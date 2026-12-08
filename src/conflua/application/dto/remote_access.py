from __future__ import annotations

import re
import socket
from collections.abc import Callable
from dataclasses import dataclass, field
from datetime import datetime
from ipaddress import IPv4Address, IPv4Network
from typing import Literal
from urllib.parse import urlsplit, urlunsplit

from conflua.application.errors.remote_access import InvalidRemoteConfigError

INSTANCE_ID_PATTERN = re.compile(r"^[a-zA-Z0-9_-]{4,32}$")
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


@dataclass(frozen=True)
class SaveLanConfigRequest:
    enabled: bool | None = None
    port: int | None = None
    host: str | None = None

    def __post_init__(self) -> None:
        if self.enabled is not None and not isinstance(self.enabled, bool):
            raise InvalidRemoteConfigError("enabled must be a boolean")
        if self.port is not None and (type(self.port) is not int or not 1024 <= self.port <= 65535):
            raise InvalidRemoteConfigError("port must be an integer between 1024 and 65535")
        if self.host is not None and (
            not isinstance(self.host, str) or (self.host and not is_lan_host(self.host))
        ):
            raise InvalidRemoteConfigError("host must be a private IPv4 address or empty")


def validate_instance_id(raw: str) -> str:
    value = raw.strip()
    if not INSTANCE_ID_PATTERN.fullmatch(value):
        raise InvalidRemoteConfigError(
            "instanceId must be 4-32 characters matching ^[a-zA-Z0-9_-]{4,32}$"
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


def pairing_url_for(gate_url: str, instance_id: str) -> str:
    if not gate_url or not instance_id:
        return ""
    base = gate_url.rstrip("/")
    return f"{base}/remote/pair?instance={instance_id}"


@dataclass(frozen=True)
class RemoteInstanceConfig:
    enabled: bool = False
    gate_url: str = ""
    instance_id: str = ""
    instance_secret: str = field(default="", repr=False)
    updated_at: datetime | None = None
    lan_enabled: bool = False
    lan_port: int = 9082
    lan_host: str = ""

    def __post_init__(self) -> None:
        if not 1024 <= self.lan_port <= 65535:
            raise InvalidRemoteConfigError("LAN port must be between 1024 and 65535")

    def mode_enabled(self, mode: AccessMode) -> bool:
        return self.lan_enabled if mode == "lan" else self.enabled

    @property
    def has_instance_secret(self) -> bool:
        return bool(self.instance_secret)

    @property
    def pairing_url(self) -> str:
        return pairing_url_for(self.gate_url, self.instance_id)


@dataclass(frozen=True)
class SaveRemoteConfigRequest:
    gate_url: str
    instance_id: str | None = None
    instance_secret: str | None = field(default=None, repr=False)
    enabled: bool | None = None


@dataclass(frozen=True)
class DeviceGrant:
    grant_id: str
    instance_id: str
    device_label: str
    fingerprint: str
    created_at: datetime
    first_used_at: datetime | None = None
    last_seen_at: datetime | None = None
    revoked_at: datetime | None = None
    access_mode: AccessMode = "gate"

    @property
    def status(self) -> GrantStatus:
        return "revoked" if self.revoked_at is not None else "active"


@dataclass(frozen=True)
class PendingPairing:
    request_id: str
    instance_id: str
    device_label: str
    fingerprint: str
    confirm_code: str
    received_at: datetime
    expires_at: datetime
    access_mode: AccessMode = "gate"


@dataclass(frozen=True)
class PairingApprovalResult:
    request_id: str
    approved: bool
    grant: DeviceGrant | None = None
    device_token: str | None = field(default=None, repr=False)


@dataclass(frozen=True)
class TunnelStatus:
    connection_status: ConnectionStatus = "disabled"
    last_error: str | None = None
    connected_at: datetime | None = None


@dataclass(frozen=True)
class LanListenerStatus:
    status: Literal["disabled", "listening", "error"] = "disabled"
    last_error: str | None = None


@dataclass(frozen=True)
class RemoteAccessSnapshot:
    config: RemoteInstanceConfig
    connection_status: ConnectionStatus
    last_error: str | None
    connected_at: datetime | None
    pending_pairings: tuple[PendingPairing, ...]
    grants: tuple[DeviceGrant, ...]
    lan_status: LanListenerStatus = LanListenerStatus()
