from collections.abc import Callable, Sequence
from dataclasses import dataclass
from typing import Any, Protocol, runtime_checkable

from conflua.application.dto.capabilities import McpCatalog, SkillCatalog
from conflua.application.dto.delivery import (
    DirectReceipt,
    InputPage,
    QueueHead,
    QueuePage,
    QueueReceipt,
    QueueRequest,
    SteerReceipt,
)
from conflua.application.dto.members import ClosedSession, MemberInterruptResult, SessionInfo
from conflua.application.dto.preferences import (
    AntigravityPermission,
    ClaudePermission,
    CodexPermission,
    GrokPermission,
)
from conflua.application.dto.session_models import (
    SessionModelCatalog,
    SessionModelOption,
    UpdateSessionModel,
)
from conflua.domain.rooms.models import AgentRuntime

type SubmissionReceipt = QueueReceipt | SteerReceipt | DirectReceipt


@dataclass(frozen=True)
class CodexRuntimeConfig:
    command: tuple[str, ...]
    timeout: float
    permission: CodexPermission = "full-access"
    https_proxy: str = ""


@dataclass(frozen=True)
class AntigravityRuntimeConfig:
    command: tuple[str, ...]
    timeout: float
    permission: AntigravityPermission = "full-access"
    https_proxy: str = ""


@dataclass(frozen=True)
class GrokRuntimeConfig:
    command: tuple[str, ...]
    timeout: float
    permission: GrokPermission = "full-access"
    https_proxy: str = ""


@dataclass(frozen=True)
class ClaudeRuntimeConfig:
    command: tuple[str, ...]
    timeout: float
    permission: ClaudePermission = "full-access"
    https_proxy: str = ""


class AgentRuntimeConfigProvider(Protocol):
    def codex_config(self) -> CodexRuntimeConfig: ...
    def antigravity_config(self) -> AntigravityRuntimeConfig: ...
    def grok_config(self) -> GrokRuntimeConfig: ...
    def claude_config(self) -> ClaudeRuntimeConfig: ...


type TerminalEventCallback = Callable[[str, str, dict[str, Any]], None]


@runtime_checkable
class TerminalEventSupport(Protocol):
    def set_terminal_event_callback(self, callback: TerminalEventCallback | None) -> None: ...


@runtime_checkable
class ActivityCallbackSupport(Protocol):
    def set_activity_callback(self, callback: Callable[[str], None] | None) -> None: ...


@runtime_checkable
class ReconnectCallbackSupport(Protocol):
    def set_reconnect_callback(self, callback: Callable[[], None] | None) -> None: ...


@runtime_checkable
class LiveSkillSupport(Protocol):
    def list_live_skills(self, workspace_path: str) -> SkillCatalog: ...


@runtime_checkable
class ExternalQueueSupport(Protocol):
    def enqueue(
        self, thread_id: str, client_message_id: str, request: QueueRequest
    ) -> QueueReceipt: ...
    def delete(self, thread_id: str, queued_submission_id: str) -> bool: ...
    def activation_candidate(self, thread_id: str) -> QueueHead | None: ...
    def activate(self, thread_id: str, queued_submission_id: str) -> str: ...
    def read_input_page(self, thread_id: str, cursor: str | None = None) -> InputPage: ...
    def read_queue_page(self, thread_id: str, cursor: str | None = None) -> QueuePage: ...


class AgentRuntimeAdapter(Protocol):
    @property
    def runtime(self) -> AgentRuntime: ...

    def list_sessions(self, working_path: str | None = None) -> list[SessionInfo]: ...
    def find_session(self, session_id: str) -> SessionInfo | None: ...
    def connected_sessions(self, session_ids: frozenset[str]) -> list[SessionInfo]: ...
    def create_session(
        self,
        working_path: str,
        model: str,
        *,
        reasoning_effort: str | None = None,
    ) -> SessionInfo: ...
    def rename_session(self, session_id: str, name: str) -> SessionInfo: ...
    def close_session(self, session_id: str) -> ClosedSession: ...
    def inspect(self, session_id: str) -> SessionInfo: ...
    def inspect_sessions(
        self,
        session_ids: Sequence[str],
        *,
        cancelled: Callable[[], bool] | None = None,
        include_offline: bool = True,
    ) -> dict[str, SessionInfo | Exception]: ...
    def interrupt(self, session_id: str) -> MemberInterruptResult: ...
    def resume_session(self, session_id: str, *, cwd: str | None = None) -> SessionInfo: ...
    def list_models(self) -> list[SessionModelOption]: ...
    def model_catalog(self, session_id: str) -> SessionModelCatalog: ...
    def update_model(self, session_id: str, request: UpdateSessionModel) -> SessionModelCatalog: ...
    def submit(
        self, session_id: str, client_message_id: str, request: QueueRequest
    ) -> SubmissionReceipt: ...
    def list_skills(self, workspace_path: str, *, force_reload: bool = False) -> SkillCatalog: ...
    def list_mcp_servers(self, session_id: str) -> McpCatalog: ...
    def close(self) -> None: ...


def as_external_queue(adapter: object) -> ExternalQueueSupport | None:
    if isinstance(adapter, ExternalQueueSupport):
        return adapter
    return None
