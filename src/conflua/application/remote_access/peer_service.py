from __future__ import annotations

import asyncio
from typing import Protocol

from conflua.application.dto.remote_peers import (
    AccessState,
    CreatePeerRequest,
    PeerError,
    PeerGrant,
    PeerPairingTicket,
    PeerStatus,
    RemotePeerTarget,
    RemotePeerTargetView,
)


class PeerStore(Protocol):
    def list_peers(self) -> list[RemotePeerTarget]: ...
    def get_peer(self, target_id: str) -> RemotePeerTarget: ...
    def create_peer(self, request: CreatePeerRequest) -> RemotePeerTarget: ...
    def rename_peer(self, target_id: str, label: str) -> RemotePeerTarget: ...
    def delete_peer(self, target_id: str) -> None: ...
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
    async def check_access(self, target: RemotePeerTarget) -> tuple[AccessState, str]: ...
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

    def create_target(self, request: CreatePeerRequest) -> RemotePeerTargetView:
        return RemotePeerTargetView.from_target(self._store.create_peer(request))

    def rename(self, target_id: str, label: str) -> RemotePeerTargetView:
        if not label.strip():
            raise PeerError(400, "invalid_peer_label")
        return RemotePeerTargetView.from_target(self._store.rename_peer(target_id, label.strip()))

    async def delete(self, target_id: str) -> None:
        await asyncio.to_thread(self._store.delete_peer, target_id)
        self._client.clear(target_id)

    def mark_revoked(self, target: RemotePeerTarget) -> RemotePeerTarget:
        return self._store.save_peer_access(
            target, target.instance_id, "revoked", target.grant_id, None
        )

    async def check_access(self, target_id: str) -> tuple[AccessState, RemotePeerTargetView]:
        target = await asyncio.to_thread(self.get_target, target_id)
        probe = getattr(self._client, "probe_access", None)
        if callable(probe):
            state, instance, remote_label = await probe(target)
        else:
            state, instance = await self._client.check_access(target)
            remote_label = None
        if state == "unpaired" and (target.grant_token or target.status == "revoked"):
            state = "revoked"
        auto_label = (
            remote_label
            if state != "offline"
            and target.mode == "lan"
            and target.label == target.base_url
            and remote_label
            and remote_label != target.label
            else None
        )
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
