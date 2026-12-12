import asyncio
from contextlib import closing
from dataclasses import asdict
from ipaddress import IPv6Address
from pathlib import Path
from unittest.mock import Mock
from urllib.parse import urlsplit

import httpx2 as httpx
import pytest

from conflua.application.dto.remote_peers import CreatePeerRequest, PeerError, RemotePeerTargetView
from conflua.application.remote_access.peer_service import RemotePeerService
from conflua.infrastructure.remote_access.device_identity import DeviceIdentityStore
from conflua.infrastructure.remote_access.peer_client import RemotePeerClient
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore


@pytest.mark.parametrize(
    "host",
    [
        "10.0.0.0",
        "172.16.0.0",
        "172.31.255.255",
        "192.168.0.0",
        "127.1.2.3",
        "[::1]",
        "[fc00::1]",
        "[fdff::1]",
        "[febf::1]",
        "localhost",
        "pc.local",
    ],
)
def test_private_origins(host: str) -> None:
    for scheme, port in [("http", 80), ("https", 443)]:
        origin = f"{scheme}://{host}"
        assert CreatePeerRequest("lan", f"{origin}:{port}/").base_url == origin


@pytest.mark.parametrize("host", ["::ffff:c0a8:101", "::ffff:7f00:1"])
def test_mapped_lan_origin_preserves_address(host: str) -> None:
    origin = CreatePeerRequest("lan", f"http://[{host}]").base_url
    parsed = urlsplit(origin)
    assert parsed.scheme == "http" and parsed.hostname
    assert IPv6Address(parsed.hostname) == IPv6Address(host)


@pytest.mark.parametrize(
    "authority",
    [
        "8.8.8.8",
        "172.15.255.255",
        "172.32.0.0",
        "0.0.0.0",
        "169.254.3.1",
        "[fec0::1]",
        "[::ffff:8.8.8.8]",
        "[::ffff:808:808]",
        "[fe80::1%eth0]",
        "[::1]suffix.local",
        "public.example",
        "x.local.evil",
        "user@pc.local",
        "pc.local?",
        "pc.local#",
        "pc.local/api",
        "pc.local:0",
        "pc.local:99999",
        "127.1",
        "0177.0.0.1",
        "pc.local\\evil.local",
        "x..local",
        "pc.local:",
    ],
)
def test_invalid_lan_origin(authority: str) -> None:
    for scheme in ["http", "https"]:
        with pytest.raises(PeerError):
            CreatePeerRequest("lan", f"{scheme}://{authority}")


def test_gate_requires_https_and_routable_server_device_id() -> None:
    for url, instance in [
        ("http://pc.local", "peer-B"),
        ("https://gate.example", ""),
        ("https://gate.example", "bad/id"),
    ]:
        with pytest.raises(PeerError):
            CreatePeerRequest("gate", url, instance)
    assert (
        CreatePeerRequest("gate", "https://GATE.example:443/", "peer-B").base_url
        == "https://gate.example"
    )
    assert CreatePeerRequest("gate", "https://gate.example", "peer-B").label == "peer-B"
    assert (
        CreatePeerRequest("gate", "https://gate.example", "peer-B", "  Work PC  ").label
        == "Work PC"
    )


def test_restart_secret_boundary_and_stale_revocation(tmp_path: Path) -> None:
    path = tmp_path / "remote_access.db"
    with closing(SqliteRemoteAccessStore(path)) as store:
        target = store.create_peer(CreatePeerRequest("lan", "http://pc.local"))
        first = store.save_peer_access(target, "peer-B", "authorized", "grant1", "token-first")
        store.save_peer_access(first, "peer-B", "authorized", "grant2", "token-second")
    with closing(SqliteRemoteAccessStore(path)) as store:
        service = RemotePeerService(
            store, RemotePeerClient(), DeviceIdentityStore(tmp_path / "device.json")
        )
        saved = service.get_target(first.target_id)
        assert saved.grant_token == "token-second" and saved.last_used_at
        assert saved.grant_token not in repr(saved)
        view = asdict(RemotePeerTargetView.from_target(saved))
        assert set(view) == {
            "targetId",
            "label",
            "mode",
            "baseUrl",
            "serverDeviceId",
            "grantId",
            "hasGrant",
            "status",
            "createdAt",
            "updatedAt",
            "lastUsedAt",
        }
        assert view["hasGrant"] is True and saved.grant_token not in str(view)
        with pytest.raises(PeerError, match="peer_credentials_changed"):
            service.mark_revoked(first)
        assert service.mark_revoked(saved).grant_token is None


def test_device_aggregation_probe_dedup_rename_and_scope_delete(tmp_path: Path) -> None:
    assert CreatePeerRequest("lan", "http://pc.local").has_explicit_label is False
    assert CreatePeerRequest("lan", "http://pc.local", label="  My PC  ").has_explicit_label is True

    upstream_online = True
    lan_host_label = "Host-B"

    def transport_handler(request: httpx.Request) -> httpx.Response:
        if not upstream_online:
            raise httpx.ConnectError("offline", request=request)
        if request.url.path == "/lan/access":
            return httpx.Response(
                200,
                json={"state": "unpaired", "serverDeviceId": "inst-pc-1", "label": lan_host_label},
            )
        if request.url.path == "/lan/auth/challenge":
            return httpx.Response(401, json={"code": "device_not_trusted"})
        pytest.fail(f"Unexpected path: {request.url.path}")

    async def scenario() -> None:
        nonlocal upstream_online, lan_host_label
        with closing(SqliteRemoteAccessStore(tmp_path / "remote_access.db")) as store:
            client = RemotePeerClient(transport=httpx.MockTransport(transport_handler))
            clear_spy = Mock(wraps=client.clear)
            client.clear = clear_spy  # type: ignore[method-assign]
            service = RemotePeerService(
                store, client, DeviceIdentityStore(tmp_path / "device.json")
            )

            # 1) Offline LAN target saves without blocking, with serverDeviceId == ""
            upstream_online = False
            offline_lan = await service.create_target(
                CreatePeerRequest("lan", "http://192.168.1.10:9080")
            )
            assert offline_lan.serverDeviceId == ""
            assert offline_lan.status == "unpaired"
            assert offline_lan.label == "http://192.168.1.10:9080"

            # 2) Gate channel added for same PC with custom name
            gate_ep = await service.create_target(
                CreatePeerRequest("gate", "https://gate.example", "inst-pc-1", "Studio PC")
            )
            assert gate_ep.label == "Studio PC"

            # 3) Idempotent Gate creation reuses same targetId; explicit label updates it
            gate_dup = await service.create_target(
                CreatePeerRequest("gate", "https://gate.example", "inst-pc-1")
            )
            assert gate_dup.targetId == gate_ep.targetId
            assert gate_dup.label == "Studio PC"

            # 4) Offline LAN comes online during check_access:
            # inherits existing device name ("Studio PC") over remote_label ("Host-B")
            upstream_online = True
            state, checked_lan = await service.check_access(offline_lan.targetId)
            assert state == "unpaired"
            assert checked_lan.serverDeviceId == "inst-pc-1"
            assert checked_lan.label == "Studio PC"

            # 5) Second LAN URL for same PC added without label while online
            # inherits existing "Studio PC"
            lan_second = await service.create_target(
                CreatePeerRequest("lan", "http://studio.local:9080")
            )
            assert lan_second.targetId != checked_lan.targetId
            assert lan_second.serverDeviceId == "inst-pc-1"
            assert lan_second.label == "Studio PC"

            # 6) Explicit label on idempotent re-add syncs all channels of same server_device_id
            lan_readd = await service.create_target(
                CreatePeerRequest("lan", "http://studio.local:9080", label="Renamed Studio")
            )
            assert lan_readd.targetId == lan_second.targetId
            assert all(t.label == "Renamed Studio" for t in service.list_targets())

            # 7) PATCH rename atomically updates all channels sharing server_device_id
            renamed = service.rename(gate_ep.targetId, "Main Workstation")
            assert renamed.label == "Main Workstation"
            assert all(t.label == "Main Workstation" for t in service.list_targets())

            # 8) scope=endpoint removes only one channel
            await service.delete(lan_second.targetId, scope="endpoint")
            clear_spy.assert_called_once_with(lan_second.targetId)
            remaining = service.list_targets()
            assert {t.targetId for t in remaining} == {offline_lan.targetId, gate_ep.targetId}

            # 9) scope=device removes all remaining channels of inst-pc-1 and clears sessions
            clear_spy.reset_mock()
            await service.delete(gate_ep.targetId, scope="device")
            assert service.list_targets() == []
            assert {call.args[0] for call in clear_spy.call_args_list} == {
                offline_lan.targetId,
                gate_ep.targetId,
            }

            # 10) Brand new PC LAN channel with no sibling adopts probed remote_label
            lan_host_label = "Render-Node"
            standalone = await service.create_target(
                CreatePeerRequest("lan", "http://10.0.0.5:9080")
            )
            assert standalone.serverDeviceId == "inst-pc-1"
            assert standalone.label == "Render-Node"
            await service.delete(standalone.targetId, scope="device")
            assert service.list_targets() == []

    asyncio.run(scenario())


def test_check_access_propagates_409_peer_device_changed_during_silent_auth(
    tmp_path: Path,
) -> None:
    def transport_handler(request: httpx.Request) -> httpx.Response:
        if request.url.path == "/lan/access":
            return httpx.Response(200, json={"state": "unpaired", "serverDeviceId": "inst-pc-1"})
        if request.url.path == "/lan/auth/challenge":
            return httpx.Response(
                200,
                json={
                    "challengeId": "chl_1",
                    "nonce": "nonce_1234",
                    "serverDeviceId": "inst-pc-other",
                    "expiresAt": "2026-12-12T12:00:30Z",
                },
            )
        pytest.fail(f"Unexpected path: {request.url.path}")

    async def scenario() -> None:
        with closing(SqliteRemoteAccessStore(tmp_path / "remote_access.db")) as store:
            client = RemotePeerClient(transport=httpx.MockTransport(transport_handler))
            service = RemotePeerService(
                store, client, DeviceIdentityStore(tmp_path / "device.json")
            )
            target = await service.create_target(
                CreatePeerRequest("lan", "http://192.168.1.10:9080", "inst-pc-1")
            )
            with pytest.raises(PeerError) as exc_info:
                await service.check_access(target.targetId)
            assert exc_info.value.status == 409
            assert exc_info.value.code == "peer_device_changed"

    asyncio.run(scenario())
