from __future__ import annotations

import asyncio
from typing import Literal, Protocol

from conflua.application.dto.remote_peers import (
    AccessState,
    CreatePeerRequest,
    PeerError,
    PeerGrant,
    PeerPairingTicket,
    PeerStatus,
    RemotePeerTarget,
    RemotePeerTargetView,
    resolve_existing_device_label,
)

LAN_CREATE_PROBE_TIMEOUT_SECONDS = 2.5


class PeerStore(Protocol):
    def list_peers(self) -> list[RemotePeerTarget]: ...
    def list_peers_by_instance(self, instance_id: str) -> list[RemotePeerTarget]: ...
    def get_peer(self, target_id: str) -> RemotePeerTarget: ...
    def upsert_peer(
        self,
        request: CreatePeerRequest,
        *,
        probed_instance_id: str = "",
        remote_label: str | None = None,
    ) -> RemotePeerTarget: ...
    def rename_peer(self, target_id: str, label: str) -> RemotePeerTarget: ...
    def delete_peer_scope(
        self, target_id: str, scope: Literal["endpoint", "device"] = "endpoint"
    ) -> list[str]: ...
    def save_peer_access(
        self,
        previous: RemotePeerTarget,
        instance_id: str,
        status: PeerStatus,
        grant_id: str | None,
        token: str | None,
        *,
        label: str | None = None,
    ) -> RemotePeerTarget: ...


class PeerClient(Protocol):
    async def probe_access(
        self, target: RemotePeerTarget, *, timeout_seconds: float | None = None
    ) -> tuple[AccessState, str, str | None]: ...
    async def create_pairing(
        self, target: RemotePeerTarget, device_label: str
    ) -> PeerPairingTicket: ...
    async def get_pairing_status(
        self, target: RemotePeerTarget, request_id: str
    ) -> PeerPairingTicket: ...
    async def claim_pairing(self, target: RemotePeerTarget, request_id: str) -> PeerGrant: ...
    def clear(self, target_id: str | None = None) -> None: ...


class RemotePeerService:
    def __init__(self, store: PeerStore, client: PeerClient) -> None:
        self._store = store
        self._client = client

    def list_targets(self) -> list[RemotePeerTargetView]:
        return [RemotePeerTargetView.from_target(peer) for peer in self._store.list_peers()]

    def get_target(self, target_id: str) -> RemotePeerTarget:
        return self._store.get_peer(target_id)

    async def _probe_lan_for_create(self, base_url: str, label: str) -> tuple[str, str | None]:
        probe_target = RemotePeerTarget(
            target_id="",
            label=label,
            mode="lan",
            base_url=base_url,
            instance_id="",
            grant_id=None,
            grant_token=None,
            status="unpaired",
            created_at="",
            updated_at="",
            last_used_at=None,
        )
        try:
            state, instance, remote_label = await self._client.probe_access(
                probe_target, timeout_seconds=LAN_CREATE_PROBE_TIMEOUT_SECONDS
            )
        except (PeerError, TimeoutError, OSError):
            return "", None
        if state == "offline" or not instance:
            return "", None
        return instance, remote_label

    async def create_target(self, request: CreatePeerRequest) -> RemotePeerTargetView:
        probed_instance_id = ""
        remote_label: str | None = None
        if request.mode == "lan" and not request.instance_id:
            probed_instance_id, remote_label = await self._probe_lan_for_create(
                request.base_url, request.label
            )
        target = await asyncio.to_thread(
            self._store.upsert_peer,
            request,
            probed_instance_id=probed_instance_id,
            remote_label=remote_label,
        )
        return RemotePeerTargetView.from_target(target)

    def rename(self, target_id: str, label: str) -> RemotePeerTargetView:
        if not label.strip():
            raise PeerError(400, "invalid_peer_label")
        return RemotePeerTargetView.from_target(self._store.rename_peer(target_id, label.strip()))

    async def delete(
        self, target_id: str, *, scope: Literal["endpoint", "device"] = "endpoint"
    ) -> None:
        cleared_ids = await asyncio.to_thread(self._store.delete_peer_scope, target_id, scope)
        for cleared_id in cleared_ids:
            self._client.clear(cleared_id)

    def mark_revoked(self, target: RemotePeerTarget) -> RemotePeerTarget:
        return self._store.save_peer_access(
            target, target.instance_id, "revoked", target.grant_id, None
        )

    async def check_access(self, target_id: str) -> tuple[AccessState, RemotePeerTargetView]:
        target = await asyncio.to_thread(self.get_target, target_id)
        state, instance, remote_label = await self._client.probe_access(target)
        if state == "unpaired" and (target.grant_token or target.status == "revoked"):
            state = "revoked"
        auto_label: str | None = None
        if state != "offline" and target.mode == "lan" and target.label == target.base_url:
            inherited = (
                resolve_existing_device_label(
                    await asyncio.to_thread(self._store.list_peers_by_instance, instance),
                    exclude_target_id=target.target_id,
                )
                if instance
                else None
            )
            candidate_label = inherited or remote_label
            if candidate_label and candidate_label != target.label:
                auto_label = candidate_label
        if state != "offline" and (
            state != target.status
            or instance != target.instance_id
            or state == "authorized"
            or auto_label is not None
        ):
            target = await asyncio.to_thread(
                self._store.save_peer_access,
                target,
                instance,
                state,
                target.grant_id,
                target.grant_token if state == "authorized" else None,
                label=auto_label,
            )
        return state, RemotePeerTargetView.from_target(target)

    async def create_pairing(self, target_id: str, device_label: str) -> PeerPairingTicket:
        target = await asyncio.to_thread(self.get_target, target_id)
        ticket = await self._client.create_pairing(target, device_label)
        if not target.instance_id:
            await asyncio.to_thread(
                self._store.save_peer_access,
                target,
                ticket.instanceId,
                target.status,
                target.grant_id,
                target.grant_token,
            )
        return ticket

    async def get_pairing_status(self, target_id: str, request_id: str) -> PeerPairingTicket:
        target = await asyncio.to_thread(self.get_target, target_id)
        return await self._client.get_pairing_status(target, request_id)

    async def claim_pairing(self, target_id: str, request_id: str) -> RemotePeerTargetView:
        target = await asyncio.to_thread(self.get_target, target_id)
        grant = await self._client.claim_pairing(target, request_id)
        saved = await asyncio.to_thread(
            self._store.save_peer_access,
            target,
            grant.instance_id,
            "authorized",
            grant.grant_id,
            grant.token,
        )
        return RemotePeerTargetView.from_target(saved)
