from sqlalchemy import false, select

from conflua.domain.rooms.models import MemberGroup
from conflua.infrastructure.persistence.orm.repository import SQLAlchemyRepository
from conflua.infrastructure.persistence.schema.mappers import member_group_from_model
from conflua.infrastructure.persistence.schema.models import MemberGroupRecord, insertion_order


class SQLAlchemyGroupRepository(SQLAlchemyRepository):
    """Single-responsibility persistence for channel member groups."""

    def list_groups(
        self, room_id: str, channel_id: str, *, include_deleted: bool = False
    ) -> list[MemberGroup]:
        criteria = [
            MemberGroupRecord.room_id == room_id,
            MemberGroupRecord.channel_id == channel_id,
        ]
        if not include_deleted:
            criteria.append(MemberGroupRecord.is_deleted == false())
        return [
            member_group_from_model(record)
            for record in self.scalars(
                select(MemberGroupRecord)
                .where(*criteria)
                .order_by(insertion_order("member_groups"))
            )
        ]

    def save_group(self, group: MemberGroup) -> None:
        record = self.merge(
            MemberGroupRecord(
                room_id=group.room_id,
                channel_id=group.channel_id,
                id=group.id,
                name=group.name,
                parent_group_id=group.parent_group_id,
                is_deleted=group.deleted_at is not None,
                deleted_at=group.deleted_at,
            )
        )
        if group.deleted_at is not None:
            record.updated_at = group.deleted_at
        self.flush()
