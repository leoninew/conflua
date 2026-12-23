import json
import os
import urllib.error
import urllib.request
from pathlib import Path
from unittest.mock import Mock

import pytest
from pytest import MonkeyPatch

from conflua.bootstrap.desktop.host.runtime import (
    ACTIVATION_TOKEN_HEADER,
    DesktopInstanceAlreadyRunningError,
    DesktopInstanceLock,
    RuntimeEndpoint,
    clear_runtime_endpoint,
    is_desktop_exited,
    is_desktop_lock_held,
    is_process_alive,
    read_runtime_endpoint,
    read_runtime_endpoint_info,
    request_existing_instance_activation,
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
        "conflua.bootstrap.desktop.host.runtime.is_process_alive",
        lambda pid: pid == os.getpid(),
    )
    (tmp_path / "runtime.json").write_text(payload, encoding="utf-8")

    assert read_runtime_endpoint(tmp_path) is None


def test_clear_runtime_endpoint_only_removes_owned_pid(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.setattr(
        "conflua.bootstrap.desktop.host.runtime.is_process_alive", lambda _pid: True
    )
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


def test_runtime_endpoint_info_and_activation_request(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    write_runtime_endpoint(
        tmp_path,
        "http://127.0.0.1:9088/",
        activation_token="secret-token-123",
    )
    assert read_runtime_endpoint_info(tmp_path) == RuntimeEndpoint(
        pid=os.getpid(),
        url="http://127.0.0.1:9088",
        activation_token="secret-token-123",
    )
    assert read_runtime_endpoint(tmp_path) == "http://127.0.0.1:9088"

    captured: dict[str, object] = {}

    class FakeResponse:
        status = 200

        def __enter__(self) -> "FakeResponse":
            return self

        def __exit__(self, *_: object) -> None:
            return None

    class FakeOpener:
        def open(self, request: urllib.request.Request, timeout: float) -> FakeResponse:
            captured["url"] = request.full_url
            captured["method"] = request.get_method()
            headers = {k.lower(): v for k, v in request.header_items()}
            captured["token"] = headers.get(ACTIVATION_TOKEN_HEADER.lower())
            captured["timeout"] = timeout
            return FakeResponse()

    proxy_handlers: list[dict[str, str]] = []

    def fake_proxy_handler(proxies: dict[str, str] | None = None) -> Mock:
        proxy_handlers.append(proxies or {})
        return Mock()

    monkeypatch.setattr(urllib.request, "ProxyHandler", fake_proxy_handler)
    monkeypatch.setattr(urllib.request, "build_opener", lambda *_args: FakeOpener())

    assert request_existing_instance_activation(tmp_path, timeout_seconds=1.5) is True
    assert proxy_handlers == [{}]
    assert captured == {
        "url": "http://127.0.0.1:9088/local/desktop/activate",
        "method": "POST",
        "token": "secret-token-123",
        "timeout": 1.5,
    }

    # Non-loopback host must be rejected without sending HTTP requests.
    write_runtime_endpoint(
        tmp_path,
        "http://192.168.1.50:9088",
        activation_token="secret-token-123",
    )
    assert request_existing_instance_activation(tmp_path) is False

    # Missing token or transport failure returns False.
    write_runtime_endpoint(tmp_path, "http://127.0.0.1:9088")
    assert request_existing_instance_activation(tmp_path) is False

    write_runtime_endpoint(tmp_path, "http://127.0.0.1:9088", activation_token="tok")

    class FailingOpener:
        def open(self, _request: urllib.request.Request, timeout: float) -> object:
            raise urllib.error.URLError("connection refused")

    monkeypatch.setattr(urllib.request, "build_opener", lambda *_args: FailingOpener())
    assert request_existing_instance_activation(tmp_path) is False
