from collections.abc import Iterator
from dataclasses import dataclass
from datetime import UTC, datetime, timedelta
from pathlib import Path

import pytest
from fastapi import FastAPI, Request
from fastapi.testclient import TestClient
from starlette.websockets import WebSocketDisconnect

from conflua.application.dto.remote_access import SaveLanConfigRequest
from conflua.application.remote_access.service import MAX_PAIRING_TTL, RemoteAccessService
from conflua.infrastructure.remote_access.lan_gate import (
    _TTL as LAN_PAIRING_TTL,
)
from conflua.infrastructure.remote_access.lan_gate import (
    LanAccessAsgiGate,
    LanAccessRuntime,
    LanConnectionRegistry,
    LanPairingBroker,
)
from conflua.infrastructure.remote_access.store import SqliteRemoteAccessStore

_ORIGIN = {"Origin": "http://testserver"}


@dataclass
class Harness:
    client: TestClient
    service: RemoteAccessService
    now: datetime
    store: SqliteRemoteAccessStore


@pytest.fixture
def lan(tmp_path: Path) -> Iterator[Harness]:
    store = SqliteRemoteAccessStore(tmp_path / "remote.db")
    service = RemoteAccessService(store, now_fn=lambda: harness.now)
    app = FastAPI()

    @app.api_route("/api/test", methods=["GET", "POST", "OPTIONS"])
    async def echo(request: Request) -> dict[str, object]:
        return {
            "remote": request.scope["conflua_remote"],
            "mode": request.scope["conflua_access_mode"],
            "header": request.headers.get("x-conflua-session-id"),
        }

    @app.get("/static/manifest.webmanifest")
    async def manifest() -> dict[str, str]:
        return {"name": "Conflua"}

    registry = LanConnectionRegistry()
    broker = LanPairingBroker(service, now=lambda: harness.now)
    gate = LanAccessAsgiGate(app, service, broker, registry)
    service.set_lan_runtime(LanAccessRuntime(broker, gate, registry))
    with TestClient(gate) as client:
        harness = Harness(client, service, datetime.now(UTC), store)
        service.save_lan_config(SaveLanConfigRequest(enabled=True))
        try:
            yield harness
        finally:
            broker.clear()
            store.close()


@pytest.mark.parametrize("transport", ["http", "websocket"])
def test_cross_origin_does_not_mark_grant_as_used(lan: Harness, transport: str) -> None:
    request_id = lan.client.post("/lan/pairing", json={}).json()["requestId"]
    approved = lan.service.approve_pairing(request_id)
    assert approved.grant and approved.device_token
    claimed = lan.client.post(f"/lan/pairing/{request_id}/claim", headers=_ORIGIN)
    assert claimed.status_code == 200
    headers = {
        "Origin": "http://testserver:1234",
        "Cookie": claimed.headers.get_list("set-cookie")[0].partition(";")[0],
    }
    if transport == "http":
        denied = lan.client.post("/api/test", headers=headers)
        assert denied.status_code == 403 and denied.json()["code"] == "origin_forbidden"
    else:
        with (
            lan.client.websocket_connect("/api/test", headers=headers) as stream,
            pytest.raises(WebSocketDisconnect) as closed,
        ):
            stream.receive_text()
        assert closed.value.code == 4403 and closed.value.reason == "origin_forbidden"
    grant = next(
        (g for g in lan.store.list_grants() if g.grant_id == approved.grant.grant_id), None
    )
    assert grant and grant.first_used_at is None and grant.last_seen_at is None
    assert lan.client.get("/api/test").status_code == 200
    used = next((g for g in lan.store.list_grants() if g.grant_id == approved.grant.grant_id), None)
    assert used and used.first_used_at is not None and used.last_seen_at is not None


@pytest.mark.parametrize("approved", [False, True])
def test_disable_invalidates_pairing_tickets(lan: Harness, approved: bool) -> None:
    request_id = lan.client.post("/lan/pairing", json={}).json()["requestId"]
    path = f"/lan/pairing/{request_id}"
    if approved:
        lan.service.approve_pairing(request_id)
    assert lan.client.get(path).status_code == 200
    lan.service.save_lan_config(SaveLanConfigRequest(enabled=False))
    assert lan.client.get(path).status_code == 410
    lan.service.save_lan_config(SaveLanConfigRequest(enabled=True))
    assert lan.client.post(path + "/claim", headers=_ORIGIN).status_code == 410
    assert lan.client.post("/lan/pairing", json={}).status_code == 201


def test_browser_pairing_approval_claim_origin_and_revocation(
    lan: Harness, monkeypatch: pytest.MonkeyPatch
) -> None:
    client = lan.client
    server_device_id = lan.service.get_config().server_device_id
    assert client.get("/lan/access").json()["state"] == "unpaired"
    assert client.get("/api/test").json()["code"] == "grant_missing"
    monkeypatch.setattr("secrets.randbelow", lambda _: 3)
    created = client.post("/lan/pairing", json={"deviceLabel": "Phone"}, headers=_ORIGIN)
    assert created.status_code == 201
    cookie = created.headers["set-cookie"]
    assert (
        "conflua_lan_pair_claim=" in cookie
        and "HttpOnly" in cookie
        and "Max-Age=120" in cookie
        and "Path=/lan/pairing" in cookie
    )
    assert LAN_PAIRING_TTL <= MAX_PAIRING_TTL
    assert timedelta(seconds=120) <= MAX_PAIRING_TTL
    ticket = created.json()
    path = "/lan/pairing/" + ticket["requestId"]
    assert ticket == {
        "status": "pending",
        "requestId": ticket["requestId"],
        "serverDeviceId": server_device_id,
        "confirmCode": "000003",
        "expiresAt": (lan.now + timedelta(seconds=120)).isoformat(),
    }
    assert client.get(path).json() == ticket
    assert client.get(path, headers={"X-Conflua-Pairing-Claim": "wrong"}).status_code == 410
    (pending,) = lan.service.get_snapshot().pending_pairings
    assert (
        pending.access_mode == "lan"
        and pending.confirm_code == "000003"
        and pending.device_label == "Phone"
    )
    approved = lan.service.approve_pairing(ticket["requestId"])
    assert approved.grant and approved.device_token
    assert client.get(path).json()["status"] == "approved"
    assert client.post(path + "/claim", headers={"Origin": "http://other"}).status_code == 403
    claimed = client.post(path + "/claim", headers={**_ORIGIN, "X-Conflua-Claim-Format": "token"})
    assert claimed.json() == {
        "status": "claimed",
        "grantId": approved.grant.grant_id,
        "serverDeviceId": server_device_id,
    }
    grant_cookie = claimed.headers.get_list("set-cookie")[0]
    assert all(
        attr in grant_cookie
        for attr in ["conflua_lan_grant=", "HttpOnly", "Max-Age=31536000", "SameSite=lax", "Path=/"]
    )
    assert "Secure" not in grant_cookie
    assert client.post(path + "/claim", headers=_ORIGIN).status_code == 410
    access = client.get("/lan/access").json()
    assert (
        access["state"] == "authorized"
        and access["serverDeviceId"] == server_device_id
        and access["mode"] == "lan"
        and access["label"]
    )
    assert client.get("/api/test", headers={"X-Conflua-Session-Id": "untrusted"}).json() == {
        "remote": True,
        "mode": "lan",
        "header": None,
    }
    for origin in [
        "",
        "null",
        "https://testserver",
        "http://testserver:90",
        "http://testserver/path",
    ]:
        denied = client.post("/api/test", headers={"Origin": origin} if origin else {})
        assert denied.status_code == 403 and denied.json()["code"] == "origin_forbidden"
    assert client.post("/api/test", headers=_ORIGIN).status_code == 200
    assert client.options("/api/test").status_code == 200
    lan.service.revoke_grant(approved.grant.grant_id)
    assert client.get("/lan/access").json()["state"] == "revoked"
    assert client.get("/api/test").json()["code"] == "grant_revoked"


def test_proxy_pairing_binds_header_and_returns_token_once(lan: Harness) -> None:
    client = lan.client
    headers = {"X-Conflua-Pairing-Claim": "a" * 43}
    created = client.post("/lan/pairing", json={}, headers=headers)
    request_id = created.json()["requestId"]
    path = "/lan/pairing/" + request_id
    client.cookies.clear()
    approved = lan.service.approve_pairing(request_id)
    assert client.get(path).status_code == 410
    assert (
        client.post(
            path + "/claim", headers={**_ORIGIN, "X-Conflua-Claim-Format": "token"}
        ).status_code
        == 410
    )
    assert client.get(path, headers=headers).json()["status"] == "approved"
    headers["X-Conflua-Claim-Format"] = "token"
    claim = client.post(path + "/claim", headers=headers)
    assert claim.json()["grantToken"] == approved.device_token and "set-cookie" not in claim.headers
    assert client.post(path + "/claim", headers=headers).status_code == 410
    bearer = {"Authorization": f"Bearer {approved.device_token}"}
    assert client.post("/api/test", headers=bearer).status_code == 200
    client.cookies.set("conflua_lan_grant", "invalid")
    assert client.get("/api/test", headers=bearer).status_code == 401
    assert client.get("/lan/access", headers=bearer).json()["state"] == "revoked"


def test_expiry_rejection_and_peer_ip_rate_window(lan: Harness) -> None:
    client = lan.client
    first = client.post("/lan/pairing", json={}).json()["requestId"]
    lan.service.reject_pairing(first)
    assert client.get("/lan/pairing/" + first).json()["status"] == "rejected"
    for attempt in range(9):
        created = client.post(
            "/lan/pairing", json={}, headers={"X-Forwarded-For": f"10.0.0.{attempt}"}
        )
        assert created.status_code == 201
    request_id = created.json()["requestId"]
    response = client.post("/lan/pairing", json={})
    assert response.status_code == 429 and response.json()["code"] == "pairing_rate_limited"
    assert response.headers["retry-after"] == "60"
    lan.service.approve_pairing(request_id)
    lan.now += timedelta(seconds=61)
    assert client.get("/lan/pairing/" + request_id).json()["status"] == "expired"
    assert client.post("/lan/pairing/" + request_id + "/claim", headers=_ORIGIN).status_code == 410
    pending = client.post("/lan/pairing", json={}).json()["requestId"]
    lan.now += timedelta(seconds=121)
    assert client.get("/lan/pairing/" + pending).json()["status"] == "expired"


def test_only_read_only_static_and_lan_routes_are_public(lan: Harness) -> None:
    client = lan.client
    for method in [client.get, client.head]:
        redirect = method("/", follow_redirects=False)
        assert redirect.status_code == 307 and redirect.headers["location"] == "/static/"
    assert client.get("/static/manifest.webmanifest").status_code == 200
    assert client.post("/static/manifest.webmanifest").status_code == 405
    assert client.get("/gate/access").status_code == 404
    for path in ["/local", "/local/remote-access/state"]:
        assert client.get(path).status_code == 403
    assert client.post("/lan/pairing", json=[], headers=_ORIGIN).status_code == 400
    assert client.post("/lan/pairing", content=b"x" * 5000).status_code == 413
    assert (
        client.post("/lan/pairing", json={}, headers={"Origin": "http://other"}).status_code == 403
    )


def test_lan_access_falls_back_to_server_device_id_when_hostname_unavailable(
    lan: Harness, monkeypatch: pytest.MonkeyPatch
) -> None:
    def _raise_hostname() -> str:
        raise OSError("hostname unavailable")

    monkeypatch.setattr(
        "conflua.infrastructure.remote_access.lan_gate.socket.gethostname",
        _raise_hostname,
    )
    payload = lan.client.get("/lan/access").json()
    assert payload["mode"] == "lan"
    assert payload["label"] == lan.service.get_config().server_device_id


def test_lan_pairing_broker_uses_lazy_expiry_without_spawning_timer_threads(
    lan: Harness, monkeypatch: pytest.MonkeyPatch
) -> None:
    import threading

    def forbid_timer(*_args: object, **_kwargs: object) -> object:
        raise AssertionError("LanPairingBroker must not spawn threading.Timer threads")

    monkeypatch.setattr(threading, "Timer", forbid_timer)

    created = lan.client.post("/lan/pairing", json={}, headers=_ORIGIN)
    assert created.status_code == 201
    request_id = created.json()["requestId"]
    approved = lan.service.approve_pairing(request_id)
    assert approved.approved is True

    # Before claim TTL (60s), ticket is approved
    assert lan.client.get(f"/lan/pairing/{request_id}").json()["status"] == "approved"

    # Past claim TTL, ticket expires lazily on lookup without any timer thread
    lan.now += timedelta(seconds=61)
    assert lan.client.get(f"/lan/pairing/{request_id}").json()["status"] == "expired"
    assert lan.client.post(f"/lan/pairing/{request_id}/claim", headers=_ORIGIN).status_code == 410

    # Past pending.expires_at + _WINDOW (180s), ticket is opportunistically pruned
    lan.now += timedelta(seconds=120)
    assert lan.client.get(f"/lan/pairing/{request_id}").status_code == 410


def test_disable_clears_auth_rate_limit_maps(lan: Harness) -> None:
    for _ in range(20):
        resp = lan.client.post(
            "/lan/auth/challenge",
            json={"clientDeviceId": "and-1111222233334444"},
            headers=_ORIGIN,
        )
        assert resp.status_code == 401
    assert (
        lan.client.post(
            "/lan/auth/challenge",
            json={"clientDeviceId": "and-1111222233334444"},
            headers=_ORIGIN,
        ).status_code
        == 429
    )
    lan.service.save_lan_config(SaveLanConfigRequest(enabled=False))
    lan.service.save_lan_config(SaveLanConfigRequest(enabled=True))
    assert (
        lan.client.post(
            "/lan/auth/challenge",
            json={"clientDeviceId": "and-1111222233334444"},
            headers=_ORIGIN,
        ).status_code
        == 401
    )
