from __future__ import annotations

import asyncio
from contextlib import closing
from datetime import UTC, datetime
from pathlib import Path
from unittest.mock import Mock

import httpx2 as httpx
import pytest

from conflua.application.dto.remote_peers import CreatePeerRequest, PeerError
from conflua.application.remote_access.peer_projects import RemotePeerProjectsService
from conflua.application.remote_access.peer_service import RemotePeerService
from conflua.domain.rooms.models import Room
from conflua.infrastructure.remote_access.device_identity import DeviceIdentityStore
from conflua.infrastructure.remote_access.peer_client import RemotePeerClient
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore


def _local_room(
    room_id: str = "r-local", repo_key: str | None = "github.com/preflite/conflua"
) -> Room:
    return Room(
        id=room_id,
        name="Conflua",
        workspace_path="D:/Work/conflua",
        raw_workspace_path=r"D:\Work\conflua",
        description="",
        repository_key=repo_key,
    )


def test_peer_projects_aggregation_priority_caching_revocation_and_delete_invalidation(
    tmp_path: Path,
) -> None:
    async def scenario() -> None:
        now_mono = 100.0
        now_dt = datetime(2026, 12, 17, 0, 52, 0, tzinfo=UTC)
        lan_mode = "ok"
        gate_mode = "ok"
        calls: list[tuple[str, str, str, str | None]] = []

        def upstream(request: httpx.Request) -> httpx.Response:
            calls.append(
                (
                    request.method,
                    str(request.url),
                    request.headers.get("cookie", ""),
                    request.headers.get("x-conflua-device"),
                )
            )
            is_gate = request.url.host == "gate.example"
            mode = gate_mode if is_gate else lan_mode
            if mode == "timeout":
                raise httpx.ReadTimeout("timeout", request=request)
            if mode == "offline":
                raise httpx.ConnectError("offline", request=request)
            if mode == "revoked":
                return httpx.Response(401, json={"code": "grant_revoked"})
            if mode == "other_401":
                return httpx.Response(401, json={"code": "unrelated_error"})
            return httpx.Response(
                200,
                json=[
                    {
                        "id": "r-remote-1",
                        "name": "Conflua",
                        "workspacePath": "/Users/me/conflua",
                        "rawWorkspacePath": "/Users/me/conflua",
                        "repositoryKey": "github.com/preflite/conflua",
                    },
                    {
                        "id": "r-legacy",
                        "name": "Legacy",
                        "workspacePath": "/Users/me/legacy",
                    },
                ],
            )

        with closing(SqliteRemoteAccessStore(tmp_path / "remote.db")) as store:
            identity_store = DeviceIdentityStore(tmp_path / "device.json")
            client = RemotePeerClient(transport=httpx.MockTransport(upstream))
            peers = RemotePeerService(store, client, device_identity=identity_store)
            projects = RemotePeerProjectsService(
                peers,
                client,
                cache_ttl_seconds=15.0,
                monotonic_fn=lambda: now_mono,
                now_fn=lambda: now_dt,
            )

            gate_target = store.upsert_peer(
                CreatePeerRequest("gate", "https://gate.example", "dev-mac", label="MacBook Pro")
            )
            gate_target = store.save_peer_access(
                gate_target, "dev-mac", "authorized", "g-gate", "secret-gate-token"
            )
            lan_target = store.upsert_peer(
                CreatePeerRequest("lan", "http://192.168.1.20:9080", "dev-mac")
            )
            lan_target = store.save_peer_access(
                lan_target, "dev-mac", "authorized", "g-lan", "secret-lan-token"
            )

            # 1) Both LAN and Gate online -> LAN preferred, LAN before Gate in targetIds
            result = await projects.list_projects(
                local_label="DESKTOP-HOME", local_rooms=[_local_room()]
            )
            assert result.localDevice.serverDeviceId == identity_store.get_or_create().device_id
            assert result.localDevice.label == "DESKTOP-HOME"
            assert len(result.localDevice.rooms) == 1
            assert result.localDevice.rooms[0].repositoryKey == "github.com/preflite/conflua"

            assert len(result.peers) == 1
            peer = result.peers[0]
            assert peer.deviceKey == "device:dev-mac"
            assert peer.serverDeviceId == "dev-mac"
            assert peer.label == "MacBook Pro"
            assert peer.liveStatus == "online"
            assert peer.preferredTargetId == lan_target.target_id
            assert peer.targetIds == [lan_target.target_id, gate_target.target_id]
            assert peer.syncedAt == "2026-12-17T00:52:00Z"
            assert [room.id for room in peer.rooms] == ["r-remote-1", "r-legacy"]
            assert peer.rooms[0].repositoryKey == "github.com/preflite/conflua"
            assert peer.rooms[1].repositoryKey is None
            assert peer.rooms[1].rawWorkspacePath == "/Users/me/legacy"

            # Verify exact credential headers/cookies for LAN & Gate
            assert any(
                url == "http://192.168.1.20:9080/api/room"
                and cookie == "conflua_lan_grant=secret-lan-token"
                and device_hdr is None
                for _, url, cookie, device_hdr in calls
            )
            assert any(
                url == "https://gate.example/api/room?device=dev-mac"
                and cookie == "conflua_grant_dev-mac=secret-gate-token"
                and device_hdr == "dev-mac"
                for _, url, cookie, device_hdr in calls
            )

            # 2) Cache hit within TTL avoids upstream requests; rename reflects immediately
            calls.clear()
            now_mono = 110.0
            peers.rename(gate_target.target_id, "MacBook M4")
            cached_result = await projects.list_projects(
                local_label="DESKTOP-HOME", local_rooms=[_local_room()]
            )
            assert calls == []
            assert cached_result.peers[0].label == "MacBook M4"

            # 3) refresh=True bypasses TTL; LAN timeout falls back to Gate(online)
            lan_mode = "timeout"
            gate_mode = "ok"
            now_dt = datetime(2026, 12, 17, 0, 53, 0, tzinfo=UTC)
            refreshed = await projects.list_projects(
                local_label="DESKTOP-HOME", local_rooms=[_local_room()], refresh=True
            )
            assert len(calls) == 2
            assert refreshed.peers[0].liveStatus == "online"
            assert refreshed.peers[0].preferredTargetId == gate_target.target_id
            assert refreshed.peers[0].syncedAt == "2026-12-17T00:53:00Z"

            # 4) Both channels offline -> liveStatus="offline", keeps cached rooms & syncedAt,
            #    prefers LAN(authorized) over Gate(authorized)
            lan_mode = "offline"
            gate_mode = "timeout"
            now_mono = 130.0
            offline_result = await projects.list_projects(
                local_label="DESKTOP-HOME", local_rooms=[_local_room()]
            )
            assert offline_result.peers[0].liveStatus == "offline"
            assert offline_result.peers[0].preferredTargetId == lan_target.target_id
            assert [room.id for room in offline_result.peers[0].rooms] == ["r-remote-1", "r-legacy"]
            assert offline_result.peers[0].syncedAt == "2026-12-17T00:53:00Z"

            # 5) LAN returns 401 grant_revoked while Gate succeeds -> marks LAN revoked, uses Gate
            lan_mode = "revoked"
            gate_mode = "ok"
            revoked_lan_result = await projects.list_projects(
                local_label="DESKTOP-HOME", local_rooms=[_local_room()], refresh=True
            )
            assert revoked_lan_result.peers[0].liveStatus == "online"
            assert revoked_lan_result.peers[0].preferredTargetId == gate_target.target_id
            lan_after = peers.get_target(lan_target.target_id)
            assert lan_after.status == "revoked"
            assert lan_after.grant_token is None

            # 6) Next non-refresh call within TTL hits cache cleanly (post-revocation signature)
            calls.clear()
            now_mono = 135.0
            _ = await projects.list_projects(
                local_label="DESKTOP-HOME", local_rooms=[_local_room()]
            )
            assert calls == []

            # 7) Gate also returns 401 grant_revoked -> all channels unauthorized
            gate_mode = "revoked"
            all_revoked = await projects.list_projects(
                local_label="DESKTOP-HOME", local_rooms=[_local_room()], refresh=True
            )
            assert all_revoked.peers[0].liveStatus == "unauthorized"
            assert all_revoked.peers[0].preferredTargetId == lan_target.target_id
            gate_after = peers.get_target(gate_target.target_id)
            assert gate_after.status == "revoked"
            assert gate_after.grant_token is None

            # 8) Deleting device clears peer_projects cache immediately
            assert "device:dev-mac" in projects.cached_device_keys()
            await peers.delete(gate_target.target_id, scope="device")
            assert "device:dev-mac" not in projects.cached_device_keys()
            after_delete = await projects.list_projects(
                local_label="DESKTOP-HOME", local_rooms=[_local_room()]
            )
            assert after_delete.peers == []

    asyncio.run(scenario())


def test_peer_projects_isolates_offline_device_from_healthy_device_and_handles_no_server_id(
    tmp_path: Path,
) -> None:
    async def scenario() -> None:
        def upstream(request: httpx.Request) -> httpx.Response:
            if request.url.host == "192.168.1.50":
                raise httpx.ConnectError("unreachable", request=request)
            return httpx.Response(
                200,
                json=[
                    {
                        "id": "r-ok",
                        "name": "Conflua",
                        "workspacePath": "/srv/conflua",
                        "rawWorkspacePath": "/srv/conflua",
                        "repositoryKey": "github.com/preflite/conflua",
                    }
                ],
            )

        with closing(SqliteRemoteAccessStore(tmp_path / "remote.db")) as store:
            identity_store = DeviceIdentityStore(tmp_path / "device.json")
            client = RemotePeerClient(transport=httpx.MockTransport(upstream))
            peers = RemotePeerService(store, client, device_identity=identity_store)
            projects = RemotePeerProjectsService(peers, client)

            down = store.upsert_peer(CreatePeerRequest("lan", "http://192.168.1.50:9080"))
            down = store.save_peer_access(down, "dev-down", "authorized", "g1", "tok-down")

            healthy = store.upsert_peer(
                CreatePeerRequest("lan", "http://192.168.1.60:9080", label="Healthy PC")
            )
            healthy = store.save_peer_access(healthy, "", "authorized", "g2", "tok-ok")

            result = await projects.list_projects(local_label="LOCAL", local_rooms=[])
            by_key = {item.deviceKey: item for item in result.peers}
            assert by_key["device:dev-down"].liveStatus == "offline"
            assert by_key["device:dev-down"].rooms == []
            assert by_key["device:dev-down"].syncedAt is None

            assert f"target:{healthy.target_id}" in by_key
            healthy_peer = by_key[f"target:{healthy.target_id}"]
            assert healthy_peer.liveStatus == "online"
            assert healthy_peer.preferredTargetId == healthy.target_id
            assert [room.id for room in healthy_peer.rooms] == ["r-ok"]

            # Same device with two LAN subnets: offline subnet A falls back to online subnet B
            subnet_a = store.upsert_peer(
                CreatePeerRequest("lan", "http://192.168.1.50:9080", "dev-multi", label="Multi NIC")
            )
            subnet_a = store.save_peer_access(subnet_a, "dev-multi", "authorized", "g3", "tok-a")
            subnet_b = store.upsert_peer(
                CreatePeerRequest("lan", "http://10.0.0.60:9080", "dev-multi")
            )
            subnet_b = store.save_peer_access(subnet_b, "dev-multi", "authorized", "g4", "tok-b")
            multi_result = await projects.list_projects(
                local_label="LOCAL", local_rooms=[], refresh=True
            )
            multi_peer = {item.deviceKey: item for item in multi_result.peers}["device:dev-multi"]
            assert multi_peer.liveStatus == "online"
            assert multi_peer.preferredTargetId == subnet_b.target_id
            assert set(multi_peer.targetIds) == {subnet_a.target_id, subnet_b.target_id}
            assert [room.id for room in multi_peer.rooms] == ["r-ok"]

    asyncio.run(scenario())


def test_peer_client_fetch_rooms_rejects_unauthorized_and_non_grant_401() -> None:
    async def scenario() -> None:
        client = RemotePeerClient(
            transport=httpx.MockTransport(
                lambda _req: httpx.Response(401, json={"code": "some_other_401"})
            )
        )
        target = Mock(
            target_id="t1",
            mode="lan",
            base_url="http://192.168.1.2:9080",
            server_device_id="dev-1",
            status="authorized",
            grant_token="secret-token",
        )
        with pytest.raises(PeerError) as exc_info:
            await client.fetch_rooms(target)
        assert exc_info.value.status == 502
        assert exc_info.value.code == "peer_request_rejected"

    asyncio.run(scenario())
