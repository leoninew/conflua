from __future__ import annotations

import json
import logging
from pathlib import Path
from unittest.mock import Mock

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient
from pydantic import ValidationError
from sqlalchemy.orm import Session

from conflua.application.dto.read_cursors import (
    MAX_ID_LENGTH,
    MAX_READ_CURSOR_UPDATES,
    READ_CURSORS_VERSION,
    ReadCursors,
    UpdateReadCursors,
)
from conflua.application.dto.rooms import ChannelMessageHead
from conflua.application.errors.read_cursors import ReadCursorsReadError, ReadCursorsWriteError
from conflua.application.preferences.service import PreferencesService
from conflua.application.read_cursors.service import ReadCursorsService
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.http import build_app
from conflua.bootstrap.read_cursors import READ_CURSORS_FILENAME, resolve_read_cursors_path
from conflua.infrastructure.persistence.dependencies import create_database
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    MemberRecord,
    MessageRecord,
    RoomRecord,
    SessionRecord,
)
from conflua.infrastructure.preferences.store import FilePreferencesStore
from conflua.infrastructure.read_cursors.store import FileReadCursorsStore
from conflua.interfaces.http.exception_handlers import (
    register_exception_handlers,
    unexpected_exception_handler,
)
from conflua.interfaces.http.middleware import (
    RequestLoggingMiddleware,
    RequestTransactionMiddleware,
)
from conflua.interfaces.http.rooms.dependencies import get_room_queries
from conflua.interfaces.http.routes import api_router


def test_read_cursors_paths_follow_profile_and_explicit_root(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    settings = load_settings()
    debug = settings.model_copy(update={"profile": "debug"})
    app = settings.model_copy(update={"profile": "app"})
    home_root = tmp_path / "home"
    explicit_root = tmp_path / "explicit"
    monkeypatch.setattr("conflua.bootstrap.read_cursors.user_data_root", lambda: home_root)

    assert resolve_read_cursors_path(debug) == settings.data.directory / READ_CURSORS_FILENAME
    assert resolve_read_cursors_path(app) == home_root / READ_CURSORS_FILENAME
    assert resolve_read_cursors_path(debug, user_root=explicit_root) == (
        explicit_root / READ_CURSORS_FILENAME
    )
    assert resolve_read_cursors_path(settings.model_copy(update={"profile": "release"})) == (
        home_root / READ_CURSORS_FILENAME
    )


def test_file_store_returns_uninitialized_empty_without_creating_file_when_missing(
    tmp_path: Path,
) -> None:
    path = tmp_path / READ_CURSORS_FILENAME
    store = FileReadCursorsStore(path)
    assert store.load() == ReadCursors(
        version=READ_CURSORS_VERSION,
        initialized=False,
        channels={},
    )
    assert not path.exists()


@pytest.mark.parametrize("raw", ["{", "[]", '"string"', "123", "null", "true"])
def test_invalid_json_or_root_payload_falls_back_without_overwriting(
    tmp_path: Path, raw: str
) -> None:
    path = tmp_path / READ_CURSORS_FILENAME
    path.write_text(raw, encoding="utf-8")
    store = FileReadCursorsStore(path)
    service = ReadCursorsService(store)

    assert store.load() == ReadCursors()
    attached = service.attach_seen_seqs(
        [
            ChannelMessageHead(room_id="r1", channel_id="c1", latest_seq=7),
            ChannelMessageHead(room_id="r1", channel_id="c2", latest_seq=0),
        ]
    )
    assert [
        (head.room_id, head.channel_id, head.latest_seq, head.seen_seq) for head in attached
    ] == [
        ("r1", "c1", 7, 7),
        ("r1", "c2", 0, 0),
    ]
    assert path.read_text(encoding="utf-8") == raw


def test_invalid_utf8_file_falls_back_without_overwriting(tmp_path: Path) -> None:
    path = tmp_path / READ_CURSORS_FILENAME
    raw = b"\xff\xfe\x00\x80"
    path.write_bytes(raw)
    store = FileReadCursorsStore(path)
    service = ReadCursorsService(store)

    assert store.load() == ReadCursors()
    attached = service.attach_seen_seqs(
        [ChannelMessageHead(room_id="r1", channel_id="c1", latest_seq=4)]
    )
    assert attached[0].seen_seq == 4
    assert path.read_bytes() == raw


def test_partially_corrupted_file_keeps_valid_entries_and_ignores_bad_ones(tmp_path: Path) -> None:
    path = tmp_path / READ_CURSORS_FILENAME
    path.write_text(
        json.dumps(
            {
                "version": 999,
                "initialized": True,
                "channels": {
                    " room-a ": {
                        " ch-1 ": 10,
                        "ch-zero": 0,
                        "ch-bool-true": True,
                        "ch-bool-false": False,
                        "ch-negative": -1,
                        "ch-float": 3.5,
                        "ch-str": "12",
                        "ch-none": None,
                        "bad\nid": 5,
                        "bad\x7fid": 5,
                        "   ": 9,
                    },
                    "room-empty": {
                        "ch-bad": True,
                        "ch-neg": -2,
                    },
                    "room-bad-type": ["not-a-dict"],
                    "bad\nroom": {"ch-1": 2},
                    "   ": {"ch-1": 2},
                },
                "extraUnknown": True,
            }
        ),
        encoding="utf-8",
    )

    loaded = FileReadCursorsStore(path).load()
    assert loaded.model_dump(by_alias=True) == {
        "version": 1,
        "initialized": True,
        "channels": {"room-a": {"ch-1": 10, "ch-zero": 0}},
    }


def test_ensure_initialized_persists_baseline_once_and_defaults_new_channels_to_zero(
    tmp_path: Path,
) -> None:
    path = tmp_path / READ_CURSORS_FILENAME
    service = ReadCursorsService(FileReadCursorsStore(path))

    first = service.attach_seen_seqs(
        [
            ChannelMessageHead(room_id="r1", channel_id="c1", latest_seq=12),
            ChannelMessageHead(room_id="r1", channel_id="c2", latest_seq=0),
        ]
    )
    assert [(head.room_id, head.channel_id, head.seen_seq) for head in first] == [
        ("r1", "c1", 12),
        ("r1", "c2", 0),
    ]
    assert json.loads(path.read_text(encoding="utf-8")) == {
        "version": 1,
        "initialized": True,
        "channels": {"r1": {"c1": 12}},
    }

    second = service.attach_seen_seqs(
        [
            ChannelMessageHead(room_id="r1", channel_id="c1", latest_seq=15),
            ChannelMessageHead(room_id="r1", channel_id="c2", latest_seq=3),
            ChannelMessageHead(room_id="r2", channel_id="c3", latest_seq=1),
        ]
    )
    assert [(head.room_id, head.channel_id, head.latest_seq, head.seen_seq) for head in second] == [
        ("r1", "c1", 15, 12),
        ("r1", "c2", 3, 0),
        ("r2", "c3", 1, 0),
    ]


def test_ensure_initialized_with_empty_heads_still_marks_initialized(tmp_path: Path) -> None:
    path = tmp_path / READ_CURSORS_FILENAME
    service = ReadCursorsService(FileReadCursorsStore(path))

    assert service.attach_seen_seqs([]) == []
    assert json.loads(path.read_text(encoding="utf-8")) == {
        "version": 1,
        "initialized": True,
        "channels": {},
    }

    after_new_channel = service.attach_seen_seqs(
        [ChannelMessageHead(room_id="r1", channel_id="c1", latest_seq=2)]
    )
    assert after_new_channel[0].seen_seq == 0


def test_ensure_initialized_write_failure_logs_warning_and_degrades_to_latest_seq(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    path = tmp_path / READ_CURSORS_FILENAME
    service = ReadCursorsService(FileReadCursorsStore(path))
    monkeypatch.setattr(
        "conflua.infrastructure.read_cursors.store.os.replace",
        Mock(side_effect=OSError("read-only filesystem")),
    )

    with caplog.at_level(logging.WARNING, logger="conflua.infrastructure.read_cursors.store"):
        attached = service.attach_seen_seqs(
            [ChannelMessageHead(room_id="r1", channel_id="c1", latest_seq=9)]
        )

    assert attached[0].seen_seq == 9
    assert not path.exists()
    assert list(tmp_path.iterdir()) == []
    assert any("degrading to latestSeq" in record.getMessage() for record in caplog.records)


def test_update_merges_monotonically_deduplicates_in_order_and_skips_redundant_writes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    path = tmp_path / READ_CURSORS_FILENAME
    store = FileReadCursorsStore(path)
    service = ReadCursorsService(store)

    first = service.update(
        UpdateReadCursors.model_validate(
            {
                "cursors": [
                    {"roomId": " r1 ", "channelId": " c1 ", "seenSeq": 5},
                    {"room_id": "r2", "channel_id": "c2", "seen_seq": 3},
                    {"roomId": "r1", "channelId": "c1", "seenSeq": 12},
                    {"roomId": "r1", "channelId": "c1", "seenSeq": 8},
                ]
            }
        )
    )
    assert first.model_dump(by_alias=True) == {
        "updated": [
            {"roomId": "r1", "channelId": "c1", "seenSeq": 12},
            {"roomId": "r2", "channelId": "c2", "seenSeq": 3},
        ]
    }
    assert json.loads(path.read_text(encoding="utf-8")) == {
        "version": 1,
        "initialized": True,
        "channels": {"r1": {"c1": 12}, "r2": {"c2": 3}},
    }

    # Lower or equal values never regress and do not trigger disk writes
    save_spy = Mock(wraps=store._save)
    monkeypatch.setattr(store, "_save", save_spy)

    second = service.update(
        UpdateReadCursors.model_validate(
            {
                "cursors": [
                    {"roomId": "r1", "channelId": "c1", "seenSeq": 7},
                    {"roomId": "r2", "channelId": "c2", "seenSeq": 3},
                    {"roomId": "r3", "channelId": "c3", "seenSeq": 0},
                ]
            }
        )
    )
    assert second.model_dump(by_alias=True) == {
        "updated": [
            {"roomId": "r1", "channelId": "c1", "seenSeq": 12},
            {"roomId": "r2", "channelId": "c2", "seenSeq": 3},
            {"roomId": "r3", "channelId": "c3", "seenSeq": 0},
        ]
    }
    save_spy.assert_not_called()

    # Strictly larger value advances and persists
    third = service.update(
        UpdateReadCursors.model_validate(
            {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 20}]}
        )
    )
    assert third.model_dump(by_alias=True) == {
        "updated": [{"roomId": "r1", "channelId": "c1", "seenSeq": 20}]
    }
    save_spy.assert_called_once()
    assert json.loads(path.read_text(encoding="utf-8")) == {
        "version": 1,
        "initialized": True,
        "channels": {"r2": {"c2": 3}, "r1": {"c1": 20}},
    }


def test_update_on_missing_file_with_zero_persists_initialized_only_once(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    path = tmp_path / READ_CURSORS_FILENAME
    store = FileReadCursorsStore(path)

    first = store.update(
        UpdateReadCursors.model_validate(
            {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 0}]}
        )
    )
    assert first.model_dump(by_alias=True) == {
        "updated": [{"roomId": "r1", "channelId": "c1", "seenSeq": 0}]
    }
    assert json.loads(path.read_text(encoding="utf-8")) == {
        "version": 1,
        "initialized": True,
        "channels": {},
    }

    save_spy = Mock(wraps=store._save)
    monkeypatch.setattr(store, "_save", save_spy)
    store.update(
        UpdateReadCursors.model_validate(
            {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 0}]}
        )
    )
    save_spy.assert_not_called()


def test_update_dto_rejects_invalid_payloads() -> None:
    too_long = "a" * (MAX_ID_LENGTH + 1)
    too_many = [
        {"roomId": "r1", "channelId": f"c{index}", "seenSeq": 1}
        for index in range(MAX_READ_CURSOR_UPDATES + 1)
    ]
    invalid_payloads: tuple[dict[str, object], ...] = (
        {},
        {"cursors": None},
        {"cursors": []},
        {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 1}], "extra": True},
        {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 1, "extra": True}]},
        {"cursors": [{"roomId": "", "channelId": "c1", "seenSeq": 1}]},
        {"cursors": [{"roomId": "   ", "channelId": "c1", "seenSeq": 1}]},
        {"cursors": [{"roomId": "r1", "channelId": "   ", "seenSeq": 1}]},
        {"cursors": [{"roomId": too_long, "channelId": "c1", "seenSeq": 1}]},
        {"cursors": [{"roomId": "r1", "channelId": too_long, "seenSeq": 1}]},
        {"cursors": [{"roomId": "bad\nroom", "channelId": "c1", "seenSeq": 1}]},
        {"cursors": [{"roomId": "\tr1", "channelId": "c1", "seenSeq": 1}]},
        {"cursors": [{"roomId": "r1", "channelId": "bad\x00ch", "seenSeq": 1}]},
        {"cursors": [{"roomId": "r1", "channelId": "bad\x7fch", "seenSeq": 1}]},
        {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": -1}]},
        {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": True}]},
        {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": False}]},
        {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": "12"}]},
        {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 12.0}]},
        {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 12.5}]},
        {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": None}]},
        {"cursors": too_many},
    )
    for invalid in invalid_payloads:
        with pytest.raises(ValidationError):
            UpdateReadCursors.model_validate(invalid)


def test_file_store_read_and_replace_errors_preserve_original(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    path = tmp_path / READ_CURSORS_FILENAME
    original = {"version": 1, "initialized": True, "channels": {"r1": {"c1": 4}}}
    path.write_text(json.dumps(original), encoding="utf-8")

    monkeypatch.setattr(
        "conflua.infrastructure.read_cursors.store.os.replace",
        Mock(side_effect=OSError("disk full")),
    )
    with pytest.raises(ReadCursorsWriteError):
        FileReadCursorsStore(path).update(
            UpdateReadCursors.model_validate(
                {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 10}]}
            )
        )
    assert json.loads(path.read_text(encoding="utf-8")) == original
    assert list(tmp_path.iterdir()) == [path]

    def fail_read(*args: object, **kwargs: object) -> str:
        raise PermissionError("denied")

    monkeypatch.setattr(Path, "read_text", fail_read)
    with pytest.raises(ReadCursorsReadError):
        FileReadCursorsStore(path).load()


def _make_test_app(
    service: ReadCursorsService,
    *,
    transaction_factory: Mock | None = None,
    room_queries: Mock | None = None,
) -> FastAPI:
    app = FastAPI()
    app.state.logger = logging.getLogger("conflua.test.read_cursors")
    app.state.config = load_settings().to_app_config()
    app.state.read_cursors = service
    app.add_middleware(
        RequestTransactionMiddleware,
        transaction_factory=transaction_factory or Mock(),
    )
    app.add_middleware(RequestLoggingMiddleware, exception_handler=unexpected_exception_handler)
    register_exception_handlers(app)
    app.include_router(api_router)
    if room_queries is not None:
        app.dependency_overrides[get_room_queries] = lambda: room_queries
    return app


def test_http_patch_read_cursors_bypasses_db_transaction_and_handles_errors(
    tmp_path: Path,
) -> None:
    tx_factory = Mock()
    store = FileReadCursorsStore(tmp_path / READ_CURSORS_FILENAME)
    app = _make_test_app(ReadCursorsService(store), transaction_factory=tx_factory)

    with TestClient(app) as client:
        patched = client.patch(
            "/api/channel/read-cursors",
            json={
                "cursors": [
                    {"roomId": "r1", "channelId": "c1", "seenSeq": 12},
                    {"roomId": "r1", "channelId": "c2", "seenSeq": 5},
                ]
            },
        )
        assert patched.status_code == 200
        assert patched.json() == {
            "updated": [
                {"roomId": "r1", "channelId": "c1", "seenSeq": 12},
                {"roomId": "r1", "channelId": "c2", "seenSeq": 5},
            ]
        }

        lower = client.patch(
            "/api/channel/read-cursors",
            json={"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 4}]},
        )
        assert lower.status_code == 200
        assert lower.json() == {"updated": [{"roomId": "r1", "channelId": "c1", "seenSeq": 12}]}

        bad_bodies: tuple[dict[str, object], ...] = (
            {},
            {"cursors": []},
            {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": True}]},
            {"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": -1}]},
        )
        for bad_body in bad_bodies:
            invalid = client.patch("/api/channel/read-cursors", json=bad_body)
            assert invalid.status_code == 422
            assert invalid.json()["code"] == "validation_error"

    tx_factory.assert_not_called()

    # 503 error mapping for read/write failures
    failing_store = Mock()
    failing_store.update.side_effect = ReadCursorsWriteError("write failed")
    failing_store.ensure_initialized.side_effect = ReadCursorsReadError("read failed")
    room_queries = Mock()
    room_queries.channel_message_heads_summary.return_value = (
        [ChannelMessageHead(room_id="r1", channel_id="c1", latest_seq=3)],
        False,
    )
    failing_tx = Mock()
    failing_app = _make_test_app(
        ReadCursorsService(failing_store),
        transaction_factory=failing_tx,
        room_queries=room_queries,
    )
    with TestClient(failing_app) as client:
        write_res = client.patch(
            "/api/channel/read-cursors",
            json={"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 1}]},
        )
        assert write_res.status_code == 503
        assert write_res.json()["code"] == "read_cursors_save_failed"
        failing_tx.assert_not_called()

        read_res = client.get("/api/channel/message-heads")
        assert read_res.status_code == 503
        assert read_res.json()["code"] == "read_cursors_read_failed"
        # /api/channel/message-heads MUST NOT bypass RequestTransactionMiddleware
        failing_tx.assert_called_once()

    failing_patch_read = Mock()
    failing_patch_read.update.side_effect = ReadCursorsReadError("read failed on patch")
    failing_patch_app = _make_test_app(ReadCursorsService(failing_patch_read))
    with TestClient(failing_patch_app) as client:
        patch_read_res = client.patch(
            "/api/channel/read-cursors",
            json={"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 1}]},
        )
        assert patch_read_res.status_code == 503
        assert patch_read_res.json()["code"] == "read_cursors_read_failed"


def test_build_app_message_heads_and_read_cursors_end_to_end(tmp_path: Path) -> None:
    state_root = tmp_path / "state"
    state_root.mkdir()
    workspace = tmp_path / "workspace"
    workspace.mkdir()
    settings = load_settings().model_copy(
        update={
            "data": load_settings().data.model_copy(update={"directory": tmp_path / "data"}),
        }
    )
    preferences = PreferencesService(
        "zh-CN", "system", FilePreferencesStore(state_root / "preferences.json"), "zh-CN"
    )
    database = create_database(tmp_path / "conflua.db")
    room_id = "0SF45S15802YH"
    channel_a = "0SF45S15802YK"
    channel_b = "0SF45S15802YL"
    channel_c = "0SF45S15802YN"

    with Session(database.engine) as session:
        session.add(
            RoomRecord(
                id=room_id,
                name="Read Cursor Room",
                description="",
                workspace_path=str(workspace),
                raw_workspace_path=str(workspace),
            )
        )
        session.flush()
        session.add_all(
            [
                ChannelRecord(
                    room_id=room_id,
                    id=channel_a,
                    name="默认",
                    is_default=True,
                    status="active",
                    workspace_kind="existing",
                ),
                ChannelRecord(
                    room_id=room_id,
                    id=channel_b,
                    name="空频道",
                    is_default=False,
                    status="active",
                    workspace_kind="existing",
                ),
            ]
        )
        session.flush()
        session.add(
            SessionRecord(
                id="sess-a",
                room_id=room_id,
                name="后端",
                provider="codex",
                runtime="codex",
                presence="available",
            )
        )
        session.flush()
        session.add_all(
            [
                MemberRecord(
                    room_id=room_id,
                    channel_id=channel_a,
                    id="human-a",
                    kind="human",
                    name="用户",
                    initials="用户",
                    presence="available",
                    activity="",
                    activity_source="",
                ),
                MemberRecord(
                    room_id=room_id,
                    channel_id=channel_a,
                    id="agent-a",
                    kind="agent",
                    name="后端",
                    initials="后",
                    presence="available",
                    activity="",
                    activity_source="",
                    session_id="sess-a",
                ),
                MemberRecord(
                    room_id=room_id,
                    channel_id=channel_b,
                    id="human-b",
                    kind="human",
                    name="用户",
                    initials="用户",
                    presence="available",
                    activity="",
                    activity_source="",
                ),
            ]
        )
        session.flush()
        session.add(
            MessageRecord(
                room_id=room_id,
                channel_id=channel_a,
                id="msg-1",
                seq=1,
                publisher_id="agent-a",
                content="hello",
            )
        )
        session.commit()

    try:
        app = build_app(
            settings=settings,
            database=database,
            session_driver=Mock(),
            queue_driver=Mock(),
            capability_driver=Mock(),
            preferences_service=preferences,
        )
        expected_file = state_root / READ_CURSORS_FILENAME
        assert not expected_file.exists()

        with TestClient(app) as client:
            # First GET establishes baseline from latestSeq and preserves X-Conflua-Active-Agents
            first = client.get("/api/channel/message-heads")
            assert first.status_code == 200
            assert first.headers["X-Conflua-Active-Agents"] == "1"
            assert {item["channelId"]: item for item in first.json()} == {
                channel_a: {
                    "roomId": room_id,
                    "channelId": channel_a,
                    "latestSeq": 1,
                    "seenSeq": 1,
                },
                channel_b: {
                    "roomId": room_id,
                    "channelId": channel_b,
                    "latestSeq": 0,
                    "seenSeq": 0,
                },
            }
            assert expected_file.is_file()
            assert json.loads(expected_file.read_text(encoding="utf-8")) == {
                "version": 1,
                "initialized": True,
                "channels": {room_id: {channel_a: 1}},
            }

            # Add new message in channel_a and a brand new channel_c with a message
            with Session(database.engine) as session:
                session.add(
                    ChannelRecord(
                        room_id=room_id,
                        id=channel_c,
                        name="新频道",
                        is_default=False,
                        status="active",
                        workspace_kind="existing",
                    )
                )
                session.flush()
                session.add_all(
                    [
                        MemberRecord(
                            room_id=room_id,
                            channel_id=channel_c,
                            id="human-c",
                            kind="human",
                            name="用户",
                            initials="用户",
                            presence="available",
                            activity="",
                            activity_source="",
                        ),
                        MemberRecord(
                            room_id=room_id,
                            channel_id=channel_c,
                            id="agent-c",
                            kind="agent",
                            name="前端",
                            initials="前",
                            presence="available",
                            activity="",
                            activity_source="",
                        ),
                    ]
                )
                session.flush()
                session.add_all(
                    [
                        MessageRecord(
                            room_id=room_id,
                            channel_id=channel_a,
                            id="msg-2",
                            seq=2,
                            publisher_id="agent-a",
                            content="second",
                        ),
                        MessageRecord(
                            room_id=room_id,
                            channel_id=channel_c,
                            id="msg-c1",
                            seq=1,
                            publisher_id="agent-c",
                            content="new channel msg",
                        ),
                    ]
                )
                session.commit()

            second = client.get("/api/channel/message-heads")
            assert second.status_code == 200
            assert {
                item["channelId"]: (item["latestSeq"], item["seenSeq"]) for item in second.json()
            } == {
                channel_a: (2, 1),
                channel_b: (0, 0),
                channel_c: (1, 0),
            }

            # PATCH /api/channel/read-cursors must route cleanly (not collide with /channel/{id})
            patched = client.patch(
                "/api/channel/read-cursors",
                json={
                    "cursors": [
                        {"roomId": room_id, "channelId": channel_a, "seenSeq": 2},
                        {"roomId": room_id, "channelId": channel_c, "seenSeq": 1},
                    ]
                },
            )
            assert patched.status_code == 200
            assert patched.json() == {
                "updated": [
                    {"roomId": room_id, "channelId": channel_a, "seenSeq": 2},
                    {"roomId": room_id, "channelId": channel_c, "seenSeq": 1},
                ]
            }

            third = client.get("/api/channel/message-heads")
            assert third.status_code == 200
            assert {
                item["channelId"]: (item["latestSeq"], item["seenSeq"]) for item in third.json()
            } == {
                channel_a: (2, 2),
                channel_b: (0, 0),
                channel_c: (1, 1),
            }

            # Corrupting file after init degrades to latestSeq without overwriting file
            corrupt_raw = "{corrupt-json"
            expected_file.write_text(corrupt_raw, encoding="utf-8")
            degraded = client.get("/api/channel/message-heads")
            assert degraded.status_code == 200
            assert {
                item["channelId"]: (item["latestSeq"], item["seenSeq"]) for item in degraded.json()
            } == {
                channel_a: (2, 2),
                channel_b: (0, 0),
                channel_c: (1, 1),
            }
            assert expected_file.read_text(encoding="utf-8") == corrupt_raw
    finally:
        database.close()
