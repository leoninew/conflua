from datetime import datetime

from sqlalchemy import false, select, text, update

from conflua.domain.rooms.errors import RoomNotFoundError
from conflua.domain.rooms.models import Room
from conflua.infrastructure.persistence.orm.repository import SQLAlchemyRepository
from conflua.infrastructure.persistence.schema.mappers import room_from_model
from conflua.infrastructure.persistence.schema.models import RoomRecord, insertion_order


class SQLAlchemyRoomRepository(SQLAlchemyRepository):
    """Single-responsibility persistence for rooms."""

    def lock(self, room_id: str) -> None:
        if not self._is_postgresql():
            return
        self.scalar(
            select(RoomRecord.id).where(RoomRecord.id == room_id).with_for_update(key_share=True)
        )

    def lock_workspace(self, workspace_identity: str) -> None:
        if not self._is_postgresql():
            return
        self.execute(
            text(
                "SELECT pg_advisory_xact_lock("
                "hashtextextended("
                "'conflua:workspace:' || current_schema() || ':' || :workspace_identity, 0"
                ")"
                ")"
            ).bindparams(workspace_identity=workspace_identity)
        )

    def rooms(self) -> list[Room]:
        return [
            room_from_model(record)
            for record in self.scalars(
                select(RoomRecord)
                .where(RoomRecord.is_deleted == false())
                .order_by(insertion_order("rooms"))
            )
        ]

    def find_room(self, room_id: str) -> Room | None:
        record = self.get(RoomRecord, room_id)
        if record is None or record.is_deleted:
            return None
        return room_from_model(record)

    def room(self, room_id: str) -> Room:
        room = self.find_room(room_id)
        if room is None:
            raise RoomNotFoundError("聊天室不存在", code="room_not_found")
        return room

    def workspace_paths(self, *, exclude_room_id: str | None = None) -> list[str]:
        statement = select(RoomRecord.workspace_path).where(RoomRecord.is_deleted == false())
        if exclude_room_id is not None:
            statement = statement.where(RoomRecord.id != exclude_room_id)
        return self.scalars(statement)

    def insert(self, room: Room) -> None:
        payload = room.model_dump(exclude={"archived_at", "repository_key"})
        if payload.get("created_at") is None:
            payload.pop("created_at", None)
        self.add(RoomRecord(**payload), flush=True)

    def update(self, room: Room) -> None:
        self.execute_synchronized(
            update(RoomRecord)
            .where(RoomRecord.id == room.id)
            .values(
                workspace_path=room.workspace_path,
                raw_workspace_path=room.raw_workspace_path,
                name=room.name,
                description=room.description,
            )
        )

    def mark_deleted(self, room_id: str, deleted_at: datetime) -> None:
        self.execute(
            update(RoomRecord)
            .where(RoomRecord.id == room_id, RoomRecord.is_deleted == false())
            .values(is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at)
        )
