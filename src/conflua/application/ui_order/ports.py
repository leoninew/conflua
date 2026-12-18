from typing import Protocol

from conflua.application.dto.ui_order import UiOrder, UpdateUiOrder


class UiOrderStore(Protocol):
    def load(self) -> UiOrder: ...
    def update(self, patch: UpdateUiOrder) -> UiOrder: ...
