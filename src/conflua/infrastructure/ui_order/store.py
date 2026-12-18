import json
import logging
import os
import tempfile
from collections.abc import Mapping
from pathlib import Path
from threading import Lock

from conflua.application.dto.ui_order import (
    MAX_ORDER_SCOPES,
    UI_ORDER_VERSION,
    UiOrder,
    UpdateUiOrder,
    parse_stored_ui_order,
)
from conflua.application.errors.ui_order import UiOrderReadError, UiOrderWriteError

logger = logging.getLogger(__name__)


def _merge_order_map(
    existing: Mapping[str, list[str]],
    patch: Mapping[str, list[str] | None] | None,
) -> dict[str, list[str]]:
    merged = {key: list(values) for key, values in existing.items()}
    if patch is None:
        return merged
    for key, values in patch.items():
        merged.pop(key, None)
        if values:
            merged[key] = list(values)
    while len(merged) > MAX_ORDER_SCOPES:
        oldest_key = next(iter(merged))
        merged.pop(oldest_key, None)
    return merged


class FileUiOrderStore:
    def __init__(self, path: Path) -> None:
        self.path = path
        self._lock = Lock()

    def load(self) -> UiOrder:
        with self._lock:
            return self._load()

    def update(self, patch: UpdateUiOrder) -> UiOrder:
        with self._lock:
            stored = self._load()
            merged = UiOrder(
                version=UI_ORDER_VERSION,
                rooms=list(patch.rooms) if patch.rooms is not None else list(stored.rooms),
                collapsedRooms=(
                    list(patch.collapsed_rooms)
                    if patch.collapsed_rooms is not None
                    else list(stored.collapsed_rooms)
                ),
                channels=_merge_order_map(stored.channels, patch.channels),
                memberTrees=_merge_order_map(stored.member_trees, patch.member_trees),
            )
            self._save(merged)
            return merged

    def _load(self) -> UiOrder:
        try:
            raw = self.path.read_text(encoding="utf-8")
        except FileNotFoundError:
            return UiOrder()
        except UnicodeError:
            logger.warning("Invalid UI order file encoding", exc_info=True)
            return UiOrder()
        except OSError as exc:
            raise UiOrderReadError("Unable to read UI order") from exc
        try:
            payload = json.loads(raw)
        except ValueError:
            logger.warning("Invalid UI order file JSON", exc_info=True)
            return UiOrder()
        if not isinstance(payload, Mapping):
            logger.warning("Invalid UI order file root payload")
            return UiOrder()
        return parse_stored_ui_order(payload)

    def _save(self, order: UiOrder) -> None:
        temporary: Path | None = None
        try:
            self.path.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.NamedTemporaryFile(
                mode="w", encoding="utf-8", dir=self.path.parent, delete=False
            ) as handle:
                temporary = Path(handle.name)
                json.dump(
                    order.model_dump(by_alias=True),
                    handle,
                    ensure_ascii=False,
                    indent=2,
                )
                handle.write("\n")
                handle.flush()
                os.fsync(handle.fileno())
            os.replace(temporary, self.path)
        except OSError as exc:
            raise UiOrderWriteError("Unable to save UI order") from exc
        finally:
            if temporary is not None:
                try:
                    temporary.unlink(missing_ok=True)
                except OSError:
                    logger.warning("Unable to remove temporary UI order file", exc_info=True)
