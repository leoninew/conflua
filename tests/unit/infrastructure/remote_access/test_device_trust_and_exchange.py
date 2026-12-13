from __future__ import annotations

import asyncio
import json
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager, closing
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Any

import httpx2 as httpx
import pytest
from fastapi import FastAPI, WebSocket
from fastapi.testclient import TestClient
from starlette.websockets import WebSocketDisconnect

from conflua.application.dto.remote_access import (
    PendingPairing,
    SaveLanConfigRequest,
    SaveRemoteConfigRequest,
)
from conflua.application.dto.remote_peers import CreatePeerRequest
from conflua.application.remote_access.device_crypto import (
    KEY_ALGORITHM,
    build_device_auth_message,
    build_pairing_proof_message,
    format_rfc3339_utc,
    generate_ecdsa_p256_keypair,
    public_key_fingerprint,
    sign_payload,
)
from conflua.application.remote_access.peer_service import RemotePeerService
from conflua.application.remote_access.service import RemoteAccessService
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.remote_access import (
    create_desktop_remote_access,
    snapshot_to_bridge_dict,
)
from conflua.infrastructure.remote_access.device_identity import DeviceIdentityStore
from conflua.infrastructure.remote_access.lan_gate import (
    LanAccessAsgiGate,
    LanAccessRuntime,
    LanConnectionRegistry,
    LanPairingBroker,
)
from conflua.infrastructure.remote_access.peer_client import RemotePeerClient
from conflua.infrastructure.remote_access.protocol import (
    FLAG_FIN,
    Frame,
    FrameType,
    decode_frame,
    decode_json_payload,
    encode_frame,
)
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore
from conflua.infrastructure.remote_access.tunnel import RemoteAccessTunnelClient
from conflua.interfaces.http.local_remote_access import router as local_remote_router


class _FakeGateSocket:
    def __init__(self) -> None:
        self.to_pc: asyncio.Queue[bytes] = asyncio.Queue()
        self.from_pc: asyncio.Queue[bytes] = asyncio.Queue()
        self.closed = False

    async def send(self, data: bytes) -> None:
        await self.from_pc.put(bytes(data))

    async def recv(self) -> bytes:
        if self.closed and self.to_pc.empty():
            raise RuntimeError("closed")
        item = await self.to_pc.get()
        if item == b"__CLOSE__":
            self.closed = True
            raise RuntimeError("closed")
        return item

    async def push_from_gate(self, raw: bytes) -> None:
        await self.to_pc.put(raw)

    async def pop_from_pc(self, timeout: float = 2.0) -> Frame:
        raw = await asyncio.wait_for(self.from_pc.get(), timeout=timeout)
        return decode_frame(raw)

    async def close(self) -> None:
        self.closed = True
        await self.to_pc.put(b"__CLOSE__")


def test_sqlite_trusted_devices_and_cross_mode_grant_revocation(tmp_path: Path) -> None:
    db_path = tmp_path / "remote_access.db"
    with closing(SqliteRemoteAccessStore(db_path)) as store:
        now = datetime.now(UTC)
        legacy_grant = store.create_grant(
            grant_id="h5_1",
            server_device_id="pc-1",
            device_label="Browser H5",
            fingerprint="fp-h5",
            token_hash="hash-h5",
            created_at=now,
            access_mode="gate",
            client_device_id=None,
        )
        assert legacy_grant.client_device_id is None

        trusted = store.upsert_trusted_device(
            client_device_id="and-1111222233334444",
            server_device_id="pc-1",
            device_label="Pixel 9",
            key_algorithm=KEY_ALGORITHM,
            public_key="pub_placeholder",
            fingerprint="0123456789abcdef",
            now=now,
        )
        assert trusted.status == "active"
        grant_lan = store.create_grant(
            grant_id="g_lan",
            server_device_id="pc-1",
            device_label="Pixel 9",
            fingerprint="0123456789abcdef",
            token_hash="h_lan",
            created_at=now,
            access_mode="lan",
            client_device_id="and-1111222233334444",
        )
        grant_gate = store.create_grant(
            grant_id="g_gate",
            server_device_id="pc-1",
            device_label="Pixel 9",
            fingerprint="0123456789abcdef",
            token_hash="h_gate",
            created_at=now,
            access_mode="gate",
            client_device_id="and-1111222233334444",
        )
        assert grant_lan.client_device_id == "and-1111222233334444"
        assert grant_gate.client_device_id == "and-1111222233334444"

        revoked_device, revoked_grants = store.revoke_trusted_device(
            "and-1111222233334444",
            server_device_id="pc-1",
            revoked_at=now + timedelta(seconds=5),
        )
        assert revoked_device is not None and revoked_device.status == "revoked"
        assert {g.grant_id for g in revoked_grants} == {"g_lan", "g_gate"}
        assert store.list_grants("pc-1", include_revoked=False) == [legacy_grant]


def test_lan_pairing_device_proof_exchange_replay_expiry_and_rate_limit(tmp_path: Path) -> None:
    now = datetime(2026, 12, 12, 12, 0, 0, tzinfo=UTC)
    store = SqliteRemoteAccessStore(tmp_path / "remote.db")
    service = RemoteAccessService(store, now_fn=lambda: now)
    app = FastAPI()

    @app.get("/api/ping")
    async def ping() -> dict[str, bool]:
        return {"ok": True}

    broker = LanPairingBroker(service, now=lambda: now)
    registry = LanConnectionRegistry()
    gate = LanAccessAsgiGate(app, service, broker, registry)
    service.set_lan_runtime(LanAccessRuntime(broker, gate, registry))

    pub, priv = generate_ecdsa_p256_keypair()
    client_device_id = "and-9f8e7d6c5b4a3210"
    expected_fp = public_key_fingerprint(pub)
    origin_headers = {"Origin": "http://testserver"}

    try:
        with TestClient(gate) as client:
            service.save_lan_config(SaveLanConfigRequest(enabled=True))
            server_device_id = service.get_config().server_device_id

            # Untrusted device cannot request auth challenge
            untrusted = client.post(
                "/lan/auth/challenge",
                json={"clientDeviceId": client_device_id},
                headers=origin_headers,
            )
            assert untrusted.status_code == 401
            assert untrusted.json()["code"] == "device_not_trusted"

            # Incomplete device proof fields -> 400 invalid_device_auth
            partial = client.post(
                "/lan/pairing",
                json={"deviceLabel": "Pixel", "clientDeviceId": client_device_id},
                headers=origin_headers,
            )
            assert partial.status_code == 400
            assert partial.json()["code"] == "invalid_device_auth"

            # Clock skew > 300s -> 400 invalid_device_auth
            stale_issued = format_rfc3339_utc(now - timedelta(seconds=301))
            stale_proof = sign_payload(
                priv,
                build_pairing_proof_message(
                    server_device_id=server_device_id,
                    access_mode="lan",
                    client_device_id=client_device_id,
                    issued_at=stale_issued,
                ),
            )
            skewed = client.post(
                "/lan/pairing",
                json={
                    "deviceLabel": "Pixel",
                    "clientDeviceId": client_device_id,
                    "clientKeyAlgorithm": KEY_ALGORITHM,
                    "clientPublicKey": pub,
                    "clientProof": stale_proof,
                    "clientProofIssuedAt": stale_issued,
                },
                headers=origin_headers,
            )
            assert skewed.status_code == 400
            assert skewed.json()["code"] == "invalid_device_auth"

            # Tampered pairing signature -> 401 invalid_device_signature
            issued_at = format_rfc3339_utc(now)
            bad_proof = sign_payload(
                priv,
                build_pairing_proof_message(
                    server_device_id="other-pc",
                    access_mode="lan",
                    client_device_id=client_device_id,
                    issued_at=issued_at,
                ),
            )
            bad_sig_resp = client.post(
                "/lan/pairing",
                json={
                    "deviceLabel": "Pixel",
                    "clientDeviceId": client_device_id,
                    "clientKeyAlgorithm": KEY_ALGORITHM,
                    "clientPublicKey": pub,
                    "clientProof": bad_proof,
                    "clientProofIssuedAt": issued_at,
                },
                headers=origin_headers,
            )
            assert bad_sig_resp.status_code == 401
            assert bad_sig_resp.json()["code"] == "invalid_device_signature"

            # Valid pairing with empty serverDeviceId (allowed for LAN)
            valid_proof = sign_payload(
                priv,
                build_pairing_proof_message(
                    server_device_id="",
                    access_mode="lan",
                    client_device_id=client_device_id,
                    issued_at=issued_at,
                ),
            )
            created = client.post(
                "/lan/pairing",
                json={
                    "deviceLabel": "Pixel 9",
                    "clientDeviceId": client_device_id,
                    "clientKeyAlgorithm": KEY_ALGORITHM,
                    "clientPublicKey": pub,
                    "clientProof": valid_proof,
                    "clientProofIssuedAt": issued_at,
                },
                headers=origin_headers,
            )
            assert created.status_code == 201
            req_id = created.json()["requestId"]
            snap = service.get_snapshot()
            assert snap.pending_pairings[0].fingerprint == expected_fp
            approved = service.approve_pairing(req_id)
            assert approved.grant is not None
            assert approved.grant.client_device_id == client_device_id
            assert store.get_trusted_device(client_device_id) is not None

            # Bridge dict exposes clientDeviceId on grants
            bridge_dict = snapshot_to_bridge_dict(service.get_snapshot(), interfaces=[])
            assert bridge_dict["grants"][0]["clientDeviceId"] == client_device_id

            # Cross-origin exchange blocked
            assert (
                client.post(
                    "/lan/auth/challenge",
                    json={"clientDeviceId": client_device_id},
                    headers={"Origin": "http://evil.example"},
                ).status_code
                == 403
            )

            # Silent auth exchange: wrong signature burns challenge (one-time use)
            chl_1 = client.post(
                "/lan/auth/challenge",
                json={"clientDeviceId": client_device_id},
                headers=origin_headers,
            )
            assert chl_1.status_code == 200
            c1 = chl_1.json()
            wrong_mode_sig = sign_payload(
                priv,
                build_device_auth_message(
                    challenge_id=c1["challengeId"],
                    nonce=c1["nonce"],
                    server_device_id=server_device_id,
                    access_mode="gate",
                    client_device_id=client_device_id,
                ),
            )
            bad_ex = client.post(
                "/lan/auth/exchange",
                json={
                    "challengeId": c1["challengeId"],
                    "clientDeviceId": client_device_id,
                    "signature": wrong_mode_sig,
                },
                headers=origin_headers,
            )
            assert bad_ex.status_code == 401
            assert bad_ex.json()["code"] == "invalid_device_signature"

            # Reusing burned challenge returns 410 auth_challenge_expired even with valid sig
            good_sig_1 = sign_payload(
                priv,
                build_device_auth_message(
                    challenge_id=c1["challengeId"],
                    nonce=c1["nonce"],
                    server_device_id=server_device_id,
                    access_mode="lan",
                    client_device_id=client_device_id,
                ),
            )
            burned_retry = client.post(
                "/lan/auth/exchange",
                json={
                    "challengeId": c1["challengeId"],
                    "clientDeviceId": client_device_id,
                    "signature": good_sig_1,
                },
                headers=origin_headers,
            )
            assert burned_retry.status_code == 410
            assert burned_retry.json()["code"] == "auth_challenge_expired"

            # Expired challenge (> 30s) returns 410 auth_challenge_expired
            chl_2 = client.post(
                "/lan/auth/challenge",
                json={"clientDeviceId": client_device_id},
                headers=origin_headers,
            ).json()
            now += timedelta(seconds=31)
            good_sig_2 = sign_payload(
                priv,
                build_device_auth_message(
                    challenge_id=chl_2["challengeId"],
                    nonce=chl_2["nonce"],
                    server_device_id=server_device_id,
                    access_mode="lan",
                    client_device_id=client_device_id,
                ),
            )
            expired_ex = client.post(
                "/lan/auth/exchange",
                json={
                    "challengeId": chl_2["challengeId"],
                    "clientDeviceId": client_device_id,
                    "signature": good_sig_2,
                },
                headers=origin_headers,
            )
            assert expired_ex.status_code == 410
            assert expired_ex.json()["code"] == "auth_challenge_expired"

            # Successful exchange in cookie mode sets HttpOnly conflua_lan_grant
            chl_3 = client.post(
                "/lan/auth/challenge",
                json={"clientDeviceId": client_device_id},
                headers=origin_headers,
            ).json()
            sig_3 = sign_payload(
                priv,
                build_device_auth_message(
                    challenge_id=chl_3["challengeId"],
                    nonce=chl_3["nonce"],
                    server_device_id=server_device_id,
                    access_mode="lan",
                    client_device_id=client_device_id,
                ),
            )
            cookie_ex = client.post(
                "/lan/auth/exchange",
                json={
                    "challengeId": chl_3["challengeId"],
                    "clientDeviceId": client_device_id,
                    "signature": sig_3,
                },
                headers=origin_headers,
            )
            assert cookie_ex.status_code == 200
            cookie_body = cookie_ex.json()
            assert cookie_body["status"] == "authorized"
            assert "grantToken" not in cookie_body
            set_cookie = cookie_ex.headers["set-cookie"]
            assert "conflua_lan_grant=" in set_cookie and "HttpOnly" in set_cookie
            assert client.get("/api/ping").status_code == 200

            # Successful exchange in token mode returns grantToken without Set-Cookie
            chl_4 = client.post(
                "/lan/auth/challenge",
                json={"clientDeviceId": client_device_id},
                headers=origin_headers,
            ).json()
            sig_4 = sign_payload(
                priv,
                build_device_auth_message(
                    challenge_id=chl_4["challengeId"],
                    nonce=chl_4["nonce"],
                    server_device_id=server_device_id,
                    access_mode="lan",
                    client_device_id=client_device_id,
                ),
            )
            token_ex = client.post(
                "/lan/auth/exchange",
                json={
                    "challengeId": chl_4["challengeId"],
                    "clientDeviceId": client_device_id,
                    "signature": sig_4,
                },
                headers={**origin_headers, "X-Conflua-Claim-Format": "token"},
            )
            assert token_ex.status_code == 200
            assert "set-cookie" not in token_ex.headers
            raw_token = token_ex.json()["grantToken"]
            assert (
                client.get(
                    "/api/ping",
                    headers={"Authorization": f"Bearer {raw_token}"},
                ).status_code
                == 200
            )

            # Rate limiting on /lan/auth/challenge and /lan/auth/exchange
            for _ in range(20):
                resp = client.post(
                    "/lan/auth/challenge",
                    json={"clientDeviceId": client_device_id},
                    headers=origin_headers,
                )
                if resp.status_code == 429:
                    assert resp.json()["code"] == "pairing_rate_limited"
                    assert resp.headers["retry-after"] == "60"
                    break
            else:
                pytest.fail("Expected rate limit 429 on /lan/auth/challenge")

            for _ in range(25):
                ex_resp = client.post(
                    "/lan/auth/exchange",
                    json={
                        "challengeId": "chl_probe",
                        "clientDeviceId": client_device_id,
                        "signature": "sig_probe",
                    },
                    headers=origin_headers,
                )
                if ex_resp.status_code == 429:
                    assert ex_resp.json()["code"] == "pairing_rate_limited"
                    assert ex_resp.headers["retry-after"] == "60"
                    break
            else:
                pytest.fail("Expected rate limit 429 on /lan/auth/exchange")
    finally:
        broker.clear()
        store.close()


@pytest.mark.anyio
async def test_gate_tunnel_pairing_exchange_and_cross_channel_revocation_disconnects_both(
    tmp_path: Path,
) -> None:
    now = datetime(2026, 12, 12, 12, 0, 0, tzinfo=UTC)
    store = SqliteRemoteAccessStore(tmp_path / "remote.db")
    service = RemoteAccessService(store, now_fn=lambda: now)
    app = FastAPI()

    @app.get("/api/hello")
    async def hello() -> dict[str, str]:
        return {"hello": "world"}

    @app.websocket("/api/ws")
    async def ws_endpoint(websocket: WebSocket) -> None:
        await websocket.accept()
        await websocket.send_text("ready")
        while True:
            await websocket.receive_text()

    broker = LanPairingBroker(service, now=lambda: now)
    registry = LanConnectionRegistry()
    lan_gate = LanAccessAsgiGate(app, service, broker, registry)
    service.set_lan_runtime(LanAccessRuntime(broker, lan_gate, registry))

    socket = _FakeGateSocket()

    @asynccontextmanager
    async def connect_fn(_url: str) -> AsyncIterator[Any]:
        yield socket

    tunnel = RemoteAccessTunnelClient(
        app,
        service,
        loop=asyncio.get_running_loop(),
        connect_fn=connect_fn,
        heartbeat_interval_seconds=60.0,
        heartbeat_timeout_seconds=2.0,
    )
    service.attach_tunnel(tunnel)

    pub, priv = generate_ecdsa_p256_keypair()
    client_device_id = "and-gate-lan-device-01"

    try:
        service.save_config(
            SaveRemoteConfigRequest(
                gate_url="https://gate.example",
                server_device_id="pc-home-01",
                device_secret="sec_tunnel_secret",
                enabled=True,
            )
        )
        service.save_lan_config(SaveLanConfigRequest(enabled=True))

        hello_frame = await socket.pop_from_pc()
        assert hello_frame.frame_type == FrameType.AUTH_HELLO
        await socket.push_from_gate(
            encode_frame(
                FrameType.AUTH_OK,
                0,
                {"serverDeviceId": "pc-home-01", "generation": 1},
                flags=FLAG_FIN,
            )
        )
        await asyncio.sleep(0.05)

        # Invalid proof on Gate PAIR_REQUEST is silently rejected
        bad_pair_issued = format_rfc3339_utc(now)
        await socket.push_from_gate(
            encode_frame(
                FrameType.PAIR_REQUEST,
                0,
                {
                    "requestId": "pair_bad",
                    "serverDeviceId": "pc-home-01",
                    "deviceLabel": "Bad App",
                    "fingerprint": "wrong",
                    "confirmCode": "111111",
                    "expiresAt": (now + timedelta(minutes=2)).isoformat(),
                    "clientDeviceId": client_device_id,
                    "clientKeyAlgorithm": KEY_ALGORITHM,
                    "clientPublicKey": pub,
                    "clientProof": "bad_sig",
                    "clientProofIssuedAt": bad_pair_issued,
                },
                flags=FLAG_FIN,
            )
        )
        await asyncio.sleep(0.05)
        assert service.get_snapshot().pending_pairings == ()

        # Valid Gate PAIR_REQUEST with device proof -> approve
        valid_proof = sign_payload(
            priv,
            build_pairing_proof_message(
                server_device_id="pc-home-01",
                access_mode="gate",
                client_device_id=client_device_id,
                issued_at=bad_pair_issued,
            ),
        )
        await socket.push_from_gate(
            encode_frame(
                FrameType.PAIR_REQUEST,
                0,
                {
                    "requestId": "pair_ok",
                    "serverDeviceId": "pc-home-01",
                    "deviceLabel": "Android App",
                    "fingerprint": "ignored",
                    "confirmCode": "654321",
                    "expiresAt": (now + timedelta(minutes=2)).isoformat(),
                    "clientDeviceId": client_device_id,
                    "clientKeyAlgorithm": KEY_ALGORITHM,
                    "clientPublicKey": pub,
                    "clientProof": valid_proof,
                    "clientProofIssuedAt": bad_pair_issued,
                },
                flags=FLAG_FIN,
            )
        )
        await asyncio.sleep(0.05)
        gate_approved = service.approve_pairing("pair_ok")
        assert gate_approved.grant is not None and gate_approved.device_token is not None
        pair_decision = await socket.pop_from_pc()
        assert pair_decision.frame_type == FrameType.PAIR_DECISION

        # Open a Gate WebSocket stream using the Gate grant token
        await socket.push_from_gate(
            encode_frame(
                FrameType.WS_OPEN,
                7,
                {
                    "requestId": "ws-gate-1",
                    "path": "/api/ws",
                    "query": "",
                    "headers": [],
                    "grantToken": gate_approved.device_token,
                },
                flags=0,
            )
        )
        ws_opened = await socket.pop_from_pc()
        assert ws_opened.frame_type == FrameType.WS_OPENED
        ws_ready = await socket.pop_from_pc()
        assert ws_ready.frame_type == FrameType.WS_MSG

        # Now exchange silently on LAN using the trust established on Gate!
        lan_chl = service.issue_device_auth_challenge(
            client_device_id=client_device_id, access_mode="lan"
        )
        lan_sig = sign_payload(
            priv,
            build_device_auth_message(
                challenge_id=lan_chl.challenge_id,
                nonce=lan_chl.nonce,
                server_device_id="pc-home-01",
                access_mode="lan",
                client_device_id=client_device_id,
            ),
        )
        lan_grant, lan_token = service.exchange_device_auth(
            challenge_id=lan_chl.challenge_id,
            client_device_id=client_device_id,
            signature=lan_sig,
            access_mode="lan",
        )
        assert lan_grant.access_mode == "lan"
        assert lan_grant.client_device_id == client_device_id

        # Gate tunnel must reject non-"gate" accessMode on challenge & exchange
        for bad_mode in ("lan", "", None):
            await socket.push_from_gate(
                encode_frame(
                    FrameType.DEVICE_AUTH_CHALLENGE,
                    0,
                    {
                        "requestId": "req-bad-mode-chl",
                        "clientDeviceId": client_device_id,
                        **({"accessMode": bad_mode} if bad_mode is not None else {}),
                    },
                    flags=FLAG_FIN,
                )
            )
            bad_chl_res = await socket.pop_from_pc()
            assert bad_chl_res.frame_type == FrameType.DEVICE_AUTH_CHALLENGE_RESULT
            assert decode_json_payload(bad_chl_res) == {
                "requestId": "req-bad-mode-chl",
                "ok": False,
                "errorCode": "invalid_device_auth",
            }
            await socket.push_from_gate(
                encode_frame(
                    FrameType.DEVICE_AUTH_EXCHANGE,
                    0,
                    {
                        "requestId": "req-bad-mode-ex",
                        "challengeId": "chl_dummy",
                        "clientDeviceId": client_device_id,
                        "signature": "sig_dummy",
                        **({"accessMode": bad_mode} if bad_mode is not None else {}),
                    },
                    flags=FLAG_FIN,
                )
            )
            bad_ex_res = await socket.pop_from_pc()
            assert bad_ex_res.frame_type == FrameType.DEVICE_AUTH_EXCHANGE_RESULT
            assert decode_json_payload(bad_ex_res) == {
                "requestId": "req-bad-mode-ex",
                "ok": False,
                "errorCode": "invalid_device_auth",
            }

        # Also verify Gate tunnel frame 16 -> 17 -> 18 -> 19 silent exchange
        await socket.push_from_gate(
            encode_frame(
                FrameType.DEVICE_AUTH_CHALLENGE,
                0,
                {
                    "requestId": "req-chl-1",
                    "clientDeviceId": client_device_id,
                    "accessMode": "gate",
                },
                flags=FLAG_FIN,
            )
        )
        chl_res = await socket.pop_from_pc()
        assert chl_res.frame_type == FrameType.DEVICE_AUTH_CHALLENGE_RESULT
        chl_payload = decode_json_payload(chl_res)
        assert chl_payload["ok"] is True
        assert chl_payload["serverDeviceId"] == "pc-home-01"

        gate_sig = sign_payload(
            priv,
            build_device_auth_message(
                challenge_id=chl_payload["challengeId"],
                nonce=chl_payload["nonce"],
                server_device_id="pc-home-01",
                access_mode="gate",
                client_device_id=client_device_id,
            ),
        )
        await socket.push_from_gate(
            encode_frame(
                FrameType.DEVICE_AUTH_EXCHANGE,
                0,
                {
                    "requestId": "req-ex-1",
                    "challengeId": chl_payload["challengeId"],
                    "clientDeviceId": client_device_id,
                    "signature": gate_sig,
                    "accessMode": "gate",
                },
                flags=FLAG_FIN,
            )
        )
        ex_res = await socket.pop_from_pc()
        assert ex_res.frame_type == FrameType.DEVICE_AUTH_EXCHANGE_RESULT
        ex_payload = decode_json_payload(ex_res)
        assert ex_payload["ok"] is True
        assert ex_payload["serverDeviceId"] == "pc-home-01"
        assert ex_payload["grantId"]
        assert ex_payload["deviceToken"]

        # Open a LAN WS and revoke via LAN grant -> must kick BOTH LAN + Gate
        with (
            TestClient(lan_gate) as lan_client,
            lan_client.websocket_connect(
                "/api/ws",
                headers={
                    "Origin": "http://testserver",
                    "Authorization": f"Bearer {lan_token}",
                },
            ) as lan_ws,
        ):
            assert lan_ws.receive_text() == "ready"
            # Revoking the LAN grant cascades to trusted device + ALL Gate grants
            service.revoke_grant(lan_grant.grant_id)
            with pytest.raises(WebSocketDisconnect) as disconnected:
                lan_ws.receive_text()
            assert disconnected.value.code == 4401

        # Gate tunnel must receive STREAM_RESET for stream 7 and GRANT_REVOKED frames
        tunnel_frames: list[Frame] = []
        for _ in range(4):
            try:
                tunnel_frames.append(await socket.pop_from_pc(timeout=0.5))
            except TimeoutError:
                break
        assert any(
            f.frame_type == FrameType.STREAM_RESET and f.stream_id == 7 for f in tunnel_frames
        )
        revoked_gate_ids = {
            decode_json_payload(f)["grantId"]
            for f in tunnel_frames
            if f.frame_type == FrameType.GRANT_REVOKED
        }
        assert gate_approved.grant.grant_id in revoked_gate_ids
        assert ex_payload["grantId"] in revoked_gate_ids

        # Subsequent Gate challenge over tunnel returns device_not_trusted
        await socket.push_from_gate(
            encode_frame(
                FrameType.DEVICE_AUTH_CHALLENGE,
                0,
                {
                    "requestId": "req-chl-after-revoke",
                    "clientDeviceId": client_device_id,
                    "accessMode": "gate",
                },
                flags=FLAG_FIN,
            )
        )
        after_revoke = await socket.pop_from_pc()
        assert after_revoke.frame_type == FrameType.DEVICE_AUTH_CHALLENGE_RESULT
        assert decode_json_payload(after_revoke) == {
            "requestId": "req-chl-after-revoke",
            "ok": False,
            "errorCode": "device_not_trusted",
        }
    finally:
        await tunnel.close_async()
        broker.clear()
        store.close()


def test_pc_to_pc_cross_channel_silent_exchange_and_legacy_fallback(tmp_path: Path) -> None:
    async def scenario() -> None:
        pc_a_dir = tmp_path / "pc_a"
        pc_b_dir = tmp_path / "pc_b"
        pc_a_dir.mkdir()
        pc_b_dir.mkdir()

        with (
            closing(SqliteRemoteAccessStore(pc_a_dir / "remote_access.db")) as store_a,
            closing(SqliteRemoteAccessStore(pc_b_dir / "remote_access.db")) as store_b,
        ):
            identity_a = DeviceIdentityStore(pc_a_dir / "device.json")
            identity_a_loaded = identity_a.get_or_create(hostname="PC-A")

            service_b = RemoteAccessService(store_b)
            service_b.save_config(
                SaveRemoteConfigRequest(
                    gate_url="https://gate.example",
                    server_device_id="pc-b-0001",
                    device_secret="sec_b_secret",
                    enabled=True,
                )
            )
            service_b.save_lan_config(SaveLanConfigRequest(enabled=True))
            broker_b = LanPairingBroker(service_b)
            registry_b = LanConnectionRegistry()
            lan_gate_b = LanAccessAsgiGate(FastAPI(), service_b, broker_b, registry_b)
            service_b.set_lan_runtime(LanAccessRuntime(broker_b, lan_gate_b, registry_b))
            lan_asgi_transport = httpx.ASGITransport(app=lan_gate_b)

            # Simulated Gate HTTP adapter backed by PC B's RemoteAccessService
            def gate_and_lan_router(request: httpx.Request) -> httpx.Response:
                if request.url.host == "pc-b.local":
                    raise AssertionError("Should be handled by async transport below")
                if request.url.host == "legacy.local":
                    if request.url.path == "/lan/access":
                        return httpx.Response(
                            200, json={"state": "unpaired", "serverDeviceId": "old-pc"}
                        )
                    if request.url.path == "/lan/auth/challenge":
                        return httpx.Response(405, json={"code": "method_not_allowed"})
                    pytest.fail(f"Unexpected legacy path {request.url.path}")

                # Simulated Gate server for https://gate.example
                assert request.headers["X-Conflua-Device"] == "pc-b-0001"
                if request.url.path == "/gate/access":
                    cookie = request.headers.get("cookie", "")
                    token = ""
                    if "conflua_grant_pc-b-0001=" in cookie:
                        token = cookie.split("conflua_grant_pc-b-0001=", 1)[1].split(";", 1)[0]
                    grant = (
                        service_b.verify_grant_token("pc-b-0001", token, access_mode="gate")
                        if token
                        else None
                    )
                    state = "authorized" if grant else ("revoked" if token else "unpaired")
                    return httpx.Response(200, json={"state": state, "serverDeviceId": "pc-b-0001"})
                if request.url.path == "/gate/auth/challenge":
                    body = json.loads(request.content)
                    try:
                        chl = service_b.issue_device_auth_challenge(
                            client_device_id=body["clientDeviceId"],
                            access_mode="gate",
                        )
                    except Exception as exc:
                        return httpx.Response(401, json={"code": getattr(exc, "code", "error")})
                    return httpx.Response(
                        200,
                        json={
                            "challengeId": chl.challenge_id,
                            "nonce": chl.nonce,
                            "serverDeviceId": chl.server_device_id,
                            "expiresAt": format_rfc3339_utc(chl.expires_at),
                        },
                    )
                if request.url.path == "/gate/auth/exchange":
                    body = json.loads(request.content)
                    try:
                        grant, token = service_b.exchange_device_auth(
                            challenge_id=body["challengeId"],
                            client_device_id=body["clientDeviceId"],
                            signature=body["signature"],
                            access_mode="gate",
                        )
                    except Exception as exc:
                        return httpx.Response(401, json={"code": getattr(exc, "code", "error")})
                    return httpx.Response(
                        200,
                        headers={
                            "Set-Cookie": (
                                f"conflua_grant_{grant.server_device_id}={token}; "
                                "Path=/; HttpOnly; Secure"
                            )
                        },
                        json={
                            "status": "authorized",
                            "serverDeviceId": grant.server_device_id,
                            "grantId": grant.grant_id,
                        },
                    )
                pytest.fail(f"Unexpected request: {request.method} {request.url}")

            gate_mock_transport = httpx.MockTransport(gate_and_lan_router)

            class CombinedTransport(httpx.AsyncBaseTransport):
                async def handle_async_request(self, request: httpx.Request) -> httpx.Response:
                    if request.url.host == "pc-b.local":
                        return await lan_asgi_transport.handle_async_request(request)
                    return await gate_mock_transport.handle_async_request(request)

            client_a = RemotePeerClient(
                transport=CombinedTransport(),
                device_identity=identity_a,
            )
            peers_a = RemotePeerService(store_a, client_a, device_identity=identity_a)
            try:
                # 1) PC A prepares & pairs over LAN (attaching device identity & clientProof)
                lan_state, lan_draft = await peers_a.prepare_target(
                    CreatePeerRequest("lan", "http://pc-b.local", label="PC B LAN")
                )
                assert lan_state == "unpaired"
                assert lan_draft.targetId.startswith("draft-")
                assert peers_a.list_targets() == []
                ticket = await peers_a.create_pairing(lan_draft.targetId, "PC-A")
                approved = service_b.approve_pairing(ticket.requestId)
                assert approved.grant is not None
                assert approved.grant.client_device_id == identity_a_loaded.device_id
                claimed = await peers_a.claim_pairing(lan_draft.targetId, ticket.requestId)
                assert claimed.status == "authorized"
                assert not claimed.targetId.startswith("draft-")

                # 2) PC A prepares Gate target -> auto-exchanges & persists without pairing!
                gate_state, gate_view = await peers_a.prepare_target(
                    CreatePeerRequest("gate", "https://gate.example", "pc-b-0001", "PC B Gate")
                )
                assert gate_state == "authorized"
                assert gate_view.status == "authorized" and gate_view.hasGrant is True
                assert not gate_view.targetId.startswith("draft-")
                assert peers_a.get_target(gate_view.targetId).grant_token

                # 3) Revoke on PC B -> both LAN and Gate silent auth fail and fall back to revoked
                service_b.revoke_grant(approved.grant.grant_id)
                lan_after, lan_view = await peers_a.check_access(claimed.targetId)
                gate_after, gate_view_after = await peers_a.check_access(gate_view.targetId)
                assert lan_after == "revoked" and lan_view.hasGrant is False
                assert gate_after == "revoked" and gate_view_after.hasGrant is False

                # 4) Legacy server returning 405 on /lan/auth/challenge falls back cleanly to draft
                legacy_state, legacy_draft = await peers_a.prepare_target(
                    CreatePeerRequest("lan", "http://legacy.local", label="Legacy PC")
                )
                assert legacy_state == "unpaired"
                assert legacy_draft.status == "unpaired"
                assert legacy_draft.targetId.startswith("draft-")
                assert all(t.baseUrl != "http://legacy.local" for t in peers_a.list_targets())
            finally:
                broker_b.clear()
                client_a.clear()

    asyncio.run(scenario())


def test_local_http_grant_revoke_cascades_across_channels(tmp_path: Path) -> None:
    now = datetime.now(UTC)
    runtime = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=load_settings(),
    )
    app = FastAPI()
    app.state.local_remote_access = runtime.bridge
    app.include_router(local_remote_router)
    pub, priv = generate_ecdsa_p256_keypair()
    client_id = "and-local-revoke-01"
    try:
        runtime.service.save_lan_config(SaveLanConfigRequest(enabled=True))
        server_device_id = runtime.service.get_config().server_device_id
        issued_at = format_rfc3339_utc(now)
        proof = sign_payload(
            priv,
            build_pairing_proof_message(
                server_device_id=server_device_id,
                access_mode="gate",
                client_device_id=client_id,
                issued_at=issued_at,
            ),
        )
        assert runtime.service.register_pair_request(
            PendingPairing(
                request_id="pair_local_1",
                server_device_id=server_device_id,
                device_label="Android",
                fingerprint="fp",
                confirm_code="123456",
                received_at=now,
                expires_at=now + timedelta(minutes=2),
                access_mode="gate",
                client_device_id=client_id,
                client_key_algorithm=KEY_ALGORITHM,
                client_public_key=pub,
                client_proof=proof,
                client_proof_issued_at=issued_at,
            )
        )
        approved = runtime.service.approve_pairing("pair_local_1")
        assert approved.grant is not None
        chl = runtime.service.issue_device_auth_challenge(
            client_device_id=client_id, access_mode="lan"
        )
        sig = sign_payload(
            priv,
            build_device_auth_message(
                challenge_id=chl.challenge_id,
                nonce=chl.nonce,
                server_device_id=server_device_id,
                access_mode="lan",
                client_device_id=client_id,
            ),
        )
        runtime.service.exchange_device_auth(
            challenge_id=chl.challenge_id,
            client_device_id=client_id,
            signature=sig,
            access_mode="lan",
        )

        with TestClient(app) as client:
            resp = client.post(f"/local/remote-access/grants/{approved.grant.grant_id}/revoke")
            assert resp.status_code == 200
            grants = resp.json()["grants"]
            assert len(grants) == 2
            assert all(g["clientDeviceId"] == client_id for g in grants)
            assert all(g["status"] == "revoked" for g in grants)
    finally:
        runtime.close()


def test_lan_pairing_verifies_ecdsa_proof_exactly_once_while_direct_register_still_validates(
    tmp_path: Path,
) -> None:
    now = datetime(2026, 12, 12, 12, 0, 0, tzinfo=UTC)
    store = SqliteRemoteAccessStore(tmp_path / "remote.db")
    service = RemoteAccessService(store, now_fn=lambda: now)
    app = FastAPI()
    broker = LanPairingBroker(service, now=lambda: now)
    registry = LanConnectionRegistry()
    gate = LanAccessAsgiGate(app, service, broker, registry)

    pub, priv = generate_ecdsa_p256_keypair()
    client_device_id = "and-single-ecdsa-01"
    issued_at = format_rfc3339_utc(now)

    call_count = 0
    original_validate = service.validate_pairing_proof

    def counted_validate(**kwargs: Any) -> str | None:
        nonlocal call_count
        call_count += 1
        return original_validate(**kwargs)

    service.validate_pairing_proof = counted_validate  # type: ignore[method-assign]

    try:
        service.save_lan_config(SaveLanConfigRequest(enabled=True))
        server_device_id = service.get_config().server_device_id
        proof = sign_payload(
            priv,
            build_pairing_proof_message(
                server_device_id=server_device_id,
                access_mode="lan",
                client_device_id=client_device_id,
                issued_at=issued_at,
            ),
        )
        with TestClient(gate) as client:
            resp = client.post(
                "/lan/pairing",
                json={
                    "deviceLabel": "Pixel",
                    "clientDeviceId": client_device_id,
                    "clientKeyAlgorithm": KEY_ALGORITHM,
                    "clientPublicKey": pub,
                    "clientProof": proof,
                    "clientProofIssuedAt": issued_at,
                },
                headers={"Origin": "http://testserver"},
            )
            assert resp.status_code == 201
            assert call_count == 1

        # Direct register_pair_request callers still validate ECDSA proof by default
        direct_bad = PendingPairing(
            request_id="direct_bad",
            server_device_id=server_device_id,
            device_label="Direct",
            fingerprint="fp",
            confirm_code="111111",
            received_at=now,
            expires_at=now + timedelta(seconds=120),
            access_mode="lan",
            client_device_id=client_device_id,
            client_key_algorithm=KEY_ALGORITHM,
            client_public_key=pub,
            client_proof="invalid-sig",
            client_proof_issued_at=issued_at,
        )
        assert service.register_pair_request(direct_bad) is False
        assert call_count == 2
    finally:
        broker.clear()
        store.close()
