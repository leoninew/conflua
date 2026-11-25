from typing import Protocol

from conflua.application.dto.members import MemberInterruptResult, SessionInfo
from conflua.application.dto.session_models import SessionModelCatalog, UpdateSessionModel


class SessionUnavailableError(RuntimeError):
    def __init__(self, message: str, *, code: str = "service_unavailable") -> None:
        super().__init__(message)
        self.code = code


class SessionCreationRejected(RuntimeError):
    def __init__(self, message: str, *, code: str = "session_create_rejected") -> None:
        super().__init__(message)
        self.code = code


class SessionCreationUnknown(RuntimeError):
    def __init__(self, message: str, *, code: str = "session_create_unknown") -> None:
        super().__init__(message)
        self.code = code


class SessionCreationPartialError(RuntimeError):
    def __init__(self, message: str, *, session_id: str) -> None:
        super().__init__(message)
        self.code = "session_created_not_joined"
        self.session_id = session_id


class SessionInterruptRejected(RuntimeError):
    def __init__(self, message: str, *, code: str) -> None:
        super().__init__(message)
        self.code = code


class SessionDriver(Protocol):
    def list_sessions(self, working_path: str | None = None) -> list[SessionInfo]: ...
    def connected_sessions(self, session_ids: frozenset[str]) -> list[SessionInfo]: ...
    def create_session(self, working_path: str, model: str) -> SessionInfo: ...
    def inspect(self, thread_id: str) -> SessionInfo: ...
    def interrupt(self, thread_id: str) -> MemberInterruptResult: ...
    def model_catalog(self, thread_id: str) -> SessionModelCatalog: ...
    def update_model(self, thread_id: str, request: UpdateSessionModel) -> SessionModelCatalog: ...


class SessionModelRejected(RuntimeError):
    def __init__(self, message: str, *, code: str) -> None:
        super().__init__(message)
        self.code = code
