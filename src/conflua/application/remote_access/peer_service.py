from __future__ import annotations

import asyncio
import logging
import secrets
import time
from collections.abc import Callable, Sequence
from dataclasses import dataclass, replace
from datetime import UTC, datetime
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
    lan_ipv4_subnet_key,
    resolve_existing_device_label,
)
from conflua.application.remote_access.ports import (
    DeviceIdentityPort,
    DeviceIdentityStorePort,
    PeerConflictError,
    PeerNotFoundError,
)

DRAFT_ID_PREFIX = "draft-"
DRAFT_TTL_SECONDS = 600.0
MAX_DRAFTS = 64
logger = logging.getLogger(__name__)


@dataclass
class _PeerDraft:
    request: CreatePeerRequest
    probed_server_device_id: str
    remote_label: str | None
    target: RemotePeerTarget
    expires_at: float


class PeerStore(Protocol):
    def list_peers(self) -> list[RemotePeerTarget]: ...
    def list_peers_by_server_device(self, server_device_id: str) -> list[RemotePeerTarget]: ...
    def get_peer(self, target_id: str) -> RemotePeerTarget: ...
    def upsert_peer(
        self,
        request: CreatePeerRequest,
        *,
        probed_server_device_id: str = "",
        remote_label: str | None = None,
    ) -> RemotePeerTarget: ...
    def rename_peer(self, target_id: str, label: str) -> RemotePeerTarget: ...
    def delete_peer_scope(
        self, target_id: str, scope: Literal["endpoint", "device"] = "endpoint"
    ) -> list[str]: ...
    def reclaim_stale_lan_base_url(
        self, base_url: str, *, owner_server_device_id: str
    ) -> list[str]: ...
    def save_peer_access(
        self,
        previous: RemotePeerTarget,
        server_device_id: str,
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
        self,
        target: RemotePeerTarget,
        device_label: str,
        *,
        device_identity: DeviceIdentityPort,
    ) -> PeerPairingTicket: ...
    async def authenticate_device(
        self,
        target: RemotePeerTarget,
        server_device_id: str,
        *,
        device_identity: DeviceIdentityPort,
    ) -> PeerGrant: ...
    async def get_pairing_status(
        self, target: RemotePeerTarget, request_id: str
    ) -> PeerPairingTicket: ...
    async def claim_pairing(self, target: RemotePeerTarget, request_id: str) -> PeerGrant: ...
    def clear(self, target_id: str | None = None) -> None: ...


class RemotePeerService:
    def __init__(
        self,
        store: PeerStore,
        client: PeerClient,
        device_identity: DeviceIdentityStorePort,
        *,
        draft_ttl_seconds: float = DRAFT_TTL_SECONDS,
        max_drafts: int = MAX_DRAFTS,
        monotonic_fn: Callable[[], float] = time.monotonic,
    ) -> None:
        self._store = store
        self._client = client
        self._device_identity = device_identity
        self._draft_ttl_seconds = draft_ttl_seconds
        self._max_drafts = max_drafts
        self._monotonic = monotonic_fn
        self._drafts: dict[str, _PeerDraft] = {}
        self._delete_listeners: list[Callable[[Sequence[str], str], None]] = []

    def add_delete_listener(self, listener: Callable[[Sequence[str], str], None]) -> None:
        if listener not in self._delete_listeners:
            self._delete_listeners.append(listener)

    def _notify_deleted(self, cleared_ids: Sequence[str], server_device_id: str = "") -> None:
        if not cleared_ids:
            return
        for listener in tuple(self._delete_listeners):
            listener(cleared_ids, server_device_id)

    def list_raw_targets(self) -> list[RemotePeerTarget]:
        return self._store.list_peers()

    def local_server_device_id(self) -> str:
        try:
            identity = self._device_identity.get_or_create()
        except OSError:
            return ""
        return identity.device_id or ""

    def list_targets(self) -> list[RemotePeerTargetView]:
        return [RemotePeerTargetView.from_target(peer) for peer in self._store.list_peers()]

    def get_target(self, target_id: str) -> RemotePeerTarget:
        try:
            return self._store.get_peer(target_id)
        except PeerNotFoundError as exc:
            raise PeerError(404, "peer_not_found") from exc

    def _save_peer_access(
        self,
        previous: RemotePeerTarget,
        server_device_id: str,
        status: PeerStatus,
        grant_id: str | None,
        token: str | None,
        *,
        label: str | None = None,
    ) -> RemotePeerTarget:
        try:
            return self._store.save_peer_access(
                previous,
                server_device_id,
                status,
                grant_id,
                token,
                label=label,
            )
        except PeerNotFoundError as exc:
            raise PeerError(404, "peer_not_found") from exc
        except PeerConflictError as exc:
            raise PeerError(409, "peer_credentials_changed") from exc

    def _prune_drafts(self) -> None:
        now = self._monotonic()
        expired = [draft_id for draft_id, draft in self._drafts.items() if draft.expires_at <= now]
        for draft_id in expired:
            self._drafts.pop(draft_id, None)
            self._client.clear(draft_id)

    def _get_draft(self, target_id: str) -> _PeerDraft | None:
        self._prune_drafts()
        draft = self._drafts.get(target_id)
        if draft is not None:
            return draft
        if target_id.startswith(DRAFT_ID_PREFIX):
            raise PeerError(410, "pairing_expired")
        return None

    def _store_draft(
        self,
        *,
        request: CreatePeerRequest,
        probed_server_device_id: str,
        remote_label: str | None,
        status: PeerStatus,
        existing_peers: list[RemotePeerTarget],
    ) -> _PeerDraft:
        self._prune_drafts()
        while len(self._drafts) >= self._max_drafts:
            oldest_id = next(iter(self._drafts))
            self._drafts.pop(oldest_id, None)
            self._client.clear(oldest_id)

        effective_server_device_id = request.server_device_id or probed_server_device_id
        siblings = (
            [peer for peer in existing_peers if peer.server_device_id == effective_server_device_id]
            if effective_server_device_id
            else []
        )
        inherited_label = resolve_existing_device_label(siblings)
        if request.has_explicit_label:
            draft_label = request.label
        elif inherited_label:
            draft_label = inherited_label
        elif request.mode == "lan" and remote_label:
            draft_label = remote_label
        else:
            draft_label = request.label

        draft_id = f"{DRAFT_ID_PREFIX}{secrets.token_urlsafe(12)}"
        now_iso = datetime.now(UTC).isoformat()
        target = RemotePeerTarget(
            target_id=draft_id,
            label=draft_label,
            mode=request.mode,
            base_url=request.base_url,
            server_device_id=effective_server_device_id,
            grant_id=None,
            grant_token=None,
            status=status,
            created_at=now_iso,
            updated_at=now_iso,
            last_used_at=None,
        )
        draft = _PeerDraft(
            request=request,
            probed_server_device_id=probed_server_device_id,
            remote_label=remote_label,
            target=target,
            expires_at=self._monotonic() + self._draft_ttl_seconds,
        )
        self._drafts[draft_id] = draft
        return draft

    @staticmethod
    def _find_matching_peer(
        peers: list[RemotePeerTarget], request: CreatePeerRequest
    ) -> RemotePeerTarget | None:
        for peer in peers:
            if peer.mode != request.mode or peer.base_url != request.base_url:
                continue
            if peer.server_device_id == request.server_device_id:
                return peer
        return None

    @staticmethod
    def _find_matching_lan_peer(
        peers: list[RemotePeerTarget], *, base_url: str, server_device_id: str
    ) -> RemotePeerTarget | None:
        if server_device_id:
            for peer in peers:
                if (
                    peer.mode == "lan"
                    and peer.base_url == base_url
                    and peer.server_device_id == server_device_id
                ):
                    return peer
            subnet_key = lan_ipv4_subnet_key(base_url)
            if subnet_key is not None:
                for peer in peers:
                    if (
                        peer.mode == "lan"
                        and peer.server_device_id == server_device_id
                        and lan_ipv4_subnet_key(peer.base_url) == subnet_key
                    ):
                        return peer
        for peer in peers:
            if peer.mode == "lan" and peer.base_url == base_url and not peer.server_device_id:
                return peer
        return None

    async def _probe_for_prepare(
        self, target: RemotePeerTarget
    ) -> tuple[PeerStatus, str, str | None]:
        try:
            state, probed_server_device_id, remote_label = await self._client.probe_access(target)
        except (TimeoutError, OSError):
            raise PeerError(503, "peer_offline") from None
        except PeerError as exc:
            if exc.status in {404, 503}:
                raise PeerError(503, "peer_offline") from None
            raise
        if state == "offline":
            raise PeerError(503, "peer_offline")
        return state, probed_server_device_id, remote_label

    async def _reclaim_stale_lan_endpoint(self, saved: RemotePeerTarget) -> None:
        if saved.mode != "lan" or not saved.server_device_id:
            return
        cleared_ids = await asyncio.to_thread(
            self._store.reclaim_stale_lan_base_url,
            saved.base_url,
            owner_server_device_id=saved.server_device_id,
        )
        for cleared_id in cleared_ids:
            self._client.clear(cleared_id)
        self._notify_deleted(cleared_ids)

    async def prepare_target(
        self, request: CreatePeerRequest
    ) -> tuple[AccessState, RemotePeerTargetView]:
        existing_peers = await asyncio.to_thread(self._store.list_peers)
        now_iso = datetime.now(UTC).isoformat()
        blank_target = RemotePeerTarget(
            target_id="",
            label=request.label,
            mode=request.mode,
            base_url=request.base_url,
            server_device_id="" if request.mode == "lan" else request.server_device_id,
            grant_id=None,
            grant_token=None,
            status="unpaired",
            created_at=now_iso,
            updated_at=now_iso,
            last_used_at=None,
        )

        if request.mode == "lan":
            state, probed_server_device_id, remote_label = await self._probe_for_prepare(
                blank_target
            )
            if (
                request.server_device_id
                and probed_server_device_id
                and request.server_device_id != probed_server_device_id
            ):
                logger.warning(
                    "peer_device_changed target_id=%s base_url=%s "
                    "expected_server_device_id=%s actual_server_device_id=%s",
                    "-",
                    request.base_url,
                    request.server_device_id,
                    probed_server_device_id,
                )
                raise PeerError(409, "peer_device_changed")
            effective_server_device_id = request.server_device_id or probed_server_device_id
            existing = self._find_matching_lan_peer(
                existing_peers,
                base_url=request.base_url,
                server_device_id=effective_server_device_id,
            )
            if existing is not None and existing.base_url == request.base_url:
                probe_target = (
                    existing
                    if existing.server_device_id or not effective_server_device_id
                    else replace(existing, server_device_id=effective_server_device_id)
                )
                if existing.grant_token:
                    state, verified_server_id, verified_label = await self._probe_for_prepare(
                        probe_target
                    )
                    probed_server_device_id = verified_server_id or probed_server_device_id
                    remote_label = verified_label or remote_label
            else:
                # Never send an existing grant_token to a different or unverified LAN address.
                probe_target = blank_target
        else:
            existing = self._find_matching_peer(existing_peers, request)
            if existing is not None:
                probe_target = (
                    existing
                    if existing.server_device_id or not request.server_device_id
                    else replace(existing, server_device_id=request.server_device_id)
                )
            else:
                probe_target = blank_target
            state, probed_server_device_id, remote_label = await self._probe_for_prepare(
                probe_target
            )
            if (
                request.server_device_id
                and probed_server_device_id
                and request.server_device_id != probed_server_device_id
            ):
                logger.warning(
                    "peer_device_changed target_id=%s base_url=%s "
                    "expected_server_device_id=%s actual_server_device_id=%s",
                    existing.target_id if existing is not None else "-",
                    request.base_url,
                    request.server_device_id,
                    probed_server_device_id,
                )
                raise PeerError(409, "peer_device_changed")

        same_endpoint = existing is not None and (
            request.mode != "lan" or existing.base_url == request.base_url
        )
        if (
            state == "unpaired"
            and same_endpoint
            and existing is not None
            and (existing.grant_token or existing.status == "revoked")
        ):
            state = "revoked"

        if state == "authorized":
            upserted = await asyncio.to_thread(
                self._store.upsert_peer,
                request,
                probed_server_device_id=probed_server_device_id,
                remote_label=remote_label,
            )
            saved = await asyncio.to_thread(
                self._save_peer_access,
                upserted,
                probed_server_device_id or upserted.server_device_id,
                "authorized",
                upserted.grant_id,
                upserted.grant_token,
            )
            await self._reclaim_stale_lan_endpoint(saved)
            return "authorized", RemotePeerTargetView.from_target(saved)

        if state in ("unpaired", "revoked") and probed_server_device_id:
            identity = await asyncio.to_thread(self._device_identity.get_or_create)
            try:
                grant = await self._client.authenticate_device(
                    probe_target, probed_server_device_id, device_identity=identity
                )
            except PeerError as exc:
                if exc.status == 409:
                    raise
                grant = None
            if grant is not None:
                upserted = await asyncio.to_thread(
                    self._store.upsert_peer,
                    request,
                    probed_server_device_id=grant.server_device_id,
                    remote_label=remote_label,
                )
                saved = await asyncio.to_thread(
                    self._save_peer_access,
                    upserted,
                    grant.server_device_id,
                    "authorized",
                    grant.grant_id,
                    grant.token,
                )
                await self._reclaim_stale_lan_endpoint(saved)
                return "authorized", RemotePeerTargetView.from_target(saved)

        if existing is not None and same_endpoint:
            upserted = await asyncio.to_thread(
                self._store.upsert_peer,
                request,
                probed_server_device_id=probed_server_device_id,
                remote_label=remote_label,
            )
            effective_server_id = probed_server_device_id or upserted.server_device_id
            if (
                state != upserted.status
                or effective_server_id != upserted.server_device_id
                or upserted.grant_token is not None
            ):
                upserted = await asyncio.to_thread(
                    self._save_peer_access,
                    upserted,
                    effective_server_id,
                    state,
                    upserted.grant_id,
                    None,
                )
            return state, RemotePeerTargetView.from_target(upserted)

        draft = self._store_draft(
            request=request,
            probed_server_device_id=probed_server_device_id,
            remote_label=remote_label,
            status=state,
            existing_peers=existing_peers,
        )
        return state, RemotePeerTargetView.from_target(draft.target)

    def rename(self, target_id: str, label: str) -> RemotePeerTargetView:
        if not label.strip():
            raise PeerError(400, "invalid_peer_label")
        try:
            updated = self._store.rename_peer(target_id, label.strip())
        except PeerNotFoundError as exc:
            raise PeerError(404, "peer_not_found") from exc
        return RemotePeerTargetView.from_target(updated)

    async def delete(
        self, target_id: str, *, scope: Literal["endpoint", "device"] = "endpoint"
    ) -> None:
        self._prune_drafts()
        if target_id in self._drafts or target_id.startswith(DRAFT_ID_PREFIX):
            self._drafts.pop(target_id, None)
            self._client.clear(target_id)
            return
        try:
            target = await asyncio.to_thread(self._store.get_peer, target_id)
            cleared_ids = await asyncio.to_thread(self._store.delete_peer_scope, target_id, scope)
        except PeerNotFoundError as exc:
            raise PeerError(404, "peer_not_found") from exc
        for cleared_id in cleared_ids:
            self._client.clear(cleared_id)
        self._notify_deleted(cleared_ids, target.server_device_id)

    def mark_revoked(self, target: RemotePeerTarget) -> RemotePeerTarget:
        return self._save_peer_access(
            target, target.server_device_id, "revoked", target.grant_id, None
        )

    async def check_access(self, target_id: str) -> tuple[AccessState, RemotePeerTargetView]:
        target = await asyncio.to_thread(self.get_target, target_id)
        state, server_device_id, remote_label = await self._client.probe_access(target)
        if state == "unpaired" and (target.grant_token or target.status == "revoked"):
            state = "revoked"
        auto_label: str | None = None
        if state != "offline" and target.mode == "lan" and target.label == target.base_url:
            inherited = (
                resolve_existing_device_label(
                    await asyncio.to_thread(
                        self._store.list_peers_by_server_device, server_device_id
                    ),
                    exclude_target_id=target.target_id,
                )
                if server_device_id
                else None
            )
            candidate_label = inherited or remote_label
            if candidate_label and candidate_label != target.label:
                auto_label = candidate_label
        if state in ("unpaired", "revoked") and server_device_id:
            identity = await asyncio.to_thread(self._device_identity.get_or_create)
            try:
                grant = await self._client.authenticate_device(
                    target, server_device_id, device_identity=identity
                )
            except PeerError as exc:
                if exc.status == 409:
                    raise
                grant = None
            if grant is not None:
                target = await asyncio.to_thread(
                    self._save_peer_access,
                    target,
                    grant.server_device_id,
                    "authorized",
                    grant.grant_id,
                    grant.token,
                    label=auto_label,
                )
                return "authorized", RemotePeerTargetView.from_target(target)
        if state != "offline" and (
            state != target.status
            or server_device_id != target.server_device_id
            or state == "authorized"
            or auto_label is not None
        ):
            target = await asyncio.to_thread(
                self._save_peer_access,
                target,
                server_device_id,
                state,
                target.grant_id,
                target.grant_token if state == "authorized" else None,
                label=auto_label,
            )
        return state, RemotePeerTargetView.from_target(target)

    async def create_pairing(self, target_id: str, device_label: str) -> PeerPairingTicket:
        draft = self._get_draft(target_id)
        if draft is not None:
            identity = await asyncio.to_thread(self._device_identity.get_or_create)
            ticket = await self._client.create_pairing(
                draft.target, device_label, device_identity=identity
            )
            if not draft.target.server_device_id and ticket.serverDeviceId:
                draft.probed_server_device_id = ticket.serverDeviceId
                draft.target = replace(draft.target, server_device_id=ticket.serverDeviceId)
            return ticket

        target = await asyncio.to_thread(self.get_target, target_id)
        identity = await asyncio.to_thread(self._device_identity.get_or_create)
        ticket = await self._client.create_pairing(target, device_label, device_identity=identity)
        if not target.server_device_id:
            await asyncio.to_thread(
                self._save_peer_access,
                target,
                ticket.serverDeviceId,
                target.status,
                target.grant_id,
                target.grant_token,
            )
        return ticket

    async def get_pairing_status(self, target_id: str, request_id: str) -> PeerPairingTicket:
        draft = self._get_draft(target_id)
        target = (
            draft.target
            if draft is not None
            else await asyncio.to_thread(self.get_target, target_id)
        )
        return await self._client.get_pairing_status(target, request_id)

    async def claim_pairing(self, target_id: str, request_id: str) -> RemotePeerTargetView:
        draft = self._get_draft(target_id)
        if draft is not None:
            grant = await self._client.claim_pairing(draft.target, request_id)
            upserted = await asyncio.to_thread(
                self._store.upsert_peer,
                draft.request,
                probed_server_device_id=grant.server_device_id,
                remote_label=draft.remote_label,
            )
            saved = await asyncio.to_thread(
                self._save_peer_access,
                upserted,
                grant.server_device_id,
                "authorized",
                grant.grant_id,
                grant.token,
            )
            await self._reclaim_stale_lan_endpoint(saved)
            self._drafts.pop(target_id, None)
            self._client.clear(target_id)
            return RemotePeerTargetView.from_target(saved)

        target = await asyncio.to_thread(self.get_target, target_id)
        grant = await self._client.claim_pairing(target, request_id)
        saved = await asyncio.to_thread(
            self._save_peer_access,
            target,
            grant.server_device_id,
            "authorized",
            grant.grant_id,
            grant.token,
        )
        await self._reclaim_stale_lan_endpoint(saved)
        return RemotePeerTargetView.from_target(saved)
