from pathlib import Path

from conflua.infrastructure.ui_order.store import FileUiOrderStore as FileUiOrderStore

__all__ = ["FileUiOrderStore", "create_ui_order_store"]


def create_ui_order_store(path: Path) -> FileUiOrderStore:
    return FileUiOrderStore(path)
