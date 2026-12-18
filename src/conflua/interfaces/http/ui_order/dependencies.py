from typing import Annotated, cast

from fastapi import Depends
from starlette.requests import HTTPConnection

from conflua.application.ui_order.service import UiOrderService
from conflua.interfaces.http.dto import HttpDependencies


def get_ui_order(connection: HTTPConnection) -> UiOrderService:
    dependencies = getattr(connection.app.state, "http_dependencies", None)
    if isinstance(dependencies, HttpDependencies) and dependencies.ui_order is not None:
        return dependencies.ui_order
    return cast(UiOrderService, connection.app.state.ui_order)


UiOrderDependency = Annotated[UiOrderService, Depends(get_ui_order)]
