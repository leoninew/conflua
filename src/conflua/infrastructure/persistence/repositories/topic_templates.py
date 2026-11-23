from sqlite3 import SQLITE_CONSTRAINT_UNIQUE

from sqlalchemy import select
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from conflua.application.dto.topic_templates import TopicTemplateInput
from conflua.application.topic_templates.ports import TopicTemplateNameConflict
from conflua.domain.rooms.models import TopicTemplate
from conflua.infrastructure.persistence.models import TopicSettingRecord


def _template(record: TopicSettingRecord) -> TopicTemplate:
    assert record.name is not None and record.description is not None
    return TopicTemplate(
        id=record.id,
        name=record.name,
        description=record.description,
        is_active=record.is_active,
    )


class SQLAlchemyTopicTemplateRepository:
    def __init__(self, session: Session) -> None:
        self.session = session

    def list_topic_templates(self) -> list[TopicTemplate]:
        records = self.session.scalars(
            select(TopicSettingRecord)
            .where(TopicSettingRecord.topic_id.is_(None))
            .order_by(TopicSettingRecord.name, TopicSettingRecord.id)
        )
        return [_template(record) for record in records]

    def insert(self, template: TopicTemplate) -> None:
        self.session.add(TopicSettingRecord(**template.model_dump()))
        self._flush_template()

    def update(self, template_id: str, request: TopicTemplateInput) -> TopicTemplate | None:
        record = self.session.get(TopicSettingRecord, template_id)
        if record is None or record.topic_id is not None:
            return None
        record.name = request.name
        record.description = request.description
        if "is_active" in request.model_fields_set:
            record.is_active = request.is_active
        self._flush_template()
        return _template(record)

    def set_activation(self, template_id: str, is_active: bool) -> TopicTemplate | None:
        record = self.session.get(TopicSettingRecord, template_id)
        if record is None or record.topic_id is not None:
            return None
        record.is_active = is_active
        self.session.flush()
        return _template(record)

    def delete(self, template_id: str) -> bool:
        record = self.session.get(TopicSettingRecord, template_id)
        if record is None or record.topic_id is not None:
            return False
        self.session.delete(record)
        self.session.flush()
        return True

    def _flush_template(self) -> None:
        try:
            self.session.flush()
        except IntegrityError as exc:
            if getattr(exc.orig, "sqlite_errorcode", None) == SQLITE_CONSTRAINT_UNIQUE:
                raise TopicTemplateNameConflict from exc
            raise
