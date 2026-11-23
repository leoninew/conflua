from datetime import UTC, datetime

from sqlalchemy import (
    Boolean,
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
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column

from conflua.domain.rooms.models import CapabilityReference
from conflua.infrastructure.persistence.types import (
    CapabilityReferences,
    ISODateTime,
    ReceiptMetadata,
)

CREATED_AT_DEFAULT = "(strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00')"


def audit_now() -> datetime:
    return datetime.now(UTC)


class Base(DeclarativeBase):
    created_at: Mapped[datetime] = mapped_column(
        ISODateTime, server_default=text(CREATED_AT_DEFAULT)
    )
    updated_at: Mapped[datetime | None] = mapped_column(ISODateTime, onupdate=audit_now)


class SoftDelete:
    is_deleted: Mapped[bool] = mapped_column(
        Boolean(create_constraint=True), server_default=text("0")
    )
    deleted_at: Mapped[datetime | None] = mapped_column(ISODateTime)


class MemberRoleRecord(Base):
    __tablename__ = "member_roles"

    id: Mapped[str] = mapped_column(Text, primary_key=True)
    name: Mapped[str] = mapped_column(Text, unique=True)
    prompt: Mapped[str] = mapped_column(Text)
    is_active: Mapped[bool] = mapped_column(
        Boolean(create_constraint=True), server_default=text("1")
    )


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
    base_commit: Mapped[str | None] = mapped_column(Text)
    archived_at: Mapped[datetime | None] = mapped_column(ISODateTime)

    __table_args__ = (
        PrimaryKeyConstraint("room_id", "id"),
        CheckConstraint("workspace_kind IN ('existing', 'worktree')"),
        CheckConstraint("is_default IN (0, 1)"),
        CheckConstraint("status IN ('active', 'archived')"),
        Index(
            "channels_active_name",
            "room_id",
            "name",
            unique=True,
            sqlite_where=text("is_deleted = 0 AND status = 'active'"),
        ),
        Index("channels_default", "room_id", unique=True, sqlite_where=text("is_default = 1")),
    )


class ChannelScoped:
    channel_id: Mapped[str] = mapped_column(Text, primary_key=True)


class ScopedEntity:
    id: Mapped[str] = mapped_column(Text, primary_key=True, sort_order=-3)
    channel_id: Mapped[str] = mapped_column(Text, primary_key=True, sort_order=-1)


class TopicRecord(ScopedEntity, SoftDelete, Base):
    __tablename__ = "topics"

    room_id: Mapped[str] = mapped_column(
        Text, ForeignKey("rooms.id"), primary_key=True, sort_order=-2
    )
    name: Mapped[str] = mapped_column(Text)
    description: Mapped[str] = mapped_column(Text)

    __table_args__ = (
        PrimaryKeyConstraint("room_id", "id", "channel_id"),
        ForeignKeyConstraint(["room_id", "channel_id"], ["channels.room_id", "channels.id"]),
        Index(
            "topics_active_name",
            "room_id",
            "channel_id",
            "name",
            unique=True,
            sqlite_where=text("is_deleted = 0"),
        ),
    )


class TopicSettingRecord(Base):
    __tablename__ = "topic_settings"

    id: Mapped[str] = mapped_column(Text, primary_key=True)
    name: Mapped[str | None] = mapped_column(Text, unique=True)
    description: Mapped[str | None] = mapped_column(Text)
    is_active: Mapped[bool] = mapped_column(
        Boolean(create_constraint=True), server_default=text("1")
    )
    room_id: Mapped[str | None] = mapped_column(Text)
    channel_id: Mapped[str | None] = mapped_column(Text)
    topic_id: Mapped[str | None] = mapped_column(Text)

    __table_args__ = (
        UniqueConstraint("room_id", "channel_id", "topic_id"),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "topic_id"],
            ["topics.room_id", "topics.channel_id", "topics.id"],
        ),
    )


class SessionRecord(Base):
    __tablename__ = "sessions"

    id: Mapped[str] = mapped_column(Text, primary_key=True)
    room_id: Mapped[str] = mapped_column(Text, ForeignKey("rooms.id"), primary_key=True)
    name: Mapped[str] = mapped_column(Text)
    provider: Mapped[str] = mapped_column(Text)
    presence: Mapped[str] = mapped_column(Text)
    observed_at: Mapped[datetime | None] = mapped_column(ISODateTime)

    __table_args__ = (
        PrimaryKeyConstraint("room_id", "id"),
        CheckConstraint("presence IN ('available', 'busy', 'offline', 'unknown')"),
    )


class MemberRecord(ScopedEntity, SoftDelete, Base):
    __tablename__ = "members"

    room_id: Mapped[str] = mapped_column(
        Text, ForeignKey("rooms.id"), primary_key=True, sort_order=-2
    )
    session_id: Mapped[str | None] = mapped_column(Text)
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
        ),
        Index(
            "members_active_session",
            "room_id",
            "channel_id",
            "session_id",
            unique=True,
            sqlite_where=text("is_deleted = 0"),
        ),
        Index(
            "members_human",
            "room_id",
            "channel_id",
            unique=True,
            sqlite_where=text("kind = 'human'"),
        ),
    )


class MemberTopicRecord(ChannelScoped, Base):
    __tablename__ = "member_topics"

    room_id: Mapped[str] = mapped_column(Text, primary_key=True)
    member_id: Mapped[str] = mapped_column(Text, primary_key=True)
    topic_id: Mapped[str] = mapped_column(Text, primary_key=True)
    position: Mapped[int]

    __table_args__ = (
        ForeignKeyConstraint(
            ["room_id", "channel_id", "member_id"],
            ["members.room_id", "members.channel_id", "members.id"],
        ),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "topic_id"],
            ["topics.room_id", "topics.channel_id", "topics.id"],
        ),
    )


class MessageRecord(ScopedEntity, SoftDelete, Base):
    __tablename__ = "messages"

    room_id: Mapped[str] = mapped_column(
        Text, ForeignKey("rooms.id"), primary_key=True, sort_order=-2
    )
    publisher_id: Mapped[str] = mapped_column(Text)
    reply_to_message_id: Mapped[str | None] = mapped_column(Text)
    seq: Mapped[int]
    publication_id: Mapped[str | None] = mapped_column(Text)
    content: Mapped[str] = mapped_column(Text)
    capabilities: Mapped[tuple[CapabilityReference, ...]] = mapped_column(
        CapabilityReferences, nullable=False, default=tuple, server_default=text("'[]'")
    )

    __table_args__ = (
        PrimaryKeyConstraint("room_id", "id", "channel_id"),
        CheckConstraint("seq > 0"),
        UniqueConstraint("room_id", "seq"),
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


class MessageTopicRecord(ChannelScoped, Base):
    __tablename__ = "message_topics"

    room_id: Mapped[str] = mapped_column(Text, primary_key=True)
    message_id: Mapped[str] = mapped_column(Text, primary_key=True)
    topic_id: Mapped[str] = mapped_column(Text, primary_key=True)
    position: Mapped[int]

    __table_args__ = (
        CheckConstraint("position >= 0"),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "message_id"],
            ["messages.room_id", "messages.channel_id", "messages.id"],
        ),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "topic_id"],
            ["topics.room_id", "topics.channel_id", "topics.id"],
        ),
        Index("message_topics_topic", "room_id", "topic_id", "message_id"),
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
        CheckConstraint("submission_method IN ('queue', 'steer')"),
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


class RoomEventRecord(Base):
    __tablename__ = "room_events"

    event_id: Mapped[int] = mapped_column(primary_key=True, autoincrement=True)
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
    topic_id: Mapped[str | None] = mapped_column(Text)
    keyword: Mapped[str | None] = mapped_column(Text)
    before_seq: Mapped[int | None]
    after_seq: Mapped[int | None]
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
        ForeignKeyConstraint(
            ["room_id", "channel_id", "topic_id"],
            ["topics.room_id", "topics.channel_id", "topics.id"],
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


class TopicPositionRecord(ChannelScoped, Base):
    __tablename__ = "member_topic_positions"

    room_id: Mapped[str] = mapped_column(Text, primary_key=True)
    member_id: Mapped[str] = mapped_column(Text, primary_key=True)
    topic_id: Mapped[str] = mapped_column(Text, primary_key=True)
    seq: Mapped[int]

    __table_args__ = (
        CheckConstraint("seq >= 0"),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "member_id"],
            ["members.room_id", "members.channel_id", "members.id"],
        ),
        ForeignKeyConstraint(
            ["room_id", "channel_id", "topic_id"],
            ["topics.room_id", "topics.channel_id", "topics.id"],
        ),
    )
