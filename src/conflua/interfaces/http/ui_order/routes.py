from fastapi import APIRouter

from conflua.application.dto.ui_order import UiOrder, UpdateUiOrder
from conflua.interfaces.http.ui_order.dependencies import UiOrderDependency

router = APIRouter(prefix="/ui-order", tags=["ui-order"])


@router.get("")
def get_ui_order(service: UiOrderDependency) -> UiOrder:
    return service.get()


@router.patch("")
def update_ui_order(request: UpdateUiOrder, service: UiOrderDependency) -> UiOrder:
    return service.update(request)
