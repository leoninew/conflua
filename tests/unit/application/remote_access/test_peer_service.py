import asyncio
from contextlib import closing
from dataclasses import asdict
from datetime import UTC, datetime, timedelta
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


def test_prepare_draft_pairing_dedup_rename_and_scope_delete(tmp_path: Path) -> None:
    assert CreatePeerRequest("lan", "http://pc.local").has_explicit_label is False
    assert CreatePeerRequest("lan", "http://pc.local", label="  My PC  ").has_explicit_label is True

    upstream_online = True
    lan_host_label = "Host-B"
    expires = (datetime.now(UTC) + timedelta(minutes=2)).isoformat()
    req_seq = 0
    claim_should_fail = False

    def transport_handler(request: httpx.Request) -> httpx.Response:
        nonlocal req_seq
        if not upstream_online:
            raise httpx.ConnectError("offline", request=request)
        if request.url.path == "/lan/access":
            state = "authorized" if "authorization" in request.headers else "unpaired"
            return httpx.Response(
                200,
                json={"state": state, "serverDeviceId": "inst-pc-1", "label": lan_host_label},
            )
        if request.url.path == "/gate/access":
            state = "authorized" if "cookie" in request.headers else "unpaired"
            return httpx.Response(
                200,
                json={"state": state, "serverDeviceId": "inst-pc-1"},
            )
        if request.url.path in ("/lan/auth/challenge", "/gate/auth/challenge"):
            return httpx.Response(401, json={"code": "device_not_trusted"})
        if request.url.path in ("/lan/pairing", "/gate/pairing"):
            req_seq += 1
            headers = (
                {"Set-Cookie": f"conflua_claim=claim-{req_seq}; Path=/; Secure"}
                if request.url.path.startswith("/gate/")
                else {}
            )
            return httpx.Response(
                201,
                headers=headers,
                json={
                    "requestId": f"req-{req_seq}",
                    "confirmCode": "123456",
                    "status": "pending",
                    "serverDeviceId": "inst-pc-1",
                    "expiresAt": expires,
                },
            )
        if "/pairing/" in request.url.path and not request.url.path.endswith("/claim"):
            rid = request.url.path.split("/")[-1]
            return httpx.Response(
                200,
                json={
                    "requestId": rid,
                    "confirmCode": "123456",
                    "status": "approved",
                    "serverDeviceId": "inst-pc-1",
                    "expiresAt": expires,
                },
            )
        if request.url.path.endswith("/claim"):
            if claim_should_fail:
                return httpx.Response(410, json={"code": "pairing_expired"})
            if request.url.path.startswith("/gate/"):
                return httpx.Response(
                    200,
                    headers={
                        "Set-Cookie": "conflua_grant_inst-pc-1=tok-gate; Path=/; HttpOnly; Secure"
                    },
                    json={
                        "status": "claimed",
                        "serverDeviceId": "inst-pc-1",
                        "grantId": f"grant-{req_seq}",
                    },
                )
            return httpx.Response(
                200,
                json={
                    "status": "claimed",
                    "serverDeviceId": "inst-pc-1",
                    "grantId": f"grant-{req_seq}",
                    "grantToken": f"tok-lan-{req_seq}",
                },
            )
        pytest.fail(f"Unexpected path: {request.url.path}")

    async def scenario() -> None:
        nonlocal upstream_online, lan_host_label, claim_should_fail
        with closing(SqliteRemoteAccessStore(tmp_path / "remote_access.db")) as store:
            client = RemotePeerClient(transport=httpx.MockTransport(transport_handler))
            clear_spy = Mock(wraps=client.clear)
            client.clear = clear_spy  # type: ignore[method-assign]
            service = RemotePeerService(
                store, client, DeviceIdentityStore(tmp_path / "device.json")
            )

            # 1) Offline LAN target is rejected with 503 peer_offline and ZERO SQLite rows
            upstream_online = False
            with pytest.raises(PeerError) as offline_err:
                await service.prepare_target(CreatePeerRequest("lan", "http://192.168.1.10:9080"))
            assert offline_err.value.status == 503
            assert offline_err.value.code == "peer_offline"
            assert service.list_targets() == []

            # 2) Online Gate target prepares draft (not persisted until claim)
            upstream_online = True
            gate_state, gate_draft = await service.prepare_target(
                CreatePeerRequest("gate", "https://gate.example", "inst-pc-1", "Studio PC")
            )
            assert gate_state == "unpaired"
            assert gate_draft.targetId.startswith("draft-")
            assert gate_draft.label == "Studio PC"
            assert service.list_targets() == []

            # Failed claim must NOT persist draft to SQLite
            t_fail = await service.create_pairing(gate_draft.targetId, "PC-A")
            assert service.list_targets() == []
            claim_should_fail = True
            with pytest.raises(PeerError):
                await service.claim_pairing(gate_draft.targetId, t_fail.requestId)
            assert service.list_targets() == []
            claim_should_fail = False

            # Successful claim persists Gate target with real ID and explicit label
            t_gate = await service.create_pairing(gate_draft.targetId, "PC-A")
            assert (
                await service.get_pairing_status(gate_draft.targetId, t_gate.requestId)
            ).status == "approved"
            gate_ep = await service.claim_pairing(gate_draft.targetId, t_gate.requestId)
            assert not gate_ep.targetId.startswith("draft-")
            assert gate_ep.label == "Studio PC"
            assert gate_ep.status == "authorized"
            assert len(service.list_targets()) == 1

            # 3) Re-preparing already authorized Gate endpoint returns existing targetId
            dup_state, gate_dup = await service.prepare_target(
                CreatePeerRequest("gate", "https://gate.example", "inst-pc-1")
            )
            assert dup_state == "authorized"
            assert gate_dup.targetId == gate_ep.targetId
            assert gate_dup.label == "Studio PC"

            # 4) LAN target for same PC inherits existing "Studio PC" over remote_label ("Host-B")
            lan_state, lan_draft = await service.prepare_target(
                CreatePeerRequest("lan", "http://192.168.1.10:9080")
            )
            assert lan_state == "unpaired"
            assert lan_draft.targetId.startswith("draft-")
            assert lan_draft.label == "Studio PC"
            t_lan1 = await service.create_pairing(lan_draft.targetId, "PC-A")
            lan_first = await service.claim_pairing(lan_draft.targetId, t_lan1.requestId)
            assert lan_first.serverDeviceId == "inst-pc-1"
            assert lan_first.label == "Studio PC"

            # 5) Second LAN URL inherits "Studio PC"; explicit label on re-prepare syncs channels
            _, lan2_draft = await service.prepare_target(
                CreatePeerRequest("lan", "http://studio.local:9080")
            )
            t_lan2 = await service.create_pairing(lan2_draft.targetId, "PC-A")
            lan_second = await service.claim_pairing(lan2_draft.targetId, t_lan2.requestId)
            assert lan_second.targetId != lan_first.targetId
            assert lan_second.label == "Studio PC"

            readd_state, lan_readd = await service.prepare_target(
                CreatePeerRequest("lan", "http://studio.local:9080", label="Renamed Studio")
            )
            assert readd_state == "authorized"
            assert lan_readd.targetId == lan_second.targetId
            assert all(t.label == "Renamed Studio" for t in service.list_targets())

            # 6) PATCH rename atomically updates all channels sharing server_device_id
            renamed = service.rename(gate_ep.targetId, "Main Workstation")
            assert renamed.label == "Main Workstation"
            assert all(t.label == "Main Workstation" for t in service.list_targets())

            # 7) scope=endpoint removes only one channel
            clear_spy.reset_mock()
            await service.delete(lan_second.targetId, scope="endpoint")
            clear_spy.assert_called_once_with(lan_second.targetId)
            remaining = service.list_targets()
            assert {t.targetId for t in remaining} == {lan_first.targetId, gate_ep.targetId}

            # 8) scope=device removes all remaining channels of inst-pc-1 and clears sessions
            clear_spy.reset_mock()
            await service.delete(gate_ep.targetId, scope="device")
            assert service.list_targets() == []
            assert {call.args[0] for call in clear_spy.call_args_list} == {
                lan_first.targetId,
                gate_ep.targetId,
            }

            # 9) New PC LAN channel with no sibling adopts probed remote_label on draft & claim
            lan_host_label = "Render-Node"
            _, standalone_draft = await service.prepare_target(
                CreatePeerRequest("lan", "http://10.0.0.5:9080")
            )
            assert standalone_draft.label == "Render-Node"
            assert service.list_targets() == []
            t_standalone = await service.create_pairing(standalone_draft.targetId, "PC-A")
            standalone = await service.claim_pairing(
                standalone_draft.targetId, t_standalone.requestId
            )
            assert standalone.serverDeviceId == "inst-pc-1"
            assert standalone.label == "Render-Node"
            await service.delete(standalone.targetId, scope="device")
            assert service.list_targets() == []

    asyncio.run(scenario())


def test_prepare_draft_ttl_capacity_cancel_and_revoked_existing_peer(tmp_path: Path) -> None:
    now_monotonic = 100.0
    access_state = "unpaired"
    expires = (datetime.now(UTC) + timedelta(minutes=2)).isoformat()

    def transport_handler(request: httpx.Request) -> httpx.Response:
        if request.url.path == "/lan/access":
            return httpx.Response(
                200,
                json={"state": access_state, "serverDeviceId": "inst-pc-2", "label": "Node-2"},
            )
        if request.url.path == "/lan/auth/challenge":
            return httpx.Response(401, json={"code": "device_not_trusted"})
        if request.url.path == "/lan/pairing":
            return httpx.Response(
                201,
                json={
                    "requestId": "req-1",
                    "confirmCode": "654321",
                    "status": "pending",
                    "serverDeviceId": "inst-pc-2",
                    "expiresAt": expires,
                },
            )
        pytest.fail(f"Unexpected path: {request.url.path}")

    async def scenario() -> None:
        nonlocal now_monotonic, access_state
        with closing(SqliteRemoteAccessStore(tmp_path / "remote_access.db")) as store:
            client = RemotePeerClient(transport=httpx.MockTransport(transport_handler))
            clear_spy = Mock(wraps=client.clear)
            client.clear = clear_spy  # type: ignore[method-assign]
            service = RemotePeerService(
                store,
                client,
                DeviceIdentityStore(tmp_path / "device.json"),
                draft_ttl_seconds=60.0,
                max_drafts=2,
                monotonic_fn=lambda: now_monotonic,
            )

            # 1) Draft cancel releases memory and calls client.clear without touching SQLite
            _, d1 = await service.prepare_target(CreatePeerRequest("lan", "http://10.0.0.1:9080"))
            assert d1.targetId.startswith("draft-")
            await service.delete(d1.targetId)
            clear_spy.assert_called_with(d1.targetId)
            assert service.list_targets() == []
            with pytest.raises(PeerError) as err:
                await service.create_pairing(d1.targetId, "PC-A")
            assert err.value.status == 410 and err.value.code == "pairing_expired"

            # 2) Capacity bound evicts oldest draft cleanly
            _, da = await service.prepare_target(CreatePeerRequest("lan", "http://10.0.0.2:9080"))
            _, db = await service.prepare_target(CreatePeerRequest("lan", "http://10.0.0.3:9080"))
            _, dc = await service.prepare_target(CreatePeerRequest("lan", "http://10.0.0.4:9080"))
            with pytest.raises(PeerError) as evicted_err:
                await service.get_pairing_status(da.targetId, "req-1")
            assert evicted_err.value.status == 410 and evicted_err.value.code == "pairing_expired"
            # Newer drafts remain active before TTL
            ticket_b = await service.create_pairing(db.targetId, "PC-A")
            assert ticket_b.requestId == "req-1"

            # 3) Advancing clock past TTL expires remaining drafts with 410 pairing_expired
            now_monotonic += 61.0
            for expired_id in (db.targetId, dc.targetId):
                with pytest.raises(PeerError) as ttl_err:
                    await service.claim_pairing(expired_id, "req-1")
                assert ttl_err.value.status == 410 and ttl_err.value.code == "pairing_expired"
            assert service.list_targets() == []

            # 4) Revoked persisted peer re-prepares with existing targetId (not a draft)
            persisted = store.create_peer(CreatePeerRequest("lan", "http://10.0.0.9:9080"))
            persisted = store.save_peer_access(
                persisted, "inst-pc-2", "authorized", "g-old", "tok-old"
            )
            access_state = "unpaired"
            rev_state, rev_view = await service.prepare_target(
                CreatePeerRequest("lan", "http://10.0.0.9:9080")
            )
            assert rev_state == "revoked"
            assert rev_view.targetId == persisted.target_id
            assert rev_view.status == "revoked" and rev_view.hasGrant is False

    asyncio.run(scenario())


def test_prepare_and_check_access_propagate_409_peer_device_changed(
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
            # prepare_target must propagate 409 and write NOTHING to SQLite
            with pytest.raises(PeerError) as prep_exc:
                await service.prepare_target(
                    CreatePeerRequest("lan", "http://192.168.1.10:9080", "inst-pc-1")
                )
            assert prep_exc.value.status == 409
            assert prep_exc.value.code == "peer_device_changed"
            assert service.list_targets() == []

            # Existing persisted peer check_access also propagates 409
            persisted = store.create_peer(
                CreatePeerRequest("lan", "http://192.168.1.10:9080", "inst-pc-1")
            )
            with pytest.raises(PeerError) as check_exc:
                await service.check_access(persisted.target_id)
            assert check_exc.value.status == 409
            assert check_exc.value.code == "peer_device_changed"

    asyncio.run(scenario())
