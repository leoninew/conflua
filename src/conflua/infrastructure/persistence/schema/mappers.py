from collections.abc import Sequence
from copy import deepcopy

from conflua.domain.rooms.models import (
    Channel,
    Delivery,
    Member,
    MemberGroup,
    Message,
    MessageGroupMention,
    Room,
    Session,
)
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    DeliveryRecord,
    MemberGroupRecord,
    MemberRecord,
    MessageGroupMentionRecord,
    MessageRecord,
    RoomRecord,
    SessionRecord,
)


def channel_from_model(record: ChannelRecord, workspace_path: str) -> Channel:
    return Channel.model_validate(
        {
            **{
                name: getattr(record, name)
                for name in Channel.model_fields
                if name != "working_path"
            },
            "working_path": (
                record.worktree_path if record.workspace_kind == "worktree" else workspace_path
            ),
        }
    )


def room_from_model(record: RoomRecord) -> Room:
    return Room(
        id=record.id,
        name=record.name,
        workspace_path=record.workspace_path,
        raw_workspace_path=record.raw_workspace_path,
        description=record.description,
        created_at=record.created_at,
        archived_at=record.deleted_at,
    )


def session_from_model(record: SessionRecord) -> Session:
    return Session.model_validate(
        {
            "id": record.id,
            "name": record.name,
            "provider": record.provider,
            "runtime": record.runtime,
            "model": record.model,
            "presence": record.presence,
            "observed_at": record.observed_at,
        }
    )


def member_from_model(record: MemberRecord) -> Member:
    return Member.model_validate(
        {
            "id": record.id,
            "name": record.name,
            "session_id": record.session_id,
            "group_id": record.group_id,
            "kind": record.kind,
            "initials": record.initials,
            "presence": record.presence,
            "activity": record.activity,
            "activity_source": record.activity_source,
            "observed_at": record.observed_at,
            "deleted_at": record.deleted_at,
        }
    )


def member_group_from_model(record: MemberGroupRecord) -> MemberGroup:
    return MemberGroup.model_validate(
        {
            "id": record.id,
            "room_id": record.room_id,
            "channel_id": record.channel_id,
            "name": record.name,
            "parent_group_id": record.parent_group_id,
            "deleted_at": record.deleted_at,
        }
    )


def message_group_mention_from_model(record: MessageGroupMentionRecord) -> MessageGroupMention:
    return MessageGroupMention.model_validate(
        {"group_id": record.group_id, "name": record.group_name}
    )


def delivery_values(delivery: Delivery) -> dict[str, object]:
    delivery = Delivery.model_validate(delivery.model_dump())
    values = delivery.model_dump(exclude={"receipt"})
    values["is_deleted"] = delivery.deleted_at is not None
    receipt = delivery.receipt
    if receipt is not None and (
        delivery.queued_submission_id is None
        or receipt.get("id") != delivery.queued_submission_id
        or receipt.get("clientUserMessageId") != delivery.client_message_id
    ):
        raise ValueError("Queue receipt does not match the delivery identifiers")
    values["receipt_metadata"] = (
        {key: value for key, value in receipt.items() if key not in {"id", "clientUserMessageId"}}
        if receipt is not None
        else None
    )
    return values


def delivery_to_model(room_id: str, message_id: str, delivery: Delivery) -> DeliveryRecord:
    return DeliveryRecord(room_id=room_id, message_id=message_id, **delivery_values(delivery))


def delivery_from_model(record: DeliveryRecord) -> Delivery:
    receipt = (
        {
            **deepcopy(record.receipt_metadata),
            "id": record.queued_submission_id,
            "clientUserMessageId": record.client_message_id,
        }
        if record.receipt_metadata is not None
        else None
    )
    return Delivery.model_validate(
        {
            "id": record.id,
            "target_member_id": record.target_member_id,
            "target_session_id": record.target_session_id,
            "client_message_id": record.client_message_id,
            "status": record.status,
            "updated_at": record.updated_at or record.created_at,
            "deleted_at": record.deleted_at,
            "queued_at": record.queued_at,
            "received_at": record.received_at,
            "received_item_id": record.received_item_id,
            "received_turn_id": record.received_turn_id,
            "activation_attempted_at": record.activation_attempted_at,
            "note": record.note,
            "queued_submission_id": record.queued_submission_id,
            "receipt": receipt,
            "error": record.error,
            "submission_method": record.submission_method,
            "steered_turn_id": record.steered_turn_id,
        }
    )


def message_from_model(
    record: MessageRecord,
    *,
    sender_name: str,
    mentioned_member_ids: list[str],
    group_mentions: Sequence[MessageGroupMention] = (),
    recipient_ids: list[str],
    deliveries: list[Delivery],
) -> Message:
    return Message(
        id=record.id,
        publication_id=record.publication_id,
        seq=record.seq,
        sender_id=record.publisher_id,
        sender_name=sender_name,
        content=record.content,
        capabilities=record.capabilities,
        mentioned_member_ids=list(mentioned_member_ids),
        mentioned_group_ids=[mention.group_id for mention in group_mentions],
        group_mentions=list(group_mentions),
        recipient_ids=list(recipient_ids),
        reply_to_message_id=record.reply_to_message_id,
        created_at=record.created_at,
        deliveries=list(deliveries),
    )
