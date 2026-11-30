from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import Any, Protocol

from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.acp.models import AcpModelOption
from conflua.infrastructure.acp.rpc import AcpRpcClient


@dataclass(frozen=True)
class AcpOpenState:
    current_model_id: str | None = None
    current_reasoning_effort: str | None = None
    available_models: tuple[AcpModelOption, ...] = ()
    config_model_ids: frozenset[str] = frozenset()
    thought_levels: tuple[str, ...] = ()


class AcpDialect(Protocol):
    """Runtime-specific ACP dialect hooks plugged into the shared ACP engine."""

    runtime: AgentRuntime
    display_name: str
    unavailable_error_code: str

    def build_resume_params(
        self,
        session_id: str,
        cwd: str,
        mcp_server: dict[str, Any],
        *,
        system_prompt_append: str,
    ) -> dict[str, Any]: ...

    def parse_open_state(
        self,
        init_result: dict[str, Any],
        resume_result: dict[str, Any],
    ) -> AcpOpenState: ...

    def apply_mode(self, rpc: AcpRpcClient, session_id: str, mode: str) -> None: ...

    def apply_model_and_effort(
        self,
        rpc: AcpRpcClient,
        session_id: str,
        state: AcpOpenState,
        *,
        model: str | None,
        reasoning_effort: str | None,
    ) -> AcpOpenState: ...

    def load_cli_models(
        self, command: Sequence[str], timeout: float, *, env: Mapping[str, str] | None = None
    ) -> tuple[AcpModelOption, ...]: ...


def apply_config_option_mode(rpc: AcpRpcClient, session_id: str, mode: str) -> None:
    rpc.call(
        "session/set_config_option",
        {
            "sessionId": session_id,
            "configId": "mode",
            "value": mode,
        },
    )
