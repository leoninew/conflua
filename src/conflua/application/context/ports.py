from collections.abc import Sequence
from datetime import datetime
from typing import Protocol

from conflua.application.dto.context import (
    ContextMessage,
    ContextQuery,
    MemberCatalog,
)


class ContextQueries(Protocol):
    def catalog(self, room_id: str, member_id: str) -> MemberCatalog: ...


class ContextRepository(Protocol):
    def record_provision(
        self,
        room_id: str,
        channel_id: str,
        member_id: str,
        request: ContextQuery,
        messages: Sequence[ContextMessage],
        query_id: str,
        provided_at: datetime,
    ) -> None: ...
