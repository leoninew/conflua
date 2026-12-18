import json
import logging
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Any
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
            ("GET", f"{ROOT}/projects"),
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


def test_http_lan_ip_drift_reprepares_without_409_deadlock_and_returns_409_on_stale_access(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    expires = (datetime.now(UTC) + timedelta(minutes=2)).isoformat()
    ip_owners: dict[str, tuple[str, str]] = {
        "192.168.10.10": ("pc-1", "Alpha"),
        "192.168.10.20": ("pc-2", "Beta"),
    }
    trusted_lan_devices: set[str] = set()
    lan_access_auth_headers: list[tuple[str, str | None]] = []
    req_seq = 0

    def upstream(request: httpx.Request) -> httpx.Response:
        nonlocal req_seq
        host = request.url.host or ""
        if request.method == "GET" and request.url.path == "/lan/access":
            dev_id, dev_label = ip_owners[host]
            auth = request.headers.get("authorization")
            lan_access_auth_headers.append((host, auth))
            state = "authorized" if auth == f"Bearer tok-{dev_id}" else "unpaired"
            return httpx.Response(
                200,
                json={"state": state, "serverDeviceId": dev_id, "label": dev_label},
            )
        if request.method == "GET" and request.url.path == "/gate/access":
            dev_id = request.headers["X-Conflua-Device"]
            state = "authorized" if "cookie" in request.headers else "unpaired"
            return httpx.Response(200, json={"state": state, "serverDeviceId": dev_id})
        if request.url.path == "/lan/auth/challenge":
            dev_id, _ = ip_owners[host]
            if dev_id not in trusted_lan_devices:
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
                    "grantToken": f"tok-{dev_id}-new",
                },
            )
        if request.url.path.endswith("/auth/challenge"):
            return httpx.Response(401, json={"code": "device_not_trusted"})
        if request.url.path.endswith("/pairing"):
            req_seq += 1
            dev_id = (
                request.headers["X-Conflua-Device"]
                if request.url.path.startswith("/gate/")
                else ip_owners[host][0]
            )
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
                    "serverDeviceId": dev_id,
                    "expiresAt": expires,
                },
            )
        if "/pairing/" in request.url.path and not request.url.path.endswith("/claim"):
            rid = request.url.path.split("/")[-1]
            dev_id = (
                request.headers["X-Conflua-Device"]
                if request.url.path.startswith("/gate/")
                else ip_owners[host][0]
            )
            return httpx.Response(
                200,
                json={
                    "requestId": rid,
                    "confirmCode": "123456",
                    "status": "approved",
                    "serverDeviceId": dev_id,
                    "expiresAt": expires,
                },
            )
        if request.url.path.endswith("/claim"):
            if request.url.path.startswith("/gate/"):
                dev_id = request.headers["X-Conflua-Device"]
                cookie = f"conflua_grant_{dev_id}=tok-gate-{dev_id}; Path=/; HttpOnly; Secure"
                return httpx.Response(
                    200,
                    headers={"Set-Cookie": cookie},
                    json={
                        "status": "claimed",
                        "serverDeviceId": dev_id,
                        "grantId": f"grant-{req_seq}",
                    },
                )
            dev_id, _ = ip_owners[host]
            return httpx.Response(
                200,
                json={
                    "status": "claimed",
                    "serverDeviceId": dev_id,
                    "grantId": f"grant-{req_seq}",
                    "grantToken": f"tok-{dev_id}",
                },
            )
        pytest.fail(f"Unexpected upstream request: {request.method} {request.url}")

    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.create_remote_peer_client",
        lambda: RemotePeerClient(transport=httpx.MockTransport(upstream)),
    )
    app = FastAPI()
    mount_remote_peers(app, tmp_path)
    register_exception_handlers(app)

    def pair_over_http(client: TestClient, payload: dict[str, object]) -> dict[str, Any]:
        draft = client.post(f"{ROOT}/prepare", json=payload).json()["target"]
        ticket = client.post(f"{ROOT}/{draft['targetId']}/pairing").json()
        claimed: dict[str, Any] = client.post(
            f"{ROOT}/{draft['targetId']}/pairing/{ticket['requestId']}/claim"
        ).json()["target"]
        return claimed

    with TestClient(app, headers={"Origin": "http://localhost:9000"}) as client:
        pc1_lan = pair_over_http(client, {"mode": "lan", "baseUrl": "http://192.168.10.10:9082"})
        pc2_gate = pair_over_http(
            client,
            {"mode": "gate", "baseUrl": "https://gate.example", "serverDeviceId": "pc-2"},
        )
        pc2_lan = pair_over_http(client, {"mode": "lan", "baseUrl": "http://192.168.10.20:9082"})

        # Swap IPs: pc-1 moves to .20, pc-2 moves to .10
        ip_owners["192.168.10.10"] = ("pc-2", "Beta")
        ip_owners["192.168.10.20"] = ("pc-1", "Alpha")
        trusted_lan_devices.add("pc-1")

        # Stale endpoint check returns 409 peer_device_changed
        stale_access = client.get(f"{ROOT}/{pc1_lan['targetId']}/access")
        assert stale_access.status_code == 409
        assert stale_access.json()["code"] == "peer_device_changed"

        # Re-preparing .20 (same /24) migrates pc-1 in-place via challenge auth (no old token sent)
        lan_access_auth_headers.clear()
        migrated = client.post(
            f"{ROOT}/prepare", json={"mode": "lan", "baseUrl": "http://192.168.10.20:9082"}
        )
        assert migrated.status_code == 200
        assert lan_access_auth_headers == [("192.168.10.20", None)]
        migrated_body = migrated.json()
        assert migrated_body["state"] == "authorized"
        assert migrated_body["target"]["targetId"] == pc1_lan["targetId"]
        assert migrated_body["target"]["baseUrl"] == "http://192.168.10.20:9082"

        remaining = client.get(ROOT).json()["targets"]
        remaining_ids = {t["targetId"] for t in remaining}
        assert remaining_ids == {pc1_lan["targetId"], pc2_gate["targetId"]}
        assert pc2_lan["targetId"] not in remaining_ids

        # Adding a different subnet for pc-1 keeps .20 intact as a second LAN endpoint
        ip_owners["10.20.30.10"] = ("pc-1", "Alpha")
        pc1_second_subnet = client.post(
            f"{ROOT}/prepare", json={"mode": "lan", "baseUrl": "http://10.20.30.10:9082"}
        )
        assert pc1_second_subnet.status_code == 200
        second_target = pc1_second_subnet.json()["target"]
        assert second_target["targetId"] != pc1_lan["targetId"]
        assert second_target["baseUrl"] == "http://10.20.30.10:9082"
        all_targets = client.get(ROOT).json()["targets"]
        assert {t["targetId"] for t in all_targets} == {
            pc1_lan["targetId"],
            second_target["targetId"],
            pc2_gate["targetId"],
        }


def test_http_local_remote_peers_projects_contract_and_secret_boundary(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    from pydantic import SecretStr

    from conflua.application.capabilities.ports import CapabilityDriver
    from conflua.application.delivery.ports import DeliveryDriver
    from conflua.application.dto.remote_peers import CreatePeerRequest
    from conflua.application.members.sessions import SessionDriver
    from conflua.bootstrap.http import build_app
    from conflua.bootstrap.settings import DatabaseSettings, DataSettings

    repo_dir = tmp_path / "workspace-conflua"
    (repo_dir / ".git").mkdir(parents=True)
    (repo_dir / ".git" / "config").write_text(
        '[remote "origin"]\n\turl = git@github.com:Preflite/Conflua.git\n',
        encoding="utf-8",
    )
    non_git_dir = tmp_path / "workspace-plain"
    non_git_dir.mkdir()

    secret_lan = "super-secret-lan-token"
    secret_gate = "super-secret-gate-token"
    remote_room_calls = 0

    def upstream(request: httpx.Request) -> httpx.Response:
        nonlocal remote_room_calls
        if request.method == "GET" and request.url.path == "/api/room":
            remote_room_calls += 1
            return httpx.Response(
                200,
                json=[
                    {
                        "id": "remote-room-1",
                        "name": "Conflua",
                        "workspacePath": "/Users/me/conflua",
                        "rawWorkspacePath": "/Users/me/conflua",
                        "repositoryKey": "github.com/preflite/conflua",
                    }
                ],
            )
        pytest.fail(f"Unexpected upstream request: {request.method} {request.url}")

    monkeypatch.setattr(
        "conflua.interfaces.http.local_remote_peers.socket.gethostname",
        lambda: "DESKTOP-HOME",
    )
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.create_remote_peer_client",
        lambda: RemotePeerClient(transport=httpx.MockTransport(upstream)),
    )

    data_dir = tmp_path / "data"
    base_settings = load_settings()
    settings = base_settings.model_copy(
        update={
            "data": DataSettings(directory=data_dir),
            "database": DatabaseSettings(
                url=SecretStr(f"sqlite+pysqlite:///{(data_dir / 'conflua.db').as_posix()}")
            ),
            "remote_access": base_settings.remote_access.model_copy(update={"visible": False}),
        }
    )
    app = build_app(
        settings=settings,
        session_driver=Mock(spec=SessionDriver),
        queue_driver=Mock(spec=DeliveryDriver),
        capability_driver=Mock(spec=CapabilityDriver),
        enable_local_remote_access=True,
        remote_user_root=tmp_path / "remote-root",
    )

    caplog.set_level(logging.DEBUG)
    with TestClient(app, headers={"Origin": "http://localhost:9000"}) as client:
        created_git = client.post(
            "/api/room", json={"name": "Conflua", "workspacePath": str(repo_dir)}
        )
        assert created_git.status_code == 201
        assert created_git.json()["repositoryKey"] == "github.com/preflite/conflua"

        created_plain = client.post(
            "/api/room", json={"name": "Plain", "workspacePath": str(non_git_dir)}
        )
        assert created_plain.status_code == 201
        assert created_plain.json()["repositoryKey"] is None

        # Seed authorized LAN + Gate targets for the same peer device
        peers_service = app.state.remote_peers
        gate = peers_service._store.upsert_peer(
            CreatePeerRequest("gate", "https://gate.example", "dev-mac", label="MacBook Pro")
        )
        gate = peers_service._store.save_peer_access(
            gate, "dev-mac", "authorized", "g-gate", secret_gate
        )
        lan = peers_service._store.upsert_peer(
            CreatePeerRequest("lan", "http://192.168.1.33:9080", "dev-mac")
        )
        lan = peers_service._store.save_peer_access(
            lan, "dev-mac", "authorized", "g-lan", secret_lan
        )

        resp = client.get(f"{ROOT}/projects")
        assert resp.status_code == 200
        assert resp.headers.get("cache-control") == "no-store"
        body = resp.json()
        assert set(body) == {"localDevice", "peers"}
        assert set(body["localDevice"]) == {"serverDeviceId", "label", "rooms"}
        assert body["localDevice"]["serverDeviceId"]
        assert body["localDevice"]["label"] == "DESKTOP-HOME"
        local_rooms_by_name = {room["name"]: room for room in body["localDevice"]["rooms"]}
        assert set(local_rooms_by_name["Conflua"]) == {
            "id",
            "name",
            "workspacePath",
            "rawWorkspacePath",
            "repositoryKey",
        }
        assert local_rooms_by_name["Conflua"]["repositoryKey"] == "github.com/preflite/conflua"
        assert local_rooms_by_name["Plain"]["repositoryKey"] is None

        assert len(body["peers"]) == 1
        peer = body["peers"][0]
        assert set(peer) == {
            "deviceKey",
            "serverDeviceId",
            "label",
            "liveStatus",
            "preferredTargetId",
            "targetIds",
            "rooms",
            "syncedAt",
        }
        assert peer["deviceKey"] == "device:dev-mac"
        assert peer["serverDeviceId"] == "dev-mac"
        assert peer["label"] == "MacBook Pro"
        assert peer["liveStatus"] == "online"
        assert peer["preferredTargetId"] == lan.target_id
        assert peer["targetIds"] == [lan.target_id, gate.target_id]
        assert peer["rooms"][0]["repositoryKey"] == "github.com/preflite/conflua"
        assert peer["syncedAt"] and peer["syncedAt"].endswith("Z")
        assert remote_room_calls == 2

        # Cached hit does not call upstream again; refresh=true forces re-fetch
        cached = client.get(f"{ROOT}/projects")
        assert cached.status_code == 200
        assert remote_room_calls == 2

        refreshed = client.get(f"{ROOT}/projects?refresh=true")
        assert refreshed.status_code == 200
        assert remote_room_calls == 4

        # Secret boundary: grant tokens never leak in response or logs
        for text in (resp.text, cached.text, refreshed.text, caplog.text):
            assert secret_lan not in text
            assert secret_gate not in text
            assert "grantToken" not in text

        # Deleting device clears peer_projects cache
        assert client.delete(f"{ROOT}/{gate.target_id}?scope=device").status_code == 204
        assert app.state.remote_peer_projects.cached_device_keys() == frozenset()
        after_delete = client.get(f"{ROOT}/projects")
        assert after_delete.status_code == 200
        assert after_delete.json()["peers"] == []
