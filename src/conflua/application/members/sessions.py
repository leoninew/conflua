from collections.abc import Callable, Sequence
from typing import Protocol

from conflua.application.dto.members import (
    ClosedSession,
    MemberInterruptResult,
    SessionInfo,
)
from conflua.application.dto.session_models import (
    SessionModelCatalog,
    SessionModelOption,
    UpdateSessionModel,
)
from conflua.domain.rooms.models import AgentRuntime


class SessionDriver(Protocol):
    def list_sessions(
        self, working_path: str | None = None, *, runtime: AgentRuntime | None = None
    ) -> list[SessionInfo]: ...
    def find_session(
        self, thread_id: str, *, runtime: AgentRuntime | None = None
    ) -> SessionInfo | None: ...
    def connected_sessions(self, session_ids: frozenset[str]) -> list[SessionInfo]: ...
    def create_session(
        self,
        working_path: str,
        model: str,
        *,
        runtime: AgentRuntime | None = None,
        reasoning_effort: str | None = None,
    ) -> SessionInfo: ...
    def close_session(self, thread_id: str) -> ClosedSession: ...
    def inspect(self, thread_id: str, *, runtime: AgentRuntime | None = None) -> SessionInfo: ...
    def inspect_sessions(
        self,
        thread_ids: Sequence[str],
        *,
        cancelled: Callable[[], bool] | None = None,
    ) -> dict[str, SessionInfo | Exception]: ...
    def interrupt(self, thread_id: str) -> MemberInterruptResult: ...
    def resume_session(self, session_id: str, *, cwd: str | None = None) -> SessionInfo: ...
    def list_models(self, *, runtime: AgentRuntime | None = None) -> list[SessionModelOption]: ...
    def model_catalog(self, thread_id: str) -> SessionModelCatalog: ...
    def update_model(self, thread_id: str, request: UpdateSessionModel) -> SessionModelCatalog: ...
