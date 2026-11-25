from datetime import datetime

from sqlalchemy import false, select, true, update

from conflua.application.dto.messages import CodexQueueTarget
from conflua.domain.rooms.delivery import ACTIVE_DELIVERY_STATUSES
from conflua.domain.rooms.models import Message
from conflua.infrastructure.persistence.mappers import delivery_to_model
from conflua.infrastructure.persistence.models import (
    DeliveryRecord,
    MessageMentionRecord,
    MessageRecipientRecord,
    MessageRecord,
    RoomEventRecord,
)
from conflua.infrastructure.persistence.repositories._message_reads import (
    SQLAlchemyMessageReads,
)


class SQLAlchemyMessageRepository(SQLAlchemyMessageReads):
    def insert_message(self, room_id: str, message: Message) -> None:
        channel_id = self.channel_id_for(room_id)
        self.session.add(
            MessageRecord(
                room_id=room_id,
                channel_id=channel_id,
                id=message.id,
                seq=message.seq,
                publisher_id=message.sender_id,
                publication_id=message.publication_id,
                content=message.content,
                capabilities=message.capabilities,
                reply_to_message_id=message.reply_to_message_id,
                created_at=message.created_at,
            )
        )
        self.session.flush()
        self.session.add_all(
            MessageMentionRecord(
                room_id=room_id,
                channel_id=channel_id,
                message_id=message.id,
                member_id=member_id,
                position=position,
            )
            for position, member_id in enumerate(message.mentioned_member_ids)
        )
        self.session.add_all(
            MessageRecipientRecord(
                room_id=room_id,
                channel_id=channel_id,
                message_id=message.id,
                member_id=member_id,
                position=position,
            )
            for position, member_id in enumerate(message.recipient_ids)
        )
        self.session.add(
            RoomEventRecord(
                room_id=room_id,
                channel_id=channel_id,
                kind="message",
                entity_id=message.id,
                message_id=message.id,
            )
        )
        self.session.flush()
        for delivery in message.deliveries:
            record = delivery_to_model(room_id, message.id, delivery)
            record.channel_id = channel_id
            self.session.add(record)
            self.session.add(
                RoomEventRecord(
                    room_id=room_id,
                    channel_id=channel_id,
                    kind="delivery",
                    entity_id=delivery.id,
                    message_id=message.id,
                )
            )
        self.session.flush()

    def clear_queue(
        self,
        room_id: str,
        *,
        member_id: str | None,
        deleted_at: datetime,
        message_id: str | None = None,
    ) -> int:
        channel_id = self.channel_id_for(room_id)
        scope = self.scope(room_id, member_id=member_id)
        if message_id is not None:
            scope &= MessageRecord.id == message_id
        criteria = (
            (DeliveryRecord.room_id == room_id)
            & (DeliveryRecord.channel_id == channel_id)
            & (DeliveryRecord.is_deleted == false())
            & DeliveryRecord.status.in_(ACTIVE_DELIVERY_STATUSES)
            & DeliveryRecord.message_id.in_(select(MessageRecord.id).where(scope))
        )
        events = (
            self.session.execute(
                select(DeliveryRecord.id, DeliveryRecord.message_id).where(criteria)
            )
            .tuples()
            .all()
        )
        self.session.execute(
            update(DeliveryRecord)
            .where(criteria)
            .values(is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at)
            .execution_options(synchronize_session="fetch")
        )
        self.session.add_all(
            RoomEventRecord(
                room_id=room_id,
                channel_id=channel_id,
                kind="delivery",
                entity_id=delivery_id,
                message_id=message_id,
            )
            for delivery_id, message_id in events
        )
        self.session.flush()
        return len({message_id for delivery_id, message_id in events})

    def codex_queue_targets(self, room_id: str, *, member_id: str | None) -> list[CodexQueueTarget]:
        scope = self.scope(room_id, member_id=member_id)
        return [
            CodexQueueTarget(session_id, submission_id)
            for session_id, submission_id in self.session.execute(
                select(DeliveryRecord.target_session_id, DeliveryRecord.queued_submission_id).where(
                    DeliveryRecord.room_id == room_id,
                    DeliveryRecord.channel_id == self.channel_id_for(room_id),
                    (DeliveryRecord.is_deleted == true()),
                    DeliveryRecord.status.in_(("submitting", "queued")),
                    DeliveryRecord.submission_method.is_distinct_from("steer"),
                    DeliveryRecord.message_id.in_(select(MessageRecord.id).where(scope)),
                )
            )
        ]
