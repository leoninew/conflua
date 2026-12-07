import socket
import threading
from collections.abc import Iterator
from contextlib import closing
from dataclasses import replace
from http.client import HTTPConnection
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock

import pytest
from fastapi import FastAPI, Request
from fastapi.responses import Response
from uvicorn import Server

from conflua.application.dto.remote_access import RemoteInstanceConfig
from conflua.infrastructure.remote_access import lan_network
from conflua.infrastructure.remote_access.asgi_dispatch import ASGIApp, Receive, Scope, Send
from conflua.infrastructure.remote_access.lan_listener import LanAccessListener
from conflua.infrastructure.remote_access.lan_network import LanInterface, active_lan_interfaces
from conflua.infrastructure.remote_access.windows_adapters import AdapterInfo


@pytest.fixture
def reserved_port() -> Iterator[socket.socket]:
    with socket.socket() as reserved:
        reserved.bind(("127.0.0.1", 0))
        reserved.listen()
        yield reserved


def _get(port: int, path: str) -> tuple[int, bytes]:
    with closing(HTTPConnection("127.0.0.1", port, timeout=2)) as connection:
        connection.request("GET", path)
        response = connection.getresponse()
        return response.status, response.read()


def test_listener_reports_conflict_retries_hot_swaps_and_closes(
    reserved_port: socket.socket,
) -> None:
    app = FastAPI()

    @app.get("/")
    async def root(request: Request) -> Response:
        assert request.scope["conflua_remote"] is True
        return Response(request.scope["conflua_access_mode"])

    port = reserved_port.getsockname()[1]
    listener = LanAccessListener(app)
    config = RemoteInstanceConfig(lan_enabled=True, lan_port=port)
    try:
        listener.apply_config(config)
        assert listener.status().status == "error" and listener.status().last_error
        reserved_port.close()
        listener.apply_config(config)
        assert listener.status().status == "listening" and listener.status().last_error is None
        assert _get(port, "/") == (200, b"lan")
        assert _get(port, "/api/private")[0] == 401
        assert _get(port, "/local/remote-access/state")[0] == 403
        with socket.socket() as second:
            second.bind(("127.0.0.1", 0))
            next_port = second.getsockname()[1]
        listener.apply_config(replace(config, lan_port=next_port))
        with pytest.raises(OSError):
            _get(port, "/")
        assert _get(next_port, "/") == (200, b"lan")
        listener.apply_config(replace(config, lan_enabled=False))
        assert listener.status().status == "disabled"
        with pytest.raises(OSError):
            _get(next_port, "/")
        listener.apply_config(config)
    finally:
        listener.close()
    with pytest.raises(OSError):
        _get(port, "/")


def test_wrapper_receives_tagged_scope(reserved_port: socket.socket) -> None:
    app = FastAPI()
    seen = Mock()

    def wrapper(inner: ASGIApp) -> ASGIApp:
        assert inner is app

        async def dispatch(scope: Scope, receive: Receive, send: Send) -> None:
            seen(scope["conflua_remote"], scope["conflua_access_mode"])
            await Response("wrapped")(scope, receive, send)

        return dispatch

    listener = LanAccessListener(app, wrapper=wrapper)
    port = reserved_port.getsockname()[1]
    reserved_port.close()
    try:
        listener.apply_config(RemoteInstanceConfig(lan_port=port, lan_enabled=True))
        assert _get(port, "/api/app") == (200, b"wrapped")
        seen.assert_called_once_with(True, "lan")
    finally:
        listener.close()


def test_active_private_interfaces_prefer_physical_and_deduplicate(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    names = {
        "WSL": ["172.18.0.1", "192.168.1.1"],
        "以太网": ["192.168.1.1", "127.0.0.1", "169.254.1.3", "8.8.8.8", "0.0.0.0", "224.0.0.1"],
        "WLAN": ["10.1.2.4"],
        "Adapter 2": ["192.168.1.2"],
        "offline": ["10.1.2.3"],
    }
    monkeypatch.setattr(lan_network, "sys", SimpleNamespace(platform="win32"))
    monkeypatch.setattr(lan_network, "_default_route_host", lambda: "10.1.2.4")
    monkeypatch.setattr(
        lan_network,
        "windows_adapter_info",
        lambda: {
            "Adapter 2": AdapterInfo(53, "Unrecognized", True),
            "WLAN": AdapterInfo(71, "Realtek", False),
            "以太网": AdapterInfo(6, "Intel", True),
        },
    )
    monkeypatch.setattr(
        "psutil.net_if_stats",
        lambda: {
            name: SimpleNamespace(isup=name != "offline", flags="", speed=100) for name in names
        },
    )
    monkeypatch.setattr(
        "psutil.net_if_addrs",
        lambda: {
            name: [
                SimpleNamespace(family=socket.AF_INET, address=value, ptp=None, broadcast=None)
                for value in addresses
            ]
            for name, addresses in names.items()
        },
    )
    assert active_lan_interfaces() == [
        LanInterface("10.1.2.4", "WLAN"),
        LanInterface("192.168.1.1", "以太网"),
        LanInterface("192.168.1.2", "Adapter 2", True),
        LanInterface("172.18.0.1", "WSL", True),
    ]
    monkeypatch.setattr(lan_network, "_default_route_host", lambda: "192.168.1.2")
    assert active_lan_interfaces()[0] == LanInterface("192.168.1.1", "以太网")


def test_listener_detects_worker_exit_and_restarts(
    reserved_port: socket.socket, monkeypatch: pytest.MonkeyPatch
) -> None:
    stop_worker = threading.Event()
    worker = None

    def fail_after_start(server: Server, sockets: list[socket.socket]) -> None:
        nonlocal worker
        worker = threading.current_thread()
        server.started = True
        assert stop_worker.wait(timeout=10)
        raise RuntimeError("unexpected worker failure")

    port = reserved_port.getsockname()[1]
    reserved_port.close()
    listener = LanAccessListener(FastAPI())
    config = RemoteInstanceConfig(lan_enabled=True, lan_port=port)
    try:
        with monkeypatch.context() as scoped:
            scoped.setattr(Server, "run", fail_after_start)
            listener.apply_config(config)
            assert listener.status().status == "listening"
            stop_worker.set()
            assert worker is not None
            worker.join(timeout=2)
            assert not worker.is_alive()
            assert listener.status().last_error == "unexpected worker failure"
        listener.apply_config(config)
        assert listener.status().status == "listening"
    finally:
        stop_worker.set()
        listener.close()


def test_listener_retains_timed_out_worker_until_it_exits(
    reserved_port: socket.socket, monkeypatch: pytest.MonkeyPatch
) -> None:
    release = threading.Event()
    runs = []

    def slow_exit(server: Server, sockets: list[socket.socket]) -> None:
        runs.append(server)
        server.started = True
        release.wait(timeout=10)

    monkeypatch.setattr(Server, "run", slow_exit)
    monkeypatch.setattr(
        "conflua.infrastructure.remote_access.lan_listener._STOP_TIMEOUT_SECONDS", 0.05
    )
    listener = LanAccessListener(FastAPI())
    config = RemoteInstanceConfig(lan_enabled=True, lan_port=reserved_port.getsockname()[1])
    reserved_port.close()
    try:
        listener.apply_config(config)
        listener.apply_config(replace(config, lan_enabled=False))
        assert listener.status().last_error == "Timed out stopping LAN listener"
        listener.apply_config(config)
        assert len(runs) == 1 and runs[0].should_exit
    finally:
        release.set()
        listener.close()
    assert listener.status().status == "disabled"


def test_unix_interface_hardware_and_link_signals(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(lan_network, "sys", SimpleNamespace(platform="linux"))
    monkeypatch.setattr(lan_network, "Path", lambda _: tmp_path)
    (tmp_path / "wired" / "device").mkdir(parents=True)
    (tmp_path / "anonymous").mkdir()
    assert not lan_network._is_virtual("wired", None, "up,broadcast", None, "10.20.0.255")
    assert lan_network._is_virtual("anonymous", None, "up,broadcast", None, "10.20.0.255")
    monkeypatch.setattr(lan_network, "sys", SimpleNamespace(platform="darwin"))
    assert lan_network._is_virtual("en9", None, "IFF_POINTOPOINT", None, "10.20.0.255")
    assert lan_network._is_virtual("en9", None, "up", "10.20.0.2", "10.20.0.255")
    assert lan_network._is_virtual("en9", None, "up", None, None)
    assert not lan_network._is_virtual("en0", None, "up,broadcast", None, "10.20.0.255")
