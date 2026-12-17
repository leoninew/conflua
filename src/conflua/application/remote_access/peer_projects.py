from __future__ import annotations

import asyncio
import threading
import time
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from datetime import UTC, datetime
from typing import Literal, Protocol

from conflua.application.dto.remote_peers import (
    LocalDeviceProjectsView,
    PeerDeviceProjectsView,
    PeerError,
    PeerLiveStatus,
    PeerProjectRoomView,
    PeerProjectsResponse,
    RemotePeerTarget,
    resolve_existing_device_label,
)
from conflua.application.remote_access.device_crypto import format_rfc3339_utc
from conflua.domain.rooms.models import Room

DEFAULT_PEER_PROJECTS_CACHE_TTL_SECONDS = 15.0

type _TargetSignature = tuple[tuple[str, str, str, str, bool], ...]
type _ProbeOutcome = Literal["ok", "revoked", "offline"]


class PeerRoomsClient(Protocol):
    async def fetch_rooms(
        self, target: RemotePeerTarget, *, timeout_seconds: float | None = None
    ) -> list[PeerProjectRoomView]: ...


class PeerProjectsPeerService(Protocol):
    def list_raw_targets(self) -> list[RemotePeerTarget]: ...
    def local_server_device_id(self) -> str: ...
    def mark_revoked(self, target: RemotePeerTarget) -> RemotePeerTarget: ...
    def add_delete_listener(self, listener: Callable[[Sequence[str], str], None]) -> None: ...


@dataclass(frozen=True)
class _PeerDeviceCacheEntry:
    rooms: tuple[PeerProjectRoomView, ...]
    synced_at: str | None
    live_status: PeerLiveStatus
    preferred_target_id: str
    fetched_monotonic: float
    targets_signature: _TargetSignature
    target_ids: frozenset[str]


def peer_device_key(target: RemotePeerTarget) -> str:
    if target.server_device_id:
        return f"device:{target.server_device_id}"
    return f"target:{target.target_id}"


def _targets_signature(
    targets: Sequence[RemotePeerTarget], *, revoked_target_ids: frozenset[str] = frozenset()
) -> _TargetSignature:
    return tuple(
        (
            target.target_id,
            target.mode,
            target.base_url,
            "revoked" if target.target_id in revoked_target_ids else target.status,
            False if target.target_id in revoked_target_ids else bool(target.grant_token),
        )
        for target in targets
    )


def _room_to_view(room: Room) -> PeerProjectRoomView:
    return PeerProjectRoomView(
        id=room.id,
        name=room.name,
        workspacePath=room.workspace_path,
        rawWorkspacePath=room.raw_workspace_path,
        repositoryKey=room.repository_key,
    )


class RemotePeerProjectsService:
    """Aggregate local and remote peer project summaries with per-device TTL caching."""

    def __init__(
        self,
        peers: PeerProjectsPeerService,
        client: PeerRoomsClient,
        *,
        cache_ttl_seconds: float = DEFAULT_PEER_PROJECTS_CACHE_TTL_SECONDS,
        monotonic_fn: Callable[[], float] = time.monotonic,
        now_fn: Callable[[], datetime] = lambda: datetime.now(UTC),
    ) -> None:
        self._peers = peers
        self._client = client
        self._cache_ttl_seconds = max(0.0, cache_ttl_seconds)
        self._monotonic = monotonic_fn
        self._now = now_fn
        self._lock = threading.Lock()
        self._cache: dict[str, _PeerDeviceCacheEntry] = {}
        self._invalidation_version = 0
        self._peers.add_delete_listener(self.invalidate)

    def clear(self) -> None:
        with self._lock:
            self._cache.clear()
            self._invalidation_version += 1

    def invalidate(self, cleared_target_ids: Sequence[str], server_device_id: str = "") -> None:
        cleared_set = set(cleared_target_ids)
        with self._lock:
            self._invalidation_version += 1
            if server_device_id:
                self._cache.pop(f"device:{server_device_id}", None)
            for target_id in cleared_set:
                self._cache.pop(f"target:{target_id}", None)
            if cleared_set:
                stale_keys = [
                    key for key, entry in self._cache.items() if entry.target_ids & cleared_set
                ]
                for key in stale_keys:
                    self._cache.pop(key, None)

    def cached_device_keys(self) -> frozenset[str]:
        with self._lock:
            return frozenset(self._cache)

    async def _revoke_target(self, target: RemotePeerTarget) -> None:
        try:
            await asyncio.to_thread(self._peers.mark_revoked, target)
        except PeerError as exc:
            if exc.code not in {"peer_not_found", "peer_credentials_changed"}:
                raise

    async def _probe_target(
        self, target: RemotePeerTarget
    ) -> tuple[RemotePeerTarget, _ProbeOutcome, list[PeerProjectRoomView] | None]:
        try:
            rooms = await self._client.fetch_rooms(target)
        except PeerError as exc:
            if exc.status == 401 and exc.code in {"grant_missing", "grant_revoked"}:
                return target, "revoked", None
            return target, "offline", None
        except Exception:
            return target, "offline", None
        return target, "ok", rooms

    async def _resolve_device(
        self,
        device_key: str,
        targets: list[RemotePeerTarget],
        *,
        refresh: bool,
    ) -> PeerDeviceProjectsView:
        sorted_targets = sorted(targets, key=lambda item: 0 if item.mode == "lan" else 1)
        target_ids = [item.target_id for item in sorted_targets]
        server_device_id = sorted_targets[0].server_device_id
        label = resolve_existing_device_label(sorted_targets) or sorted_targets[0].label
        signature = _targets_signature(sorted_targets)
        now_mono = self._monotonic()

        with self._lock:
            cached = self._cache.get(device_key)
            version_at_start = self._invalidation_version

        if (
            not refresh
            and cached is not None
            and (now_mono - cached.fetched_monotonic) < self._cache_ttl_seconds
            and cached.targets_signature == signature
            and cached.preferred_target_id in target_ids
        ):
            return PeerDeviceProjectsView(
                deviceKey=device_key,
                serverDeviceId=server_device_id,
                label=label,
                liveStatus=cached.live_status,
                preferredTargetId=cached.preferred_target_id,
                targetIds=target_ids,
                rooms=list(cached.rooms),
                syncedAt=cached.synced_at,
            )

        authorized_targets = [
            target
            for target in sorted_targets
            if target.status == "authorized" and target.grant_token
        ]
        probe_results = (
            await asyncio.gather(*(self._probe_target(target) for target in authorized_targets))
            if authorized_targets
            else []
        )

        outcomes: dict[str, _ProbeOutcome] = {}
        rooms_by_target: dict[str, list[PeerProjectRoomView]] = {}
        revoked_targets: list[RemotePeerTarget] = []
        for target, outcome, rooms in probe_results:
            outcomes[target.target_id] = outcome
            if outcome == "ok" and rooms is not None:
                rooms_by_target[target.target_id] = rooms
            elif outcome == "revoked":
                revoked_targets.append(target)

        if revoked_targets:
            await asyncio.gather(*(self._revoke_target(target) for target in revoked_targets))

        online_targets = [
            target for target in sorted_targets if outcomes.get(target.target_id) == "ok"
        ]
        offline_targets = [
            target for target in sorted_targets if outcomes.get(target.target_id) == "offline"
        ]

        if online_targets:
            chosen = online_targets[0]
            live_status: PeerLiveStatus = "online"
            preferred_target_id = chosen.target_id
            resolved_rooms = rooms_by_target[chosen.target_id]
            synced_at: str | None = format_rfc3339_utc(self._now())
        elif offline_targets:
            chosen = offline_targets[0]
            live_status = "offline"
            preferred_target_id = chosen.target_id
            resolved_rooms = list(cached.rooms) if cached is not None else []
            synced_at = cached.synced_at if cached is not None else None
        else:
            live_status = "unauthorized"
            preferred_target_id = sorted_targets[0].target_id
            resolved_rooms = list(cached.rooms) if cached is not None else []
            synced_at = cached.synced_at if cached is not None else None

        revoked_ids = frozenset(target.target_id for target in revoked_targets)
        next_entry = _PeerDeviceCacheEntry(
            rooms=tuple(resolved_rooms),
            synced_at=synced_at,
            live_status=live_status,
            preferred_target_id=preferred_target_id,
            fetched_monotonic=self._monotonic(),
            targets_signature=_targets_signature(sorted_targets, revoked_target_ids=revoked_ids),
            target_ids=frozenset(target_ids),
        )
        with self._lock:
            if self._invalidation_version == version_at_start:
                self._cache[device_key] = next_entry

        return PeerDeviceProjectsView(
            deviceKey=device_key,
            serverDeviceId=server_device_id,
            label=label,
            liveStatus=live_status,
            preferredTargetId=preferred_target_id,
            targetIds=target_ids,
            rooms=resolved_rooms,
            syncedAt=synced_at,
        )

    async def list_projects(
        self,
        *,
        local_label: str,
        local_rooms: Sequence[Room],
        refresh: bool = False,
    ) -> PeerProjectsResponse:
        local_server_device_id, raw_targets = await asyncio.gather(
            asyncio.to_thread(self._peers.local_server_device_id),
            asyncio.to_thread(self._peers.list_raw_targets),
        )

        grouped: dict[str, list[RemotePeerTarget]] = {}
        for target in raw_targets:
            grouped.setdefault(peer_device_key(target), []).append(target)

        active_keys = set(grouped)
        with self._lock:
            stale_keys = [key for key in self._cache if key not in active_keys]
            for key in stale_keys:
                self._cache.pop(key, None)

        peers = (
            list(
                await asyncio.gather(
                    *(
                        self._resolve_device(device_key, targets, refresh=refresh)
                        for device_key, targets in grouped.items()
                    )
                )
            )
            if grouped
            else []
        )

        local_device = LocalDeviceProjectsView(
            serverDeviceId=local_server_device_id,
            label=local_label,
            rooms=[_room_to_view(room) for room in local_rooms],
        )
        return PeerProjectsResponse(localDevice=local_device, peers=peers)
