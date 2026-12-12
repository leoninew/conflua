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
        created = client.post(ROOT, json={"mode": "lan", "baseUrl": "http://pc.local"})
        assert created.status_code == 201
        target = created.json()
        assert set(target) == {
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
        path = f"{ROOT}/{target['targetId']}"
        assert target["status"] == "unpaired" and target["hasGrant"] is False
        assert client.get(ROOT).json() == {"targets": [target], "localLabel": "DESKTOP-5C03B03"}
        renamed = client.patch(path, json={"label": "Office"})
        assert renamed.status_code == 200 and renamed.json()["label"] == "Office"
        assert client.get(f"{path}/access").json()["state"] == "unpaired"
        pairing = client.post(f"{path}/pairing")
        assert pairing.status_code == 201
        assert sent_labels == ["Conflua Desktop from DESKTOP-5C03B03"]
        assert client.post(f"{path}/pairing", json={}).status_code == 201
        assert sent_labels[-1] == "Conflua Desktop from DESKTOP-5C03B03"
        ticket = pairing.json()
        assert set(ticket) == set(pairing_ticket)
        assert ticket["confirmCode"] == "000007" and ticket["status"] == "pending"
        assert datetime.fromisoformat(ticket["expiresAt"]) == datetime.fromisoformat(expires)
        ticket_path = f"{path}/pairing/{ticket['requestId']}"
        poll = client.get(ticket_path)
        assert poll.status_code == 200 and poll.json() == {**ticket, "status": "approved"}
        claim = client.post(f"{ticket_path}/claim")
        assert claim.status_code == 200
        saved = claim.json()["target"]
        assert claim.json() == {"status": "claimed", "target": saved}
        assert set(saved) == set(target) and saved["hasGrant"] and saved["grantId"] == "grant-001"
        assert saved["serverDeviceId"] == "work-pc" and saved["status"] == "authorized"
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
            ("POST", ROOT),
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


def test_http_create_rename_and_delete_scope_aggregation(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    online = False

    def upstream(request: httpx.Request) -> httpx.Response:
        if not online:
            raise httpx.ConnectError("offline", request=request)
        if request.method == "GET" and request.url.path == "/lan/access":
            return httpx.Response(
                200,
                json={"state": "unpaired", "serverDeviceId": "work-pc-9", "label": "Workstation-9"},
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
        # Offline LAN add succeeds immediately with 201 and empty serverDeviceId
        offline_resp = client.post(
            ROOT, json={"mode": "lan", "baseUrl": "http://192.168.10.2:9080"}
        )
        assert offline_resp.status_code == 201
        offline_target = offline_resp.json()
        assert offline_target["serverDeviceId"] == ""
        assert offline_target["status"] == "unpaired"
        assert offline_target["label"] == "http://192.168.10.2:9080"

        # Online LAN add dedups and fills serverDeviceId + hostname
        online = True
        dedup_resp = client.post(ROOT, json={"mode": "lan", "baseUrl": "http://192.168.10.2:9080"})
        assert dedup_resp.status_code == 201
        dedup_target = dedup_resp.json()
        assert dedup_target["targetId"] == offline_target["targetId"]
        assert dedup_target["serverDeviceId"] == "work-pc-9"
        assert dedup_target["label"] == "Workstation-9"

        # Add Gate channel for same serverDeviceId without label -> inherits "Workstation-9"
        gate_resp = client.post(
            ROOT,
            json={
                "mode": "gate",
                "baseUrl": "https://gate.example",
                "serverDeviceId": "work-pc-9",
            },
        )
        assert gate_resp.status_code == 201
        gate_target = gate_resp.json()
        assert gate_target["label"] == "Workstation-9"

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
