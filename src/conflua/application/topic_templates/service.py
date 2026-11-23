from conflua.application.dto.topic_templates import TopicTemplateInput
from conflua.application.topic_templates.ports import TopicTemplateData, TopicTemplateNameConflict
from conflua.application.transactions import RepositoryScope
from conflua.domain.identifiers import new_tsid
from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.domain.rooms.models import TopicTemplate


def _not_found() -> RoomNotFoundError:
    return RoomNotFoundError("话题模板不存在", code="topic_template_not_found")


def _name_conflict() -> RoomConflictError:
    return RoomConflictError("话题模板名称已存在", code="topic_template_name_conflict")


class TopicTemplateService:
    def __init__(self, store: RepositoryScope[TopicTemplateData]) -> None:
        self.store = store

    def list_templates(self) -> list[TopicTemplate]:
        with self.store.read() as templates:
            return templates.list_topic_templates()

    def create(self, request: TopicTemplateInput) -> TopicTemplate:
        template = TopicTemplate(
            id=new_tsid(),
            name=request.name,
            description=request.description,
            is_active=request.is_active,
        )
        with self.store.write() as templates:
            try:
                templates.insert(template)
            except TopicTemplateNameConflict as exc:
                raise _name_conflict() from exc
        return template

    def update(self, template_id: str, request: TopicTemplateInput) -> TopicTemplate:
        with self.store.write() as templates:
            try:
                template = templates.update(template_id, request)
            except TopicTemplateNameConflict as exc:
                raise _name_conflict() from exc
            if template is None:
                raise _not_found()
            return template

    def set_activation(self, template_id: str, is_active: bool) -> TopicTemplate:
        with self.store.write() as templates:
            template = templates.set_activation(template_id, is_active)
            if template is None:
                raise _not_found()
            return template

    def delete(self, template_id: str) -> None:
        with self.store.write() as templates:
            if not templates.delete(template_id):
                raise _not_found()
