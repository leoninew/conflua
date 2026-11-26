from collections.abc import Sequence
from datetime import datetime

from conflua.application.dto.context import ContextMessage, ContextQuery
from conflua.infrastructure.persistence.orm.repository import SQLAlchemyRepository
from conflua.infrastructure.persistence.schema.models import (
    ContextMessageRecord,
    ContextQueryRecord,
)


class SQLAlchemyContextRepository(SQLAlchemyRepository):
    """Single-responsibility persistence for context provision audit logs."""

    def record_provision(
        self,
        room_id: str,
        channel_id: str,
        member_id: str,
        request: ContextQuery,
        messages: Sequence[ContextMessage],
        query_id: str,
        provided_at: datetime,
    ) -> None:
        self.add(
            ContextQueryRecord(
                id=query_id,
                room_id=room_id,
                channel_id=channel_id,
                member_id=member_id,
                message_id=request.message_id,
                keyword=request.keyword,
                before_seq=request.before_seq,
                after_seq=request.after_seq,
                page_limit=request.limit,
                provided_at=provided_at,
            ),
            flush=True,
        )
        self.add_all(
            (
                ContextMessageRecord(
                    room_id=room_id,
                    channel_id=channel_id,
                    query_id=query_id,
                    message_id=message.id,
                    position=position,
                )
                for position, message in enumerate(messages)
            ),
            flush=True,
        )
