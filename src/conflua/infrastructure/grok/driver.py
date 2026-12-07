from __future__ import annotations

import re
import subprocess
from collections.abc import Callable, Mapping, Sequence
from dataclasses import replace
from typing import Any

from conflua.application.errors.members import SessionUnavailableError
from conflua.application.runtimes.ports import GrokRuntimeConfig
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.acp.adapter import (
    MODEL_CACHE_TTL_SECONDS,
    SUMMARY_CACHE_TTL_SECONDS,
    AcpLaunchConfig,
    AcpRuntimeAdapter,
)
from conflua.infrastructure.acp.dialect import AcpOpenState
from conflua.infrastructure.acp.errors import (
    AcpConfigurationError,
    AcpDisconnectedError,
    AcpRejectedError,
)
from conflua.infrastructure.acp.models import AcpModelOption, parse_config_options
from conflua.infrastructure.acp.rpc import AcpRpcClient, resolve_acp_command
from conflua.infrastructure.runtimes.hosted import CONFLUA_SYSTEM_PROMPT_APPEND
from conflua.infrastructure.runtimes.network import child_environment, https_proxy_overrides


class GrokDialect:
    runtime: AgentRuntime = "grok"
    display_name = "Grok Build"
    unavailable_error_code = "grok_unavailable"

    def build_resume_params(
        self,
        session_id: str,
        cwd: str,
        mcp_server: dict[str, Any],
        *,
        system_prompt_append: str,
    ) -> dict[str, Any]:
        return {
            "sessionId": session_id,
            "cwd": cwd,
            "mcpServers": [mcp_server],
            "_meta": {"rules": system_prompt_append},
        }

    def parse_open_state(
        self, init_result: dict[str, Any], resume_result: dict[str, Any]
    ) -> AcpOpenState:
        snapshot = parse_config_options(
            resume_result.get("configOptions"), thought_config_id="reasoning_effort"
        )
        if snapshot is None:
            return AcpOpenState()
        models = tuple(
            replace(
                option,
                default_reasoning_effort=snapshot.current_thought_level,
                supported_reasoning_efforts=snapshot.thought_levels,
            )
            if option.model_id == snapshot.current_model_id
            else option
            for option in snapshot.models
        )
        return AcpOpenState(
            current_model_id=snapshot.current_model_id,
            current_reasoning_effort=snapshot.current_thought_level,
            available_models=models,
            config_model_ids=frozenset(option.model_id for option in models),
            thought_levels=snapshot.thought_levels,
        )

    def apply_mode(self, rpc: AcpRpcClient, session_id: str, mode: str) -> None:
        raise AcpRejectedError(f"Unsupported Grok Build session mode: {mode}", -32602)

    def apply_model_and_effort(
        self,
        rpc: AcpRpcClient,
        session_id: str,
        state: AcpOpenState,
        *,
        model: str | None,
        reasoning_effort: str | None,
    ) -> AcpOpenState:
        if model is not None and model != state.current_model_id:
            state = self._set_option(rpc, session_id, "model", model)
        if reasoning_effort is not None and reasoning_effort != state.current_reasoning_effort:
            if reasoning_effort not in state.thought_levels:
                raise AcpRejectedError("Unsupported Grok Build reasoning effort", -32602)
            state = self._set_option(rpc, session_id, "reasoning_effort", reasoning_effort)
        return state

    def _set_option(
        self, rpc: AcpRpcClient, session_id: str, config_id: str, value: str
    ) -> AcpOpenState:
        response = rpc.call(
            "session/set_config_option",
            {"sessionId": session_id, "configId": config_id, "value": value},
        )
        return self.parse_open_state({}, response)

    def load_cli_models(
        self, command: Sequence[str], timeout: float, *, env: Mapping[str, str] | None = None
    ) -> tuple[AcpModelOption, ...]:
        try:
            launch = resolve_acp_command(
                [*command[:1], "--no-auto-update", "models"], runtime_label=self.display_name
            )
            completed = subprocess.run(
                launch,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=timeout,
                check=False,
                env=child_environment(env),
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
        except (AcpConfigurationError, OSError) as exc:
            raise SessionUnavailableError(
                "无法启动 Grok Build CLI，请检查配置的可执行文件路径和执行权限",
                code="session_model_unavailable",
                recovery="check_grok_cli",
            ) from exc
        if completed.returncode != 0:
            output = f"{completed.stderr}\n{completed.stdout}"
            if re.search(
                r"\b(?:auth(?:entication)?|unauthenticated|unauthorized|log(?:ged)?[ -]?in|"
                r"sign(?:ed)?[ -]?in|invalid api key|401)\b",
                output,
                re.IGNORECASE,
            ):
                raise SessionUnavailableError(
                    "Grok Build 认证失败，请检查 CLI 登录状态",
                    code="session_model_unavailable",
                    recovery="check_grok_login",
                )
            raise AcpDisconnectedError("Unable to list Grok Build models")
        _, separator, listing = completed.stdout.partition("Available models:")
        model_ids: dict[str, None] = {}
        if separator:
            for line in listing.splitlines():
                match = re.fullmatch(r"\s*[-*]\s+(\S+)(?:\s+\(default\))?\s*", line)
                if match:
                    model_ids[match[1]] = None
        if not model_ids:
            raise AcpDisconnectedError("Grok Build did not report any available models")
        return tuple(AcpModelOption(model_id, model_id) for model_id in model_ids)


class GrokRuntimeAdapter(AcpRuntimeAdapter):
    def __init__(
        self,
        *,
        conflua_url: str,
        config_provider: Callable[[], GrokRuntimeConfig],
        rpc_factory: Callable[..., AcpRpcClient] = AcpRpcClient,
        model_cache_ttl_seconds: float = MODEL_CACHE_TTL_SECONDS,
        summary_cache_ttl_seconds: float = SUMMARY_CACHE_TTL_SECONDS,
    ) -> None:
        self._config_provider = config_provider
        super().__init__(
            GrokDialect(),
            launch_provider=self._launch_config,
            conflua_url=conflua_url,
            rpc_factory=rpc_factory,
            allow_busy_prompt=False,
            prompt_prefix=CONFLUA_SYSTEM_PROMPT_APPEND,
            report_allocated_session_on_rejection=True,
            close_remote_on_shutdown=True,
            model_cache_ttl_seconds=model_cache_ttl_seconds,
            summary_cache_ttl_seconds=summary_cache_ttl_seconds,
        )

    def _launch_config(self) -> AcpLaunchConfig:
        config = self._config_provider()
        worker_command = config.command
        if config.permission == "full-access" and "--always-approve" not in worker_command:
            try:
                agent_index = worker_command.index("agent", 1) + 1
            except ValueError as exc:
                raise AcpConfigurationError(
                    "Grok full access requires the agent subcommand"
                ) from exc
            worker_command = (
                *worker_command[:agent_index],
                "--always-approve",
                *worker_command[agent_index:],
            )
        return AcpLaunchConfig(
            base_command=config.command,
            worker_command=worker_command,
            timeout=config.timeout,
            env=https_proxy_overrides(config.https_proxy),
        )
