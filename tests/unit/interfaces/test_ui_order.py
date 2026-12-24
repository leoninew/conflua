from __future__ import annotations

import json
import logging
from pathlib import Path
from unittest.mock import Mock

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient
from pydantic import ValidationError

from conflua.application.dto.ui_order import UI_ORDER_VERSION, UiOrder, UpdateUiOrder
from conflua.application.errors.ui_order import UiOrderReadError, UiOrderWriteError
from conflua.application.preferences.service import PreferencesService
from conflua.application.ui_order.service import UiOrderService
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.http import build_app
from conflua.bootstrap.ui_order import UI_ORDER_FILENAME, resolve_ui_order_path
from conflua.infrastructure.persistence.dependencies import create_database
from conflua.infrastructure.preferences.store import FilePreferencesStore
from conflua.infrastructure.ui_order.store import FileUiOrderStore
from conflua.interfaces.http.exception_handlers import (
    register_exception_handlers,
    unexpected_exception_handler,
)
from conflua.interfaces.http.middleware import (
    RequestLoggingMiddleware,
    RequestTransactionMiddleware,
)
from conflua.interfaces.http.routes import api_router


def test_ui_order_paths_follow_profile_and_explicit_root(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    settings = load_settings()
    debug = settings.model_copy(update={"profile": "debug"})
    app = settings.model_copy(update={"profile": "app"})
    home_root = tmp_path / "home"
    explicit_root = tmp_path / "explicit"
    monkeypatch.setattr("conflua.bootstrap.ui_order.user_data_root", lambda: home_root)

    assert resolve_ui_order_path(debug) == settings.data.directory / UI_ORDER_FILENAME
    assert resolve_ui_order_path(app) == home_root / UI_ORDER_FILENAME
    assert resolve_ui_order_path(debug, user_root=explicit_root) == (
        explicit_root / UI_ORDER_FILENAME
    )
    assert resolve_ui_order_path(settings.model_copy(update={"profile": "release"})) == (
        home_root / UI_ORDER_FILENAME
    )


def test_file_store_returns_empty_without_creating_file_when_missing(tmp_path: Path) -> None:
    path = tmp_path / UI_ORDER_FILENAME
    store = FileUiOrderStore(path)
    assert store.load() == UiOrder(
        version=UI_ORDER_VERSION, rooms=[], collapsedRooms=[], channels={}, memberTrees={}
    )
    assert not path.exists()


@pytest.mark.parametrize("raw", ["{", "[]", '"string"', "123"])
def test_invalid_json_or_root_payload_falls_back_without_overwriting(
    tmp_path: Path, raw: str
) -> None:
    path = tmp_path / UI_ORDER_FILENAME
    path.write_text(raw, encoding="utf-8")
    assert FileUiOrderStore(path).load() == UiOrder()
    assert path.read_text(encoding="utf-8") == raw


def test_invalid_utf8_file_falls_back_to_empty(tmp_path: Path) -> None:
    path = tmp_path / UI_ORDER_FILENAME
    path.write_bytes(b"\xff\xfe\x00\x80")
    assert FileUiOrderStore(path).load() == UiOrder()


def test_partially_corrupted_file_keeps_valid_entries_and_ignores_bad_ones(tmp_path: Path) -> None:
    path = tmp_path / UI_ORDER_FILENAME
    path.write_text(
        json.dumps(
            {
                "version": 999,
                "rooms": [" r2 ", 42, "", "r1", "r2", "bad\nid", None],
                "collapsed_rooms": [" r3 ", "r1", "r3", 99, "bad\nid", ""],
                "channels": {
                    "room-a": ["ch-2", "ch-1", "ch-2", 123, ""],
                    "room-empty": [123, "   "],
                    "room-bad-type": "not-a-list",
                    "bad\nkey": ["ch-x"],
                },
                "memberTrees": {
                    "room-a:ch-1": ["group:g1", "member:m1", "group:g1"],
                    "room-a:ch-2": None,
                },
                "extraUnknown": True,
            }
        ),
        encoding="utf-8",
    )

    loaded = FileUiOrderStore(path).load()
    assert loaded.model_dump(by_alias=True) == {
        "version": 1,
        "rooms": ["r2", "r1"],
        "collapsedRooms": ["r3", "r1"],
        "channels": {"room-a": ["ch-2", "ch-1"]},
        "memberTrees": {"room-a:ch-1": ["group:g1", "member:m1"]},
    }


def test_file_store_partial_updates_preserve_other_scopes_and_delete_empty_or_null(
    tmp_path: Path,
) -> None:
    path = tmp_path / UI_ORDER_FILENAME
    service = UiOrderService(FileUiOrderStore(path))

    first = service.update(UpdateUiOrder.model_validate({"rooms": ["r2", "r1", "r2"]}))
    assert first.rooms == ["r2", "r1"]
    assert first.collapsed_rooms == []

    second = service.update(
        UpdateUiOrder.model_validate(
            {
                "collapsedRooms": ["r2", "r2"],
                "channels": {"r1": ["c2", "c1"], "r2": ["c9"]},
                "memberTrees": {"r1:c1": ["group:g1", "member:m1"]},
            }
        )
    )
    assert second.rooms == ["r2", "r1"]
    assert second.collapsed_rooms == ["r2"]
    assert second.channels == {"r1": ["c2", "c1"], "r2": ["c9"]}
    assert second.member_trees == {"r1:c1": ["group:g1", "member:m1"]}

    # Updating only r1 channels preserves r2 channels, rooms, collapsedRooms, and memberTrees
    third = service.update(UpdateUiOrder.model_validate({"channels": {"r1": ["c1", "c2"]}}))
    assert third.rooms == ["r2", "r1"]
    assert third.collapsed_rooms == ["r2"]
    assert third.channels == {"r1": ["c1", "c2"], "r2": ["c9"]}
    assert third.member_trees == {"r1:c1": ["group:g1", "member:m1"]}

    # Explicit null or empty list clears that scope key cleanly
    fourth = service.update(
        UpdateUiOrder.model_validate(
            {
                "collapsedRooms": [],
                "channels": {"r2": None, "r1": []},
                "memberTrees": {"r1:c1": None},
            }
        )
    )
    assert fourth.collapsed_rooms == []
    assert fourth.channels == {}
    assert fourth.member_trees == {}
    assert fourth.rooms == ["r2", "r1"]

    persisted = json.loads(path.read_text(encoding="utf-8"))
    assert persisted == {
        "version": 1,
        "rooms": ["r2", "r1"],
        "collapsedRooms": [],
        "channels": {},
        "memberTrees": {},
    }


def test_update_dto_rejects_empty_null_extra_and_control_chars() -> None:
    for invalid in (
        {},
        {"rooms": None},
        {"collapsedRooms": None},
        {"channels": None},
        {"memberTrees": None},
        {"rooms": ["r1"], "unknown": []},
        {"rooms": ["bad\nid"]},
        {"collapsedRooms": ["bad\nid"]},
        {"channels": {"bad\nkey": ["c1"]}},
    ):
        with pytest.raises(ValidationError):
            UpdateUiOrder.model_validate(invalid)


def test_file_store_read_and_replace_errors_preserve_original(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    path = tmp_path / UI_ORDER_FILENAME
    path.write_text('{"version":1,"rooms":["r1"]}', encoding="utf-8")

    monkeypatch.setattr(
        "conflua.infrastructure.ui_order.store.os.replace", Mock(side_effect=OSError("disk full"))
    )
    with pytest.raises(UiOrderWriteError):
        FileUiOrderStore(path).update(UpdateUiOrder.model_validate({"rooms": ["r2"]}))
    assert json.loads(path.read_text(encoding="utf-8")) == {"version": 1, "rooms": ["r1"]}
    assert list(tmp_path.iterdir()) == [path]

    def fail_read(*args: object, **kwargs: object) -> str:
        raise PermissionError("denied")

    monkeypatch.setattr(Path, "read_text", fail_read)
    with pytest.raises(UiOrderReadError):
        FileUiOrderStore(path).load()


def _make_test_app(service: UiOrderService, *, transaction_factory: Mock | None = None) -> FastAPI:
    app = FastAPI()
    app.state.logger = logging.getLogger("conflua.test.ui_order")
    app.state.config = load_settings().to_app_config()
    app.state.ui_order = service
    app.add_middleware(
        RequestTransactionMiddleware,
        transaction_factory=transaction_factory or Mock(),
    )
    app.add_middleware(RequestLoggingMiddleware, exception_handler=unexpected_exception_handler)
    register_exception_handlers(app)
    app.include_router(api_router)
    return app


def test_http_ui_order_routes_bypass_db_transaction_and_handle_errors(tmp_path: Path) -> None:
    tx_factory = Mock()
    store = FileUiOrderStore(tmp_path / UI_ORDER_FILENAME)
    app = _make_test_app(UiOrderService(store), transaction_factory=tx_factory)

    with TestClient(app) as client:
        initial = client.get("/api/ui-order")
        assert initial.status_code == 200
        assert initial.json() == {
            "version": 1,
            "rooms": [],
            "collapsedRooms": [],
            "channels": {},
            "memberTrees": {},
        }

        patched = client.patch(
            "/api/ui-order",
            json={
                "rooms": ["r2", "r1"],
                "collapsedRooms": ["r1"],
                "channels": {"r1": ["c2", "c1"]},
                "memberTrees": {"r1:c1": ["group:g1", "member:m1"]},
            },
        )
        assert patched.status_code == 200
        assert patched.json() == {
            "version": 1,
            "rooms": ["r2", "r1"],
            "collapsedRooms": ["r1"],
            "channels": {"r1": ["c2", "c1"]},
            "memberTrees": {"r1:c1": ["group:g1", "member:m1"]},
        }

        fetched = client.get("/api/ui-order")
        assert fetched.status_code == 200
        assert fetched.json() == patched.json()

        invalid = client.patch("/api/ui-order", json={})
        assert invalid.status_code == 422
        assert invalid.json()["code"] == "validation_error"

    tx_factory.assert_not_called()

    # Error contract for read/write failures
    failing_store = Mock()
    failing_store.load.side_effect = UiOrderReadError("read failed")
    failing_store.update.side_effect = UiOrderWriteError("write failed")
    failing_app = _make_test_app(UiOrderService(failing_store))
    with TestClient(failing_app) as client:
        read_res = client.get("/api/ui-order")
        assert read_res.status_code == 503
        assert read_res.json()["code"] == "ui_order_read_failed"

        write_res = client.patch("/api/ui-order", json={"rooms": ["r1"]})
        assert write_res.status_code == 503
        assert write_res.json()["code"] == "ui_order_save_failed"


def test_build_app_places_ui_order_next_to_preferences_store(tmp_path: Path) -> None:
    state_root = tmp_path / "state"
    state_root.mkdir()
    settings = load_settings().model_copy(
        update={
            "data": load_settings().data.model_copy(update={"directory": tmp_path / "data"}),
        }
    )
    preferences = PreferencesService(
        "zh-CN", "system", FilePreferencesStore(state_root / "preferences.json"), "zh-CN"
    )
    database = create_database(tmp_path / "conflua.db")
    try:
        app = build_app(
            settings=settings,
            database=database,
            session_driver=Mock(),
            queue_driver=Mock(),
            capability_driver=Mock(),
            preferences_service=preferences,
        )
        with TestClient(app) as client:
            res = client.patch("/api/ui-order", json={"rooms": ["r2", "r1"]})
            assert res.status_code == 200
        expected_file = state_root / UI_ORDER_FILENAME
        assert expected_file.is_file()
        assert json.loads(expected_file.read_text(encoding="utf-8"))["rooms"] == ["r2", "r1"]
    finally:
        database.close()
