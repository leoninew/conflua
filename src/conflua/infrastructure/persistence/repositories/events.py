from collections.abc import Sequence

from sqlalchemy import func, select

from conflua.application.dto.rooms import RoomEvent, RoomEventPage
from conflua.domain.rooms.models import RoomChangeKind
from conflua.infrastructure.persistence.orm.repository import SQLAlchemyRepository
from conflua.infrastructure.persistence.schema.models import RoomEventRecord


class SQLAlchemyEventRepository(SQLAlchemyRepository):
    """Single-responsibility persistence for room/channel change events."""

    def append(
        self,
        room_id: str,
        channel_id: str,
        kind: RoomChangeKind,
        entity_id: str,
        *,
        message_id: str | None = None,
    ) -> None:
        self.add(
            RoomEventRecord(
                room_id=room_id,
                channel_id=channel_id,
                kind=kind,
                entity_id=entity_id,
                message_id=message_id,
            ),
            flush=True,
        )

    def append_many(
        self,
        events: Sequence[tuple[str, str, RoomChangeKind, str, str | None]],
    ) -> None:
        if not events:
            return
        self.add_all(
            (
                RoomEventRecord(
                    room_id=room_id,
                    channel_id=channel_id,
                    kind=kind,
                    entity_id=entity_id,
                    message_id=message_id,
                )
                for room_id, channel_id, kind, entity_id, message_id in events
            ),
            flush=True,
        )

    def latest_event_id(self, room_id: str, channel_id: str) -> int:
        return (
            self.scalar(
                select(func.max(RoomEventRecord.event_id)).where(
                    RoomEventRecord.room_id == room_id,
                    RoomEventRecord.channel_id == channel_id,
                )
            )
            or 0
        )

    def events(
        self, room_id: str, channel_id: str, after_event_id: int, limit: int = 200
    ) -> RoomEventPage:
        if self.exists(
            select(RoomEventRecord.event_id).where(
                RoomEventRecord.room_id == room_id,
                RoomEventRecord.channel_id == channel_id,
                RoomEventRecord.kind == "clear",
                RoomEventRecord.event_id > after_event_id,
            )
        ):
            return RoomEventPage(
                events=[],
                next_event_id=self.latest_event_id(room_id, channel_id),
                has_more=False,
                resync_required=True,
            )
        if after_event_id and not self.exists(
            select(RoomEventRecord.event_id).where(
                RoomEventRecord.room_id == room_id,
                RoomEventRecord.event_id == after_event_id,
            )
        ):
            return RoomEventPage(
                events=[],
                next_event_id=self.latest_event_id(room_id, channel_id),
                has_more=False,
                resync_required=True,
            )
        rows = self.scalars(
            select(RoomEventRecord)
            .where(
                RoomEventRecord.room_id == room_id,
                RoomEventRecord.event_id > after_event_id,
                RoomEventRecord.channel_id == channel_id,
            )
            .order_by(RoomEventRecord.event_id)
            .limit(limit + 1)
        )
        events = [
            RoomEvent.model_validate(
                {
                    "event_id": record.event_id,
                    "kind": record.kind,
                    "entity_id": record.entity_id,
                    "message_id": record.message_id,
                }
            )
            for record in rows[:limit]
        ]
        return RoomEventPage(
            events=events,
            next_event_id=events[-1].event_id if events else after_event_id,
            has_more=len(rows) > limit,
            resync_required=False,
        )
