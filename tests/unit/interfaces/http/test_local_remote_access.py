from pathlib import Path

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient
from starlette.types import Receive, Scope, Send

from conflua.bootstrap.config import load_settings
from conflua.bootstrap.remote_access import DesktopRemoteAccessBridge, create_desktop_remote_access
from conflua.infrastructure.remote_access.lan_network import LanInterface
from conflua.interfaces.http.local_remote_access import router


def test_local_remote_access_state_etag_and_on_demand_refresh(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    interfaces = [LanInterface("192.168.1.10", "Wi-Fi")]
    calls = 0
    now = 50.0

    def fake_interfaces() -> list[LanInterface]:
        nonlocal calls
        calls += 1
        return list(interfaces)

    monkeypatch.setattr("conflua.bootstrap.remote_access.active_lan_interfaces", fake_interfaces)
    runtime = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=load_settings(),
    )
    bridge = DesktopRemoteAccessBridge(
        runtime.service, lan_interfaces_ttl_seconds=15.0, monotonic_fn=lambda: now
    )
    app = FastAPI()
    app.state.local_remote_access = bridge
    app.include_router(router)
    try:
        with TestClient(app) as client:
            first = client.get("/local/remote-access/state")
            assert first.status_code == 200
            assert first.headers["cache-control"] == "private, no-cache"
            etag = first.headers["etag"]
            assert calls == 1

            not_modified = client.get(
                "/local/remote-access/state",
                headers={"If-None-Match": etag},
            )
            assert not_modified.status_code == 304
            assert not_modified.content == b""
            assert not_modified.headers["etag"] == etag
            assert calls == 1

            weak_match = client.get(
                "/local/remote-access/state",
                headers={"If-None-Match": f'"other", W/{etag}'},
            )
            assert weak_match.status_code == 304

            interfaces = [LanInterface("192.168.1.99", "Ethernet")]
            still_cached = client.get(
                "/local/remote-access/state",
                headers={"If-None-Match": etag},
            )
            assert still_cached.status_code == 304
            assert calls == 1

            refreshed = client.get(
                "/local/remote-access/state",
                params={"refresh": "true"},
                headers={"If-None-Match": etag},
            )
            assert refreshed.status_code == 200
            assert calls == 2
            assert refreshed.headers["etag"] != etag
            assert [item["host"] for item in refreshed.json()["lan"]["addresses"]] == [
                "192.168.1.99"
            ]
    finally:
        bridge.close()
        runtime.close()


def test_local_remote_access_guards_remote_non_loopback_and_cross_origin(
    tmp_path: Path,
) -> None:
    runtime = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=load_settings(),
    )
    app = FastAPI()
    app.state.local_remote_access = runtime.bridge
    app.include_router(router)

    async def remote_ingress(scope: Scope, receive: Receive, send: Send) -> None:
        await app({**scope, "conflua_remote": True}, receive, send)

    try:
        with TestClient(remote_ingress) as remote_client:
            assert remote_client.get("/local/remote-access/state").status_code == 403
        with TestClient(app, client=("192.168.1.50", 12345)) as lan_client:
            assert lan_client.get("/local/remote-access/state").status_code == 403
        with TestClient(app, headers={"Origin": "https://evil.example"}) as cross_origin_client:
            assert (
                cross_origin_client.post(
                    "/local/remote-access/enabled", json={"enabled": False}
                ).status_code
                == 403
            )
    finally:
        runtime.close()


def test_local_remote_access_gateway_http_endpoints(tmp_path: Path) -> None:
    runtime = create_desktop_remote_access(
        app=FastAPI(),
        loop=None,
        user_root=tmp_path,
        settings=load_settings(),
    )
    app = FastAPI()
    app.state.local_remote_access = runtime.bridge
    app.include_router(router)
    try:
        with TestClient(app) as client:
            added = client.post(
                "/local/remote-access/gateways",
                json={"url": "https://conflua.preflite.cn/", "activate": True},
            )
            assert added.status_code == 200
            payload = added.json()
            assert payload["config"]["enabled"] is True
            assert payload["config"]["gateUrl"] == "https://conflua.preflite.cn"
            assert len(payload["gateways"]) == 1
            gw_id = payload["gateways"][0]["id"]
            assert payload["gateways"][0]["label"] == "conflua.preflite.cn"

            duplicate = client.post(
                "/local/remote-access/gateways",
                json={"url": "https://conflua.preflite.cn"},
            )
            assert duplicate.status_code == 409

            in_use_delete = client.delete(f"/local/remote-access/gateways/{gw_id}")
            assert in_use_delete.status_code == 409

            second = client.post(
                "/local/remote-access/gateways",
                json={"url": "https://gate2.example", "label": "Second", "activate": False},
            )
            assert second.status_code == 200
            second_id = second.json()["gateways"][1]["id"]

            updated = client.patch(
                f"/local/remote-access/gateways/{second_id}",
                json={"label": "Office Gate", "url": "https://office.gate.example/"},
            )
            assert updated.status_code == 200
            assert updated.json()["gateways"][1] == {
                "id": second_id,
                "label": "Office Gate",
                "url": "https://office.gate.example",
            }

            selected = client.post(f"/local/remote-access/gateways/{second_id}/select")
            assert selected.status_code == 200
            assert selected.json()["config"]["gateUrl"] == "https://office.gate.example"

            deleted = client.delete(f"/local/remote-access/gateways/{gw_id}")
            assert deleted.status_code == 200
            assert [gw["id"] for gw in deleted.json()["gateways"]] == [second_id]

            assert client.post("/local/remote-access/gateways/missing/select").status_code == 404
            assert client.patch("/local/remote-access/gateways/missing", json={}).status_code == 404
            assert (
                client.patch(f"/local/remote-access/gateways/{second_id}", json={}).status_code
                == 400
            )
            assert (
                client.post(
                    "/local/remote-access/gateways",
                    json={"url": "https://x.example", "extra": 1},
                ).status_code
                == 422
            )
    finally:
        runtime.close()
