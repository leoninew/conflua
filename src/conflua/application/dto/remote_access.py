from __future__ import annotations

import hashlib
import re
import socket
from collections.abc import Callable, Sequence
from dataclasses import dataclass, field
from datetime import datetime
from ipaddress import IPv4Address, IPv4Network
from typing import Literal
from urllib.parse import urlsplit, urlunsplit
from uuid import uuid4

from conflua.application.errors.remote_access import InvalidRemoteConfigError

SERVER_DEVICE_ID_PATTERN = re.compile(r"^[a-zA-Z0-9_-]{4,32}$")
_LOOPBACK_HOSTS = {"127.0.0.1", "localhost", "::1"}

ConnectionStatus = Literal[
    "disabled",
    "disconnected",
    "connecting",
    "connected",
    "auth_error",
    "error",
]
GrantStatus = Literal["active", "revoked"]
AccessMode = Literal["gate", "lan"]
_PRIVATE_NETWORKS = tuple(
    IPv4Network(cidr) for cidr in ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16")
)


def sanitize_printable_label(raw: str, *, max_length: int = 128) -> str:
    return "".join(ch for ch in raw if ch.isprintable()).strip()[:max_length]


def read_hostname(gethostname: Callable[[], str] = socket.gethostname) -> str:
    try:
        return "".join(ch for ch in gethostname() if ch.isprintable()).strip()
    except OSError:
        return ""


def is_lan_host(host: str) -> bool:
    try:
        address = IPv4Address(host)
    except ValueError:
        return False
    return any(address in network for network in _PRIVATE_NETWORKS)


def normalize_lan_interfaces(raw: Sequence[str]) -> tuple[str, ...]:
    if isinstance(raw, (str, bytes)) or not isinstance(raw, Sequence):
        raise InvalidRemoteConfigError("interfaces must be a list of interface names")
    normalized: list[str] = []
    seen: set[str] = set()
    for item in raw:
        if not isinstance(item, str):
            raise InvalidRemoteConfigError("interface names must be strings")
        if any(not ch.isprintable() for ch in item):
            raise InvalidRemoteConfigError("interface name contains invalid characters")
        cleaned = item.strip()
        if not cleaned or len(cleaned) > 128:
            raise InvalidRemoteConfigError("interface name must be between 1 and 128 characters")
        key = cleaned.casefold()
        if key not in seen:
            seen.add(key)
            normalized.append(cleaned)
    return tuple(normalized)


@dataclass(frozen=True)
class LanInterface:
    host: str
    label: str
    is_virtual: bool = False


@dataclass(frozen=True)
class SaveLanConfigRequest:
    enabled: bool | None = None
    port: int | None = None
    host: str | None = None
    interfaces: tuple[str, ...] | None = None

    def __post_init__(self) -> None:
        if self.enabled is not None and not isinstance(self.enabled, bool):
            raise InvalidRemoteConfigError("enabled must be a boolean")
        if self.port is not None and (type(self.port) is not int or not 1024 <= self.port <= 65535):
            raise InvalidRemoteConfigError("port must be an integer between 1024 and 65535")
        if self.host is not None and (
            not isinstance(self.host, str) or (self.host and not is_lan_host(self.host))
        ):
            raise InvalidRemoteConfigError("host must be a private IPv4 address or empty")
        if self.interfaces is not None:
            object.__setattr__(self, "interfaces", normalize_lan_interfaces(self.interfaces))


def validate_server_device_id(raw: str) -> str:
    value = raw.strip()
    if not SERVER_DEVICE_ID_PATTERN.fullmatch(value):
        raise InvalidRemoteConfigError(
            "serverDeviceId must be 4-32 characters matching ^[a-zA-Z0-9_-]{4,32}$"
        )
    return value


def validate_gate_url(raw: str) -> str:
    value = raw.strip()
    if not value:
        raise InvalidRemoteConfigError("gateUrl cannot be empty")
    if any(ch.isspace() or ord(ch) < 32 for ch in value):
        raise InvalidRemoteConfigError("gateUrl cannot contain whitespace or control characters")
    parsed = urlsplit(value)
    scheme = parsed.scheme.lower()
    if scheme not in {"https", "http"}:
        raise InvalidRemoteConfigError("gateUrl must use https:// or http://")
    if not parsed.netloc or not parsed.hostname:
        raise InvalidRemoteConfigError("gateUrl must include a valid host")
    if parsed.username is not None or parsed.password is not None:
        raise InvalidRemoteConfigError("gateUrl cannot include credentials")
    if parsed.query or parsed.fragment:
        raise InvalidRemoteConfigError("gateUrl cannot include query parameters or fragments")
    normalized_path = parsed.path.rstrip("/")
    return urlunsplit((scheme, parsed.netloc, normalized_path, "", ""))


def ws_tunnel_url(gate_url: str) -> str:
    normalized = validate_gate_url(gate_url)
    parsed = urlsplit(normalized)
    ws_scheme = "wss" if parsed.scheme == "https" else "ws"
    base_path = parsed.path.rstrip("/")
    tunnel_path = f"{base_path}/tunnel/v1" if base_path else "/tunnel/v1"
    return urlunsplit((ws_scheme, parsed.netloc, tunnel_path, "", ""))


def pairing_url_for(gate_url: str, server_device_id: str) -> str:
    if not gate_url or not server_device_id:
        return ""
    base = gate_url.rstrip("/")
    return f"{base}/remote/pair?device={server_device_id}"


def default_gateway_label(url: str) -> str:
    parsed = urlsplit(url)
    return parsed.netloc or url


def stable_gateway_id(url: str) -> str:
    digest = hashlib.blake2b(url.encode("utf-8"), digest_size=8).hexdigest()
    return f"gw_{digest}"


def generate_gateway_id() -> str:
    return f"gw_{uuid4().hex[:16]}"


def normalize_gateway_label(raw: str | None, url: str, *, allow_fallback: bool) -> str:
    value = "" if raw is None else raw
    if any(ord(ch) < 32 for ch in value):
        raise InvalidRemoteConfigError("Gateway label cannot contain control characters")
    cleaned = value.strip()
    if len(cleaned) > 128:
        raise InvalidRemoteConfigError("Gateway label cannot exceed 128 characters")
    if not cleaned:
        if allow_fallback:
            return default_gateway_label(url)
        raise InvalidRemoteConfigError("Gateway label cannot be empty")
    return cleaned


def ensure_gateway_for_url(
    gateways: tuple[RemoteGateway, ...],
    gate_url: str,
    *,
    enabled: bool = False,
) -> tuple[RemoteGateway, ...]:
    if not gate_url or any(gw.url == gate_url for gw in gateways):
        return gateways
    return (
        *gateways,
        RemoteGateway(
            id=stable_gateway_id(gate_url),
            label=default_gateway_label(gate_url),
            url=gate_url,
            enabled=enabled,
        ),
    )


@dataclass(frozen=True)
class RemoteGateway:
    id: str
    label: str
    url: str
    enabled: bool = False


@dataclass(frozen=True)
class AddGatewayRequest:
    url: str
    label: str | None = None
    activate: bool = False


@dataclass(frozen=True)
class UpdateGatewayRequest:
    gateway_id: str
    label: str | None = None
    url: str | None = None
    enabled: bool | None = None


@dataclass(frozen=True)
class RemoteInstanceConfig:
    enabled: bool = False
    gate_url: str = ""
    server_device_id: str = ""
    device_secret: str = field(default="", repr=False)
    updated_at: datetime | None = None
    lan_enabled: bool = False
    lan_port: int = 9082
    lan_host: str = ""
    lan_interfaces: tuple[str, ...] | None = None
    gateways: tuple[RemoteGateway, ...] = ()

    def __post_init__(self) -> None:
        if not 1024 <= self.lan_port <= 65535:
            raise InvalidRemoteConfigError("LAN port must be between 1024 and 65535")
        if self.lan_interfaces is not None and not isinstance(self.lan_interfaces, tuple):
            object.__setattr__(
                self, "lan_interfaces", normalize_lan_interfaces(self.lan_interfaces)
            )

    @property
    def enabled_gateways(self) -> tuple[RemoteGateway, ...]:
        return tuple(gw for gw in self.gateways if gw.enabled)

    def gateway_enabled(self, gateway_id: str) -> bool:
        return any(gw.id == gateway_id and gw.enabled for gw in self.gateways)

    def mode_enabled(self, mode: AccessMode) -> bool:
        if mode == "lan":
            return self.lan_enabled
        return self.enabled or any(gw.enabled for gw in self.gateways)

    @property
    def has_device_secret(self) -> bool:
        return bool(self.device_secret)

    @property
    def pairing_url(self) -> str:
        return pairing_url_for(self.gate_url, self.server_device_id)


@dataclass(frozen=True)
class SaveRemoteConfigRequest:
    gate_url: str
    server_device_id: str | None = None
    device_secret: str | None = field(default=None, repr=False)
    enabled: bool | None = None


@dataclass(frozen=True)
class DeviceGrant:
    grant_id: str
    server_device_id: str
    device_label: str
    fingerprint: str
    created_at: datetime
    first_used_at: datetime | None = None
    last_seen_at: datetime | None = None
    revoked_at: datetime | None = None
    access_mode: AccessMode = "gate"
    client_device_id: str | None = None

    @property
    def status(self) -> GrantStatus:
        return "revoked" if self.revoked_at is not None else "active"


@dataclass(frozen=True)
class PendingPairing:
    request_id: str
    server_device_id: str
    device_label: str
    fingerprint: str
    confirm_code: str
    received_at: datetime
    expires_at: datetime
    access_mode: AccessMode = "gate"
    client_device_id: str | None = None
    client_key_algorithm: str | None = None
    client_public_key: str | None = None
    client_proof: str | None = None
    client_proof_issued_at: str | None = None
    gateway_id: str | None = None


@dataclass(frozen=True)
class TrustedDevice:
    client_device_id: str
    server_device_id: str
    device_label: str
    key_algorithm: str
    public_key: str
    fingerprint: str
    created_at: datetime
    last_seen_at: datetime | None = None
    revoked_at: datetime | None = None

    @property
    def status(self) -> GrantStatus:
        return "revoked" if self.revoked_at is not None else "active"


@dataclass(frozen=True)
class DeviceAuthChallenge:
    challenge_id: str
    nonce: str
    server_device_id: str
    expires_at: datetime


@dataclass(frozen=True)
class PairingApprovalResult:
    request_id: str
    approved: bool
    grant: DeviceGrant | None = None
    device_token: str | None = field(default=None, repr=False)


_TUNNEL_STATUS_PRIORITY: dict[ConnectionStatus, int] = {
    "connected": 0,
    "connecting": 1,
    "auth_error": 2,
    "error": 3,
    "disconnected": 4,
    "disabled": 5,
}


@dataclass(frozen=True)
class TunnelStatus:
    connection_status: ConnectionStatus = "disabled"
    last_error: str | None = None
    connected_at: datetime | None = None


def aggregate_tunnel_statuses(statuses: Sequence[TunnelStatus]) -> TunnelStatus:
    if not statuses:
        return TunnelStatus(connection_status="disabled")
    return min(statuses, key=lambda item: _TUNNEL_STATUS_PRIORITY[item.connection_status])


@dataclass(frozen=True)
class LanListenerStatus:
    status: Literal["disabled", "listening", "error"] = "disabled"
    last_error: str | None = None
    listening_hosts: tuple[str, ...] = ()
    host_errors: tuple[tuple[str, str], ...] = ()

    def host_error_map(self) -> dict[str, str]:
        return dict(self.host_errors)


@dataclass(frozen=True)
class RemoteAccessSnapshot:
    config: RemoteInstanceConfig
    connection_status: ConnectionStatus
    last_error: str | None
    connected_at: datetime | None
    pending_pairings: tuple[PendingPairing, ...]
    grants: tuple[DeviceGrant, ...]
    lan_status: LanListenerStatus = LanListenerStatus()
    gateway_statuses: tuple[tuple[str, TunnelStatus], ...] = ()

    def gateway_status_map(self) -> dict[str, TunnelStatus]:
        return dict(self.gateway_statuses)
