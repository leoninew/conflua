from __future__ import annotations

import re
from dataclasses import dataclass, field
from datetime import datetime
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
        raise InvalidRemoteConfigError("gateUrl must use https:// or loopback http://")
    if not parsed.netloc or not parsed.hostname:
        raise InvalidRemoteConfigError("gateUrl must include a valid host")
    if parsed.username is not None or parsed.password is not None:
        raise InvalidRemoteConfigError("gateUrl cannot include credentials")
    if parsed.query or parsed.fragment:
        raise InvalidRemoteConfigError("gateUrl cannot include query parameters or fragments")
    hostname = parsed.hostname.lower()
    if scheme == "http" and hostname not in _LOOPBACK_HOSTS:
        raise InvalidRemoteConfigError(
            "Plain http:// gateUrl is only permitted for loopback hosts "
            "(127.0.0.1, localhost, [::1])"
        )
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

    @property
    def has_instance_secret(self) -> bool:
        return bool(self.instance_secret)

    @property
    def pairing_url(self) -> str:
        return pairing_url_for(self.gate_url, self.instance_id)


@dataclass(frozen=True)
class SaveRemoteConfigRequest:
    gate_url: str
    instance_id: str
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
class RemoteAccessSnapshot:
    config: RemoteInstanceConfig
    connection_status: ConnectionStatus
    last_error: str | None
    connected_at: datetime | None
    pending_pairings: tuple[PendingPairing, ...]
    grants: tuple[DeviceGrant, ...]
