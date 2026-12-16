from __future__ import annotations

import subprocess
from collections.abc import Mapping, Sequence
from dataclasses import replace
from types import MappingProxyType
from typing import Any

from conflua.application.dto.preferences import AntigravityPermission
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.acp.dialect import AcpOpenState, apply_config_option_mode
from conflua.infrastructure.acp.errors import (
    AcpConfigurationError,
    AcpDisconnectedError,
    AcpRejectedError,
)
from conflua.infrastructure.acp.models import (
    AcpModelOption,
    merge_model_options,
    parse_config_options,
)
from conflua.infrastructure.acp.rpc import AcpRpcClient, resolve_acp_command
from conflua.infrastructure.antigravity.models import (
    parse_cli_models_output,
    parse_models,
    resolve_flat_model_variant,
)
from conflua.infrastructure.runtimes.network import child_environment

ANTIGRAVITY_CHILD_ENV: Mapping[str, str] = MappingProxyType(
    {
        # Prevent `agy` from spawning a detached `--bg-updater` process that opens a
        # visible Windows console when invoking `agy --version` under GUI hosts.
        "AGY_CLI_DISABLE_AUTO_UPDATE": "true",
    }
)


def permission_launch_options(permission: AntigravityPermission) -> tuple[list[str], str | None]:
    if permission == "full-access":
        return ["--dangerously-skip-permissions"], None
    if permission == "sandbox-auto":
        return ["--sandbox"], "auto"
    if permission == "accept-edits":
        return [], "accept-edits"
    return [], "plan"


class AntigravityDialect:
    """Antigravity (`agy acp --stdio`) ACP dialect implementation."""

    runtime: AgentRuntime = "antigravity"
    display_name: str = "Antigravity"
    unavailable_error_code: str = "antigravity_unavailable"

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
            "_meta": {
                "antigravity": {"systemPrompt": {"append": system_prompt_append}},
            },
        }

    def parse_open_state(
        self,
        init_result: dict[str, Any],
        resume_result: dict[str, Any],
    ) -> AcpOpenState:
        del init_result
        parsed_model, grouped_models = parse_models(resume_result.get("models"))
        raw_models = resume_result.get("models")
        raw_current_id = raw_models.get("currentModelId") if isinstance(raw_models, dict) else None
        _norm_model, parsed_effort = resolve_flat_model_variant(
            raw_current_id if isinstance(raw_current_id, str) else None,
            grouped_models,
        )
        config_snapshot = parse_config_options(resume_result.get("configOptions"))
        models = merge_model_options(grouped_models, config_snapshot)
        config_model_ids = (
            frozenset(option.model_id for option in config_snapshot.models)
            if config_snapshot is not None
            else frozenset()
        )
        current_model = (
            config_snapshot.current_model_id
            if config_snapshot is not None and config_snapshot.current_model_id is not None
            else parsed_model
        )
        current_effort = (
            config_snapshot.current_thought_level if config_snapshot is not None else parsed_effort
        )
        thought_levels = config_snapshot.thought_levels if config_snapshot is not None else ()
        return AcpOpenState(
            current_model_id=current_model,
            current_reasoning_effort=current_effort,
            available_models=models,
            config_model_ids=config_model_ids,
            thought_levels=thought_levels,
        )

    def apply_mode(self, rpc: AcpRpcClient, session_id: str, mode: str) -> None:
        apply_config_option_mode(rpc, session_id, mode)

    def apply_model_and_effort(
        self,
        rpc: AcpRpcClient,
        session_id: str,
        state: AcpOpenState,
        *,
        model: str | None,
        reasoning_effort: str | None,
    ) -> AcpOpenState:
        current_model = state.current_model_id
        current_effort = state.current_reasoning_effort
        thought_levels = state.thought_levels

        if model is not None:
            if state.config_model_ids and model in state.config_model_ids:
                if model != current_model:
                    updated = rpc.call(
                        "session/set_config_option",
                        {
                            "sessionId": session_id,
                            "configId": "model",
                            "value": model,
                        },
                    )
                    updated_snapshot = parse_config_options(updated.get("configOptions"))
                    if updated_snapshot is not None:
                        current_model = updated_snapshot.current_model_id or model
                        current_effort = updated_snapshot.current_thought_level
                        thought_levels = updated_snapshot.thought_levels
                    else:
                        current_model = model
            elif model != current_model:
                rpc.call(
                    "session/set_model",
                    {"sessionId": session_id, "modelId": model},
                )
                normalized, effort_from_slug = resolve_flat_model_variant(
                    model, state.available_models
                )
                current_model = normalized or model
                if effort_from_slug is not None:
                    current_effort = effort_from_slug

        if reasoning_effort is not None:
            if state.config_model_ids and (
                not thought_levels or reasoning_effort not in thought_levels
            ):
                raise AcpRejectedError(
                    f"Unsupported Antigravity reasoning effort: {reasoning_effort}",
                    -32602,
                )
            if current_effort != reasoning_effort:
                updated = rpc.call(
                    "session/set_config_option",
                    {
                        "sessionId": session_id,
                        "configId": "thought_level",
                        "value": reasoning_effort,
                    },
                )
                updated_snapshot = parse_config_options(updated.get("configOptions"))
                if updated_snapshot is not None:
                    current_effort = updated_snapshot.current_thought_level or reasoning_effort
                    thought_levels = updated_snapshot.thought_levels
                else:
                    current_effort = reasoning_effort

        return replace(
            state,
            current_model_id=current_model,
            current_reasoning_effort=current_effort,
            thought_levels=thought_levels,
        )

    def load_cli_models(
        self, command: Sequence[str], timeout: float, *, env: Mapping[str, str] | None = None
    ) -> tuple[AcpModelOption, ...]:
        if not command or not command[0].strip():
            raise AcpConfigurationError("Antigravity ACP command cannot be blank")
        launch = resolve_acp_command([command[0], "models"], runtime_label=self.display_name)
        merged_env = {**ANTIGRAVITY_CHILD_ENV, **(env or {})}
        completed = subprocess.run(
            launch,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
            check=False,
            env=child_environment(merged_env),
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        if completed.returncode != 0:
            raise AcpDisconnectedError(
                completed.stderr.strip() or "Failed to query Antigravity models"
            )
        return tuple(parse_cli_models_output(completed.stdout))
