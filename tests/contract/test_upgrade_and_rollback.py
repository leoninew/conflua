from __future__ import annotations

import contextlib
import json
import sqlite3
import subprocess
import urllib.error
import urllib.request
from collections.abc import Iterator
from pathlib import Path
from typing import Any
from uuid import uuid4
from zipfile import ZipFile

import pytest

from contract.conftest import (
    DESKTOP_TOKEN_HEADER,
    RUST_SQLITE_REVISION,
    LiveServer,
    _prepare_isolated_dirs,
    default_server_command,
    http_request,
    read_json_line,
    terminate_process,
)
from contract.support import (
    REMOTE_ACCESS_SCHEMA_VERSION,
    ArchiveVerificationError,
    DesktopPlatformTarget,
    seed_remote_access_identity,
    validate_desktop_archive,
)

_WINDOWS_TARGET = DesktopPlatformTarget(system="windows", architecture="x64")
_MACOS_ARM64_TARGET = DesktopPlatformTarget(system="macos", architecture="arm64")
_MACOS_AMD64_TARGET = DesktopPlatformTarget(system="macos", architecture="amd64")


def _write_zip(path: Path, entries: dict[str, bytes]) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    with ZipFile(path, "w") as zf:
        for name, data in entries.items():
            zf.writestr(name, data)
    return path


def _rust_windows_zip_entries() -> dict[str, bytes]:
    return {
        "conflua/conflua.exe": b"MZ-tauri-shell",
        "conflua/conflua-cli.exe": b"MZ-rust-sidecar",
        "conflua/_internal/resources/web/dist/index.html": b"<!doctype html><title>Conflua</title>",
        "conflua/_internal/resources/plugins/conflua/.codex-plugin/plugin.json": b"{}",
        "conflua/_internal/resources/assets/conflua.png": b"\x89PNG\r\n\x1a\n",
        "conflua/_internal/resources/config/conflua.yaml": b"server:\n  port: 9081\n",
    }


def _rust_macos_zip_entries() -> dict[str, bytes]:
    return {
        "Conflua.app/Contents/MacOS/conflua": b"\xcf\xfa\xed\xfe-tauri-shell",
        "Conflua.app/Contents/Info.plist": b"<plist version='1.0'></plist>",
        "Conflua.app/Contents/Resources/conflua-macos.icns": b"icns",
        "Conflua.app/Contents/Resources/backend/conflua-cli": b"\xcf\xfa\xed\xfe-rust-sidecar",
        "Conflua.app/Contents/Resources/backend/_internal/resources/web/dist/index.html": (
            b"<!doctype html><title>Conflua</title>"
        ),
        (
            "Conflua.app/Contents/Resources/backend/_internal/resources/"
            "plugins/conflua/.codex-plugin/plugin.json"
        ): b"{}",
        "Conflua.app/Contents/Resources/backend/_internal/resources/assets/conflua.png": (
            b"\x89PNG\r\n\x1a\n"
        ),
        "Conflua.app/Contents/Resources/backend/_internal/resources/config/conflua.yaml": (
            b"server:\n  port: 9081\n"
        ),
    }


def test_updater_accepts_rust_sidecar_windows_zip(tmp_path: Path) -> None:
    archive = _write_zip(
        tmp_path / "conflua-0.251.0-windows-x64.zip",
        _rust_windows_zip_entries(),
    )
    validate_desktop_archive(archive, _WINDOWS_TARGET)


@pytest.mark.parametrize("target", [_MACOS_ARM64_TARGET, _MACOS_AMD64_TARGET])
def test_updater_accepts_rust_sidecar_macos_zip(
    tmp_path: Path,
    target: DesktopPlatformTarget,
) -> None:
    archive = _write_zip(
        tmp_path / f"conflua-0.251.0-{target.suffix}.zip",
        _rust_macos_zip_entries(),
    )
    validate_desktop_archive(archive, target)


def test_updater_rejects_mismatched_and_unsafe_archives(tmp_path: Path) -> None:
    # Cross-platform mismatch: macOS ZIP validated as Windows, and vice versa.
    mac_zip = _write_zip(tmp_path / "mac.zip", _rust_macos_zip_entries())
    win_zip = _write_zip(tmp_path / "win.zip", _rust_windows_zip_entries())
    with pytest.raises(ArchiveVerificationError):
        validate_desktop_archive(mac_zip, _WINDOWS_TARGET)
    with pytest.raises(ArchiveVerificationError):
        validate_desktop_archive(win_zip, _MACOS_ARM64_TARGET)

    # Missing _internal/ layout on both platforms.
    win_no_internal = _write_zip(
        tmp_path / "win-no-internal.zip",
        {
            "conflua/conflua.exe": b"MZ",
            "conflua/conflua-cli.exe": b"MZ",
        },
    )
    with pytest.raises(ArchiveVerificationError, match="_internal/"):
        validate_desktop_archive(win_no_internal, _WINDOWS_TARGET)

    mac_no_internal = _write_zip(
        tmp_path / "mac-no-internal.zip",
        {
            "Conflua.app/Contents/MacOS/conflua": b"bin",
            "Conflua.app/Contents/Info.plist": b"<plist/>",
            "Conflua.app/Contents/Resources/backend/conflua-cli": b"bin",
        },
    )
    with pytest.raises(ArchiveVerificationError, match="_internal/"):
        validate_desktop_archive(mac_no_internal, _MACOS_ARM64_TARGET)

    # Path traversal (../) entries must be rejected.
    win_traversal = _write_zip(
        tmp_path / "win-traversal.zip",
        {
            **_rust_windows_zip_entries(),
            "conflua/../../evil.exe": b"nope",
        },
    )
    with pytest.raises(ArchiveVerificationError, match="traversal"):
        validate_desktop_archive(win_traversal, _WINDOWS_TARGET)

    mac_traversal = _write_zip(
        tmp_path / "mac-traversal.zip",
        {
            **_rust_macos_zip_entries(),
            "Conflua.app/Contents/Resources/../../evil": b"nope",
        },
    )
    with pytest.raises(ArchiveVerificationError, match="traversal"):
        validate_desktop_archive(mac_traversal, _MACOS_ARM64_TARGET)


@contextlib.contextmanager
def _run_server_on_dir(
    *,
    root: Path,
    user_root: Path,
    env: dict[str, str],
    command: tuple[str, ...],
    label: str,
) -> Iterator[LiveServer]:
    process = subprocess.Popen(
        list(command),
        env=env,
        cwd=root,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        bufsize=1,
    )
    try:
        ready = read_json_line(process, timeout=30.0, label=f"{label} ready")
        if ready.get("event") != "ready":
            raise AssertionError(f"{label} did not emit ready: {ready!r}")
        url = str(ready["url"])
        token = str(ready.get("desktopToken") or "")
        yield LiveServer(
            url=url,
            root=root,
            user_root=user_root,
            db_path=user_root / "data" / "conflua.db",
            desktop_token=token,
            base_env=env,
        )
        if token:
            with contextlib.suppress(urllib.error.URLError, TimeoutError, OSError):
                http_request(
                    f"{url}/local/desktop/shutdown",
                    method="POST",
                    headers={
                        DESKTOP_TOKEN_HEADER: token,
                        "Content-Type": "application/json",
                    },
                    body=b'{"notifyOffline":false}',
                    timeout=10.0,
                )
            with contextlib.suppress(TimeoutError, AssertionError, json.JSONDecodeError):
                read_json_line(process, timeout=15.0, label=f"{label} stopped")
        elif process.stdin is not None:
            with contextlib.suppress(OSError):
                process.stdin.close()
        with contextlib.suppress(subprocess.TimeoutExpired):
            process.wait(timeout=15.0)
    finally:
        terminate_process(process)


def _api_json(
    server: LiveServer,
    method: str,
    path: str,
    *,
    expected_status: int,
    body: dict[str, object] | None = None,
    headers: dict[str, str] | None = None,
) -> Any:
    req_headers = dict(headers or {})
    data: bytes | None = None
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        req_headers.setdefault("Content-Type", "application/json")
    status, raw = http_request(
        f"{server.url}{path}",
        method=method,
        headers=req_headers,
        body=data,
        timeout=10.0,
    )
    assert status == expected_status, (
        f"{method} {path}: expected {expected_status}, got {status}, body={raw!r}"
    )
    return json.loads(raw) if raw else None


def _read_sqlite_revision(db_path: Path) -> list[str]:
    with sqlite3.connect(db_path) as conn:
        rows = conn.execute("SELECT version_num FROM alembic_version").fetchall()
    return [str(row[0]) for row in rows]


def _read_remote_user_version(remote_db_path: Path) -> int:
    with sqlite3.connect(remote_db_path) as conn:
        row = conn.execute("PRAGMA user_version").fetchone()
    assert row is not None
    return int(row[0])


def _read_device_id(user_root: Path) -> str:
    device_file = user_root / "device.json"
    assert device_file.is_file(), f"missing device.json at {device_file}"
    data = json.loads(device_file.read_text(encoding="utf-8"))
    device_id = data.get("deviceId")
    assert isinstance(device_id, str) and device_id
    return device_id


def _publish_message(
    server: LiveServer,
    *,
    channel_id: str,
    member_id: str,
    mentioned_id: str,
    content: str,
) -> dict[str, Any]:
    result = _api_json(
        server,
        "POST",
        f"/api/channel/{channel_id}/member/{member_id}/message",
        expected_status=201,
        body={
            "publicationId": f"upgrade-{uuid4().hex[:10]}",
            "content": content,
            "mentionedMemberIds": [mentioned_id],
        },
    )
    assert isinstance(result, dict)
    return result


def test_rust_inplace_upgrade_and_restart_lossless(tmp_path: Path) -> None:
    _home, user_root, _static_dir, env = _prepare_isolated_dirs(tmp_path)
    workspace = tmp_path / "workspace"
    workspace.mkdir(parents=True, exist_ok=True)
    remote_db_path = user_root / "remote_access.db"

    seeded_device_id, _public_key = seed_remote_access_identity(user_root)
    assert _read_remote_user_version(remote_db_path) == REMOTE_ACCESS_SCHEMA_VERSION
    assert _read_device_id(user_root) == seeded_device_id

    rust_cmd = default_server_command()

    with _run_server_on_dir(
        root=tmp_path,
        user_root=user_root,
        env=env,
        command=rust_cmd,
        label="rust-initial",
    ) as server1:
        room = _api_json(
            server1,
            "POST",
            "/api/room",
            expected_status=201,
            body={"name": "upgrade-room", "workspacePath": str(workspace)},
        )
        room_id = str(room["id"])
        issued = _api_json(
            server1,
            "POST",
            f"/api/room/{room_id}/channel/issue-id",
            expected_status=200,
        )
        channel_id = str(issued["channelId"])
        _api_json(
            server1,
            "POST",
            f"/api/room/{room_id}/channel",
            expected_status=201,
            body={
                "channelId": channel_id,
                "name": "migration-check",
                "description": "Rust in-place upgrade contract",
                "useWorktree": False,
            },
        )
        tree = _api_json(
            server1,
            "GET",
            f"/api/channel/{channel_id}/member/tree",
            expected_status=200,
        )
        human_id = str(next(item for item in tree["members"] if item["kind"] == "human")["id"])
        agent = _api_json(
            server1,
            "POST",
            f"/api/channel/{channel_id}/member",
            expected_status=201,
            body={"name": "worker-bot"},
        )
        agent_id = str(agent["id"])
        server1.bind_test_session(
            room_id=room_id,
            channel_id=channel_id,
            member_id=agent_id,
            session_id=str(uuid4()),
        )
        msg1 = _publish_message(
            server1,
            channel_id=channel_id,
            member_id=agent_id,
            mentioned_id=human_id,
            content="written before restart",
        )
        task1 = _api_json(
            server1,
            "POST",
            f"/api/channel/{channel_id}/task",
            expected_status=201,
            body={"title": "task-initial"},
        )
        _api_json(
            server1,
            "PATCH",
            "/api/preferences",
            expected_status=200,
            body={"theme": "dark"},
        )
        state1 = _api_json(
            server1,
            "GET",
            "/local/remote-access/state",
            expected_status=200,
            headers={DESKTOP_TOKEN_HEADER: server1.desktop_token},
        )
        assert state1["config"]["serverDeviceId"] == seeded_device_id

    db_path = user_root / "data" / "conflua.db"
    assert _read_sqlite_revision(db_path) == [RUST_SQLITE_REVISION]
    assert _read_device_id(user_root) == seeded_device_id
    assert _read_remote_user_version(remote_db_path) == REMOTE_ACCESS_SCHEMA_VERSION
    assert json.loads((user_root / "preferences.json").read_text(encoding="utf-8"))["theme"] == (
        "dark"
    )

    # Restart on the exact same user_root and append new state.
    with _run_server_on_dir(
        root=tmp_path,
        user_root=user_root,
        env=env,
        command=rust_cmd,
        label="rust-upgrade-restart",
    ) as server2:
        rooms = _api_json(server2, "GET", "/api/room", expected_status=200)
        assert any(r["id"] == room_id for r in rooms)
        hist_msgs = _api_json(
            server2,
            "GET",
            f"/api/channel/{channel_id}/message",
            expected_status=200,
        )
        assert [m["id"] for m in hist_msgs["messages"]] == [msg1["id"]]
        msg2 = _publish_message(
            server2,
            channel_id=channel_id,
            member_id=agent_id,
            mentioned_id=human_id,
            content="written after restart",
        )
        task2 = _api_json(
            server2,
            "POST",
            f"/api/channel/{channel_id}/task",
            expected_status=201,
            body={"title": "task-after-restart", "dependsOnTaskIds": [task1["id"]]},
        )

    # Final restart confirms messages, task DAG, preferences, and device identity persist cleanly.
    with _run_server_on_dir(
        root=tmp_path,
        user_root=user_root,
        env=env,
        command=rust_cmd,
        label="rust-final-verify",
    ) as server3:
        msgs = _api_json(server3, "GET", f"/api/channel/{channel_id}/message", expected_status=200)
        assert [m["id"] for m in msgs["messages"]] == [msg1["id"], msg2["id"]]
        assert msgs["messages"][1]["content"] == "written after restart"

        tasks = _api_json(server3, "GET", f"/api/channel/{channel_id}/task", expected_status=200)
        by_id = {t["id"]: t for t in tasks["tasks"]}
        assert set(by_id) == {task1["id"], task2["id"]}
        assert by_id[task2["id"]]["dependsOnTaskIds"] == [task1["id"]]

        prefs = _api_json(server3, "GET", "/api/preferences", expected_status=200)
        assert prefs["theme"] == "dark"

        state3 = _api_json(
            server3,
            "GET",
            "/local/remote-access/state",
            expected_status=200,
            headers={DESKTOP_TOKEN_HEADER: server3.desktop_token},
        )
        assert state3["config"]["serverDeviceId"] == seeded_device_id

    assert _read_sqlite_revision(db_path) == [RUST_SQLITE_REVISION]
    assert _read_device_id(user_root) == seeded_device_id
    assert _read_remote_user_version(remote_db_path) == REMOTE_ACCESS_SCHEMA_VERSION
