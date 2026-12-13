import asyncio
from contextlib import closing
from datetime import UTC, datetime, timedelta
from pathlib import Path

import httpx2 as httpx
import pytest
from fastapi import FastAPI

from conflua.application.dto.remote_access import SaveLanConfigRequest
from conflua.application.dto.remote_peers import CreatePeerRequest, PeerError
from conflua.application.remote_access.peer_service import RemotePeerService
from conflua.application.remote_access.service import RemoteAccessService
from conflua.infrastructure.remote_access.device_identity import DeviceIdentityStore
from conflua.infrastructure.remote_access.lan_gate import (
    LanAccessAsgiGate,
    LanAccessRuntime,
    LanConnectionRegistry,
    LanPairingBroker,
)
from conflua.infrastructure.remote_access.peer_client import RemotePeerClient
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore


def test_lan_approval_claim_access_and_revocation(tmp_path: Path) -> None:
    async def scenario() -> None:
        with (
            closing(SqliteRemoteAccessStore(tmp_path / "a.db")) as local,
            closing(SqliteRemoteAccessStore(tmp_path / "b.db")) as remote,
        ):
            server = RemoteAccessService(remote)
            server.save_lan_config(SaveLanConfigRequest(enabled=True))
            broker = LanPairingBroker(server)
            registry = LanConnectionRegistry()
            gate = LanAccessAsgiGate(FastAPI(), server, broker, registry)
            server.set_lan_runtime(LanAccessRuntime(broker, gate, registry))
            client = RemotePeerClient(transport=httpx.ASGITransport(app=gate))
            peers = RemotePeerService(
                local, client, DeviceIdentityStore(tmp_path / "device_a.json")
            )
            try:
                state, draft = await peers.prepare_target(
                    CreatePeerRequest("lan", "http://pc.local")
                )
                assert state == "unpaired"
                assert draft.targetId.startswith("draft-")
                assert draft.serverDeviceId == server.get_config().server_device_id
                assert peers.list_targets() == []

                state, custom = await peers.prepare_target(
                    CreatePeerRequest("lan", "http://pc.local", label="Custom PC")
                )
                assert state == "unpaired"
                assert custom.targetId.startswith("draft-")
                assert custom.label == "Custom PC"
                assert peers.list_targets() == []

                ticket = await peers.create_pairing(custom.targetId, "PC-A")
                assert ticket.serverDeviceId == custom.serverDeviceId
                assert len(ticket.confirmCode) == 6
                assert peers.list_targets() == []
                approved = server.approve_pairing(ticket.requestId)
                status = await peers.get_pairing_status(custom.targetId, ticket.requestId)
                assert status.status == "approved" and status.confirmCode == ticket.confirmCode
                view = await peers.claim_pairing(custom.targetId, ticket.requestId)
                assert not view.targetId.startswith("draft-")
                assert view.label == "Custom PC"
                assert approved.grant and view.grantId == approved.grant.grant_id
                assert view.hasGrant and view.status == "authorized"
                state, checked_view = await peers.check_access(view.targetId)
                assert state == "authorized"
                assert checked_view.label == "Custom PC"
                assert peers.get_target(view.targetId).label == checked_view.label
                with pytest.raises(PeerError, match="pairing_expired"):
                    await peers.claim_pairing(view.targetId, ticket.requestId)
                server.revoke_grant(approved.grant.grant_id)
                state, revoked_view = await peers.check_access(view.targetId)
                assert state == "revoked" and not revoked_view.hasGrant
                assert (await peers.check_access(view.targetId))[0] == "revoked"
            finally:
                broker.clear()
                client.clear()

    asyncio.run(scenario())


def test_gate_cookies_isolated_by_target_and_ticket(tmp_path: Path) -> None:
    issued = 0

    def reply(request: httpx.Request) -> httpx.Response:
        nonlocal issued
        instance = request.headers["X-Conflua-Device"]
        assert request.headers["Origin"] == "https://gate.example"
        path = request.url.path
        if path.endswith("/access"):
            if "cookie" in request.headers:
                assert request.headers["cookie"] == f"conflua_grant_{instance}=device-token"
                return httpx.Response(200, json={"serverDeviceId": instance, "state": "authorized"})
            return httpx.Response(200, json={"serverDeviceId": instance, "state": "unpaired"})
        if path == "/gate/auth/challenge":
            return httpx.Response(401, json={"code": "device_not_trusted"})
        if path == "/gate/pairing":
            issued += 1
            assert "cookie" not in request.headers
            seq = str(issued)
        else:
            seq = path.split("/")[3]
            assert request.headers["cookie"] == f"conflua_claim=claim-{seq}"
        if path.endswith("/claim"):
            return httpx.Response(
                200,
                headers={
                    "Set-Cookie": f"conflua_grant_{instance}=device-token; Path=/; HttpOnly; Secure"
                },
                json={"status": "claimed", "serverDeviceId": instance, "grantId": "g_1"},
            )
        return httpx.Response(
            200,
            headers={"Set-Cookie": f"conflua_claim=claim-{seq}; Path=/; Secure"},
            json={
                "requestId": seq,
                "confirmCode": "000009",
                "status": "pending" if path == "/gate/pairing" else "approved",
                "serverDeviceId": instance,
                "expiresAt": (datetime.now(UTC) + timedelta(minutes=2)).isoformat(),
            },
        )

    async def scenario() -> None:
        with closing(SqliteRemoteAccessStore(tmp_path / "remote.db")) as store:
            client = RemotePeerClient(transport=httpx.MockTransport(reply), max_sessions=2)
            peers = RemotePeerService(store, client, DeviceIdentityStore(tmp_path / "device.json"))
            first, second = [
                (
                    await peers.prepare_target(
                        CreatePeerRequest("gate", "https://gate.example", label)
                    )
                )[1].targetId
                for label in ("pc-01", "pc-02")
            ]
            assert peers.list_targets() == []
            one = await peers.create_pairing(first, "Desktop")
            two = await peers.create_pairing(second, "Desktop")
            with pytest.raises(PeerError, match="rate_limited"):
                await peers.create_pairing(first, "Desktop")
            with pytest.raises(PeerError, match="expired"):
                await peers.claim_pairing(second, one.requestId)
            assert (await peers.get_pairing_status(first, one.requestId)).confirmCode == "000009"
            for draft_id, ticket in [(second, two), (first, one)]:
                claimed = await peers.claim_pairing(draft_id, ticket.requestId)
                assert claimed.hasGrant
                assert (await peers.check_access(claimed.targetId))[0] == "authorized"

    asyncio.run(scenario())


def test_redirects_and_expiry(tmp_path: Path) -> None:
    paths: list[str] = []

    def reply(request: httpx.Request) -> httpx.Response:
        paths.append(request.url.path)
        if request.url.path.endswith("/access"):
            return httpx.Response(307, headers={"Location": "https://elsewhere.example/redir"})
        return httpx.Response(
            201,
            json={
                "requestId": "ticket",
                "serverDeviceId": "peer-1",
                "status": "pending",
                "confirmCode": "000001",
                "expiresAt": (datetime.now(UTC) + timedelta(minutes=2)).isoformat(),
            },
        )

    async def scenario() -> None:
        with closing(SqliteRemoteAccessStore(tmp_path / "remote.db")) as store:
            client = RemotePeerClient(
                transport=httpx.MockTransport(reply),
                session_ttl=0.01,
                max_sessions=1,
                device_identity=DeviceIdentityStore(tmp_path / "device.json"),
            )
            target = store.upsert_peer(CreatePeerRequest("lan", "http://127.0.0.1"))
            assert (await client.check_access(target))[0] == "offline"
            assert paths == ["/lan/access"]
            await client.create_pairing(target, "PC-A")
            await asyncio.sleep(0.03)
            with pytest.raises(PeerError, match="expired"):
                await client.claim_pairing(target, "ticket")
            await client.create_pairing(target, "PC-A")
            client.clear()

    asyncio.run(scenario())


def test_probe_access_uses_mode_and_explicit_short_timeouts(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    recorded_timeouts: list[float] = []

    def reply(request: httpx.Request) -> httpx.Response:
        return httpx.Response(200, json={"state": "unpaired", "serverDeviceId": "peer-1"})

    orig_timeout = asyncio.timeout

    def spy_timeout(delay: float | None) -> asyncio.Timeout:
        if delay is not None:
            recorded_timeouts.append(delay)
        return orig_timeout(delay)

    monkeypatch.setattr(
        "conflua.infrastructure.remote_access.peer_client.asyncio.timeout", spy_timeout
    )

    async def scenario() -> None:
        with closing(SqliteRemoteAccessStore(tmp_path / "remote.db")) as store:
            client = RemotePeerClient(transport=httpx.MockTransport(reply))
            lan = store.upsert_peer(CreatePeerRequest("lan", "http://pc.local"))
            gate = store.upsert_peer(CreatePeerRequest("gate", "https://gate.example", "peer-1"))
            await client.probe_access(lan)
            await client.probe_access(gate)
            await client.probe_access(lan, timeout_seconds=2.5)
            assert recorded_timeouts == [3.0, 8.0, 2.5]

    asyncio.run(scenario())
