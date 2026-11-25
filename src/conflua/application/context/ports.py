from datetime import datetime
from typing import Protocol

from conflua.application.dto.context import (
    ContextMessage,
    ContextQuery,
    MemberCatalog,
)


class ContextQueries(Protocol):
    def catalog(self, room_id: str, member_id: str) -> MemberCatalog: ...


class ContextReadRepository(Protocol):
    def catalog(self, room_id: str, member_id: str) -> MemberCatalog: ...
    def require_member(self, room_id: str, member_id: str) -> None: ...


class ContextRepository(Protocol):
    def require_member(self, room_id: str, member_id: str) -> None: ...
    def select_messages(
        self, room_id: str, request: ContextQuery, member_id: str
    ) -> tuple[list[ContextMessage], bool]: ...
    def record_provision(
        self,
        room_id: str,
        member_id: str,
        request: ContextQuery,
        messages: list[ContextMessage],
        query_id: str,
        provided_at: datetime,
    ) -> None: ...


class ContextData(ContextReadRepository, ContextRepository, Protocol):
    pass
