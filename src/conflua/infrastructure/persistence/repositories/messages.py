from collections.abc import Sequence
from datetime import datetime

from sqlalchemy import Select, and_, false, func, literal, or_, select, tuple_, update
from sqlalchemy.sql.elements import ColumnElement

from conflua.application.dto.messages import MessageSearchFilter, MessageUpdatesQuery
from conflua.domain.rooms.errors import RoomInputError
from conflua.domain.rooms.models import Message, MessageGroupMention
from conflua.infrastructure.persistence.orm.expressions import (
    literal_contains,
    time_at_or_after,
    time_before,
)
from conflua.infrastructure.persistence.orm.repository import SQLAlchemyRepository
from conflua.infrastructure.persistence.schema.mappers import (
    message_from_model,
    message_group_mention_from_model,
)
from conflua.infrastructure.persistence.schema.models import (
    DeliveryRecord,
    MessageGroupMentionRecord,
    MessageMentionRecord,
    MessageRecipientRecord,
    MessageRecord,
)


class SQLAlchemyMessageRepository(SQLAlchemyRepository):
    """Single-responsibility persistence for messages, mentions, and recipients."""

    @staticmethod
    def _visibility(member_id: str | None) -> ColumnElement[bool] | None:
        if member_id is None:
            return None
        return or_(
            MessageRecord.publisher_id == member_id,
            select(MessageRecipientRecord.message_id)
            .where(
                MessageRecipientRecord.room_id == MessageRecord.room_id,
                MessageRecipientRecord.channel_id == MessageRecord.channel_id,
                MessageRecipientRecord.message_id == MessageRecord.id,
                MessageRecipientRecord.member_id == member_id,
            )
            .correlate(MessageRecord)
            .exists(),
        )

    def _relations(self, statement: Select[tuple[str, str]]) -> dict[str, list[str]]:
        relations: dict[str, list[str]] = {}
        for message_id, target_id in self.tuples(statement):
            relations.setdefault(message_id, []).append(target_id)
        return relations

    def _hydrate(
        self, room_id: str, channel_id: str, records: Sequence[MessageRecord]
    ) -> list[Message]:
        if not records:
            return []
        message_ids = [record.id for record in records]
        mentions = self._relations(
            select(MessageMentionRecord.message_id, MessageMentionRecord.member_id)
            .where(
                MessageMentionRecord.room_id == room_id,
                MessageMentionRecord.channel_id == channel_id,
                MessageMentionRecord.message_id.in_(message_ids),
            )
            .order_by(MessageMentionRecord.position)
        )
        group_mentions: dict[str, list[MessageGroupMention]] = {}
        for group_mention in self.scalars(
            select(MessageGroupMentionRecord)
            .where(
                MessageGroupMentionRecord.room_id == room_id,
                MessageGroupMentionRecord.channel_id == channel_id,
                MessageGroupMentionRecord.message_id.in_(message_ids),
            )
            .order_by(MessageGroupMentionRecord.position)
        ):
            group_mentions.setdefault(group_mention.message_id, []).append(
                message_group_mention_from_model(group_mention)
            )
        recipients = self._relations(
            select(MessageRecipientRecord.message_id, MessageRecipientRecord.member_id)
            .where(
                MessageRecipientRecord.room_id == room_id,
                MessageRecipientRecord.channel_id == channel_id,
                MessageRecipientRecord.message_id.in_(message_ids),
            )
            .order_by(MessageRecipientRecord.position)
        )
        return [
            message_from_model(
                record,
                sender_name="",
                mentioned_member_ids=mentions.get(record.id, []),
                group_mentions=group_mentions.get(record.id, []),
                recipient_ids=recipients.get(record.id, []),
                deliveries=[],
            )
            for record in records
        ]

    def next_seq(self, room_id: str, channel_id: str) -> int:
        next_seq = self.scalar(
            select(func.coalesce(func.max(MessageRecord.seq), 0) + 1).where(
                MessageRecord.room_id == room_id,
                MessageRecord.channel_id == channel_id,
            )
        )
        return next_seq if next_seq is not None else 1

    def message_id_by_seq(self, room_id: str, channel_id: str, seq: int) -> str | None:
        return self.scalar(
            select(MessageRecord.id).where(
                MessageRecord.room_id == room_id,
                MessageRecord.channel_id == channel_id,
                MessageRecord.seq == seq,
                (MessageRecord.is_deleted == false()),
            )
        )

    def message_seq(self, room_id: str, channel_id: str, message_id: str) -> int | None:
        return self.scalar(
            select(MessageRecord.seq).where(
                MessageRecord.room_id == room_id,
                MessageRecord.channel_id == channel_id,
                MessageRecord.id == message_id,
                (MessageRecord.is_deleted == false()),
            )
        )

    def message_exists(self, room_id: str, channel_id: str, message_id: str) -> bool:
        return self.exists(
            select(MessageRecord.id).where(
                MessageRecord.room_id == room_id,
                MessageRecord.channel_id == channel_id,
                MessageRecord.id == message_id,
                (MessageRecord.is_deleted == false()),
            )
        )

    def count(self, room_id: str, channel_id: str) -> int:
        return (
            self.scalar(
                select(func.count())
                .select_from(MessageRecord)
                .where(
                    MessageRecord.room_id == room_id,
                    MessageRecord.channel_id == channel_id,
                    (MessageRecord.is_deleted == false()),
                )
            )
            or 0
        )

    def message(self, room_id: str, channel_id: str, message_id: str) -> Message | None:
        record = self.scalar(
            select(MessageRecord).where(
                MessageRecord.room_id == room_id,
                MessageRecord.channel_id == channel_id,
                MessageRecord.id == message_id,
                (MessageRecord.is_deleted == false()),
            )
        )
        if record is None:
            return None
        return self._hydrate(room_id, channel_id, [record])[0]

    def publication(
        self, room_id: str, channel_id: str, publisher_id: str, publication_id: str
    ) -> Message | None:
        record = self.scalar(
            select(MessageRecord).where(
                MessageRecord.room_id == room_id,
                MessageRecord.channel_id == channel_id,
                MessageRecord.publisher_id == publisher_id,
                MessageRecord.publication_id == publication_id,
            )
        )
        if record is None:
            return None
        return self._hydrate(room_id, channel_id, [record])[0]

    def insert(self, room_id: str, channel_id: str, message: Message) -> None:
        group_mention_ids = [mention.group_id for mention in message.group_mentions]
        if message.mentioned_group_ids != group_mention_ids:
            raise RoomInputError(
                "消息组选择与组快照不一致",
                code="message_group_mentions_mismatch",
            )
        self.add(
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
            ),
            flush=True,
        )
        self.add_all(
            MessageMentionRecord(
                room_id=room_id,
                channel_id=channel_id,
                message_id=message.id,
                member_id=member_id,
                position=position,
            )
            for position, member_id in enumerate(message.mentioned_member_ids)
        )
        self.add_all(
            MessageGroupMentionRecord(
                room_id=room_id,
                channel_id=channel_id,
                message_id=message.id,
                group_id=mention.group_id,
                group_name=mention.name,
                position=position,
            )
            for position, mention in enumerate(message.group_mentions)
        )
        self.add_all(
            MessageRecipientRecord(
                room_id=room_id,
                channel_id=channel_id,
                message_id=message.id,
                member_id=member_id,
                position=position,
            )
            for position, member_id in enumerate(message.recipient_ids)
        )
        self.flush()

    def list_updates(
        self, room_id: str, channel_id: str, request: MessageUpdatesQuery
    ) -> list[Message]:
        if not request.message_ids:
            return []
        match_criteria: list[ColumnElement[bool]] = []
        visibility = self._visibility(request.member_id)
        if visibility is not None:
            match_criteria.append(visibility)
        if request.keyword and request.keyword.strip():
            match_criteria.append(
                literal_contains(MessageRecord.content.expression, request.keyword.strip())
            )
        filters: list[ColumnElement[bool]] = [
            MessageRecord.room_id == room_id,
            MessageRecord.channel_id == channel_id,
            (MessageRecord.is_deleted == false()),
            MessageRecord.id.in_(request.message_ids),
        ]
        if match_criteria:
            matches = and_(*match_criteria)
            filters.append(
                or_(matches, MessageRecord.id.in_(request.retained_ids))
                if request.retained_ids
                else matches
            )
        records = self.scalars(select(MessageRecord).where(*filters).order_by(MessageRecord.seq))
        return self._hydrate(room_id, channel_id, records)

    @staticmethod
    def _recipient_exists(member_ids: Sequence[str]) -> ColumnElement[bool]:
        return (
            select(MessageRecipientRecord.message_id)
            .where(
                MessageRecipientRecord.room_id == MessageRecord.room_id,
                MessageRecipientRecord.channel_id == MessageRecord.channel_id,
                MessageRecipientRecord.message_id == MessageRecord.id,
                MessageRecipientRecord.member_id.in_(list(member_ids)),
            )
            .correlate(MessageRecord)
            .exists()
        )

    @staticmethod
    def _group_mention_exists(
        group_ids: Sequence[str], group_names: Sequence[str]
    ) -> ColumnElement[bool]:
        group_predicates: list[ColumnElement[bool]] = []
        if group_ids:
            group_predicates.append(MessageGroupMentionRecord.group_id.in_(list(group_ids)))
        if group_names:
            group_predicates.append(
                func.lower(MessageGroupMentionRecord.group_name).in_(
                    [name.lower() for name in group_names]
                )
            )
        return (
            select(MessageGroupMentionRecord.message_id)
            .where(
                MessageGroupMentionRecord.room_id == MessageRecord.room_id,
                MessageGroupMentionRecord.channel_id == MessageRecord.channel_id,
                MessageGroupMentionRecord.message_id == MessageRecord.id,
                or_(*group_predicates),
            )
            .correlate(MessageRecord)
            .exists()
        )

    @classmethod
    def _search_filter_criteria(
        cls, search_filter: MessageSearchFilter
    ) -> list[ColumnElement[bool]]:
        criteria: list[ColumnElement[bool]] = []
        if search_filter.sender_ids:
            criteria.append(MessageRecord.publisher_id.in_(list(search_filter.sender_ids)))
        if search_filter.exclude_sender_ids:
            criteria.append(~MessageRecord.publisher_id.in_(list(search_filter.exclude_sender_ids)))

        positive_targets: list[ColumnElement[bool]] = []
        if search_filter.recipient_ids:
            positive_targets.append(cls._recipient_exists(search_filter.recipient_ids))
        if search_filter.group_ids or search_filter.group_names:
            positive_targets.append(
                cls._group_mention_exists(search_filter.group_ids, search_filter.group_names)
            )
        if positive_targets:
            criteria.append(or_(*positive_targets))

        if search_filter.exclude_recipient_ids:
            criteria.append(~cls._recipient_exists(search_filter.exclude_recipient_ids))
        if search_filter.exclude_group_ids or search_filter.exclude_group_names:
            criteria.append(
                ~cls._group_mention_exists(
                    search_filter.exclude_group_ids, search_filter.exclude_group_names
                )
            )

        for term in search_filter.terms:
            criteria.append(
                literal_contains(
                    func.lower(MessageRecord.content.expression),
                    func.lower(literal(term)),
                )
            )
        for term in search_filter.exclude_terms:
            criteria.append(
                ~literal_contains(
                    func.lower(MessageRecord.content.expression),
                    func.lower(literal(term)),
                )
            )

        if search_filter.created_after is not None:
            criteria.append(time_at_or_after(MessageRecord.created_at, search_filter.created_after))
        if search_filter.created_before is not None:
            criteria.append(time_before(MessageRecord.created_at, search_filter.created_before))
        if search_filter.seq_min is not None:
            criteria.append(MessageRecord.seq >= search_filter.seq_min)
        if search_filter.seq_max is not None:
            criteria.append(MessageRecord.seq <= search_filter.seq_max)

        if search_filter.has_reply is True:
            criteria.append(MessageRecord.reply_to_message_id.is_not(None))
        elif search_filter.has_reply is False:
            criteria.append(MessageRecord.reply_to_message_id.is_(None))

        if search_filter.has_code is True:
            criteria.append(literal_contains(MessageRecord.content.expression, "```"))
        elif search_filter.has_code is False:
            criteria.append(~literal_contains(MessageRecord.content.expression, "```"))

        image_expr = and_(
            literal_contains(MessageRecord.content.expression, "!["),
            literal_contains(MessageRecord.content.expression, "]("),
        )
        if search_filter.has_image is True:
            criteria.append(image_expr)
        elif search_filter.has_image is False:
            criteria.append(~image_expr)

        return criteria

    def _base_window_criteria(
        self,
        room_id: str,
        channel_id: str,
        *,
        visible_to_member_id: str | None = None,
        message_id: str | None = None,
        keyword: str | None = None,
        search_filter: MessageSearchFilter | None = None,
        message_ids: Sequence[str] | None = None,
    ) -> list[ColumnElement[bool]]:
        criteria: list[ColumnElement[bool]] = [
            MessageRecord.room_id == room_id,
            MessageRecord.channel_id == channel_id,
            (MessageRecord.is_deleted == false()),
        ]
        visibility = self._visibility(visible_to_member_id)
        if visibility is not None:
            criteria.append(visibility)
        if message_id is not None:
            criteria.append(MessageRecord.id == message_id)
        if message_ids is not None:
            criteria.append(MessageRecord.id.in_(list(message_ids)))
        if keyword and keyword.strip():
            criteria.append(literal_contains(MessageRecord.content.expression, keyword.strip()))
        if search_filter is not None and not search_filter.is_empty():
            criteria.extend(self._search_filter_criteria(search_filter))
        return criteria

    def select_window(
        self,
        room_id: str,
        channel_id: str,
        *,
        visible_to_member_id: str | None = None,
        message_id: str | None = None,
        keyword: str | None = None,
        search_filter: MessageSearchFilter | None = None,
        before_seq: int | None = None,
        after_seq: int | None = None,
        message_ids: Sequence[str] | None = None,
        forward: bool = False,
        limit: int = 50,
    ) -> tuple[list[Message], bool, bool]:
        if message_ids is not None and not message_ids:
            return [], False, False
        criteria = self._base_window_criteria(
            room_id,
            channel_id,
            visible_to_member_id=visible_to_member_id,
            message_id=message_id,
            keyword=keyword,
            search_filter=search_filter,
            message_ids=message_ids,
        )
        base = and_(*criteria)
        if before_seq is not None:
            criteria.append(MessageRecord.seq < before_seq)
        if after_seq is not None:
            criteria.append(MessageRecord.seq > after_seq)
        order = MessageRecord.seq.asc() if forward else MessageRecord.seq.desc()
        records = self.scalars(
            select(MessageRecord).where(and_(*criteria)).order_by(order).limit(limit + 1)
        )
        if after_seq is not None and forward:
            has_newer = len(records) > limit
            has_more = self.exists(
                select(MessageRecord.id).where(base, MessageRecord.seq <= after_seq)
            )
        else:
            has_more = len(records) > limit
            has_newer = before_seq is not None and self.exists(
                select(MessageRecord.id).where(base, MessageRecord.seq >= before_seq)
            )
        selected = records[:limit]
        if not forward:
            selected = list(reversed(selected))
        return self._hydrate(room_id, channel_id, selected), has_more, has_newer

    def select_around_window(
        self,
        room_id: str,
        channel_id: str,
        *,
        around_seq: int,
        visible_to_member_id: str | None = None,
        keyword: str | None = None,
        search_filter: MessageSearchFilter | None = None,
        limit: int = 50,
    ) -> tuple[list[Message], bool, bool]:
        if limit <= 0:
            return [], False, False
        base = and_(
            *self._base_window_criteria(
                room_id,
                channel_id,
                visible_to_member_id=visible_to_member_id,
                keyword=keyword,
                search_filter=search_filter,
            )
        )
        older_records = self.scalars(
            select(MessageRecord)
            .where(base, MessageRecord.seq <= around_seq)
            .order_by(MessageRecord.seq.desc())
            .limit(limit + 1)
        )
        newer_records = self.scalars(
            select(MessageRecord)
            .where(base, MessageRecord.seq > around_seq)
            .order_by(MessageRecord.seq.asc())
            .limit(limit + 1)
        )
        older_quota = (limit + 1) // 2
        newer_quota = limit - older_quota
        older_take = min(len(older_records), older_quota)
        newer_take = min(len(newer_records), newer_quota)
        remaining = limit - (older_take + newer_take)
        if remaining > 0 and len(older_records) > older_take:
            extra_older = min(len(older_records) - older_take, remaining)
            older_take += extra_older
            remaining -= extra_older
        if remaining > 0 and len(newer_records) > newer_take:
            extra_newer = min(len(newer_records) - newer_take, remaining)
            newer_take += extra_newer
        has_more = len(older_records) > older_take
        has_newer = len(newer_records) > newer_take
        selected = list(reversed(older_records[:older_take])) + list(newer_records[:newer_take])
        return self._hydrate(room_id, channel_id, selected), has_more, has_newer

    def mark_deleted(
        self, room_id: str, channel_id: str, message_id: str, deleted_at: datetime
    ) -> bool:
        removed = self.scalar_synchronized(
            update(MessageRecord)
            .where(
                MessageRecord.room_id == room_id,
                MessageRecord.channel_id == channel_id,
                MessageRecord.id == message_id,
                (MessageRecord.is_deleted == false()),
            )
            .values(is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at)
            .returning(MessageRecord.id)
        )
        return removed is not None

    def mark_deleted_by_channel(self, room_id: str, channel_id: str, deleted_at: datetime) -> int:
        removed = self.scalars_synchronized(
            update(MessageRecord)
            .where(
                MessageRecord.room_id == room_id,
                MessageRecord.channel_id == channel_id,
                (MessageRecord.is_deleted == false()),
            )
            .values(is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at)
            .returning(MessageRecord.id)
        )
        return len(removed)

    def mark_deleted_without_deliveries(
        self, targets: Sequence[tuple[str, str, str]], deleted_at: datetime
    ) -> list[tuple[str, str, str]]:
        if not targets:
            return []
        has_delivery = (
            select(DeliveryRecord.id)
            .where(
                DeliveryRecord.room_id == MessageRecord.room_id,
                DeliveryRecord.channel_id == MessageRecord.channel_id,
                DeliveryRecord.message_id == MessageRecord.id,
                (DeliveryRecord.is_deleted == false()),
            )
            .correlate(MessageRecord)
            .exists()
        )
        return self.returning_tuples(
            update(MessageRecord)
            .where(
                tuple_(MessageRecord.room_id, MessageRecord.channel_id, MessageRecord.id).in_(
                    list(dict.fromkeys(targets))
                ),
                (MessageRecord.is_deleted == false()),
                ~has_delivery,
            )
            .values(is_deleted=True, deleted_at=deleted_at, updated_at=deleted_at)
            .returning(MessageRecord.room_id, MessageRecord.channel_id, MessageRecord.id)
        )

    def visible_message_ids(
        self,
        room_id: str,
        channel_id: str,
        *,
        member_id: str | None = None,
        message_id: str | None = None,
    ) -> list[str]:
        criteria: list[ColumnElement[bool]] = [
            MessageRecord.room_id == room_id,
            MessageRecord.channel_id == channel_id,
            (MessageRecord.is_deleted == false()),
        ]
        visibility = self._visibility(member_id)
        if visibility is not None:
            criteria.append(visibility)
        if message_id is not None:
            criteria.append(MessageRecord.id == message_id)
        return self.scalars(select(MessageRecord.id).where(and_(*criteria)))

    def latest_seqs_excluding_publishers(
        self, pairs_and_excluded: Sequence[tuple[str, str, str]]
    ) -> dict[tuple[str, str], int]:
        if not pairs_and_excluded:
            return {}
        pairs = [(room_id, channel_id) for room_id, channel_id, _ in pairs_and_excluded]
        excluded = [
            (room_id, channel_id, pub_id)
            for room_id, channel_id, pub_id in pairs_and_excluded
            if pub_id
        ]
        statement = select(
            MessageRecord.room_id, MessageRecord.channel_id, func.max(MessageRecord.seq)
        ).where(
            tuple_(MessageRecord.room_id, MessageRecord.channel_id).in_(pairs),
            (MessageRecord.is_deleted == false()),
        )
        if excluded:
            statement = statement.where(
                ~tuple_(
                    MessageRecord.room_id, MessageRecord.channel_id, MessageRecord.publisher_id
                ).in_(excluded)
            )
        rows = self.tuples(statement.group_by(MessageRecord.room_id, MessageRecord.channel_id))
        return {(room_id, channel_id): seq or 0 for room_id, channel_id, seq in rows}

    def channels_with_messages_by_publishers_since(
        self, started_at: datetime, publisher_ids: Sequence[str]
    ) -> list[tuple[str, str]]:
        if not publisher_ids:
            return []
        return self.tuples(
            select(MessageRecord.room_id, MessageRecord.channel_id)
            .where(
                MessageRecord.publisher_id.in_(list(publisher_ids)),
                (MessageRecord.is_deleted == false()),
                MessageRecord.created_at >= started_at,
            )
            .distinct()
        )
