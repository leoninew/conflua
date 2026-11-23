from typing import Protocol

from conflua.application.dto.topic_templates import TopicTemplateInput
from conflua.domain.rooms.models import TopicTemplate


class TopicTemplateNameConflict(ValueError):
    pass


class TopicTemplateReader(Protocol):
    def list_topic_templates(self) -> list[TopicTemplate]: ...


class TopicTemplateData(TopicTemplateReader, Protocol):
    def insert(self, template: TopicTemplate) -> None: ...
    def update(self, template_id: str, request: TopicTemplateInput) -> TopicTemplate | None: ...
    def set_activation(self, template_id: str, is_active: bool) -> TopicTemplate | None: ...
    def delete(self, template_id: str) -> bool: ...
