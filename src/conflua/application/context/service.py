from datetime import UTC, datetime

from conflua.application.context.ports import ContextRepository
from conflua.application.dto.context import ContextQuery, ContextResult
from conflua.application.transactions import RepositoryScope
from conflua.domain.identifiers import new_tsid


class ContextService:
    def __init__(self, scope: RepositoryScope[ContextRepository]) -> None:
        self.scope = scope

    def provide(self, room_id: str, member_id: str, request: ContextQuery) -> ContextResult:
        with self.scope.write() as repository:
            repository.require_member(room_id, member_id)
            messages, more = repository.select_messages(room_id, request, member_id)
            query_id = None
            if messages:
                query_id = new_tsid()
                repository.record_provision(
                    room_id, member_id, request, messages, query_id, datetime.now(UTC)
                )
            forward = request.after_seq is not None
            return ContextResult(
                query_id=query_id,
                messages=messages,
                has_more=more,
                next_before_seq=messages[0].seq if more and not forward else None,
                next_after_seq=messages[-1].seq if more and forward else None,
            )
