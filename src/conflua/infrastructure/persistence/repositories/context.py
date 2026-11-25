from datetime import datetime

from sqlalchemy import false, or_, select
from sqlalchemy.orm import Session
from sqlalchemy.sql.elements import ColumnElement

from conflua.application.dto.context import (
    CatalogMember,
    ContextMessage,
    ContextQuery,
    MemberCatalog,
)
from conflua.domain.rooms.errors import RoomNotFoundError
from conflua.infrastructure.persistence.models import (
    ContextMessageRecord,
    ContextQueryRecord,
    MemberRecord,
    MessageRecipientRecord,
    MessageRecord,
)
from conflua.infrastructure.persistence.repositories.messages import SQLAlchemyMessageRepository
from conflua.infrastructure.persistence.repositories.rooms import SQLAlchemyRoomRepository
from conflua.infrastructure.persistence.sqlite import insertion_order, literal_contains


class SQLAlchemyContextRepository:
    def __init__(self, session: Session, channel_id: str) -> None:
        self.session = session
        self.channel_id = channel_id
        self.resources = SQLAlchemyRoomRepository(session, channel_id)
        self.messages = SQLAlchemyMessageRepository(session, channel_id)

    def require_member(self, room_id: str, member_id: str) -> None:
        self.resources.working_path(room_id)
        member = self.session.scalar(
            select(MemberRecord.id).where(
                MemberRecord.room_id == room_id,
                MemberRecord.channel_id == self.channel_id,
                MemberRecord.id == member_id,
                (MemberRecord.is_deleted == false()),
            )
        )
        if member is None:
            raise RoomNotFoundError("聊天室成员不存在", code="member_not_found")

    def catalog(self, room_id: str, member_id: str) -> MemberCatalog:
        self.require_member(room_id, member_id)
        room = self.resources.room(room_id)
        members = [
            CatalogMember.model_validate(
                {
                    "id": record.id,
                    "kind": record.kind,
                    "name": record.name,
                }
            )
            for record in self.session.scalars(
                select(MemberRecord)
                .where(
                    MemberRecord.room_id == room_id,
                    MemberRecord.channel_id == self.channel_id,
                    (MemberRecord.is_deleted == false()),
                )
                .order_by(insertion_order("members"))
            )
        ]
        return MemberCatalog(
            room_id=room.id,
            room_name=room.name,
            room_description=room.description,
            workspace_path=room.workspace_path,
            channel_id=self.channel_id,
            working_path=self.resources.working_path(room_id),
            member_id=member_id,
            members=members,
        )

    @staticmethod
    def _visibility(member_id: str) -> ColumnElement[bool]:
        received = (
            select(MessageRecipientRecord.message_id)
            .where(
                MessageRecipientRecord.room_id == MessageRecord.room_id,
                MessageRecipientRecord.channel_id == MessageRecord.channel_id,
                MessageRecipientRecord.message_id == MessageRecord.id,
                MessageRecipientRecord.member_id == member_id,
            )
            .correlate(MessageRecord)
            .exists()
        )
        return or_(MessageRecord.publisher_id == member_id, received)

    def select_messages(
        self, room_id: str, request: ContextQuery, member_id: str
    ) -> tuple[list[ContextMessage], bool]:
        statement = self.messages.statement().where(
            MessageRecord.room_id == room_id,
            MessageRecord.channel_id == self.channel_id,
            self._visibility(member_id),
        )
        if request.message_id is not None:
            statement = statement.where(MessageRecord.id == request.message_id)
        if request.keyword is not None:
            statement = statement.where(
                literal_contains(MessageRecord.content.expression, request.keyword)
            )
        if request.before_seq is not None:
            statement = statement.where(MessageRecord.seq < request.before_seq)
        if request.after_seq is not None:
            statement = statement.where(MessageRecord.seq > request.after_seq)
        forward = request.after_seq is not None
        statement = statement.order_by(
            MessageRecord.seq.asc() if forward else MessageRecord.seq.desc()
        ).limit(request.limit + 1)
        rows = self.session.execute(statement).tuples().all()
        if request.message_id is not None and not rows:
            raise RoomNotFoundError("消息不存在或不在查阅范围内", code="message_not_visible")
        messages = [
            ContextMessage.model_validate(message.model_dump())
            for message in self.messages.load(
                room_id, rows[: request.limit], include_deliveries=False
            )
        ]
        if not forward:
            messages.reverse()
        return messages, len(rows) > request.limit

    def record_provision(
        self,
        room_id: str,
        member_id: str,
        request: ContextQuery,
        messages: list[ContextMessage],
        query_id: str,
        provided_at: datetime,
    ) -> None:
        self.session.add(
            ContextQueryRecord(
                id=query_id,
                room_id=room_id,
                channel_id=self.channel_id,
                member_id=member_id,
                message_id=request.message_id,
                keyword=request.keyword,
                before_seq=request.before_seq,
                after_seq=request.after_seq,
                page_limit=request.limit,
                provided_at=provided_at,
            )
        )
        self.session.flush()
        self.session.add_all(
            ContextMessageRecord(
                room_id=room_id,
                channel_id=self.channel_id,
                query_id=query_id,
                message_id=message.id,
                position=position,
            )
            for position, message in enumerate(messages)
        )
        self.session.flush()
