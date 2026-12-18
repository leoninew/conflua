import asyncio
import logging
from contextlib import closing
from dataclasses import asdict
from datetime import UTC, datetime, timedelta
from ipaddress import IPv6Address
from pathlib import Path
from unittest.mock import Mock
from urllib.parse import urlsplit

import httpx2 as httpx
import pytest

from conflua.application.dto.remote_peers import (
    CreatePeerRequest,
    PeerError,
    RemotePeerTargetView,
    lan_ipv4_subnet_key,
)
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
        target = store.upsert_peer(CreatePeerRequest("lan", "http://pc.local"))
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

            # 5) Second LAN URL for same PC adds a distinct endpoint and keeps lan_first intact
            prep2_state, lan2_draft = await service.prepare_target(
                CreatePeerRequest("lan", "http://studio.local:9080")
            )
            assert prep2_state == "unpaired"
            assert lan2_draft.targetId.startswith("draft-")
            assert lan2_draft.label == "Studio PC"
            assert service.get_target(lan_first.targetId).base_url == "http://192.168.1.10:9080"
            t_lan2 = await service.create_pairing(lan2_draft.targetId, "PC-A")
            lan_second = await service.claim_pairing(lan2_draft.targetId, t_lan2.requestId)
            assert lan_second.targetId != lan_first.targetId
            assert lan_second.baseUrl == "http://studio.local:9080"
            assert lan_second.label == "Studio PC"
            assert service.get_target(lan_first.targetId).base_url == "http://192.168.1.10:9080"

            readd_labeled_state, lan_readd = await service.prepare_target(
                CreatePeerRequest("lan", "http://studio.local:9080", label="Renamed Studio")
            )
            assert readd_labeled_state == "authorized"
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
            persisted = store.upsert_peer(CreatePeerRequest("lan", "http://10.0.0.9:9080"))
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
            persisted = store.upsert_peer(
                CreatePeerRequest("lan", "http://192.168.1.10:9080", "inst-pc-1")
            )
            with pytest.raises(PeerError) as check_exc:
                await service.check_access(persisted.target_id)
            assert check_exc.value.status == 409
            assert check_exc.value.code == "peer_device_changed"

    asyncio.run(scenario())


def test_lan_ip_drift_and_swap_avoids_deadlock_and_reclaims_stale_endpoints(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    expires = (datetime.now(UTC) + timedelta(minutes=2)).isoformat()
    ip_owners: dict[str, tuple[str, str]] = {
        "10.126.126.10": ("pc-a", "Node-A"),
        "10.126.126.20": ("pc-b", "Node-B"),
    }
    sent_auth_headers: list[tuple[str, str | None]] = []
    trusted_devices: set[str] = {"pc-a", "pc-b"}
    req_seq = 0

    def transport_handler(request: httpx.Request) -> httpx.Response:
        nonlocal req_seq
        host = request.url.host or ""
        if request.url.path == "/lan/access":
            dev_id, dev_label = ip_owners[host]
            auth = request.headers.get("authorization")
            sent_auth_headers.append((host, auth))
            expected_tok = f"tok-{dev_id}"
            state = "authorized" if auth == f"Bearer {expected_tok}" else "unpaired"
            return httpx.Response(
                200,
                json={"state": state, "serverDeviceId": dev_id, "label": dev_label},
            )
        if request.url.path == "/gate/access":
            dev_id = request.headers["X-Conflua-Device"]
            state = "authorized" if "cookie" in request.headers else "unpaired"
            return httpx.Response(200, json={"state": state, "serverDeviceId": dev_id})
        if request.url.path == "/lan/auth/challenge":
            dev_id, _ = ip_owners[host]
            if dev_id not in trusted_devices:
                return httpx.Response(401, json={"code": "device_not_trusted"})
            return httpx.Response(
                200,
                json={
                    "challengeId": f"chl-{dev_id}",
                    "nonce": f"nonce-{dev_id}",
                    "serverDeviceId": dev_id,
                    "expiresAt": expires,
                },
            )
        if request.url.path == "/lan/auth/exchange":
            dev_id, _ = ip_owners[host]
            return httpx.Response(
                200,
                json={
                    "status": "authorized",
                    "serverDeviceId": dev_id,
                    "grantId": f"grant-auth-{dev_id}",
                    "grantToken": f"tok-{dev_id}",
                },
            )
        if request.url.path == "/lan/pairing":
            dev_id, _ = ip_owners[host]
            req_seq += 1
            return httpx.Response(
                201,
                json={
                    "requestId": f"req-{req_seq}",
                    "confirmCode": "123456",
                    "status": "pending",
                    "serverDeviceId": dev_id,
                    "expiresAt": expires,
                },
            )
        if request.url.path.endswith("/claim"):
            dev_id, _ = ip_owners[host]
            return httpx.Response(
                200,
                json={
                    "status": "claimed",
                    "serverDeviceId": dev_id,
                    "grantId": f"grant-claim-{req_seq}",
                    "grantToken": f"tok-{dev_id}",
                },
            )
        pytest.fail(f"Unexpected path: {request.method} {request.url}")

    async def scenario() -> None:
        with closing(SqliteRemoteAccessStore(tmp_path / "remote_access.db")) as store:
            client = RemotePeerClient(transport=httpx.MockTransport(transport_handler))
            clear_spy = Mock(wraps=client.clear)
            client.clear = clear_spy  # type: ignore[method-assign]
            service = RemotePeerService(
                store, client, DeviceIdentityStore(tmp_path / "device.json")
            )

            # Seed pc-a (pure LAN at .10) and pc-b (Gate + LAN at .20)
            lan_a = store.upsert_peer(
                CreatePeerRequest("lan", "http://10.126.126.10:9082", label="Custom A"),
                probed_server_device_id="pc-a",
            )
            lan_a = store.save_peer_access(lan_a, "pc-a", "authorized", "g-a", "tok-pc-a")
            gate_b = store.upsert_peer(
                CreatePeerRequest("gate", "https://gate.example", "pc-b", "Box B")
            )
            gate_b = store.save_peer_access(gate_b, "pc-b", "authorized", "g-b-gate", "tok-gate-b")
            lan_b = store.upsert_peer(
                CreatePeerRequest("lan", "http://10.126.126.20:9082"),
                probed_server_device_id="pc-b",
            )
            lan_b = store.save_peer_access(lan_b, "pc-b", "authorized", "g-b-lan", "tok-pc-b")

            # Swap IPs: pc-a moves to .20, pc-b moves to .10
            ip_owners["10.126.126.10"] = ("pc-b", "Node-B")
            ip_owners["10.126.126.20"] = ("pc-a", "Node-A")

            # 1) Checking stale LAN endpoint rejects with 409, never sends token, logs WARNING
            sent_auth_headers.clear()
            caplog.clear()
            with (
                caplog.at_level(logging.WARNING),
                pytest.raises(PeerError) as stale_err,
            ):
                await service.check_access(lan_a.target_id)
            assert stale_err.value.status == 409
            assert stale_err.value.code == "peer_device_changed"
            assert sent_auth_headers == [("10.126.126.10", None)]
            assert any(
                "peer_device_changed" in r.getMessage()
                and lan_a.target_id in r.getMessage()
                and "tok-pc-a" not in r.getMessage()
                for r in caplog.records
                if r.levelno == logging.WARNING
            )

            # Gate endpoint for pc-b still works
            assert (await service.check_access(gate_b.target_id))[0] == "authorized"

            # 2) Preparing .20 (same /24 as .10) discovers pc-a anonymously, NEVER sends old
            #    tok-pc-a to .20, migrates lan_a in-place via challenge auth, and reclaims lan_b
            sent_auth_headers.clear()
            clear_spy.reset_mock()
            state_a, view_a = await service.prepare_target(
                CreatePeerRequest("lan", "http://10.126.126.20:9082")
            )
            assert state_a == "authorized"
            assert view_a.targetId == lan_a.target_id
            assert view_a.baseUrl == "http://10.126.126.20:9082"
            assert view_a.label == "Custom A"
            assert sent_auth_headers == [("10.126.126.20", None)]
            clear_spy.assert_any_call(lan_b.target_id)
            target_ids = {t.targetId for t in service.list_targets()}
            assert target_ids == {lan_a.target_id, gate_b.target_id}

            # 3) Preparing .10 discovers pc-b (which trusts us via Gate), silently authenticates,
            #    and creates new LAN endpoint inheriting "Box B"
            state_b, view_b_lan = await service.prepare_target(
                CreatePeerRequest("lan", "http://10.126.126.10:9082")
            )
            assert state_b == "authorized"
            assert view_b_lan.serverDeviceId == "pc-b"
            assert view_b_lan.label == "Box B"
            assert view_b_lan.baseUrl == "http://10.126.126.10:9082"

            # 4) Explicit serverDeviceId mismatch on prepare_target logs WARNING and returns 409
            caplog.clear()
            with (
                caplog.at_level(logging.WARNING),
                pytest.raises(PeerError) as explicit_err,
            ):
                await service.prepare_target(
                    CreatePeerRequest("lan", "http://10.126.126.20:9082", "pc-wrong")
                )
            assert explicit_err.value.status == 409
            assert explicit_err.value.code == "peer_device_changed"
            assert any(
                "peer_device_changed" in r.getMessage()
                and "pc-wrong" in r.getMessage()
                and "pc-a" in r.getMessage()
                for r in caplog.records
                if r.levelno == logging.WARNING
            )

            # 5) New device pc-c taking over .20 pairs & claims without deleting pure-LAN pc-a
            ip_owners["10.126.126.20"] = ("pc-c", "Node-C")
            state_c, draft_c = await service.prepare_target(
                CreatePeerRequest("lan", "http://10.126.126.20:9082")
            )
            assert state_c == "unpaired" and draft_c.targetId.startswith("draft-")
            ticket_c = await service.create_pairing(draft_c.targetId, "Client")
            claimed_c = await service.claim_pairing(draft_c.targetId, ticket_c.requestId)
            assert claimed_c.serverDeviceId == "pc-c"
            # Pure single-LAN pc-a is preserved!
            all_ids = {t.targetId for t in service.list_targets()}
            assert {
                view_a.targetId,
                gate_b.target_id,
                view_b_lan.targetId,
                claimed_c.targetId,
            } == all_ids

    asyncio.run(scenario())


def test_lan_new_ip_never_sends_old_token_and_preserves_existing_until_claimed(
    tmp_path: Path,
) -> None:
    expires = (datetime.now(UTC) + timedelta(minutes=2)).isoformat()
    old_token = "tok-secret-old-do-not-leak"
    observed_new_ip_auth: list[str | None] = []

    def transport_handler(request: httpx.Request) -> httpx.Response:
        host = request.url.host or ""
        if request.url.path == "/lan/access":
            if host == "10.0.0.99":
                observed_new_ip_auth.append(request.headers.get("authorization"))
                return httpx.Response(
                    200,
                    json={"state": "unpaired", "serverDeviceId": "pc-a", "label": "Spoof-Or-New"},
                )
            auth = request.headers.get("authorization")
            state = "authorized" if auth == f"Bearer {old_token}" else "unpaired"
            return httpx.Response(
                200,
                json={"state": state, "serverDeviceId": "pc-a", "label": "Node-A"},
            )
        if request.url.path == "/lan/auth/challenge":
            return httpx.Response(401, json={"code": "device_not_trusted"})
        if request.url.path == "/lan/pairing":
            return httpx.Response(
                201,
                json={
                    "requestId": "req-new-ip",
                    "confirmCode": "123456",
                    "status": "pending",
                    "serverDeviceId": "pc-a",
                    "expiresAt": expires,
                },
            )
        if request.url.path == "/lan/pairing/req-new-ip/claim":
            return httpx.Response(
                200,
                json={
                    "status": "claimed",
                    "serverDeviceId": "pc-a",
                    "grantId": "grant-new-ip",
                    "grantToken": "tok-fresh-after-pair",
                },
            )
        pytest.fail(f"Unexpected path: {request.method} {request.url}")

    async def scenario() -> None:
        with closing(SqliteRemoteAccessStore(tmp_path / "remote_access.db")) as store:
            client = RemotePeerClient(transport=httpx.MockTransport(transport_handler))
            service = RemotePeerService(
                store, client, DeviceIdentityStore(tmp_path / "device.json")
            )

            existing = store.upsert_peer(
                CreatePeerRequest("lan", "http://10.0.0.10:9082", label="Original Desktop"),
                probed_server_device_id="pc-a",
            )
            existing = store.save_peer_access(existing, "pc-a", "authorized", "g-old", old_token)

            # 1) Untrusted/spoofed new IP must NEVER receive old_token and must return a draft
            state, draft = await service.prepare_target(
                CreatePeerRequest("lan", "http://10.0.0.99:9082")
            )
            assert state == "unpaired"
            assert draft.targetId.startswith("draft-")
            assert draft.label == "Original Desktop"
            assert observed_new_ip_auth == [None]

            # 2) Existing SQLite record remains intact while draft is pending or cancelled
            intact = service.get_target(existing.target_id)
            assert intact.base_url == "http://10.0.0.10:9082"
            assert intact.status == "authorized"
            assert intact.grant_id == "g-old"
            assert intact.grant_token == old_token

            await service.delete(draft.targetId)
            still_intact = service.get_target(existing.target_id)
            assert still_intact.base_url == "http://10.0.0.10:9082"
            assert still_intact.grant_token == old_token

            # 3) Only after pairing is claimed does same-/24 existing migrate base_url & token
            _, draft2 = await service.prepare_target(
                CreatePeerRequest("lan", "http://10.0.0.99:9082")
            )
            ticket = await service.create_pairing(draft2.targetId, "Client")
            claimed = await service.claim_pairing(draft2.targetId, ticket.requestId)
            assert claimed.targetId == existing.target_id
            assert claimed.baseUrl == "http://10.0.0.99:9082"
            assert claimed.label == "Original Desktop"
            assert claimed.grantId == "grant-new-ip"
            assert service.get_target(existing.target_id).grant_token == "tok-fresh-after-pair"

    asyncio.run(scenario())


def test_lan_ipv4_subnet_key_extracts_first_three_octets_with_scheme_and_port() -> None:
    assert lan_ipv4_subnet_key("http://192.168.1.10:9082") == ("http", (192, 168, 1), 9082)
    assert lan_ipv4_subnet_key("http://192.168.1.250:9082") == ("http", (192, 168, 1), 9082)
    assert lan_ipv4_subnet_key("http://192.168.2.10:9082") == ("http", (192, 168, 2), 9082)
    assert lan_ipv4_subnet_key("http://192.168.1.10") == ("http", (192, 168, 1), 80)
    assert lan_ipv4_subnet_key("https://192.168.1.10") == ("https", (192, 168, 1), 443)
    assert lan_ipv4_subnet_key("http://[::ffff:192.168.1.10]:9082") == (
        "http",
        (192, 168, 1),
        9082,
    )
    assert lan_ipv4_subnet_key("http://studio.local:9082") is None
    assert lan_ipv4_subnet_key("http://localhost:9082") is None
    assert lan_ipv4_subnet_key("http://[fc00::1]:9082") is None


def test_same_device_supports_multiple_lan_subnets_and_merges_same_subnet_drift(
    tmp_path: Path,
) -> None:
    expires = (datetime.now(UTC) + timedelta(minutes=2)).isoformat()
    valid_tokens: dict[str, str] = {}
    trusted = False
    grant_seq = 0

    def transport_handler(request: httpx.Request) -> httpx.Response:
        nonlocal trusted, grant_seq
        host = request.url.host or ""
        if request.url.path == "/lan/access":
            auth = request.headers.get("authorization")
            expected = valid_tokens.get(host)
            state = "authorized" if expected and auth == f"Bearer {expected}" else "unpaired"
            return httpx.Response(
                200,
                json={"state": state, "serverDeviceId": "pc-multi", "label": "Office-PC"},
            )
        if request.url.path == "/lan/auth/challenge":
            if not trusted:
                return httpx.Response(401, json={"code": "device_not_trusted"})
            safe_host = host.replace(".", "_")
            return httpx.Response(
                200,
                json={
                    "challengeId": f"chl-{safe_host}",
                    "nonce": f"nonce-{safe_host}",
                    "serverDeviceId": "pc-multi",
                    "expiresAt": expires,
                },
            )
        if request.url.path == "/lan/auth/exchange":
            grant_seq += 1
            tok = f"tok-{host}-{grant_seq}"
            valid_tokens[host] = tok
            return httpx.Response(
                200,
                json={
                    "status": "authorized",
                    "serverDeviceId": "pc-multi",
                    "grantId": f"grant-{grant_seq}",
                    "grantToken": tok,
                },
            )
        if request.url.path == "/lan/pairing":
            return httpx.Response(
                201,
                json={
                    "requestId": "req-subnet-a",
                    "confirmCode": "123456",
                    "status": "pending",
                    "serverDeviceId": "pc-multi",
                    "expiresAt": expires,
                },
            )
        if request.url.path == "/lan/pairing/req-subnet-a/claim":
            trusted = True
            grant_seq += 1
            tok = f"tok-{host}-{grant_seq}"
            valid_tokens[host] = tok
            return httpx.Response(
                200,
                json={
                    "status": "claimed",
                    "serverDeviceId": "pc-multi",
                    "grantId": f"grant-{grant_seq}",
                    "grantToken": tok,
                },
            )
        pytest.fail(f"Unexpected path: {request.method} {request.url}")

    async def scenario() -> None:
        with closing(SqliteRemoteAccessStore(tmp_path / "remote_access.db")) as store:
            client = RemotePeerClient(transport=httpx.MockTransport(transport_handler))
            service = RemotePeerService(
                store, client, DeviceIdentityStore(tmp_path / "device.json")
            )

            # 1) Add LAN subnet A via pairing
            state_a, draft_a = await service.prepare_target(
                CreatePeerRequest("lan", "http://192.168.1.10:9082")
            )
            assert state_a == "unpaired"
            ticket_a = await service.create_pairing(draft_a.targetId, "Laptop")
            ep_a = await service.claim_pairing(draft_a.targetId, ticket_a.requestId)
            assert ep_a.baseUrl == "http://192.168.1.10:9082"
            assert ep_a.label == "Office-PC"

            # 2) Add different subnets B (10.0.0.x) and C (192.168.2.x) -> all 3 coexist!
            state_b, ep_b = await service.prepare_target(
                CreatePeerRequest("lan", "http://10.0.0.10:9082")
            )
            assert state_b == "authorized"
            assert ep_b.targetId != ep_a.targetId

            state_c, ep_c = await service.prepare_target(
                CreatePeerRequest("lan", "http://192.168.2.10:9082")
            )
            assert state_c == "authorized"
            assert len({ep_a.targetId, ep_b.targetId, ep_c.targetId}) == 3

            # 3) Add 192.168.1.88 (same first 3 octets as subnet A) -> merges into ep_a in-place!
            state_a2, ep_a2 = await service.prepare_target(
                CreatePeerRequest("lan", "http://192.168.1.88:9082")
            )
            assert state_a2 == "authorized"
            assert ep_a2.targetId == ep_a.targetId
            assert ep_a2.baseUrl == "http://192.168.1.88:9082"

            targets = service.list_targets()
            assert {t.baseUrl for t in targets} == {
                "http://192.168.1.88:9082",
                "http://10.0.0.10:9082",
                "http://192.168.2.10:9082",
            }
            assert (await service.check_access(ep_a2.targetId))[0] == "authorized"
            assert (await service.check_access(ep_b.targetId))[0] == "authorized"
            assert (await service.check_access(ep_c.targetId))[0] == "authorized"

            # 4) Removing subnet A with scope=endpoint keeps subnets B & C intact
            await service.delete(ep_a2.targetId, scope="endpoint")
            assert {t.targetId for t in service.list_targets()} == {ep_b.targetId, ep_c.targetId}

    asyncio.run(scenario())
