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
from fastapi import FastAPI
from fastapi.responses import Response
from uvicorn import Server

from conflua.application.dto.remote_access import RemoteInstanceConfig
from conflua.infrastructure.remote_access import lan_network
from conflua.infrastructure.remote_access.asgi_dispatch import Receive, Scope, Send
from conflua.infrastructure.remote_access.lan_listener import LanAccessListener
from conflua.infrastructure.remote_access.lan_network import LanInterface, active_lan_interfaces
from conflua.infrastructure.remote_access.windows_adapters import AdapterInfo


@pytest.fixture
def reserved_port() -> Iterator[socket.socket]:
    with socket.socket() as reserved:
        reserved.bind(("127.0.0.1", 0))
        reserved.listen()
        yield reserved


def _get(port: int, path: str, *, host: str = "127.0.0.1") -> tuple[int, bytes]:
    with closing(HTTPConnection(host, port, timeout=2)) as connection:
        connection.request("GET", path)
        response = connection.getresponse()
        return response.status, response.read()


def _can_bind_loopback(host: str) -> bool:
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
            probe.bind((host, 0))
        return True
    except OSError:
        return False


def test_listener_serves_asgi_app(reserved_port: socket.socket) -> None:
    seen = Mock()

    async def app(scope: Scope, receive: Receive, send: Send) -> None:
        seen(scope["path"])
        await Response("served")(scope, receive, send)

    listener = LanAccessListener(app, interfaces_fn=lambda: [LanInterface("127.0.0.1", "Loopback")])
    port = reserved_port.getsockname()[1]
    reserved_port.close()
    try:
        listener.apply_config(RemoteInstanceConfig(lan_port=port, lan_enabled=True))
        assert listener.status().listening_hosts == ("127.0.0.1",)
        assert _get(port, "/api/app") == (200, b"served")
        seen.assert_called_once_with("/api/app")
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
    listener = LanAccessListener(
        FastAPI(), interfaces_fn=lambda: [LanInterface("127.0.0.1", "Loopback")]
    )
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
    listener = LanAccessListener(
        FastAPI(), interfaces_fn=lambda: [LanInterface("127.0.0.1", "Loopback")]
    )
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


def test_listener_binds_selected_interfaces_with_single_server_and_blocks_disabled(
    reserved_port: socket.socket,
) -> None:
    if not (_can_bind_loopback("127.0.0.2") and _can_bind_loopback("127.0.0.3")):
        pytest.skip("Multiple loopback addresses unavailable on this host")

    async def app(scope: Scope, receive: Receive, send: Send) -> None:
        await Response(f"ok:{scope['path']}")(scope, receive, send)

    interfaces = [
        LanInterface("127.0.0.1", "Wi-Fi"),
        LanInterface("127.0.0.2", "Ethernet"),
        LanInterface("127.0.0.3", "VPN", is_virtual=True),
    ]
    listener = LanAccessListener(app, interfaces_fn=lambda: list(interfaces))
    port = reserved_port.getsockname()[1]
    reserved_port.close()
    try:
        config = RemoteInstanceConfig(
            lan_enabled=True,
            lan_port=port,
            lan_interfaces=("wi-fi", "Ethernet"),
        )
        listener.apply_config(config)
        first_server = listener._server
        assert first_server is not None
        status = listener.status()
        assert status.status == "listening"
        assert status.listening_hosts == ("127.0.0.1", "127.0.0.2")
        assert status.host_errors == ()
        assert _get(port, "/ping", host="127.0.0.1") == (200, b"ok:/ping")
        assert _get(port, "/ping", host="127.0.0.2") == (200, b"ok:/ping")
        with pytest.raises(OSError):
            _get(port, "/ping", host="127.0.0.3")

        # Re-applying identical config is idempotent and keeps the same server instance.
        listener.apply_config(config)
        assert listener._server is first_server
    finally:
        listener.close()


def test_listener_isolates_single_interface_bind_failure_and_all_failure(
    reserved_port: socket.socket,
) -> None:
    async def app(scope: Scope, receive: Receive, send: Send) -> None:
        await Response("ok")(scope, receive, send)

    port = reserved_port.getsockname()[1]
    reserved_port.close()
    interfaces = [
        LanInterface("127.0.0.1", "Wi-Fi"),
        LanInterface("203.0.113.1", "Broken"),
    ]
    listener = LanAccessListener(app, interfaces_fn=lambda: list(interfaces))
    try:
        # Partial bind: Wi-Fi binds while Broken fails without blocking Wi-Fi.
        listener.apply_config(
            RemoteInstanceConfig(
                lan_enabled=True,
                lan_port=port,
                lan_interfaces=("Wi-Fi", "Broken"),
            )
        )
        partial = listener.status()
        assert partial.status == "listening"
        assert partial.listening_hosts == ("127.0.0.1",)
        assert "203.0.113.1" in partial.host_error_map()
        assert partial.last_error == partial.host_error_map()["203.0.113.1"]
        assert _get(port, "/health", host="127.0.0.1") == (200, b"ok")

        # All targets failing transitions to error status cleanly.
        listener.apply_config(
            RemoteInstanceConfig(
                lan_enabled=True,
                lan_port=port,
                lan_interfaces=("Broken",),
            )
        )
        failed = listener.status()
        assert failed.status == "error"
        assert failed.listening_hosts == ()
        assert "203.0.113.1" in failed.host_error_map()
        assert failed.last_error is not None
    finally:
        listener.close()


def test_listener_rebinds_on_dhcp_ip_change_and_disables_when_targets_empty(
    reserved_port: socket.socket,
) -> None:
    if not _can_bind_loopback("127.0.0.2"):
        pytest.skip("Secondary loopback address unavailable on this host")

    async def app(scope: Scope, receive: Receive, send: Send) -> None:
        await Response("ok")(scope, receive, send)

    current = [LanInterface("127.0.0.1", "Wi-Fi")]
    listener = LanAccessListener(app, interfaces_fn=lambda: list(current))
    port = reserved_port.getsockname()[1]
    reserved_port.close()
    config = RemoteInstanceConfig(lan_enabled=True, lan_port=port, lan_interfaces=("Wi-Fi",))
    try:
        listener.apply_config(config)
        assert listener.status().listening_hosts == ("127.0.0.1",)
        assert _get(port, "/", host="127.0.0.1") == (200, b"ok")

        # DHCP changes Wi-Fi IP from 127.0.0.1 to 127.0.0.2
        current = [LanInterface("127.0.0.2", "Wi-Fi")]
        listener.apply_config(config)
        assert listener.status().listening_hosts == ("127.0.0.2",)
        assert _get(port, "/", host="127.0.0.2") == (200, b"ok")
        with pytest.raises(OSError):
            _get(port, "/", host="127.0.0.1")

        # Interface goes offline -> empty targets cleanly stop listener as disabled
        current = []
        listener.apply_config(config)
        assert listener.status().status == "disabled"
        assert listener.status().listening_hosts == ()
        assert listener.status().last_error is None
    finally:
        listener.close()
