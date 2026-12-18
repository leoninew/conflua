from __future__ import annotations

from collections.abc import AsyncIterator, Iterable, Sequence
from contextlib import AbstractAsyncContextManager, AbstractContextManager
from datetime import datetime
from typing import Any, Protocol

from conflua.application.dto.remote_access import (
    AccessMode,
    DeviceGrant,
    LanInterface,
    LanListenerStatus,
    PairingApprovalResult,
    RemoteGateway,
    RemoteInstanceConfig,
    TrustedDevice,
    TunnelStatus,
)
from conflua.application.dto.remote_peers import RemotePeerTarget


class PeerNotFoundError(Exception):
    """Raised by peer persistence when a target ID does not exist."""

    def __init__(self, target_id: str) -> None:
        self.target_id = target_id
        super().__init__(f"Peer target not found: {target_id}")


class PeerConflictError(Exception):
    """Raised by peer persistence when an optimistic update conflicts with concurrent changes."""

    def __init__(self, target_id: str) -> None:
        self.target_id = target_id
        super().__init__(f"Peer credentials changed concurrently: {target_id}")


class RemoteAccessStorePort(Protocol):
    def get_config(self) -> RemoteInstanceConfig: ...

    def save_config(
        self,
        *,
        enabled: bool,
        gate_url: str,
        server_device_id: str,
        device_secret: str,
        updated_at: datetime,
        gateways: tuple[RemoteGateway, ...] | None = None,
    ) -> RemoteInstanceConfig: ...

    def save_gateways(
        self,
        *,
        gateways: tuple[RemoteGateway, ...],
        gate_url: str | None = None,
        enabled: bool | None = None,
        server_device_id: str | None = None,
        device_secret: str | None = None,
        updated_at: datetime,
    ) -> RemoteInstanceConfig: ...

    def set_enabled(self, enabled: bool, *, updated_at: datetime) -> RemoteInstanceConfig: ...

    def save_lan_config(
        self,
        *,
        enabled: bool,
        port: int,
        host: str,
        server_device_id: str,
        updated_at: datetime,
        interfaces: tuple[str, ...] | None = None,
    ) -> RemoteInstanceConfig: ...

    def create_grant(
        self,
        *,
        grant_id: str,
        server_device_id: str,
        device_label: str,
        fingerprint: str,
        token_hash: str,
        created_at: datetime,
        access_mode: AccessMode = "gate",
        client_device_id: str | None = None,
    ) -> DeviceGrant: ...

    def approve_device_grant(
        self,
        *,
        grant_id: str,
        server_device_id: str,
        device_label: str,
        fingerprint: str,
        token_hash: str,
        created_at: datetime,
        access_mode: AccessMode = "gate",
        client_device_id: str | None = None,
        client_key_algorithm: str | None = None,
        client_public_key: str | None = None,
    ) -> DeviceGrant: ...

    def list_grants(
        self, server_device_id: str | None = None, *, include_revoked: bool = True
    ) -> list[DeviceGrant]: ...

    def verify_grant_token(
        self,
        *,
        server_device_id: str,
        token_hash: str,
        now: datetime,
        last_seen_throttle_seconds: float,
        access_mode: AccessMode = "gate",
    ) -> DeviceGrant | None: ...

    def revoke_grant(self, grant_id: str, *, revoked_at: datetime) -> DeviceGrant | None: ...

    def revoke_grant_and_device(
        self, grant_id: str, *, revoked_at: datetime
    ) -> tuple[DeviceGrant | None, list[DeviceGrant]]: ...

    def upsert_trusted_device(
        self,
        *,
        client_device_id: str,
        server_device_id: str,
        device_label: str,
        key_algorithm: str,
        public_key: str,
        fingerprint: str,
        now: datetime,
    ) -> TrustedDevice: ...

    def get_trusted_device(self, client_device_id: str) -> TrustedDevice | None: ...

    def touch_trusted_device(self, client_device_id: str, *, now: datetime) -> None: ...

    def revoke_trusted_device(
        self,
        client_device_id: str,
        *,
        server_device_id: str | None = None,
        revoked_at: datetime,
    ) -> tuple[TrustedDevice | None, list[DeviceGrant]]: ...


class DeviceIdentityPort(Protocol):
    @property
    def device_id(self) -> str: ...

    @property
    def key_algorithm(self) -> str: ...

    @property
    def public_key(self) -> str: ...

    def sign_pairing_proof(
        self,
        *,
        server_device_id: str,
        access_mode: AccessMode,
        issued_at: str | None = None,
    ) -> tuple[str, str]: ...

    def sign_auth_challenge(
        self,
        *,
        challenge_id: str,
        nonce: str,
        server_device_id: str,
        access_mode: AccessMode,
    ) -> str: ...


class DeviceIdentityStorePort(Protocol):
    def get_or_create(self, *, hostname: str | None = None) -> DeviceIdentityPort: ...


class LanListenerPort(Protocol):
    def apply_config(
        self,
        config: RemoteInstanceConfig,
        *,
        interfaces: Sequence[LanInterface] | None = None,
    ) -> None: ...

    def status(self) -> LanListenerStatus: ...


class LanRuntimePort(Protocol):
    def send_pair_decision(self, result: PairingApprovalResult) -> None: ...

    def on_lan_disabled(self) -> None: ...

    def revoke_grant(self, grant: DeviceGrant) -> None: ...


class RemoteAccessTunnelPort(Protocol):
    def status(self) -> TunnelStatus: ...

    def status_by_gateway(self) -> dict[str, TunnelStatus]: ...

    def apply_config(self, config: RemoteInstanceConfig) -> None: ...

    def reconnect_gateway(self, gateway_id: str) -> None: ...

    def send_pair_decision(
        self,
        result: PairingApprovalResult,
        /,
        *,
        gateway_id: str | None = None,
    ) -> None: ...

    def revoke_grant_streams(self, grant_id: str) -> None: ...

    def close(self) -> None: ...


class UpstreamHeadersPort(Protocol):
    @property
    def raw(self) -> list[tuple[bytes, bytes]]: ...


class UpstreamHttpResponsePort(Protocol):
    @property
    def status_code(self) -> int: ...

    @property
    def headers(self) -> UpstreamHeadersPort: ...


class UpstreamWebSocketPort(Protocol):
    async def recv(self) -> str | bytes: ...

    async def send(self, message: str | bytes) -> None: ...

    async def close(self, code: int = 1000, reason: str = "") -> None: ...


class RemotePeerLookupPort(Protocol):
    def get_target(self, target_id: str) -> RemotePeerTarget: ...


class RemotePeerProxyPort(Protocol):
    @property
    def peers(self) -> RemotePeerLookupPort: ...

    def operation(self) -> AbstractContextManager[None]: ...

    def http(
        self,
        target: RemotePeerTarget,
        method: str,
        path: str,
        query: bytes,
        headers: list[tuple[bytes, bytes]],
        content: AsyncIterator[bytes] | None,
    ) -> AbstractAsyncContextManager[UpstreamHttpResponsePort]: ...

    async def open_body(self, upstream: Any, target: RemotePeerTarget) -> AsyncIterator[bytes]: ...

    def socket(
        self, target: RemotePeerTarget, path: str, query: bytes
    ) -> AbstractAsyncContextManager[UpstreamWebSocketPort]: ...

    async def revoke(self, target: RemotePeerTarget) -> None: ...

    def relay_response_headers(
        self, raw: Iterable[tuple[bytes, bytes]]
    ) -> list[tuple[bytes, bytes]]: ...

    def is_grant_error_body(self, body: bytes | bytearray, encoding: str = "identity") -> bool: ...

    async def aclose(self) -> None: ...
