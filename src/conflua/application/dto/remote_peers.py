from __future__ import annotations

import re
from dataclasses import dataclass, field
from datetime import datetime
from ipaddress import IPv4Address, IPv6Address, IPv6Network, ip_address
from typing import Literal
from urllib.parse import urlsplit

from conflua.application.dto.remote_access import (
    SERVER_DEVICE_ID_PATTERN,
    AccessMode,
    is_lan_host,
)

PeerStatus = Literal["unpaired", "authorized", "revoked"]
AccessState = Literal["unpaired", "authorized", "revoked", "offline"]
PeerLiveStatus = Literal["online", "offline", "unauthorized"]
_AUTHORITY = re.compile(r"(?:\[[a-fA-F0-9:.]+\]|[^:@%\[\]]+)(?::[0-9]+)?")
_LABEL = re.compile(r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?")


class PeerError(Exception):
    def __init__(self, status: int, code: str) -> None:
        self.status = status
        self.code = code
        super().__init__(code)


def normalize_peer_origin(mode: AccessMode, raw: str) -> str:
    value = raw.strip()
    invalid = PeerError(400, "invalid_peer_origin")
    if mode not in {"lan", "gate"} or any(
        char in "?#\\" or not char.isprintable() or char.isspace() for char in value
    ):
        raise invalid
    try:
        parts = urlsplit(value)
        port = parts.port
        host = parts.hostname or ""
        if not host.isascii():
            host = host.encode("idna").decode("ascii").lower()
    except (ValueError, UnicodeError):
        raise invalid from None
    if (
        not _AUTHORITY.fullmatch(parts.netloc)
        or parts.path not in {"", "/"}
        or parts.scheme not in ({"https"} if mode == "gate" else {"http", "https"})
        or port == 0
    ):
        raise invalid
    try:
        address = ip_address(host)
    except ValueError:
        labels = host.removesuffix(".").split(".")
        if (
            len(host.rstrip(".")) > 253
            or not all(_LABEL.fullmatch(label) for label in labels)
            or re.fullmatch(r"(?:[0-9]+|0x[0-9a-f]*)", labels[-1])
            or parts.netloc.startswith("[")
        ):
            raise invalid from None
        local = labels == ["localhost"] or (len(labels) > 1 and labels[-1] == "local")
    else:
        effective_address = address
        if isinstance(address, IPv6Address) and address.ipv4_mapped is not None:
            effective_address = address.ipv4_mapped
        if isinstance(effective_address, IPv4Address):
            local = effective_address.is_loopback or is_lan_host(str(effective_address))
        else:
            local = (
                effective_address.is_loopback
                or effective_address.is_link_local
                or effective_address in IPv6Network("fc00::/7")
            )
        host = f"[{address}]" if isinstance(address, IPv6Address) else str(address)
    if mode == "lan" and not local:
        raise invalid
    suffix = f":{port}" if port and port != (443 if parts.scheme == "https" else 80) else ""
    return f"{parts.scheme}://{host}{suffix}"


def lan_ipv4_subnet_key(base_url: str) -> tuple[str, tuple[int, int, int], int] | None:
    """Return ``(scheme, (a, b, c), port)`` for IPv4 LAN URLs so same-/24 DHCP drift merges."""
    try:
        parts = urlsplit(base_url)
        port = parts.port
        host = parts.hostname or ""
        if not parts.scheme or not host:
            return None
        address = ip_address(host)
    except ValueError:
        return None
    if isinstance(address, IPv6Address) and address.ipv4_mapped is not None:
        address = address.ipv4_mapped
    if not isinstance(address, IPv4Address):
        return None
    octets = address.packed
    effective_port = port if port is not None else (443 if parts.scheme.lower() == "https" else 80)
    return (parts.scheme.lower(), (octets[0], octets[1], octets[2]), effective_port)


@dataclass(frozen=True)
class CreatePeerRequest:
    mode: AccessMode
    base_url: str
    server_device_id: str = ""
    label: str = ""
    has_explicit_label: bool = field(init=False, default=False)

    def __post_init__(self) -> None:
        if (
            self.mode == "gate" or self.server_device_id
        ) and not SERVER_DEVICE_ID_PATTERN.fullmatch(self.server_device_id):
            raise PeerError(400, "invalid_peer_instance")
        object.__setattr__(self, "base_url", normalize_peer_origin(self.mode, self.base_url))
        explicit = self.label.strip()
        object.__setattr__(self, "has_explicit_label", bool(explicit))
        fallback_label = self.server_device_id if self.mode == "gate" else self.base_url
        object.__setattr__(self, "label", explicit or fallback_label)


@dataclass(frozen=True, kw_only=True)
class RemotePeerTarget:
    target_id: str
    label: str
    mode: AccessMode
    base_url: str
    server_device_id: str
    grant_id: str | None
    grant_token: str | None = field(repr=False)
    status: PeerStatus
    created_at: str
    updated_at: str
    last_used_at: str | None


@dataclass(frozen=True)
class RemotePeerTargetView:
    targetId: str
    label: str
    mode: AccessMode
    baseUrl: str
    serverDeviceId: str
    grantId: str | None
    hasGrant: bool
    status: PeerStatus
    createdAt: str
    updatedAt: str
    lastUsedAt: str | None

    @classmethod
    def from_target(cls, target: RemotePeerTarget) -> RemotePeerTargetView:
        return cls(
            target.target_id,
            target.label,
            target.mode,
            target.base_url,
            target.server_device_id,
            target.grant_id,
            bool(target.grant_token),
            target.status,
            target.created_at,
            target.updated_at,
            target.last_used_at,
        )


@dataclass(frozen=True)
class PeerPairingTicket:
    requestId: str
    confirmCode: str
    status: str
    expiresAt: datetime
    serverDeviceId: str


@dataclass(frozen=True)
class PeerGrant:
    server_device_id: str
    grant_id: str
    token: str = field(repr=False)


@dataclass(frozen=True)
class PeerProjectRoomView:
    id: str
    name: str
    workspacePath: str
    rawWorkspacePath: str
    repositoryKey: str | None


@dataclass(frozen=True)
class LocalDeviceProjectsView:
    serverDeviceId: str
    label: str
    rooms: list[PeerProjectRoomView]


@dataclass(frozen=True)
class PeerDeviceProjectsView:
    deviceKey: str
    serverDeviceId: str
    label: str
    liveStatus: PeerLiveStatus
    preferredTargetId: str
    targetIds: list[str]
    rooms: list[PeerProjectRoomView]
    syncedAt: str | None


@dataclass(frozen=True)
class PeerProjectsResponse:
    localDevice: LocalDeviceProjectsView
    peers: list[PeerDeviceProjectsView]


def resolve_existing_device_label(
    peers: list[RemotePeerTarget], *, exclude_target_id: str | None = None
) -> str | None:
    candidates = [peer for peer in peers if peer.target_id != exclude_target_id]
    if not candidates:
        return None
    for peer in candidates:
        if peer.label and peer.label not in {peer.base_url, peer.server_device_id}:
            return peer.label
    return candidates[0].label or None
