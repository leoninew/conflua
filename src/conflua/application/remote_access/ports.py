from __future__ import annotations

from datetime import datetime
from typing import Protocol

from conflua.application.dto.remote_access import (
    DeviceGrant,
    PairingApprovalResult,
    RemoteInstanceConfig,
    TunnelStatus,
)


class RemoteAccessStorePort(Protocol):
    def get_config(self) -> RemoteInstanceConfig: ...

    def save_config(
        self,
        *,
        enabled: bool,
        gate_url: str,
        instance_id: str,
        instance_secret: str,
        updated_at: datetime,
    ) -> RemoteInstanceConfig: ...

    def set_enabled(self, enabled: bool, *, updated_at: datetime) -> RemoteInstanceConfig: ...

    def create_grant(
        self,
        *,
        grant_id: str,
        instance_id: str,
        device_label: str,
        fingerprint: str,
        token_hash: str,
        created_at: datetime,
    ) -> DeviceGrant: ...

    def list_grants(self, instance_id: str | None = None) -> list[DeviceGrant]: ...

    def get_grant(self, grant_id: str) -> DeviceGrant | None: ...

    def verify_grant_token(
        self,
        *,
        instance_id: str,
        token_hash: str,
        now: datetime,
        last_seen_throttle_seconds: float,
    ) -> DeviceGrant | None: ...

    def revoke_grant(self, grant_id: str, *, revoked_at: datetime) -> DeviceGrant | None: ...


class RemoteAccessTunnelPort(Protocol):
    def status(self) -> TunnelStatus: ...

    def apply_config(self, config: RemoteInstanceConfig) -> None: ...

    def send_pair_decision(self, result: PairingApprovalResult) -> None: ...

    def revoke_grant_streams(self, grant_id: str) -> None: ...

    def close(self) -> None: ...
