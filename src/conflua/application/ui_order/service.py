from conflua.application.dto.ui_order import UiOrder, UpdateUiOrder
from conflua.application.ui_order.ports import UiOrderStore


class UiOrderService:
    def __init__(self, store: UiOrderStore) -> None:
        self.store = store

    def get(self) -> UiOrder:
        return self.store.load()

    def update(self, patch: UpdateUiOrder) -> UiOrder:
        return self.store.update(patch)
