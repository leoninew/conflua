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
            initial = client.get("/local/remote-access/state")
            assert initial.status_code == 200
            payload = initial.json()
            assert payload["config"]["enabled"] is True
            assert payload["config"]["gateUrl"] == "https://conflua.preflite.cn"
            assert len(payload["gateways"]) == 1
            gw_id = payload["gateways"][0]["id"]
            assert payload["gateways"][0]["label"] == "conflua.preflite.cn"

            duplicate = client.post(
                "/local/remote-access/gateways",
                json={"url": "https://conflua.preflite.cn/"},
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
                "enabled": False,
                "connectionStatus": "disabled",
                "lastError": None,
                "connectedAt": None,
                "pairingUrl": None,
            }

            # PATCH with enabled=true enables second gateway without disabling first gateway
            toggled_on = client.patch(
                f"/local/remote-access/gateways/{second_id}",
                json={"enabled": True},
            )
            assert toggled_on.status_code == 200
            assert [gw["enabled"] for gw in toggled_on.json()["gateways"]] == [True, True]
            assert toggled_on.json()["gateways"][1]["pairingUrl"] is not None

            # POST /select keeps other gateways enabled and updates summary gateUrl
            selected = client.post(f"/local/remote-access/gateways/{second_id}/select")
            assert selected.status_code == 200
            assert selected.json()["config"]["gateUrl"] == "https://office.gate.example"
            assert [gw["enabled"] for gw in selected.json()["gateways"]] == [True, True]

            # Deleting an enabled gateway returns 409; disabling it first allows deletion
            assert client.delete(f"/local/remote-access/gateways/{gw_id}").status_code == 409
            disabled_first = client.patch(
                f"/local/remote-access/gateways/{gw_id}",
                json={"enabled": False},
            )
            assert disabled_first.status_code == 200
            assert [gw["enabled"] for gw in disabled_first.json()["gateways"]] == [False, True]
            assert disabled_first.json()["gateways"][0]["connectionStatus"] == "disabled"
            assert disabled_first.json()["gateways"][0]["pairingUrl"] is None

            deleted = client.delete(f"/local/remote-access/gateways/{gw_id}")
            assert deleted.status_code == 200
            assert [gw["id"] for gw in deleted.json()["gateways"]] == [second_id]

            # Legacy POST /enabled false disables all, true re-enables first/current gateway
            all_off = client.post("/local/remote-access/enabled", json={"enabled": False})
            assert all_off.status_code == 200
            assert all_off.json()["config"]["enabled"] is False
            assert all_off.json()["gateways"][0]["enabled"] is False
            all_on = client.post("/local/remote-access/enabled", json={"enabled": True})
            assert all_on.status_code == 200
            assert all_on.json()["config"]["enabled"] is True
            assert all_on.json()["gateways"][0]["enabled"] is True

            assert client.post("/local/remote-access/gateways/missing/select").status_code == 404
            assert client.patch("/local/remote-access/gateways/missing", json={}).status_code == 404
            assert (
                client.patch(f"/local/remote-access/gateways/{second_id}", json={}).status_code
                == 400
            )
            assert (
                client.patch(
                    f"/local/remote-access/gateways/{second_id}",
                    json={"enabled": "true"},
                ).status_code
                == 422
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


def test_local_remote_access_lan_interfaces_http_validation_and_persistence(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(
        "conflua.bootstrap.remote_access.active_lan_interfaces",
        lambda: [
            LanInterface("127.0.0.1", "Wi-Fi"),
            LanInterface("10.0.0.1", "VPN", is_virtual=True),
        ],
    )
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
            assert (
                client.put("/local/remote-access/lan/config", json={"interfaces": None}).status_code
                == 400
            )
            assert (
                client.put(
                    "/local/remote-access/lan/config", json={"interfaces": ["   "]}
                ).status_code
                == 400
            )
            assert (
                client.put(
                    "/local/remote-access/lan/config", json={"interfaces": [123]}
                ).status_code
                == 422
            )

            disabled = client.put("/local/remote-access/lan/config", json={"interfaces": []})
            assert disabled.status_code == 200
            assert disabled.json()["lan"]["enabled"] is False
            assert disabled.json()["lan"]["enabledInterfaces"] == []
            assert disabled.json()["lan"]["status"] == "disabled"

            enabled = client.put(
                "/local/remote-access/lan/config",
                json={"interfaces": ["Wi-Fi"], "port": 19182},
            )
            assert enabled.status_code == 200
            lan = enabled.json()["lan"]
            assert lan["enabled"] is True
            assert lan["enabledInterfaces"] == ["Wi-Fi"]
            assert lan["addresses"][0]["enabled"] is True
            assert lan["addresses"][0]["isVirtual"] is False
            assert lan["addresses"][1]["enabled"] is False
            assert lan["addresses"][1]["isVirtual"] is True
    finally:
        runtime.close()
