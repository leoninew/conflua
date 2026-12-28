from collections.abc import Mapping, Sequence
from datetime import datetime
from pathlib import Path

from sqlalchemy import case, false, func, literal, select, true, tuple_, update
from sqlalchemy.sql.elements import ColumnElement

from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.domain.rooms.models import Channel, ChannelListStatus
from conflua.infrastructure.persistence.orm.expressions import literal_contains
from conflua.infrastructure.persistence.orm.repository import SQLAlchemyRepository
from conflua.infrastructure.persistence.schema.mappers import channel_from_model
from conflua.infrastructure.persistence.schema.models import ChannelRecord


def _normalized_keyword(keyword: str | None) -> str:
    return keyword.strip() if keyword else ""


def _name_matches(keyword: str) -> ColumnElement[bool]:
    return literal_contains(func.lower(ChannelRecord.name), func.lower(literal(keyword)))


class SQLAlchemyChannelRepository(SQLAlchemyRepository):
    """Single-responsibility persistence for room channels."""

    def lock(self, room_id: str, channel_id: str) -> None:
        if not self._is_postgresql():
            return
        self.scalar(
            select(ChannelRecord.id)
            .where(ChannelRecord.room_id == room_id, ChannelRecord.id == channel_id)
            .with_for_update(key_share=True)
        )

    def lock_many(self, targets: Sequence[tuple[str, str]]) -> None:
        if not self._is_postgresql():
            return
        ordered = sorted(set(targets))
        if not ordered:
            return
        self.tuples(
            select(ChannelRecord.room_id, ChannelRecord.id)
            .where(tuple_(ChannelRecord.room_id, ChannelRecord.id).in_(ordered))
            .order_by(ChannelRecord.room_id, ChannelRecord.id)
            .with_for_update(key_share=True)
        )

    def lock_room_channels(self, room_id: str) -> None:
        if not self._is_postgresql():
            return
        self.scalars(
            select(ChannelRecord.id)
            .where(ChannelRecord.room_id == room_id, ChannelRecord.is_deleted == false())
            .order_by(ChannelRecord.room_id, ChannelRecord.id)
            .with_for_update(key_share=True)
        )

    def default_channel_id(self, room_id: str) -> str:
        channel_id = self.scalar(
            select(ChannelRecord.id).where(
                ChannelRecord.room_id == room_id,
                ChannelRecord.is_default == true(),
                ChannelRecord.is_deleted == false(),
            )
        )
        if channel_id is None:
            raise RoomNotFoundError("频道不存在", code="channel_not_found")
        return channel_id

    def room_id_for_channel(self, channel_id: str) -> str:
        room_ids = self.scalars(
            select(ChannelRecord.room_id).where(
                ChannelRecord.id == channel_id,
                ChannelRecord.is_deleted == false(),
            )
        )
        if not room_ids:
            raise RoomNotFoundError("频道不存在", code="channel_not_found")
        if len(room_ids) > 1:
            raise RoomConflictError("频道归属不唯一", code="channel_ambiguous")
        return room_ids[0]

    def channel_exists(self, room_id: str, channel_id: str) -> bool:
        return self.get(ChannelRecord, (room_id, channel_id)) is not None

    def find_channel(self, room_id: str, channel_id: str, *, workspace_path: str) -> Channel | None:
        record = self.get(ChannelRecord, (room_id, channel_id))
        if record is None or record.is_deleted:
            return None
        return channel_from_model(record, workspace_path)

    def channel(self, room_id: str, channel_id: str, *, workspace_path: str) -> Channel:
        record = self.get(ChannelRecord, (room_id, channel_id))
        if record is None:
            raise RoomNotFoundError("频道不存在", code="channel_not_found")
        if record.is_deleted:
            raise RoomConflictError("频道已删除", code="channel_unavailable")
        return channel_from_model(record, workspace_path)

    def working_path(self, room_id: str, channel_id: str, *, workspace_path: str) -> str:
        channel = self.channel(room_id, channel_id, workspace_path=workspace_path)
        if channel.workspace_kind == "existing":
            return workspace_path
        if not channel.working_path or not Path(channel.working_path).is_dir():
            raise RoomConflictError("频道工作目录不存在", code="channel_directory_missing")
        return channel.working_path

    def _status_criteria(
        self, room_id: str, status: ChannelListStatus
    ) -> list[ColumnElement[bool]]:
        criteria: list[ColumnElement[bool]] = [
            ChannelRecord.room_id == room_id,
            ChannelRecord.is_deleted == false(),
        ]
        if status != "all":
            criteria.append(ChannelRecord.status == status)
        return criteria

    def list_active(
        self,
        room_id: str,
        *,
        workspace_path: str,
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> list[Channel]:
        return self.list_by_status(
            room_id,
            workspace_path=workspace_path,
            status="active",
            keyword=keyword,
            limit=limit,
            offset=offset,
        )

    def list_archived(
        self,
        room_id: str,
        *,
        workspace_path: str,
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> list[Channel]:
        return self.list_by_status(
            room_id,
            workspace_path=workspace_path,
            status="archived",
            keyword=keyword,
            limit=limit,
            offset=offset,
        )

    def count_archived(self, room_id: str, *, keyword: str | None = None) -> int:
        return self.count_by_status(room_id, status="archived", keyword=keyword)

    def count_by_status(
        self,
        room_id: str,
        *,
        status: ChannelListStatus = "active",
        keyword: str | None = None,
    ) -> int:
        trimmed = _normalized_keyword(keyword)
        criteria = self._status_criteria(room_id, status)
        statement = select(func.count()).select_from(ChannelRecord).where(*criteria)
        if trimmed:
            statement = statement.where(_name_matches(trimmed))
        total = self.scalar(statement)
        return int(total or 0)

    def list_by_status(
        self,
        room_id: str,
        *,
        workspace_path: str,
        status: ChannelListStatus = "active",
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> list[Channel]:
        trimmed = _normalized_keyword(keyword)
        criteria = self._status_criteria(room_id, status)
        statement = select(ChannelRecord).where(*criteria)
        if trimmed:
            statement = statement.where(_name_matches(trimmed))
        if status == "active":
            statement = statement.order_by(
                ChannelRecord.is_default.desc(), ChannelRecord.created_at, ChannelRecord.id
            )
        elif status == "archived":
            statement = statement.order_by(
                ChannelRecord.archived_at.desc(), ChannelRecord.id.desc()
            )
        else:
            statement = statement.order_by(
                case((ChannelRecord.status == "active", 0), else_=1),
                ChannelRecord.is_default.desc(),
                case(
                    (ChannelRecord.status == "active", ChannelRecord.created_at), else_=None
                ).asc(),
                case(
                    (ChannelRecord.status == "archived", ChannelRecord.archived_at), else_=None
                ).desc(),
                case((ChannelRecord.status == "active", ChannelRecord.id), else_=None).asc(),
                ChannelRecord.id.desc(),
            )
        if limit is not None:
            statement = statement.limit(limit)
        if offset > 0:
            statement = statement.offset(offset)
        records = self.scalars(statement)
        return [channel_from_model(record, workspace_path) for record in records]

    def list_active_for_rooms(self, room_workspaces: Mapping[str, str]) -> list[Channel]:
        if not room_workspaces:
            return []
        return [
            channel_from_model(record, room_workspaces[record.room_id])
            for record in self.scalars(
                select(ChannelRecord)
                .where(
                    ChannelRecord.room_id.in_(list(room_workspaces)),
                    ChannelRecord.is_deleted == false(),
                    ChannelRecord.status == "active",
                )
                .order_by(
                    ChannelRecord.room_id,
                    ChannelRecord.is_default.desc(),
                    ChannelRecord.created_at,
                    ChannelRecord.id,
                )
            )
        ]

    def active_channel_ids(self, room_ids: Sequence[str] | None = None) -> set[tuple[str, str]]:
        statement = select(ChannelRecord.room_id, ChannelRecord.id).where(
            ChannelRecord.is_deleted == false(),
            ChannelRecord.status == "active",
        )
        if room_ids is not None:
            if not room_ids:
                return set()
            statement = statement.where(ChannelRecord.room_id.in_(room_ids))
        return set(self.tuples(statement))

    def active_names(self, room_id: str, *, exclude_channel_id: str | None = None) -> list[str]:
        statement = select(ChannelRecord.name).where(
            ChannelRecord.room_id == room_id,
            ChannelRecord.is_deleted == false(),
            ChannelRecord.status == "active",
        )
        if exclude_channel_id is not None:
            statement = statement.where(ChannelRecord.id != exclude_channel_id)
        return self.scalars(statement)

    def worktree_paths(self) -> list[str]:
        return [
            path
            for path in self.scalars(
                select(ChannelRecord.worktree_path).where(
                    ChannelRecord.workspace_kind == "worktree",
                    ChannelRecord.is_deleted == false(),
                )
            )
            if path is not None
        ]

    def insert(self, channel: Channel) -> None:
        self.add(
            ChannelRecord(
                **channel.model_dump(exclude={"working_path"}),
                worktree_path=(
                    channel.working_path if channel.workspace_kind == "worktree" else None
                ),
            ),
            flush=True,
        )

    def save(self, channel: Channel) -> None:
        record = self.get(ChannelRecord, (channel.room_id, channel.id))
        if record is None:
            raise RoomNotFoundError("频道不存在", code="channel_not_found")
        record.name = channel.name
        record.description = channel.description
        record.status = channel.status
        record.archived_at = channel.archived_at
        self.flush()

    def mark_deleted(self, room_id: str, channel_id: str, deleted_at: datetime) -> None:
        self.execute(
            update(ChannelRecord)
            .where(
                ChannelRecord.room_id == room_id,
                ChannelRecord.id == channel_id,
                ChannelRecord.is_deleted == false(),
            )
            .values(is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at)
        )

    def mark_room_deleted(self, room_id: str, deleted_at: datetime) -> None:
        self.execute(
            update(ChannelRecord)
            .where(
                ChannelRecord.room_id == room_id,
                ChannelRecord.is_deleted == false(),
                ChannelRecord.status == "active",
            )
            .values(is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at)
        )
