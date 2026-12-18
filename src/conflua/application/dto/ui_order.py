from collections.abc import Mapping, Sequence
from typing import Annotated, Self

from pydantic import AfterValidator, BaseModel, ConfigDict, Field, model_validator

UI_ORDER_VERSION = 1
MAX_ORDER_ITEMS = 2000
MAX_ORDER_SCOPES = 1000
MAX_ITEM_LENGTH = 256
MAX_SCOPE_KEY_LENGTH = 512


def _has_control_chars(value: str) -> bool:
    return any(ord(char) < 32 for char in value)


def _validate_scope_key(value: str) -> str:
    key = value.strip()
    if not key or len(key) > MAX_SCOPE_KEY_LENGTH:
        raise ValueError("UI order scope keys must contain between 1 and 512 characters")
    if _has_control_chars(value):
        raise ValueError("UI order scope keys cannot contain control characters")
    return key


def _validate_id_list(values: Sequence[str]) -> list[str]:
    if len(values) > MAX_ORDER_ITEMS:
        raise ValueError(f"At most {MAX_ORDER_ITEMS} UI order items are allowed")
    cleaned: list[str] = []
    for value in values:
        item = value.strip()
        if not item or len(item) > MAX_ITEM_LENGTH:
            raise ValueError("UI order IDs must contain between 1 and 256 characters")
        if _has_control_chars(value):
            raise ValueError("UI order IDs cannot contain control characters")
        cleaned.append(item)
    return list(dict.fromkeys(cleaned))


def _validate_order_map(mapping: Mapping[str, Sequence[str]]) -> dict[str, list[str]]:
    if len(mapping) > MAX_ORDER_SCOPES:
        raise ValueError(f"At most {MAX_ORDER_SCOPES} UI order scopes are allowed")
    cleaned: dict[str, list[str]] = {}
    for raw_key, raw_values in mapping.items():
        key = _validate_scope_key(raw_key)
        values = _validate_id_list(raw_values)
        if values:
            cleaned[key] = values
    return cleaned


def _validate_patch_map(
    mapping: Mapping[str, Sequence[str] | None],
) -> dict[str, list[str] | None]:
    if len(mapping) > MAX_ORDER_SCOPES:
        raise ValueError(f"At most {MAX_ORDER_SCOPES} UI order scopes are allowed")
    cleaned: dict[str, list[str] | None] = {}
    for raw_key, raw_values in mapping.items():
        key = _validate_scope_key(raw_key)
        cleaned[key] = None if raw_values is None else _validate_id_list(raw_values)
    return cleaned


_OrderIds = Annotated[list[str], AfterValidator(_validate_id_list)]
_OrderMap = Annotated[dict[str, list[str]], AfterValidator(_validate_order_map)]
_OrderPatchMap = Annotated[dict[str, list[str] | None], AfterValidator(_validate_patch_map)]


def _sanitize_id_list(raw: object) -> list[str]:
    if not isinstance(raw, list):
        return []
    cleaned: list[str] = []
    seen: set[str] = set()
    for value in raw:
        if not isinstance(value, str) or _has_control_chars(value):
            continue
        item = value.strip()
        if not item or len(item) > MAX_ITEM_LENGTH or item in seen:
            continue
        seen.add(item)
        cleaned.append(item)
        if len(cleaned) >= MAX_ORDER_ITEMS:
            break
    return cleaned


def _sanitize_order_map(raw: object) -> dict[str, list[str]]:
    if not isinstance(raw, Mapping):
        return {}
    cleaned: dict[str, list[str]] = {}
    for raw_key, raw_values in raw.items():
        if not isinstance(raw_key, str) or _has_control_chars(raw_key):
            continue
        key = raw_key.strip()
        if not key or len(key) > MAX_SCOPE_KEY_LENGTH:
            continue
        values = _sanitize_id_list(raw_values)
        if not values:
            continue
        cleaned[key] = values
        if len(cleaned) >= MAX_ORDER_SCOPES:
            break
    return cleaned


class UiOrder(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    version: int = UI_ORDER_VERSION
    rooms: _OrderIds = Field(default_factory=list)
    collapsed_rooms: _OrderIds = Field(default_factory=list, alias="collapsedRooms")
    channels: _OrderMap = Field(default_factory=dict)
    member_trees: _OrderMap = Field(default_factory=dict, alias="memberTrees")


class UpdateUiOrder(BaseModel):
    model_config = ConfigDict(extra="forbid", populate_by_name=True)

    rooms: _OrderIds | None = None
    collapsed_rooms: _OrderIds | None = Field(default=None, alias="collapsedRooms")
    channels: _OrderPatchMap | None = None
    member_trees: _OrderPatchMap | None = Field(default=None, alias="memberTrees")

    @model_validator(mode="after")
    def require_update(self) -> Self:
        if any(getattr(self, field) is None for field in self.model_fields_set):
            raise ValueError("UI order sections cannot be null")
        if not self.model_fields_set:
            raise ValueError("At least one UI order section is required")
        return self


def parse_stored_ui_order(raw: object) -> UiOrder:
    """Parse a persisted ui-order.json payload leniently, ignoring malformed entries."""
    if not isinstance(raw, Mapping):
        return UiOrder()
    collapsed_rooms_raw = raw.get("collapsedRooms")
    if collapsed_rooms_raw is None:
        collapsed_rooms_raw = raw.get("collapsed_rooms")
    member_trees_raw = raw.get("memberTrees")
    if member_trees_raw is None:
        member_trees_raw = raw.get("member_trees")
    return UiOrder(
        version=UI_ORDER_VERSION,
        rooms=_sanitize_id_list(raw.get("rooms")),
        collapsedRooms=_sanitize_id_list(collapsed_rooms_raw),
        channels=_sanitize_order_map(raw.get("channels")),
        memberTrees=_sanitize_order_map(member_trees_raw),
    )
