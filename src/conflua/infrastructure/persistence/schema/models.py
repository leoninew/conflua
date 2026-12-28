from datetime import datetime
from typing import Literal

from sqlalchemy import (
    BigInteger,
    CheckConstraint,
    ForeignKey,
    ForeignKeyConstraint,
    Index,
    Integer,
    PrimaryKeyConstraint,
    Text,
    UniqueConstraint,
    text,
)
from sqlalchemy.orm import Mapped, mapped_column
from sqlalchemy.sql.elements import ColumnElement

from conflua.domain.rooms.models import CapabilityReference
from conflua.infrastructure.persistence.orm.base import Base, SoftDelete
from conflua.infrastructure.persistence.orm.expressions import insertion_order_column
from conflua.infrastructure.persistence.orm.types import ISODateTime
from conflua.infrastructure.persistence.schema.types import (
    CapabilityReferences,
    ReceiptMetadata,
)


def insertion_order(
    table: Literal[
        "rooms",
        "sessions",
        "members",
        "member_groups",
        "deliveries",
    ],
) -> ColumnElement[int]:
    if table not in {"rooms", "sessions", "members", "member_groups", "deliveries"}:
        raise ValueError(f"Unsupported insertion-order table: {table!r}")
    return insertion_order_column(table)


class RoomRecord(SoftDelete, Base):
    __tablename__ = "rooms"

    id: Mapped[str] = mapped_column(Text, primary_key=True)
    workspace_path: Mapped[str] = mapped_column(Text)
    raw_workspace_path: Mapped[str] = mapped_column(Text)
    name: Mapped[str] = mapped_column(Text)
    description: Mapped[str] = mapped_column(Text)

    __table_args__ = (
        Index(
            "rooms_active_workspace",
            "workspace_path",
            unique=True,
            sqlite_where=text("is_deleted = 0"),
            postgresql_where=text("NOT is_deleted"),
        ),
    )


class ChannelRecord(SoftDelete, Base):
    __tablename__ = "channels"

    id: Mapped[str] = mapped_column(Text, primary_key=True)
    room_id: Mapped[str] = mapped_column(Text, ForeignKey("rooms.id"), primary_key=True)
    name: Mapped[str] = mapped_column(Text)
    description: Mapped[str] = mapped_column(Text, server_default="")
    worktree_path: Mapped[str | None] = mapped_column(Text)
    is_default: Mapped[bool]
    status: Mapped[str] = mapped_column(Text, default="active", server_default="active")
    workspace_kind: Mapped[str] = mapped_column(Text)
    branch: Mapped[str | None] = mapped_column(Text)
    base_branch: Mapped[str | None] = mapped_column(Text)
    base_commit: Mapped[str | None] = mapped_column(Text)
    archived_at: Mapped[datetime | None] = mapped_column(ISODateTime)

    __table_args__ = (
        PrimaryKeyConstraint("room_id", "id"),
        CheckConstraint("workspace_kind IN ('existing', 'worktree')"),
        CheckConstraint("is_default IN (false, true)"),
        CheckConstraint("status IN ('active', 'archived')"),
        Index(
            "channels_active_name",
            "room_id",
            "name",
            unique=True,
            sqlite_where=text("is_deleted = 0 AND status = 'active'"),
            postgresql_where=text("NOT is_deleted AND status = 'active'"),
        ),
        Index(
            "channels_default",
            "room_id",
            unique=True,
            sqlite_where=text("is_default = 1"),
            postgresql_where=text("is_default"),
        ),
    )


class ChannelScoped:
    channel_id: Mapped[str] = mapped_column(Text, primary_key=True)


class ScopedEntity:
    id: Mapped[str] = mapped_column(Text, primary_key=True, sort_order=-3)
    channel_id: Mapped[str] = mapped_column(Text, primary_key=True, sort_order=-1)


class SessionRecord(Base):
    __tablename__ = "sessions"

    id: Mapped[str] = mapped_column(Text, primary_key=True)
    room_id: Mapped[str] = mapped_column(Text, ForeignKey("rooms.id"), primary_key=True)
    name: Mapped[str] = mapped_column(Text)
    provider: Mapped[str] = mapped_column(Text)
    runtime: Mapped[str] = mapped_column(Text, default="codex", server_default="codex")
    model: Mapped[str | None] = mapped_column(Text)
    presence: Mapped[str] = mapped_column(Text)
    observed_at: Mapped[datetime | None] = mapped_column(ISODateTime)

    __table_args__ = (
        PrimaryKeyConstraint("room_id", "id"),
        CheckConstraint("length(trim(runtime)) > 0"),
        CheckConstraint("presence IN ('available', 'busy', 'offline', 'unknown')"),
    )


class MemberGroupRecord(ScopedEntity, SoftDelete, Base):
    __tablename__ = "member_groups"

    room_id: Mapped[str] = mapped_column(
        Text, ForeignKey("rooms.id"), primary_key=True, sort_order=-2
    )
    name: Mapped[str] = mapped_column(Text)
    parent_group_id: Mapped[str | None] = mapped_column(Text)

    __table_args__ = (
        PrimaryKeyConstraint("room_id", "id", "channel_id"),
        ForeignKeyConstraint(["room_id", "channel_id"], ["channels.room_id", "channels.id"]),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "parent_group_id"],
            ["member_groups.room_id", "member_groups.channel_id", "member_groups.id"],
        ),
        Index("member_groups_parent", "room_id", "channel_id", "parent_group_id"),
        Index(
            "member_groups_active_root_name",
            "room_id",
            "channel_id",
            "name",
            unique=True,
            sqlite_where=text("is_deleted = 0 AND parent_group_id IS NULL"),
            postgresql_where=text("NOT is_deleted AND parent_group_id IS NULL"),
        ),
        Index(
            "member_groups_active_child_name",
            "room_id",
            "channel_id",
            "parent_group_id",
            "name",
            unique=True,
            sqlite_where=text("is_deleted = 0 AND parent_group_id IS NOT NULL"),
            postgresql_where=text("NOT is_deleted AND parent_group_id IS NOT NULL"),
        ),
    )


class MemberRecord(ScopedEntity, SoftDelete, Base):
    __tablename__ = "members"

    room_id: Mapped[str] = mapped_column(
        Text, ForeignKey("rooms.id"), primary_key=True, sort_order=-2
    )
    session_id: Mapped[str | None] = mapped_column(Text)
    group_id: Mapped[str | None] = mapped_column(Text)
    name: Mapped[str] = mapped_column(Text)
    kind: Mapped[str] = mapped_column(Text)
    initials: Mapped[str] = mapped_column(Text)
    presence: Mapped[str] = mapped_column(Text)
    activity: Mapped[str] = mapped_column(Text)
    activity_source: Mapped[str] = mapped_column(Text)
    observed_at: Mapped[datetime | None] = mapped_column(ISODateTime)

    __table_args__ = (
        PrimaryKeyConstraint("room_id", "id", "channel_id"),
        ForeignKeyConstraint(["room_id", "channel_id"], ["channels.room_id", "channels.id"]),
        ForeignKeyConstraint(["room_id", "session_id"], ["sessions.room_id", "sessions.id"]),
        CheckConstraint("kind IN ('human', 'agent')"),
        CheckConstraint("presence IN ('available', 'busy', 'offline', 'unknown')"),
        Index(
            "members_active_name",
            "room_id",
            "channel_id",
            "name",
            unique=True,
            sqlite_where=text("is_deleted = 0"),
            postgresql_where=text("NOT is_deleted"),
        ),
        Index(
            "members_active_session",
            "room_id",
            "channel_id",
            "session_id",
            unique=True,
            sqlite_where=text("is_deleted = 0"),
            postgresql_where=text("NOT is_deleted"),
        ),
        Index(
            "members_human",
            "room_id",
            "channel_id",
            unique=True,
            sqlite_where=text("kind = 'human'"),
            postgresql_where=text("kind = 'human'"),
        ),
        Index("members_group", "room_id", "channel_id", "group_id"),
    )


class MessageRecord(ScopedEntity, SoftDelete, Base):
    __tablename__ = "messages"

    room_id: Mapped[str] = mapped_column(
        Text, ForeignKey("rooms.id"), primary_key=True, sort_order=-2
    )
    publisher_id: Mapped[str] = mapped_column(Text)
    reply_to_message_id: Mapped[str | None] = mapped_column(Text)
    seq: Mapped[int] = mapped_column(BigInteger().with_variant(Integer(), "sqlite"))
    publication_id: Mapped[str | None] = mapped_column(Text)
    content: Mapped[str] = mapped_column(Text)
    capabilities: Mapped[tuple[CapabilityReference, ...]] = mapped_column(
        CapabilityReferences, nullable=False, default=tuple, server_default=text("'[]'")
    )

    __table_args__ = (
        PrimaryKeyConstraint("room_id", "id", "channel_id"),
        CheckConstraint("seq > 0"),
        UniqueConstraint("room_id", "channel_id", "seq"),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "publisher_id"],
            ["members.room_id", "members.channel_id", "members.id"],
        ),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "reply_to_message_id"],
            ["messages.room_id", "messages.channel_id", "messages.id"],
        ),
        Index(
            "messages_publication",
            "room_id",
            "channel_id",
            "publisher_id",
            "publication_id",
            unique=True,
        ),
        Index("messages_sender_page", "room_id", "channel_id", "publisher_id", "seq"),
    )


class MessageMentionRecord(ChannelScoped, Base):
    __tablename__ = "message_mentions"

    room_id: Mapped[str] = mapped_column(Text, primary_key=True)
    message_id: Mapped[str] = mapped_column(Text, primary_key=True)
    member_id: Mapped[str] = mapped_column(Text, primary_key=True)
    position: Mapped[int]

    __table_args__ = (
        CheckConstraint("position >= 0"),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "message_id"],
            ["messages.room_id", "messages.channel_id", "messages.id"],
        ),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "member_id"],
            ["members.room_id", "members.channel_id", "members.id"],
        ),
        Index("message_mentions_member", "room_id", "member_id", "message_id"),
    )


class MessageGroupMentionRecord(ChannelScoped, Base):
    __tablename__ = "message_group_mentions"

    room_id: Mapped[str] = mapped_column(Text, primary_key=True)
    message_id: Mapped[str] = mapped_column(Text, primary_key=True)
    group_id: Mapped[str] = mapped_column(Text, primary_key=True)
    position: Mapped[int]
    group_name: Mapped[str] = mapped_column(Text)

    __table_args__ = (
        CheckConstraint("position >= 0"),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "message_id"],
            ["messages.room_id", "messages.channel_id", "messages.id"],
        ),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "group_id"],
            ["member_groups.room_id", "member_groups.channel_id", "member_groups.id"],
        ),
        Index("message_group_mentions_group", "room_id", "group_id", "message_id"),
    )


class MessageRecipientRecord(ChannelScoped, Base):
    __tablename__ = "message_recipients"

    room_id: Mapped[str] = mapped_column(Text, primary_key=True)
    message_id: Mapped[str] = mapped_column(Text, primary_key=True)
    member_id: Mapped[str] = mapped_column(Text, primary_key=True)
    position: Mapped[int]

    __table_args__ = (
        CheckConstraint("position >= 0"),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "message_id"],
            ["messages.room_id", "messages.channel_id", "messages.id"],
        ),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "member_id"],
            ["members.room_id", "members.channel_id", "members.id"],
        ),
        Index("message_recipients_member", "room_id", "member_id", "message_id"),
    )


class DeliveryRecord(ScopedEntity, SoftDelete, Base):
    __tablename__ = "deliveries"

    room_id: Mapped[str] = mapped_column(Text, primary_key=True, sort_order=-2)
    message_id: Mapped[str] = mapped_column(Text)
    target_member_id: Mapped[str] = mapped_column(Text)
    target_session_id: Mapped[str] = mapped_column(Text)
    client_message_id: Mapped[str] = mapped_column(Text)
    status: Mapped[str] = mapped_column(Text)
    attempt_count: Mapped[int] = mapped_column(Integer, default=0, server_default="0")
    next_attempt_at: Mapped[datetime | None] = mapped_column(ISODateTime)
    queued_at: Mapped[datetime | None] = mapped_column(ISODateTime)
    received_at: Mapped[datetime | None] = mapped_column(ISODateTime)
    received_item_id: Mapped[str | None] = mapped_column(Text)
    received_turn_id: Mapped[str | None] = mapped_column(Text)
    activation_attempted_at: Mapped[datetime | None] = mapped_column(ISODateTime)
    note: Mapped[str | None] = mapped_column(Text)
    queued_submission_id: Mapped[str | None] = mapped_column(Text)
    receipt_metadata: Mapped[dict[str, object] | None] = mapped_column(ReceiptMetadata)
    submission_method: Mapped[str | None] = mapped_column(Text)
    steered_turn_id: Mapped[str | None] = mapped_column(Text)
    error: Mapped[str | None] = mapped_column(Text)

    __table_args__ = (
        PrimaryKeyConstraint("room_id", "id", "channel_id"),
        CheckConstraint(
            "status IN ('pending', 'submitting', 'queued', 'received', 'rejected', 'unknown')"
        ),
        CheckConstraint("submission_method IN ('queue', 'steer', 'prompt')"),
        UniqueConstraint("room_id", "channel_id", "message_id", "target_member_id"),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "message_id"],
            ["messages.room_id", "messages.channel_id", "messages.id"],
        ),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "target_member_id"],
            ["members.room_id", "members.channel_id", "members.id"],
        ),
        ForeignKeyConstraint(["room_id", "target_session_id"], ["sessions.room_id", "sessions.id"]),
        Index("deliveries_dispatch", "status", "target_session_id"),
        Index("deliveries_client", "target_session_id", "client_message_id", unique=True),
    )


class TaskRecord(ScopedEntity, SoftDelete, Base):
    __tablename__ = "tasks"

    room_id: Mapped[str] = mapped_column(
        Text, ForeignKey("rooms.id"), primary_key=True, sort_order=-2
    )
    seq: Mapped[int] = mapped_column(BigInteger().with_variant(Integer(), "sqlite"))
    parent_task_id: Mapped[str | None] = mapped_column(Text)
    title: Mapped[str] = mapped_column(Text)
    description: Mapped[str | None] = mapped_column(Text)
    status: Mapped[str] = mapped_column(Text, server_default="todo")
    assignee_member_id: Mapped[str | None] = mapped_column(Text)
    created_by_member_id: Mapped[str | None] = mapped_column(Text)
    note: Mapped[str | None] = mapped_column(Text)
    source_message_seq: Mapped[int | None] = mapped_column(
        BigInteger().with_variant(Integer(), "sqlite")
    )
    started_at: Mapped[datetime | None] = mapped_column(ISODateTime)
    finished_at: Mapped[datetime | None] = mapped_column(ISODateTime)

    __table_args__ = (
        PrimaryKeyConstraint("room_id", "id", "channel_id"),
        UniqueConstraint("room_id", "channel_id", "seq"),
        CheckConstraint("seq > 0"),
        CheckConstraint("source_message_seq > 0"),
        CheckConstraint("status IN ('todo', 'in_progress', 'blocked', 'done', 'cancelled')"),
        ForeignKeyConstraint(["room_id", "channel_id"], ["channels.room_id", "channels.id"]),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "parent_task_id"],
            ["tasks.room_id", "tasks.channel_id", "tasks.id"],
        ),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "assignee_member_id"],
            ["members.room_id", "members.channel_id", "members.id"],
        ),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "created_by_member_id"],
            ["members.room_id", "members.channel_id", "members.id"],
        ),
    )


class TaskDependencyRecord(Base):
    __tablename__ = "task_dependencies"

    room_id: Mapped[str] = mapped_column(Text, primary_key=True)
    channel_id: Mapped[str] = mapped_column(Text, primary_key=True)
    task_id: Mapped[str] = mapped_column(Text, primary_key=True)
    depends_on_task_id: Mapped[str] = mapped_column(Text, primary_key=True)
    position: Mapped[int] = mapped_column(Integer)

    __table_args__ = (
        CheckConstraint("task_id <> depends_on_task_id"),
        CheckConstraint("position >= 0"),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "task_id"],
            ["tasks.room_id", "tasks.channel_id", "tasks.id"],
        ),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "depends_on_task_id"],
            ["tasks.room_id", "tasks.channel_id", "tasks.id"],
        ),
        Index("task_dependencies_target", "room_id", "channel_id", "depends_on_task_id"),
    )


class RoomEventRecord(Base):
    __tablename__ = "room_events"

    event_id: Mapped[int] = mapped_column(
        BigInteger().with_variant(Integer(), "sqlite"), primary_key=True, autoincrement=True
    )
    room_id: Mapped[str] = mapped_column(Text, ForeignKey("rooms.id"))
    channel_id: Mapped[str] = mapped_column(Text)
    kind: Mapped[str] = mapped_column(Text)
    entity_id: Mapped[str] = mapped_column(Text)
    message_id: Mapped[str | None] = mapped_column(Text)

    __table_args__ = (
        ForeignKeyConstraint(["room_id", "channel_id"], ["channels.room_id", "channels.id"]),
        Index("room_events_cursor", "room_id", "channel_id", "event_id"),
        {"sqlite_autoincrement": True},
    )


class ContextQueryRecord(Base):
    __tablename__ = "member_context_queries"

    id: Mapped[str] = mapped_column(Text, primary_key=True)
    room_id: Mapped[str] = mapped_column(Text)
    channel_id: Mapped[str] = mapped_column(Text)
    member_id: Mapped[str] = mapped_column(Text)
    message_id: Mapped[str | None] = mapped_column(Text)
    keyword: Mapped[str | None] = mapped_column(Text)
    before_seq: Mapped[int | None] = mapped_column(BigInteger().with_variant(Integer(), "sqlite"))
    after_seq: Mapped[int | None] = mapped_column(BigInteger().with_variant(Integer(), "sqlite"))
    page_limit: Mapped[int]
    provided_at: Mapped[datetime] = mapped_column(ISODateTime)

    __table_args__ = (
        UniqueConstraint("room_id", "channel_id", "id"),
        CheckConstraint("before_seq >= 1"),
        CheckConstraint("after_seq >= 0"),
        CheckConstraint("page_limit BETWEEN 1 AND 200"),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "member_id"],
            ["members.room_id", "members.channel_id", "members.id"],
        ),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "message_id"],
            ["messages.room_id", "messages.channel_id", "messages.id"],
        ),
        Index("member_context_queries_member", "room_id", "member_id"),
    )


class ContextMessageRecord(ChannelScoped, Base):
    __tablename__ = "member_context_messages"

    room_id: Mapped[str] = mapped_column(Text, primary_key=True)
    query_id: Mapped[str] = mapped_column(Text, primary_key=True)
    message_id: Mapped[str] = mapped_column(Text, primary_key=True)
    position: Mapped[int]

    __table_args__ = (
        CheckConstraint("position >= 0"),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "query_id"],
            [
                "member_context_queries.room_id",
                "member_context_queries.channel_id",
                "member_context_queries.id",
            ],
        ),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "message_id"],
            ["messages.room_id", "messages.channel_id", "messages.id"],
        ),
    )


class DispatchLeaseRecord(Base):
    __tablename__ = "dispatch_leases"

    scope: Mapped[str] = mapped_column(Text, primary_key=True)
    owner_id: Mapped[str] = mapped_column(Text)
    acquired_at: Mapped[datetime] = mapped_column(ISODateTime)
    renewed_at: Mapped[datetime] = mapped_column(ISODateTime)
    expires_at: Mapped[datetime] = mapped_column(ISODateTime)
