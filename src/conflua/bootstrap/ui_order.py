from pathlib import Path

from conflua.application.ui_order.service import UiOrderService
from conflua.bootstrap.paths import user_data_root
from conflua.bootstrap.settings import Settings
from conflua.infrastructure.ui_order.dependencies import create_ui_order_store

UI_ORDER_FILENAME = "ui-order.json"


def resolve_ui_order_path(settings: Settings, *, user_root: Path | None = None) -> Path:
    if user_root is not None:
        return user_root / UI_ORDER_FILENAME
    if settings.profile == "debug":
        return settings.data.directory / UI_ORDER_FILENAME
    return user_data_root() / UI_ORDER_FILENAME


def create_ui_order_service(settings: Settings, *, user_root: Path | None = None) -> UiOrderService:
    return UiOrderService(
        create_ui_order_store(resolve_ui_order_path(settings, user_root=user_root))
    )
