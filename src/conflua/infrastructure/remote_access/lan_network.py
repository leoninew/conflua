import logging
import socket
import sys
from dataclasses import dataclass
from ipaddress import IPv4Address
from pathlib import Path

import psutil

from conflua.application.dto.remote_access import is_lan_host
from conflua.infrastructure.remote_access.windows_adapters import AdapterInfo, windows_adapter_info

_VIRTUAL_NAMES = (
    "wsl",
    "docker",
    "vpn",
    "vethernet",
    "veth",
    "virtual",
    "vmware",
    "vbox",
    "hyper-v",
    "tailscale",
    "wireguard",
    "tun",
    "tap",
    "utun",
    "zerotier",
    "bridge",
    "br-",
    "loopback",
)


@dataclass(frozen=True)
class LanInterface:
    host: str
    label: str
    is_virtual: bool = False


def _default_route_host() -> str | None:
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as probe:
            probe.connect(("192.0.2.1", 80))
            host = str(probe.getsockname()[0])
            return host if is_lan_host(host) else None
    except OSError:
        return None


def _linux_gateways() -> set[str]:
    try:
        rows = Path("/proc/net/route").read_text().splitlines()[1:]
        return {
            fields[0]
            for row in rows
            if len(fields := row.split()) >= 8
            and fields[1] == fields[7] == "00000000"
            and int(fields[3], 16) & 3 == 3
        }
    except (OSError, ValueError):
        return set()


def _is_virtual(
    name: str, adapter: AdapterInfo | None, flags: str, ptp: str | None, broadcast: str | None
) -> bool:
    signature = name if adapter is None else f"{name} {adapter.description}"
    if any(marker in signature.casefold() for marker in _VIRTUAL_NAMES):
        return True
    if ptp or "pointopoint" in flags.casefold() or "loopback" in flags.casefold():
        return True
    if adapter is not None:
        return adapter.if_type not in {6, 71}
    if sys.platform.startswith("linux"):
        interface = Path("/sys/class/net") / name
        if interface.exists() and not (interface / "device").exists():
            return True
    return sys.platform != "win32" and broadcast in {None, "", "0.0.0.0"}


def active_lan_interfaces() -> list[LanInterface]:
    try:
        stats = psutil.net_if_stats()
        interfaces = psutil.net_if_addrs()
    except (OSError, psutil.Error):
        logging.getLogger(__name__).warning("Cannot enumerate LAN interfaces", exc_info=True)
        return []
    try:
        native = windows_adapter_info() if sys.platform == "win32" else {}
    except OSError:
        logging.getLogger(__name__).warning("Cannot read Windows adapter metadata", exc_info=True)
        native = {}
    default_host = _default_route_host()
    gateways = _linux_gateways() if sys.platform.startswith("linux") else set()
    candidates = []
    for name, addresses in interfaces.items():
        link = stats.get(name)
        if not link or not link.isup:
            continue
        adapter = native.get(name)
        has_gateway = adapter.has_gateway if adapter else name in gateways
        for address in addresses:
            host = address.address
            if address.family != socket.AF_INET or not is_lan_host(host):
                continue
            virtual = _is_virtual(name, adapter, link.flags, address.ptp, address.broadcast)
            subnet_rank = 0 if host.startswith("192.168.") else 1 if host.startswith("10.") else 2
            rank = (
                virtual,
                virtual or host != default_host,
                not has_gateway,
                subnet_rank,
                -link.speed,
                name.casefold(),
                IPv4Address(host),
            )
            candidates.append((rank, LanInterface(host, name, virtual)))
    unique: dict[str, LanInterface] = {}
    for _, item in sorted(candidates, key=lambda candidate: candidate[0]):
        unique.setdefault(item.host, item)
    return list(unique.values())
