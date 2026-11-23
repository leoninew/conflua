from typing import Annotated, cast

from fastapi import Depends, Request

from conflua.application.topic_templates.service import TopicTemplateService
from conflua.interfaces.http.dependencies import get_http_dependencies
from conflua.interfaces.http.transactions import RequestTransaction


def get_topic_template_service(request: Request) -> TopicTemplateService:
    transaction = cast(RequestTransaction, request.state.database_transaction)
    return get_http_dependencies(request).request_topic_template_service(transaction)


TopicTemplateServiceDependency = Annotated[
    TopicTemplateService, Depends(get_topic_template_service)
]
