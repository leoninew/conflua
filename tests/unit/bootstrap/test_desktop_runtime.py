import json
import os
from pathlib import Path

import pytest
from pytest import MonkeyPatch

from conflua.bootstrap.desktop_runtime import (
    DesktopInstanceAlreadyRunningError,
    DesktopInstanceLock,
    clear_runtime_endpoint,
    is_desktop_exited,
    is_desktop_lock_held,
    is_process_alive,
    read_runtime_endpoint,
    write_runtime_endpoint,
)


def test_is_process_alive_distinguishes_current_and_invalid_pids() -> None:
    assert is_process_alive(os.getpid()) is True
    assert is_process_alive(0) is False
    assert is_process_alive(-1) is False


def test_instance_lock_blocks_duplicate_owner_and_reports_live_endpoint(tmp_path: Path) -> None:
    with DesktopInstanceLock(tmp_path):
        write_runtime_endpoint(tmp_path, "http://127.0.0.1:9082/")
        duplicate = DesktopInstanceLock(tmp_path)
        with pytest.raises(DesktopInstanceAlreadyRunningError) as failure:
            duplicate.acquire()
        assert failure.value.url == "http://127.0.0.1:9082"

    with DesktopInstanceLock(tmp_path):
        assert read_runtime_endpoint(tmp_path) == "http://127.0.0.1:9082"


@pytest.mark.parametrize(
    "payload",
    [
        "{bad json",
        json.dumps(["not", "a", "dict"]),
        json.dumps({"pid": True, "url": "http://127.0.0.1:9082"}),
        json.dumps({"pid": os.getpid(), "url": "ftp://127.0.0.1:9082"}),
        json.dumps({"pid": 999999999, "url": "http://127.0.0.1:9082"}),
    ],
)
def test_read_runtime_endpoint_rejects_invalid_or_dead_entries(
    tmp_path: Path, monkeypatch: MonkeyPatch, payload: str
) -> None:
    monkeypatch.setattr(
        "conflua.bootstrap.desktop_runtime.is_process_alive",
        lambda pid: pid == os.getpid(),
    )
    (tmp_path / "runtime.json").write_text(payload, encoding="utf-8")

    assert read_runtime_endpoint(tmp_path) is None


def test_clear_runtime_endpoint_only_removes_owned_pid(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.setattr("conflua.bootstrap.desktop_runtime.is_process_alive", lambda _pid: True)
    write_runtime_endpoint(tmp_path, "http://127.0.0.1:9083", pid=1234)

    clear_runtime_endpoint(tmp_path, pid=5678)
    assert read_runtime_endpoint(tmp_path) == "http://127.0.0.1:9083"

    clear_runtime_endpoint(tmp_path, pid=1234)
    assert read_runtime_endpoint(tmp_path) is None


def test_is_desktop_exited_distinguishes_running_never_run_and_exited(tmp_path: Path) -> None:
    assert is_desktop_lock_held(tmp_path) is False
    assert is_desktop_exited(tmp_path) is False

    lock = DesktopInstanceLock(tmp_path)
    with lock:
        assert is_desktop_lock_held(tmp_path) is True
        assert is_desktop_exited(tmp_path) is False
        write_runtime_endpoint(tmp_path, "http://127.0.0.1:9085")
        assert is_desktop_exited(tmp_path) is False

    assert is_desktop_lock_held(tmp_path) is False
    # Live runtime.json still reports not exited until cleared or PID dead
    assert is_desktop_exited(tmp_path) is False

    clear_runtime_endpoint(tmp_path)
    assert is_desktop_exited(tmp_path) is True

    write_runtime_endpoint(tmp_path, "http://127.0.0.1:9085", pid=999999999)
    assert is_desktop_exited(tmp_path) is True
