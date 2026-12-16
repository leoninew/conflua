from __future__ import annotations

from collections.abc import Callable, Sequence

from conflua.application.dto.preferences import AntigravityPermission
from conflua.application.runtimes.ports import AntigravityRuntimeConfig
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.acp.adapter import (
    MODEL_CACHE_TTL_SECONDS,
    SUMMARY_CACHE_TTL_SECONDS,
    AcpLaunchConfig,
    AcpRuntimeAdapter,
)
from conflua.infrastructure.acp.rpc import AcpRpcClient
from conflua.infrastructure.antigravity.dialect import (
    ANTIGRAVITY_CHILD_ENV,
    AntigravityDialect,
    permission_launch_options,
)
from conflua.infrastructure.runtimes.network import https_proxy_overrides

__all__ = ["AntigravityRuntimeAdapter", "permission_launch_options"]


class AntigravityRuntimeAdapter(AcpRuntimeAdapter):
    """AgentRuntimeAdapter backed by hosted `agy acp --stdio` session workers."""

    runtime: AgentRuntime = "antigravity"

    def __init__(
        self,
        command: Sequence[str],
        timeout: float,
        *,
        conflua_url: str | None = None,
        permission: AntigravityPermission = "full-access",
        config_provider: Callable[[], AntigravityRuntimeConfig] | None = None,
        rpc_factory: Callable[..., AcpRpcClient] = AcpRpcClient,
        on_activity_change: Callable[[str], None] | None = None,
        model_cache_ttl_seconds: float = MODEL_CACHE_TTL_SECONDS,
        summary_cache_ttl_seconds: float = SUMMARY_CACHE_TTL_SECONDS,
    ) -> None:
        self.command = list(command)
        self.timeout = timeout
        self.permission = permission
        self._config_provider = config_provider
        super().__init__(
            AntigravityDialect(),
            launch_provider=self._launch_config,
            conflua_url=conflua_url,
            rpc_factory=rpc_factory,
            on_activity_change=on_activity_change,
            model_cache_ttl_seconds=model_cache_ttl_seconds,
            summary_cache_ttl_seconds=summary_cache_ttl_seconds,
        )

    def _active_config(self) -> AntigravityRuntimeConfig:
        if self._config_provider is not None:
            return self._config_provider()
        return AntigravityRuntimeConfig(
            command=tuple(self.command),
            timeout=self.timeout,
            permission=self.permission,
        )

    def _launch_for_config(self, config: AntigravityRuntimeConfig) -> tuple[list[str], str | None]:
        flags, acp_mode = permission_launch_options(config.permission)
        command = list(config.command)
        for flag in flags:
            if flag not in command:
                command.append(flag)
        return command, acp_mode

    def _launch_config(self) -> AcpLaunchConfig:
        config = self._active_config()
        worker_command, acp_mode = self._launch_for_config(config)
        return AcpLaunchConfig(
            base_command=tuple(config.command),
            worker_command=tuple(worker_command),
            timeout=config.timeout,
            acp_mode=acp_mode,
            env={**ANTIGRAVITY_CHILD_ENV, **https_proxy_overrides(config.https_proxy)},
        )
