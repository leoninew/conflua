from collections import defaultdict
from collections.abc import Sequence
from datetime import datetime

from sqlalchemy import Select, false, or_, select, tuple_, update

from conflua.domain.rooms.errors import RoomConflictError
from conflua.domain.rooms.models import AGENT_RUNTIMES, AgentRuntime, Member, Session
from conflua.infrastructure.persistence.orm.expressions import time_at_or_before
from conflua.infrastructure.persistence.orm.repository import SQLAlchemyRepository
from conflua.infrastructure.persistence.schema.mappers import (
    member_from_model,
    session_from_model,
)
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    MemberRecord,
    RoomRecord,
    SessionRecord,
    insertion_order,
)


class SQLAlchemyMemberRepository(SQLAlchemyRepository):
    """Single-responsibility persistence for room members and bound sessions."""

    def list_members(
        self, room_id: str, channel_id: str, *, include_deleted: bool = False
    ) -> list[Member]:
        statement = select(MemberRecord).where(
            MemberRecord.room_id == room_id,
            MemberRecord.channel_id == channel_id,
        )
        if not include_deleted:
            statement = statement.where(MemberRecord.is_deleted == false())
        return [
            member_from_model(record)
            for record in self.scalars(
                statement.order_by(MemberRecord.session_id.is_(None), insertion_order("members"))
            )
        ]

    def list_sessions(self, room_id: str, channel_id: str) -> list[Session]:
        return [
            session_from_model(record)
            for record in self.scalars(
                select(SessionRecord)
                .where(
                    SessionRecord.room_id == room_id,
                    select(MemberRecord.id)
                    .where(
                        MemberRecord.room_id == SessionRecord.room_id,
                        MemberRecord.channel_id == channel_id,
                        MemberRecord.session_id == SessionRecord.id,
                    )
                    .exists(),
                )
                .order_by(insertion_order("sessions"))
            )
        ]

    def get_member(self, room_id: str, channel_id: str, member_id: str) -> Member | None:
        record = self.scalar(
            select(MemberRecord).where(
                MemberRecord.room_id == room_id,
                MemberRecord.channel_id == channel_id,
                MemberRecord.id == member_id,
                (MemberRecord.is_deleted == false()),
            )
        )
        return member_from_model(record) if record is not None else None

    def member_names(
        self, room_id: str, channel_id: str, member_ids: Sequence[str]
    ) -> dict[str, str]:
        unique_ids = list(dict.fromkeys(member_ids))
        if not unique_ids:
            return {}
        return dict(
            self.tuples(
                select(MemberRecord.id, MemberRecord.name).where(
                    MemberRecord.room_id == room_id,
                    MemberRecord.channel_id == channel_id,
                    MemberRecord.id.in_(unique_ids),
                )
            )
        )

    def human_member_ids(
        self, pairs: Sequence[tuple[str, str]] | None = None
    ) -> dict[tuple[str, str], str]:
        statement = select(MemberRecord.room_id, MemberRecord.channel_id, MemberRecord.id).where(
            MemberRecord.kind == "human",
            (MemberRecord.is_deleted == false()),
        )
        if pairs is not None:
            if not pairs:
                return {}
            statement = statement.where(
                tuple_(MemberRecord.room_id, MemberRecord.channel_id).in_(list(pairs))
            )
        return {
            (room_id, channel_id): member_id
            for room_id, channel_id, member_id in self.tuples(statement)
        }

    def busy_agent_members(
        self, pairs: Sequence[tuple[str, str]]
    ) -> dict[tuple[str, str], list[str]]:
        if not pairs:
            return {}
        grouped: dict[tuple[str, str], list[str]] = defaultdict(list)
        for room_id, channel_id, member_id in self.tuples(
            select(MemberRecord.room_id, MemberRecord.channel_id, MemberRecord.id)
            .where(
                tuple_(MemberRecord.room_id, MemberRecord.channel_id).in_(list(pairs)),
                MemberRecord.kind == "agent",
                (MemberRecord.is_deleted == false()),
                MemberRecord.session_id.is_not(None),
                MemberRecord.presence == "busy",
            )
            .order_by(MemberRecord.room_id, MemberRecord.id)
        ):
            grouped[(room_id, channel_id)].append(member_id)
        return dict(grouped)

    def has_active_agent_sessions(self, pairs: Sequence[tuple[str, str]]) -> bool:
        if not pairs:
            return False
        return self.scalar(self._active_agent_sessions(pairs).limit(1)) is not None

    def active_agent_session_ids(self, pairs: Sequence[tuple[str, str]]) -> list[str]:
        if not pairs:
            return []
        return [
            session_id
            for session_id in self.scalars(
                self._active_agent_sessions(pairs).distinct().order_by(MemberRecord.session_id)
            )
            if session_id is not None
        ]

    @staticmethod
    def _active_agent_sessions(pairs: Sequence[tuple[str, str]]) -> Select[tuple[str | None]]:
        return select(MemberRecord.session_id).where(
            tuple_(MemberRecord.room_id, MemberRecord.channel_id).in_(list(pairs)),
            MemberRecord.kind == "agent",
            (MemberRecord.is_deleted == false()),
            MemberRecord.session_id.is_not(None),
            MemberRecord.presence.in_(("available", "busy")),
        )

    def active_bindings_in_room(self, room_id: str) -> list[tuple[str, str, str]]:
        return [
            (session_id, channel_id, member_id)
            for session_id, channel_id, member_id in self.tuples(
                select(MemberRecord.session_id, MemberRecord.channel_id, MemberRecord.id).where(
                    MemberRecord.room_id == room_id,
                    MemberRecord.kind == "agent",
                    MemberRecord.session_id.is_not(None),
                    (MemberRecord.is_deleted == false()),
                )
            )
            if session_id is not None
        ]

    def all_active_bindings(self) -> list[tuple[str, str, str, str, str]]:
        return [
            (room_id, channel_id, member_id, member_name, session_id)
            for room_id, channel_id, member_id, member_name, session_id in self.tuples(
                select(
                    MemberRecord.room_id,
                    MemberRecord.channel_id,
                    MemberRecord.id,
                    MemberRecord.name,
                    MemberRecord.session_id,
                ).where(
                    MemberRecord.session_id.is_not(None),
                    MemberRecord.kind == "agent",
                    (MemberRecord.is_deleted == false()),
                )
            )
            if session_id is not None
        ]

    def active_binding_presences(self) -> dict[str, set[str]]:
        statement = (
            select(MemberRecord.session_id, MemberRecord.presence)
            .join(RoomRecord, MemberRecord.room_id == RoomRecord.id)
            .join(
                ChannelRecord,
                (MemberRecord.channel_id == ChannelRecord.id)
                & (MemberRecord.room_id == ChannelRecord.room_id),
            )
            .where(
                RoomRecord.is_deleted == false(),
                ChannelRecord.is_deleted == false(),
                ChannelRecord.status == "active",
                MemberRecord.is_deleted == false(),
                MemberRecord.kind == "agent",
                MemberRecord.session_id.is_not(None),
            )
            .distinct()
        )
        grouped: dict[str, set[str]] = defaultdict(set)
        for session_id, presence in self.tuples(statement):
            if session_id is not None:
                grouped[session_id].add(presence)
        return dict(grouped)

    def session_runtime(self, session_id: str) -> AgentRuntime | None:
        value = self.scalar(
            select(SessionRecord.runtime).where(SessionRecord.id == session_id).limit(1)
        )
        if value in AGENT_RUNTIMES:
            return value
        return None

    def session_runtimes(self, session_ids: Sequence[str]) -> dict[str, AgentRuntime]:
        unique_ids = list(dict.fromkeys(session_ids))
        if not unique_ids:
            return {}
        return {
            session_id: runtime
            for session_id, runtime in self.tuples(
                select(SessionRecord.id, SessionRecord.runtime).where(
                    SessionRecord.id.in_(unique_ids)
                )
            )
            if runtime in AGENT_RUNTIMES
        }

    def save_members(
        self,
        room_id: str,
        channel_id: str,
        members: Sequence[Member],
        original: Sequence[Member],
    ) -> list[str]:
        changed: list[str] = []
        old_members = {member.id: member for member in original}
        for member in members:
            if old_members.get(member.id) == member:
                continue
            if member.session_id and member.deleted_at is None:
                existing = self.scalar(
                    select(MemberRecord.id).where(
                        MemberRecord.room_id == room_id,
                        MemberRecord.channel_id == channel_id,
                        MemberRecord.session_id == member.session_id,
                        (MemberRecord.is_deleted == false()),
                        MemberRecord.id != member.id,
                    )
                )
                if existing is not None:
                    raise RoomConflictError("该会话已加入此频道", code="session_already_joined")
            existing_record = self.get(MemberRecord, (room_id, member.id, channel_id))
            if existing_record is not None and existing_record.is_deleted:
                continue
            member_record = self.merge(
                MemberRecord(
                    room_id=room_id,
                    channel_id=channel_id,
                    **member.model_dump(),
                    is_deleted=member.deleted_at is not None,
                )
            )
            if member.deleted_at is not None:
                member_record.updated_at = member.deleted_at
            self.flush()
            changed.append(member.id)
        return changed

    def save_sessions(
        self,
        room_id: str,
        sessions: Sequence[Session],
        original: Sequence[Session],
    ) -> list[str]:
        changed: list[str] = []
        old_sessions = {item.id: item for item in original}
        for item in sessions:
            if old_sessions.get(item.id) != item:
                values = item.model_dump(exclude={"can_rename"})
                if values.get("model") is None:
                    existing_record = self.get(SessionRecord, (room_id, item.id))
                    if existing_record is not None and existing_record.model is not None:
                        values["model"] = existing_record.model
                self.merge(SessionRecord(room_id=room_id, **values), flush=True)
                changed.append(item.id)
        return changed

    def save_observation(
        self,
        room_id: str,
        channel_id: str,
        member_id: str,
        session_id: str,
        presence: str,
        activity: str,
        observed_at: datetime,
        session_name: str | None,
        *,
        refresh_cutoff: datetime,
        activity_source: str = "codex",
        session_model: str | None = None,
    ) -> tuple[bool, bool]:
        member_diff = or_(
            MemberRecord.presence.is_distinct_from(presence),
            MemberRecord.activity.is_distinct_from(activity),
            MemberRecord.activity_source.is_distinct_from(activity_source),
        )
        member_rows = self.tuples(
            select(MemberRecord, member_diff)
            .where(
                MemberRecord.room_id == room_id,
                MemberRecord.channel_id == channel_id,
                MemberRecord.id == member_id,
                MemberRecord.session_id == session_id,
                (MemberRecord.is_deleted == false()),
                or_(MemberRecord.observed_at.is_(None), MemberRecord.observed_at <= observed_at),
                or_(
                    member_diff,
                    MemberRecord.observed_at.is_(None),
                    time_at_or_before(MemberRecord.observed_at, refresh_cutoff),
                ),
            )
            .with_for_update(key_share=True)
            .execution_options(populate_existing=True)
        )
        for member, _ in member_rows:
            member.presence = presence
            member.activity = activity
            member.activity_source = activity_source
            member.observed_at = observed_at
        name_changed = (
            SessionRecord.name.is_distinct_from(session_name)
            if session_name is not None
            else false()
        )
        model_changed = (
            SessionRecord.model.is_distinct_from(session_model)
            if session_model is not None
            else false()
        )
        session_diff = or_(
            SessionRecord.presence.is_distinct_from(presence), name_changed, model_changed
        )
        session_rows = self.tuples(
            select(SessionRecord, session_diff)
            .where(
                SessionRecord.room_id == room_id,
                SessionRecord.id == session_id,
                or_(SessionRecord.observed_at.is_(None), SessionRecord.observed_at <= observed_at),
                or_(
                    session_diff,
                    SessionRecord.observed_at.is_(None),
                    time_at_or_before(SessionRecord.observed_at, refresh_cutoff),
                ),
            )
            .with_for_update(key_share=True)
            .execution_options(populate_existing=True)
        )
        for session_record, _ in session_rows:
            session_record.presence = presence
            session_record.observed_at = observed_at
            if session_name is not None:
                session_record.name = session_name
            if session_model is not None:
                session_record.model = session_model
        self.flush()
        return any(changed for _, changed in member_rows), any(
            changed for _, changed in session_rows
        )

    def update_session_model(self, room_id: str, session_id: str, model: str | None) -> bool:
        normalized = model.strip() if isinstance(model, str) else ""
        if not normalized:
            return False
        updated = self.scalar_synchronized(
            update(SessionRecord)
            .where(
                SessionRecord.room_id == room_id,
                SessionRecord.id == session_id,
                SessionRecord.model.is_distinct_from(normalized),
            )
            .values(model=normalized)
            .returning(SessionRecord.id)
        )
        self.flush()
        return updated is not None

    def update_session_name(self, session_id: str, name: str) -> list[str]:
        updated_rooms = self.scalars_synchronized(
            update(SessionRecord)
            .where(SessionRecord.id == session_id, SessionRecord.name.is_distinct_from(name))
            .values(name=name)
            .returning(SessionRecord.room_id)
        )
        self.flush()
        return updated_rooms

    def mark_agents_deleted(
        self, room_id: str, *, channel_id: str | None = None, deleted_at: datetime
    ) -> None:
        statement = update(MemberRecord).where(
            MemberRecord.room_id == room_id,
            MemberRecord.kind == "agent",
            (MemberRecord.is_deleted == false()),
        )
        if channel_id is not None:
            statement = statement.where(MemberRecord.channel_id == channel_id)
        self.execute(
            statement.values(is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at)
        )
