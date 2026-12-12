import json
import logging
from datetime import UTC, datetime, timedelta
from pathlib import Path
from unittest.mock import Mock

import httpx2 as httpx
import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient
from starlette.types import Receive, Scope, Send
from starlette.websockets import WebSocketDisconnect

from conflua.bootstrap.config import load_settings
from conflua.bootstrap.remote_access import mount_remote_peers
from conflua.infrastructure.remote_access.peer_client import RemotePeerClient
from conflua.interfaces.http.exception_handlers import (
    register_exception_handlers,
    unexpected_exception_handler,
)
from conflua.interfaces.http.middleware import (
    RequestLoggingMiddleware,
    RequestTransactionMiddleware,
)

ROOT = "/local/remote-peers"


def test_management_contract_and_secret_boundary(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    secret = "test-issued-peer-grant"
    expires = (datetime.now(UTC) + timedelta(minutes=2)).isoformat()
    pairing_ticket = {
        "requestId": "req-001",
        "confirmCode": "000007",
        "status": "pending",
        "serverDeviceId": "work-pc",
        "expiresAt": expires,
    }

    def upstream(request: httpx.Request) -> httpx.Response:
        match (request.method, request.url.path):
            case "GET", "/lan/access":
                state = "authorized" if "authorization" in request.headers else "unpaired"
                return httpx.Response(200, json={"state": state, "serverDeviceId": "work-pc"})
            case "POST", "/lan/auth/challenge":
                return httpx.Response(404, json={"code": "not_found"})
            case "POST", "/lan/pairing":
                body = json.loads(request.content)
                assert body["clientDeviceId"]
                assert body["clientKeyAlgorithm"] == "ecdsa-p256"
                assert body["clientPublicKey"]
                assert body["clientProof"]
                assert body["clientProofIssuedAt"]
                sent_labels.append(body["deviceLabel"])
                req_id = f"req-{len(sent_labels):03d}"
                return httpx.Response(201, json={**pairing_ticket, "requestId": req_id})
            case "GET", "/lan/pairing/req-001":
                return httpx.Response(200, json={**pairing_ticket, "status": "approved"})
            case "POST", "/lan/pairing/req-001/claim":
                assert request.headers["X-Conflua-Claim-Format"] == "token"
                return httpx.Response(
                    200,
                    json={
                        "status": "claimed",
                        "serverDeviceId": "work-pc",
                        "grantId": "grant-001",
                        "grantToken": secret,
                    },
                )
            case _:
                pytest.fail(f"Unexpected upstream request: {request.method} {request.url.path}")

    sent_labels: list[str] = []
    monkeypatch.setattr(
        "conflua.interfaces.http.local_remote_peers.socket.gethostname",
        lambda: "DESKTOP-5C03B03",
    )
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.create_remote_peer_client",
        lambda: RemotePeerClient(transport=httpx.MockTransport(upstream)),
    )
    app = FastAPI()
    mount_remote_peers(app, tmp_path)
    register_exception_handlers(app)
    app.state.config = load_settings().to_app_config()
    app.state.logger = logging.getLogger(__name__)
    app.add_middleware(RequestLoggingMiddleware, exception_handler=unexpected_exception_handler)
    transaction = Mock(side_effect=AssertionError("unexpected business database transaction"))
    app.add_middleware(RequestTransactionMiddleware, transaction_factory=transaction)
    caplog.set_level(logging.DEBUG)
    with TestClient(app, headers={"Origin": "http://[::1]:9000"}) as client:
        # Legacy POST /local/remote-peers is removed (no compatibility shim)
        assert (
            client.post(ROOT, json={"mode": "lan", "baseUrl": "http://pc.local"}).status_code == 405
        )

        prepared = client.post(
            f"{ROOT}/prepare", json={"mode": "lan", "baseUrl": "http://pc.local"}
        )
        assert prepared.status_code == 200
        prepared_body = prepared.json()
        assert prepared_body["state"] == "unpaired"
        draft = prepared_body["target"]
        assert set(draft) == {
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
        assert draft["targetId"].startswith("draft-")
        assert draft["status"] == "unpaired" and draft["hasGrant"] is False
        # Unpaired draft is NOT persisted in SQLite
        assert client.get(ROOT).json() == {"targets": [], "localLabel": "DESKTOP-5C03B03"}

        draft_path = f"{ROOT}/{draft['targetId']}"
        pairing = client.post(f"{draft_path}/pairing")
        assert pairing.status_code == 201
        assert sent_labels == ["Conflua Desktop from DESKTOP-5C03B03"]
        assert client.post(f"{draft_path}/pairing", json={}).status_code == 201
        assert sent_labels[-1] == "Conflua Desktop from DESKTOP-5C03B03"
        # Still not persisted while waiting for approval
        assert client.get(ROOT).json() == {"targets": [], "localLabel": "DESKTOP-5C03B03"}

        ticket = pairing.json()
        assert set(ticket) == set(pairing_ticket)
        assert ticket["confirmCode"] == "000007" and ticket["status"] == "pending"
        assert datetime.fromisoformat(ticket["expiresAt"]) == datetime.fromisoformat(expires)
        ticket_path = f"{draft_path}/pairing/{ticket['requestId']}"
        poll = client.get(ticket_path)
        assert poll.status_code == 200 and poll.json() == {**ticket, "status": "approved"}
        assert client.get(ROOT).json() == {"targets": [], "localLabel": "DESKTOP-5C03B03"}

        claim = client.post(f"{ticket_path}/claim")
        assert claim.status_code == 200
        saved = claim.json()["target"]
        assert claim.json() == {"status": "claimed", "target": saved}
        assert not saved["targetId"].startswith("draft-")
        assert saved["targetId"] != draft["targetId"]
        assert set(saved) == set(draft) and saved["hasGrant"] and saved["grantId"] == "grant-001"
        assert saved["serverDeviceId"] == "work-pc" and saved["status"] == "authorized"

        path = f"{ROOT}/{saved['targetId']}"
        renamed = client.patch(path, json={"label": "Office"})
        assert renamed.status_code == 200 and renamed.json()["label"] == "Office"
        access = client.get(f"{path}/access")
        assert access.status_code == 200 and access.json()["state"] == "authorized"
        listed = client.get(ROOT)
        assert listed.json() == {
            "targets": [access.json()["target"]],
            "localLabel": "DESKTOP-5C03B03",
        }
        invalid = client.patch(path, json={"label": "Office", "grantToken": secret})
        assert invalid.status_code == 422
        for response in (claim, access, listed, invalid):
            assert secret not in response.text and "grantToken" not in response.text
            assert "set-cookie" not in response.headers
        deleted = client.delete(path)
        assert deleted.status_code == 204 and not deleted.content
        assert client.get(ROOT).json() == {"targets": [], "localLabel": "DESKTOP-5C03B03"}

        def _raise_hostname() -> str:
            raise OSError("hostname unavailable")

        monkeypatch.setattr(
            "conflua.interfaces.http.local_remote_peers.socket.gethostname",
            _raise_hostname,
        )
        assert client.get(ROOT).json() == {"targets": [], "localLabel": ""}
        missing = client.get(f"{path}/access")
        assert missing.status_code == 404 and missing.json()["code"] == "peer_not_found"
        assert client.get("/local/remote-proxy/target/api/app").status_code == 404
    assert ROOT in caplog.text and secret not in caplog.text and "grantToken" not in caplog.text
    transaction.assert_not_called()


@pytest.mark.parametrize(
    "remote, host, origin",
    [
        (True, "127.0.0.1", "http://localhost"),
        (False, "192.168.0.5", "http://localhost"),
        (False, "::1", "https://example.org"),
    ],
)
def test_guards_precede_routing_and_body_validation(
    tmp_path: Path, remote: bool, host: str, origin: str
) -> None:
    app = FastAPI()
    mount_remote_peers(app, tmp_path)

    async def ingress(scope: Scope, receive: Receive, send: Send) -> None:
        await app({**scope, "conflua_remote": remote}, receive, send)

    with TestClient(ingress, client=(host, 12345), headers={"Origin": origin}) as client:
        requests = [
            ("POST", f"{ROOT}/prepare"),
            ("PATCH", f"{ROOT}/one"),
            ("DELETE", f"{ROOT}/one"),
            ("POST", f"{ROOT}/one/pairing"),
            ("POST", f"{ROOT}/one/pairing/two/claim"),
            ("POST", "/local/remote-proxy/one/api/app"),
            ("GET", ROOT),
            ("GET", f"{ROOT}/one/access"),
            ("GET", f"{ROOT}/one/pairing/two"),
            ("GET", "/local/remote-proxy/one/api/app"),
        ]
        for method, url in requests:
            response = client.request(method, url)
            assert response.status_code == 403
            assert response.json()["requestId"] == response.headers["X-Request-Id"]
        with (
            pytest.raises(WebSocketDisconnect) as closed,
            client.websocket_connect("/local/remote-proxy/one/api/event/stream"),
        ):
            pytest.fail("guard accepted WebSocket handshake")
        assert closed.value.code == 4403


@pytest.mark.parametrize("method", ["GET", "HEAD", "OPTIONS"])
@pytest.mark.parametrize("path", [ROOT, "/local/remote-proxy/one/api/app"])
def test_safe_methods_validate_present_origin(tmp_path: Path, method: str, path: str) -> None:
    app = FastAPI()
    mount_remote_peers(app, tmp_path)

    with TestClient(app, client=("127.0.0.1", 12345)) as client:
        native = client.request(method, path)
        assert native.status_code != 403
        local = client.request(method, path, headers={"Origin": "http://localhost:9080"})
        assert local.status_code == native.status_code
        for origins in (
            ["https://example.org"],
            ["null"],
            [""],
            ["http://localhost:65536"],
            ["http://localhost:9080", "http://localhost:9080"],
        ):
            headers = [("Origin", origin) for origin in origins]
            assert client.request(method, path, headers=headers).status_code == 403


def test_http_prepare_draft_lifecycle_and_delete_scope_aggregation(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    online = False
    expires = (datetime.now(UTC) + timedelta(minutes=2)).isoformat()
    gate_silent_auth_enabled = False

    def upstream(request: httpx.Request) -> httpx.Response:
        if not online:
            raise httpx.ConnectError("offline", request=request)
        if request.method == "GET" and request.url.path == "/lan/access":
            state = "authorized" if "authorization" in request.headers else "unpaired"
            return httpx.Response(
                200,
                json={"state": state, "serverDeviceId": "work-pc-9", "label": "Workstation-9"},
            )
        if request.method == "POST" and request.url.path == "/lan/auth/challenge":
            return httpx.Response(401, json={"code": "device_not_trusted"})
        if request.method == "POST" and request.url.path == "/lan/pairing":
            return httpx.Response(
                201,
                json={
                    "requestId": "req-lan-1",
                    "confirmCode": "123456",
                    "status": "pending",
                    "serverDeviceId": "work-pc-9",
                    "expiresAt": expires,
                },
            )
        if request.method == "POST" and request.url.path == "/lan/pairing/req-lan-1/claim":
            return httpx.Response(
                200,
                json={
                    "status": "claimed",
                    "serverDeviceId": "work-pc-9",
                    "grantId": "grant-lan-1",
                    "grantToken": "tok-lan-1",
                },
            )
        if request.method == "GET" and request.url.path == "/gate/access":
            return httpx.Response(200, json={"state": "unpaired", "serverDeviceId": "work-pc-9"})
        if request.method == "POST" and request.url.path == "/gate/auth/challenge":
            if not gate_silent_auth_enabled:
                return httpx.Response(401, json={"code": "device_not_trusted"})
            return httpx.Response(
                200,
                json={
                    "challengeId": "chl-gate-1",
                    "nonce": "nonce-gate-1",
                    "serverDeviceId": "work-pc-9",
                    "expiresAt": expires,
                },
            )
        if request.method == "POST" and request.url.path == "/gate/auth/exchange":
            return httpx.Response(
                200,
                headers={
                    "Set-Cookie": "conflua_grant_work-pc-9=tok-gate-1; Path=/; HttpOnly; Secure"
                },
                json={
                    "status": "authorized",
                    "serverDeviceId": "work-pc-9",
                    "grantId": "grant-gate-1",
                },
            )
        pytest.fail(f"Unexpected upstream request: {request.method} {request.url.path}")

    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.create_remote_peer_client",
        lambda: RemotePeerClient(transport=httpx.MockTransport(upstream)),
    )
    app = FastAPI()
    mount_remote_peers(app, tmp_path)
    register_exception_handlers(app)

    with TestClient(app, headers={"Origin": "http://localhost:9000"}) as client:
        # Offline LAN prepare rejects with 503 peer_offline and persists nothing
        offline_resp = client.post(
            f"{ROOT}/prepare", json={"mode": "lan", "baseUrl": "http://192.168.10.2:9080"}
        )
        assert offline_resp.status_code == 503
        assert offline_resp.json()["code"] == "peer_offline"
        assert client.get(ROOT).json()["targets"] == []

        # Online LAN prepare returns unpaired draft with remote hostname, zero DB writes
        online = True
        prep_resp = client.post(
            f"{ROOT}/prepare", json={"mode": "lan", "baseUrl": "http://192.168.10.2:9080"}
        )
        assert prep_resp.status_code == 200
        prep_body = prep_resp.json()
        assert prep_body["state"] == "unpaired"
        draft_target = prep_body["target"]
        assert draft_target["targetId"].startswith("draft-")
        assert draft_target["serverDeviceId"] == "work-pc-9"
        assert draft_target["label"] == "Workstation-9"
        assert client.get(ROOT).json()["targets"] == []

        # Canceling draft releases it with 204 and zero DB writes
        assert client.delete(f"{ROOT}/{draft_target['targetId']}").status_code == 204
        assert client.get(ROOT).json()["targets"] == []
        # Calling pairing on a deleted draft returns 410 pairing_expired
        expired_pair = client.post(f"{ROOT}/{draft_target['targetId']}/pairing")
        assert expired_pair.status_code == 410
        assert expired_pair.json()["code"] == "pairing_expired"

        # Prepare again, pair, and claim -> persists with remote label "Workstation-9"
        draft2 = client.post(
            f"{ROOT}/prepare", json={"mode": "lan", "baseUrl": "http://192.168.10.2:9080"}
        ).json()["target"]
        ticket = client.post(f"{ROOT}/{draft2['targetId']}/pairing").json()
        lan_claimed = client.post(
            f"{ROOT}/{draft2['targetId']}/pairing/{ticket['requestId']}/claim"
        ).json()["target"]
        assert not lan_claimed["targetId"].startswith("draft-")
        assert lan_claimed["label"] == "Workstation-9"
        assert len(client.get(ROOT).json()["targets"]) == 1

        # Gate channel for same device with silent auth authorizes & inherits "Workstation-9"
        gate_silent_auth_enabled = True
        gate_resp = client.post(
            f"{ROOT}/prepare",
            json={
                "mode": "gate",
                "baseUrl": "https://gate.example",
                "serverDeviceId": "work-pc-9",
            },
        )
        assert gate_resp.status_code == 200
        gate_body = gate_resp.json()
        assert gate_body["state"] == "authorized"
        gate_target = gate_body["target"]
        assert not gate_target["targetId"].startswith("draft-")
        assert gate_target["label"] == "Workstation-9"
        assert gate_target["hasGrant"] is True

        # PATCH renames both endpoints in one shot
        patch_resp = client.patch(
            f"{ROOT}/{gate_target['targetId']}", json={"label": "Lab Desktop"}
        )
        assert patch_resp.status_code == 200
        assert all(t["label"] == "Lab Desktop" for t in client.get(ROOT).json()["targets"])

        # Invalid scope query fails validation cleanly
        assert client.delete(f"{ROOT}/{gate_target['targetId']}?scope=invalid").status_code == 422

        # DELETE ?scope=device removes all endpoints for work-pc-9
        assert client.delete(f"{ROOT}/{gate_target['targetId']}?scope=device").status_code == 204
        assert client.get(ROOT).json()["targets"] == []
