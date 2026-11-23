from fastapi import APIRouter

from conflua.application.dto.rooms import SetTopicActivation
from conflua.application.dto.topic_templates import TopicTemplateInput
from conflua.domain.rooms.models import TopicTemplate
from conflua.interfaces.http.topic_templates.dependencies import TopicTemplateServiceDependency

router = APIRouter(prefix="/topic-template", tags=["topic-template"])


@router.get("")
def list_templates(service: TopicTemplateServiceDependency) -> list[TopicTemplate]:
    return service.list_templates()


@router.post("", status_code=201)
def create_template(
    request: TopicTemplateInput, service: TopicTemplateServiceDependency
) -> TopicTemplate:
    return service.create(request)


@router.patch("/{template_id}")
def update_template(
    template_id: str, request: TopicTemplateInput, service: TopicTemplateServiceDependency
) -> TopicTemplate:
    return service.update(template_id, request)


@router.put("/{template_id}/activation")
def set_template_activation(
    template_id: str, request: SetTopicActivation, service: TopicTemplateServiceDependency
) -> TopicTemplate:
    return service.set_activation(template_id, request.is_active)


@router.delete("/{template_id}", status_code=204)
def delete_template(template_id: str, service: TopicTemplateServiceDependency) -> None:
    service.delete(template_id)
