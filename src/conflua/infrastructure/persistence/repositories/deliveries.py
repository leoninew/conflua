from collections.abc import Sequence
from datetime import UTC, datetime

from sqlalchemy import and_, false, func, or_, select, true, update
from sqlalchemy.orm import aliased

from conflua.application.dto.delivery import (
    ActivationWork,
    ClaimedDelivery,
    QueueHead,
    QueueReceipt,
    ReceivedInput,
)
from conflua.application.dto.messages import CodexQueueTarget
from conflua.domain.rooms.delivery import (
    ACTIVE_DELIVERY_STATUSES,
    INTERRUPTED_SUBMISSION,
    QUEUED_NOTE,
    UNCONFIRMED_DELIVERY_STATUSES,
)
from conflua.domain.rooms.models import Delivery
from conflua.infrastructure.persistence.orm.expressions import time_at_or_before
from conflua.infrastructure.persistence.orm.repository import SQLAlchemyRepository
from conflua.infrastructure.persistence.schema.mappers import (
    delivery_from_model,
    delivery_to_model,
    delivery_values,
)
from conflua.infrastructure.persistence.schema.models import (
    DeliveryRecord,
    MessageRecord,
    insertion_order,
)


class SQLAlchemyDeliveryRepository(SQLAlchemyRepository):
    """Single-responsibility persistence for deliveries."""

    def insert_many(
        self,
        room_id: str,
        channel_id: str,
        message_id: str,
        deliveries: Sequence[Delivery],
    ) -> None:
        for delivery in deliveries:
            record = delivery_to_model(room_id, message_id, delivery)
            record.channel_id = channel_id
            self.add(record)
        self.flush()

    def by_messages(
        self, room_id: str, channel_id: str, message_ids: Sequence[str]
    ) -> dict[str, list[Delivery]]:
        if not message_ids:
            return {}
        grouped: dict[str, list[Delivery]] = {}
        for record in self.scalars(
            select(DeliveryRecord)
            .where(
                DeliveryRecord.room_id == room_id,
                DeliveryRecord.channel_id == channel_id,
                DeliveryRecord.message_id.in_(list(message_ids)),
            )
            .order_by(insertion_order("deliveries"))
        ):
            grouped.setdefault(record.message_id, []).append(delivery_from_model(record))
        return grouped

    def status_counts(self, room_id: str, channel_id: str) -> dict[str, int]:
        return {
            status: count
            for status, count in self.tuples(
                select(DeliveryRecord.status, func.count())
                .where(
                    DeliveryRecord.room_id == room_id,
                    DeliveryRecord.channel_id == channel_id,
                    (DeliveryRecord.is_deleted == false()),
                )
                .group_by(DeliveryRecord.status)
            )
        }

    def has_submitting(self, room_id: str, *, channel_id: str | None = None) -> bool:
        statement = select(DeliveryRecord.id).where(
            DeliveryRecord.room_id == room_id,
            DeliveryRecord.status == "submitting",
            (DeliveryRecord.is_deleted == false()),
        )
        if channel_id is not None:
            statement = statement.where(DeliveryRecord.channel_id == channel_id)
        return self.exists(statement)

    def has_submitting_for_session(self, session_id: str) -> bool:
        return self.exists(
            select(DeliveryRecord.id).where(
                DeliveryRecord.target_session_id == session_id,
                DeliveryRecord.status == "submitting",
                DeliveryRecord.is_deleted == false(),
            )
        )

    def channels_by_client_messages(
        self, session_id: str, client_message_ids: Sequence[str]
    ) -> list[tuple[str, str]]:
        unique_ids = list(dict.fromkeys(client_message_ids))
        if not unique_ids:
            return []
        return self.tuples(
            select(DeliveryRecord.room_id, DeliveryRecord.channel_id)
            .where(
                DeliveryRecord.target_session_id == session_id,
                DeliveryRecord.client_message_id.in_(unique_ids),
                DeliveryRecord.is_deleted == false(),
            )
            .distinct()
            .order_by(DeliveryRecord.room_id, DeliveryRecord.channel_id)
        )

    def recovery_channels(self, publication_prefix: str) -> list[tuple[str, str]]:
        criteria = DeliveryRecord.status == "submitting"
        if publication_prefix:
            matching_message = (
                select(MessageRecord.id)
                .where(
                    MessageRecord.room_id == DeliveryRecord.room_id,
                    MessageRecord.channel_id == DeliveryRecord.channel_id,
                    MessageRecord.id == DeliveryRecord.message_id,
                    MessageRecord.publication_id.startswith(publication_prefix, autoescape=True),
                )
                .correlate(DeliveryRecord)
                .exists()
            )
            criteria = or_(
                criteria,
                and_(DeliveryRecord.status == "pending", matching_message),
            )
        return self.tuples(
            select(DeliveryRecord.room_id, DeliveryRecord.channel_id)
            .where(DeliveryRecord.is_deleted == false(), criteria)
            .distinct()
            .order_by(DeliveryRecord.room_id, DeliveryRecord.channel_id)
        )

    def active_message_ids(self, room_id: str, channel_id: str) -> list[str]:
        return self.scalars(
            select(DeliveryRecord.message_id)
            .where(
                DeliveryRecord.room_id == room_id,
                DeliveryRecord.channel_id == channel_id,
                (DeliveryRecord.is_deleted == false()),
                DeliveryRecord.status.in_(ACTIVE_DELIVERY_STATUSES),
            )
            .distinct()
        )

    def soft_delete_active(
        self,
        room_id: str,
        channel_id: str,
        *,
        message_ids: Sequence[str] | None,
        deleted_at: datetime,
    ) -> list[tuple[str, str]]:
        if message_ids is not None and not message_ids:
            return []
        criteria = and_(
            DeliveryRecord.room_id == room_id,
            DeliveryRecord.channel_id == channel_id,
            (DeliveryRecord.is_deleted == false()),
            DeliveryRecord.status.in_(ACTIVE_DELIVERY_STATUSES),
        )
        if message_ids is not None:
            criteria = and_(criteria, DeliveryRecord.message_id.in_(list(message_ids)))
        return self.returning_tuples(
            update(DeliveryRecord)
            .where(criteria)
            .values(is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at)
            .returning(DeliveryRecord.id, DeliveryRecord.message_id)
        )

    def soft_delete_pending(
        self, room_id: str, *, channel_id: str | None, deleted_at: datetime
    ) -> None:
        statement = update(DeliveryRecord).where(
            DeliveryRecord.room_id == room_id,
            DeliveryRecord.status == "pending",
            (DeliveryRecord.is_deleted == false()),
        )
        if channel_id is not None:
            statement = statement.where(DeliveryRecord.channel_id == channel_id)
        self.execute(
            statement.values(is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at)
        )

    def soft_delete_pending_messages(
        self,
        room_id: str,
        channel_id: str,
        message_ids: Sequence[str],
        deleted_at: datetime,
    ) -> list[tuple[str, str]]:
        if not message_ids:
            return []
        return self.returning_tuples(
            update(DeliveryRecord)
            .where(
                DeliveryRecord.room_id == room_id,
                DeliveryRecord.channel_id == channel_id,
                DeliveryRecord.message_id.in_(list(message_ids)),
                DeliveryRecord.status == "pending",
                (DeliveryRecord.is_deleted == false()),
            )
            .values(is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at)
            .returning(DeliveryRecord.id, DeliveryRecord.message_id)
        )

    def soft_delete_pending_by_publication_prefix(
        self, publication_prefix: str, deleted_at: datetime
    ) -> list[tuple[str, str, str, str]]:
        if not publication_prefix:
            return []
        matching_message = (
            select(MessageRecord.id)
            .where(
                MessageRecord.room_id == DeliveryRecord.room_id,
                MessageRecord.channel_id == DeliveryRecord.channel_id,
                MessageRecord.id == DeliveryRecord.message_id,
                MessageRecord.publication_id.startswith(publication_prefix, autoescape=True),
            )
            .correlate(DeliveryRecord)
            .exists()
        )
        return self.returning_tuples(
            update(DeliveryRecord)
            .where(
                DeliveryRecord.status == "pending",
                (DeliveryRecord.is_deleted == false()),
                matching_message,
            )
            .values(is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at)
            .returning(
                DeliveryRecord.room_id,
                DeliveryRecord.channel_id,
                DeliveryRecord.id,
                DeliveryRecord.message_id,
            )
        )

    def soft_delete_by_message(
        self, room_id: str, channel_id: str, message_id: str, deleted_at: datetime
    ) -> int:
        removed = self.scalars_synchronized(
            update(DeliveryRecord)
            .where(
                DeliveryRecord.room_id == room_id,
                DeliveryRecord.channel_id == channel_id,
                DeliveryRecord.message_id == message_id,
                (DeliveryRecord.is_deleted == false()),
            )
            .values(is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at)
            .returning(DeliveryRecord.id)
        )
        return len(removed)

    def soft_delete_by_channel(self, room_id: str, channel_id: str, deleted_at: datetime) -> None:
        self.execute_synchronized(
            update(DeliveryRecord)
            .where(
                DeliveryRecord.room_id == room_id,
                DeliveryRecord.channel_id == channel_id,
                (DeliveryRecord.is_deleted == false()),
            )
            .values(is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at)
        )

    def codex_queue_targets(
        self,
        room_id: str,
        channel_id: str,
        *,
        message_ids: Sequence[str] | None = None,
    ) -> list[CodexQueueTarget]:
        if message_ids is not None and not message_ids:
            return []
        statement = select(
            DeliveryRecord.target_session_id, DeliveryRecord.queued_submission_id
        ).where(
            DeliveryRecord.room_id == room_id,
            DeliveryRecord.channel_id == channel_id,
            (DeliveryRecord.is_deleted == true()),
            DeliveryRecord.status.in_(("submitting", "queued")),
            DeliveryRecord.submission_method.is_distinct_from("steer"),
        )
        if message_ids is not None:
            statement = statement.where(DeliveryRecord.message_id.in_(list(message_ids)))
        return [
            CodexQueueTarget(session_id, submission_id)
            for session_id, submission_id in self.tuples(statement)
        ]

    def interrupt_submitting(self, now: datetime) -> list[tuple[str, str, str, str]]:
        return self.returning_tuples(
            update(DeliveryRecord)
            .where(DeliveryRecord.status == "submitting", (DeliveryRecord.is_deleted == false()))
            .values(
                status=INTERRUPTED_SUBMISSION.status,
                updated_at=now,
                error=INTERRUPTED_SUBMISSION.error,
            )
            .returning(
                DeliveryRecord.room_id,
                DeliveryRecord.channel_id,
                DeliveryRecord.id,
                DeliveryRecord.message_id,
            )
        )

    def pending_candidates(
        self, excluded_sessions: frozenset[str], now: datetime
    ) -> list[tuple[str, str, Delivery, bool]]:
        active = aliased(DeliveryRecord)
        busy = (
            select(active.id)
            .where(
                active.target_session_id == DeliveryRecord.target_session_id,
                active.status == "submitting",
                (active.is_deleted == false()),
            )
            .exists()
        )
        rows = self.scalars(
            select(DeliveryRecord)
            .where(
                or_(
                    DeliveryRecord.status == "pending",
                    and_(DeliveryRecord.status == "unknown", DeliveryRecord.attempt_count > 0),
                ),
                (DeliveryRecord.is_deleted == false()),
                DeliveryRecord.target_session_id.not_in(excluded_sessions),
                ~busy,
            )
            .order_by(insertion_order("deliveries"))
        )
        return [
            (
                record.room_id,
                record.channel_id,
                delivery_from_model(record),
                record.status == "pending"
                and (record.next_attempt_at is None or record.next_attempt_at <= now),
            )
            for record in rows
        ]

    def claim_pending(
        self, room_id: str, channel_id: str, delivery_id: str, now: datetime
    ) -> tuple[Delivery, int, str] | None:
        records = self.scalars_synchronized(
            update(DeliveryRecord)
            .where(
                DeliveryRecord.room_id == room_id,
                DeliveryRecord.channel_id == channel_id,
                DeliveryRecord.id == delivery_id,
                DeliveryRecord.status == "pending",
                (DeliveryRecord.is_deleted == false()),
            )
            .values(
                status="submitting",
                updated_at=now,
                attempt_count=DeliveryRecord.attempt_count + 1,
                next_attempt_at=None,
            )
            .returning(DeliveryRecord)
        )
        if len(records) != 1:
            return None
        record = records[0]
        return delivery_from_model(record), record.attempt_count, record.message_id

    def defer_delivery(
        self, work: ClaimedDelivery, reason: str, next_attempt_at: datetime
    ) -> list[tuple[str, str, str, str]]:
        return self.returning_tuples(
            update(DeliveryRecord)
            .where(
                DeliveryRecord.room_id == work.room_id,
                DeliveryRecord.channel_id == work.channel_id,
                DeliveryRecord.id == work.delivery.id,
                DeliveryRecord.status == "submitting",
                (DeliveryRecord.is_deleted == false()),
                DeliveryRecord.client_message_id == work.delivery.client_message_id,
                DeliveryRecord.attempt_count == work.attempt_count,
            )
            .values(
                status="pending",
                updated_at=datetime.now(UTC),
                next_attempt_at=next_attempt_at,
                note=reason,
                error=None,
            )
            .returning(
                DeliveryRecord.room_id,
                DeliveryRecord.channel_id,
                DeliveryRecord.id,
                DeliveryRecord.message_id,
            )
        )

    def queued_activation_candidates(
        self, excluded_sessions: frozenset[str], now: datetime
    ) -> list[tuple[str, str, Delivery]]:
        busy = aliased(DeliveryRecord)
        rows = self.scalars(
            select(DeliveryRecord)
            .where(
                DeliveryRecord.status == "queued",
                DeliveryRecord.submission_method == "queue",
                DeliveryRecord.attempt_count > 0,
                DeliveryRecord.queued_submission_id.is_not(None),
                DeliveryRecord.receipt_metadata.is_not(None),
                DeliveryRecord.activation_attempted_at.is_(None),
                (DeliveryRecord.is_deleted == false()),
                DeliveryRecord.next_attempt_at.is_not(None),
                time_at_or_before(DeliveryRecord.next_attempt_at, now),
                DeliveryRecord.target_session_id.not_in(excluded_sessions),
                ~select(busy.id)
                .where(
                    busy.target_session_id == DeliveryRecord.target_session_id,
                    busy.status == "submitting",
                    (busy.is_deleted == false()),
                )
                .exists(),
            )
            .order_by(DeliveryRecord.next_attempt_at, insertion_order("deliveries"))
        )
        return [(record.room_id, record.channel_id, delivery_from_model(record)) for record in rows]

    def bump_activation_attempt(
        self, room_id: str, channel_id: str, delivery_id: str, next_attempt_at: datetime
    ) -> ActivationWork | None:
        records = self.scalars_synchronized(
            update(DeliveryRecord)
            .where(
                DeliveryRecord.room_id == room_id,
                DeliveryRecord.channel_id == channel_id,
                DeliveryRecord.id == delivery_id,
                DeliveryRecord.status == "queued",
                DeliveryRecord.submission_method == "queue",
                DeliveryRecord.attempt_count > 0,
                DeliveryRecord.queued_submission_id.is_not(None),
                DeliveryRecord.receipt_metadata.is_not(None),
                DeliveryRecord.activation_attempted_at.is_(None),
                (DeliveryRecord.is_deleted == false()),
            )
            .values(next_attempt_at=next_attempt_at)
            .returning(DeliveryRecord)
        )
        if len(records) != 1:
            return None
        record = records[0]
        if record.queued_submission_id is None:
            return None
        return ActivationWork(
            record.target_session_id, record.client_message_id, record.queued_submission_id
        )

    def finish_delivery(
        self, room_id: str, channel_id: str, delivery: Delivery
    ) -> list[tuple[str, str, str, str]]:
        values = delivery_values(delivery)
        for field in ("id", "target_member_id", "target_session_id", "client_message_id"):
            del values[field]
        values["next_attempt_at"] = (
            datetime.now(UTC)
            if delivery.status == "queued" and delivery.submission_method == "queue"
            else None
        )
        return self.returning_tuples(
            update(DeliveryRecord)
            .where(
                DeliveryRecord.room_id == room_id,
                DeliveryRecord.channel_id == channel_id,
                DeliveryRecord.id == delivery.id,
                DeliveryRecord.status == "submitting",
                (DeliveryRecord.is_deleted == false()),
                DeliveryRecord.client_message_id == delivery.client_message_id,
            )
            .values(**values)
            .returning(
                DeliveryRecord.room_id,
                DeliveryRecord.channel_id,
                DeliveryRecord.id,
                DeliveryRecord.message_id,
            )
        )

    def claim_activation(
        self, room_id: str, channel_id: str, session_id: str, head: QueueHead
    ) -> list[tuple[str, str, str, str]]:
        if head.client_message_id is None:
            return []
        return self.returning_tuples(
            update(DeliveryRecord)
            .where(
                DeliveryRecord.room_id == room_id,
                DeliveryRecord.channel_id == channel_id,
                DeliveryRecord.target_session_id == session_id,
                DeliveryRecord.status == "queued",
                DeliveryRecord.submission_method.is_distinct_from("steer"),
                (DeliveryRecord.is_deleted == false()),
                DeliveryRecord.queued_submission_id == head.id,
                DeliveryRecord.client_message_id == head.client_message_id,
                DeliveryRecord.activation_attempted_at.is_(None),
            )
            .values(activation_attempted_at=datetime.now(UTC), next_attempt_at=None)
            .returning(
                DeliveryRecord.room_id,
                DeliveryRecord.channel_id,
                DeliveryRecord.id,
                DeliveryRecord.message_id,
            )
        )

    def delivery_note(
        self, session_id: str, client_message_id: str, note: str
    ) -> list[tuple[str, str, str, str]]:
        return self.returning_tuples(
            update(DeliveryRecord)
            .where(
                DeliveryRecord.target_session_id == session_id,
                DeliveryRecord.status == "queued",
                (DeliveryRecord.is_deleted == false()),
                DeliveryRecord.client_message_id == client_message_id,
            )
            .values(note=note)
            .returning(
                DeliveryRecord.room_id,
                DeliveryRecord.channel_id,
                DeliveryRecord.id,
                DeliveryRecord.message_id,
            )
        )

    def unconfirmed_inputs(self) -> dict[str, set[str]]:
        result: dict[str, set[str]] = {}
        rows = self.tuples(
            select(DeliveryRecord.target_session_id, DeliveryRecord.client_message_id)
            .where(
                DeliveryRecord.status.in_(UNCONFIRMED_DELIVERY_STATUSES),
                (DeliveryRecord.is_deleted == false()),
            )
            .order_by(insertion_order("deliveries"))
        )
        for session_id, client_message_id in rows:
            result.setdefault(session_id, set()).add(client_message_id)
        return result

    def confirm_input(
        self, session_id: str, received: ReceivedInput
    ) -> list[tuple[str, str, str, str]]:
        now = datetime.now(UTC)
        return self.returning_tuples(
            update(DeliveryRecord)
            .where(
                DeliveryRecord.target_session_id == session_id,
                DeliveryRecord.status.in_(UNCONFIRMED_DELIVERY_STATUSES),
                (DeliveryRecord.is_deleted == false()),
                DeliveryRecord.client_message_id == received.client_message_id,
            )
            .values(
                status="received",
                updated_at=now,
                received_at=now,
                received_item_id=received.item_id,
                received_turn_id=received.turn_id,
                note=None,
                error=None,
            )
            .returning(
                DeliveryRecord.room_id,
                DeliveryRecord.channel_id,
                DeliveryRecord.id,
                DeliveryRecord.message_id,
            )
        )

    def confirm_queue(
        self, session_id: str, client_message_id: str, receipt: QueueReceipt
    ) -> list[tuple[str, str, str, str]]:
        if (
            receipt.metadata.get("id") != receipt.id
            or receipt.metadata.get("clientUserMessageId") != client_message_id
        ):
            raise ValueError("Queue evidence does not match the original request")
        now = datetime.now(UTC)
        return self.returning_tuples(
            update(DeliveryRecord)
            .where(
                DeliveryRecord.target_session_id == session_id,
                DeliveryRecord.client_message_id == client_message_id,
                DeliveryRecord.status == "unknown",
                DeliveryRecord.attempt_count > 0,
                DeliveryRecord.submission_method.is_distinct_from("steer"),
                (DeliveryRecord.is_deleted == false()),
            )
            .values(
                status="queued",
                submission_method="queue",
                queued_submission_id=receipt.id,
                receipt_metadata={
                    key: value
                    for key, value in receipt.metadata.items()
                    if key not in {"id", "clientUserMessageId"}
                },
                queued_at=now,
                updated_at=now,
                note=QUEUED_NOTE,
                error=None,
                next_attempt_at=now,
            )
            .returning(
                DeliveryRecord.room_id,
                DeliveryRecord.channel_id,
                DeliveryRecord.id,
                DeliveryRecord.message_id,
            )
        )
