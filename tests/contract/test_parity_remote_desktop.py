from __future__ import annotations

import http.client
import json
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import DESKTOP_TOKEN_HEADER, LiveServer

ACTIVATION_TOKEN_HEADER = "X-Conflua-Activation-Token"


def _http_request(
    base_url: str,
    method: str,
    path: str,
    *,
    body: object | None = None,
    raw_body: bytes | None = None,
    headers: dict[str, str] | None = None,
    timeout: float = 10.0,
) -> tuple[int, dict[str, str], bytes]:
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    req_headers = dict(headers or {})
    data: bytes | None = raw_body
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        req_headers.setdefault("Content-Type", "application/json")
    request = urllib.request.Request(
        f"{base_url}{path}",
        data=data,
        method=method,
        headers=req_headers,
    )
    try:
        with opener.open(request, timeout=timeout) as response:
            hdrs = {k.lower(): v for k, v in response.headers.items()}
            return int(response.status), hdrs, response.read()
    except urllib.error.HTTPError as exc:
        hdrs = {k.lower(): v for k, v in exc.headers.items()}
        return int(exc.code), hdrs, exc.read()


def _json_request(
    base_url: str,
    method: str,
    path: str,
    *,
    expected_status: int,
    body: object | None = None,
    headers: dict[str, str] | None = None,
) -> tuple[dict[str, str], Any]:
    status, hdrs, raw = _http_request(base_url, method, path, body=body, headers=headers)
    assert status == expected_status, (
        f"{method} {path}: expected {expected_status}, got {status}, body={raw!r}"
    )
    payload = json.loads(raw.decode("utf-8")) if raw else None
    return hdrs, payload


def _assert_snapshot_shape(payload: Any) -> None:
    assert isinstance(payload, dict)
    for key in (
        "lan",
        "config",
        "gateways",
        "connectionStatus",
        "pendingPairings",
        "grants",
    ):
        assert key in payload, f"missing snapshot key {key!r} in {payload!r}"
    assert isinstance(payload["lan"], dict)
    assert isinstance(payload["config"], dict)
    assert isinstance(payload["gateways"], list)
    assert isinstance(payload["pendingPairings"], list)
    assert isinstance(payload["grants"], list)


def _desktop_headers(server: LiveServer) -> dict[str, str]:
    return {DESKTOP_TOKEN_HEADER: server.desktop_token}


def _read_activation_token(user_root: Path) -> str:
    runtime_path = user_root / "runtime.json"
    assert runtime_path.is_file(), f"runtime.json not found at {runtime_path}"
    data = json.loads(runtime_path.read_text(encoding="utf-8"))
    token = data.get("activationToken")
    assert isinstance(token, str) and token, f"invalid activationToken in {data!r}"
    return token


# ---------------------------------------------------------------------------
# /local/remote-access/*
# ---------------------------------------------------------------------------


def test_remote_access_state_etag_and_gateways_lifecycle(core_server: LiveServer) -> None:
    hdrs, state = _json_request(
        core_server.url,
        "GET",
        "/local/remote-access/state",
        expected_status=200,
    )
    _assert_snapshot_shape(state)
    etag = hdrs.get("etag")
    assert etag, f"missing ETag header: {hdrs}"
    assert "no-cache" in hdrs.get("cache-control", "")

    # Conditional GET returns 304 Not Modified with ETag
    status304, hdrs304, raw304 = _http_request(
        core_server.url,
        "GET",
        "/local/remote-access/state",
        headers={"If-None-Match": etag},
    )
    assert status304 == 304
    assert hdrs304.get("etag") == etag
    assert raw304 == b""

    # Refresh query parameter works
    _, refreshed = _json_request(
        core_server.url,
        "GET",
        "/local/remote-access/state?refresh=true",
        expected_status=200,
    )
    _assert_snapshot_shape(refreshed)

    # Reject cross-origin local administration on state-changing requests
    status_origin, _, _ = _http_request(
        core_server.url,
        "POST",
        "/local/remote-access/enabled",
        body={"enabled": False},
        headers={"Origin": "https://evil.example"},
    )
    assert status_origin == 403

    # Add gateway -> returns full snapshot
    _, after_add = _json_request(
        core_server.url,
        "POST",
        "/local/remote-access/gateways",
        expected_status=200,
        body={"label": "Primary Gate", "url": "https://gate-a.example.com"},
    )
    _assert_snapshot_shape(after_add)
    gw = next((g for g in after_add["gateways"] if g["label"] == "Primary Gate"), None)
    assert gw is not None
    gw_id = gw["id"]

    # Patch gateway URL updates gateUrl & returns full snapshot
    _, after_patch = _json_request(
        core_server.url,
        "PATCH",
        f"/local/remote-access/gateways/{gw_id}",
        expected_status=200,
        body={"url": "https://gate-b.example.com", "enabled": True},
    )
    _assert_snapshot_shape(after_patch)
    gw_b = next(g for g in after_patch["gateways"] if g["id"] == gw_id)
    assert gw_b["url"] == "https://gate-b.example.com"
    assert after_patch["config"]["gateUrl"] == "https://gate-b.example.com"

    # Disabling the last enabled gateway clears gateUrl and disables gate
    _, after_disable = _json_request(
        core_server.url,
        "PATCH",
        f"/local/remote-access/gateways/{gw_id}",
        expected_status=200,
        body={"enabled": False},
    )
    _assert_snapshot_shape(after_disable)
    assert after_disable["config"]["gateUrl"] == ""
    assert after_disable["config"]["enabled"] is False

    # Select gateway -> deleting enabled gateway returns 409; disabling then deleting returns 200
    _, after_select = _json_request(
        core_server.url,
        "POST",
        f"/local/remote-access/gateways/{gw_id}/select",
        expected_status=200,
    )
    _assert_snapshot_shape(after_select)
    assert after_select["config"]["gateUrl"] == "https://gate-b.example.com"

    status_del_active, _, _ = _http_request(
        core_server.url,
        "DELETE",
        f"/local/remote-access/gateways/{gw_id}",
    )
    assert status_del_active == 409

    _json_request(
        core_server.url,
        "PATCH",
        f"/local/remote-access/gateways/{gw_id}",
        expected_status=200,
        body={"enabled": False},
    )

    _, after_delete = _json_request(
        core_server.url,
        "DELETE",
        f"/local/remote-access/gateways/{gw_id}",
        expected_status=200,
    )
    _assert_snapshot_shape(after_delete)
    assert all(g["id"] != gw_id for g in after_delete["gateways"])

    # Missing pairing / grant -> 404
    status_app, _, _ = _http_request(
        core_server.url,
        "POST",
        "/local/remote-access/pairings/nonexistent-req/approve",
    )
    assert status_app == 404
    status_rej, _, _ = _http_request(
        core_server.url,
        "POST",
        "/local/remote-access/pairings/nonexistent-req/reject",
    )
    assert status_rej == 404
    status_rev, _, _ = _http_request(
        core_server.url,
        "POST",
        "/local/remote-access/grants/nonexistent-grant/revoke",
    )
    assert status_rev == 404


def test_remote_access_lan_config_validation(core_server: LiveServer) -> None:
    # Unknown field rejected with 422
    status_unk, _, _ = _http_request(
        core_server.url,
        "PUT",
        "/local/remote-access/lan/config",
        body={"enabled": False, "unknownField": 123},
    )
    assert status_unk == 422

    # Port below 1024 rejected with 422
    status_port, _, _ = _http_request(
        core_server.url,
        "PUT",
        "/local/remote-access/lan/config",
        body={"port": 80},
    )
    assert status_port == 422

    # Explicit null rejected (400 or 422)
    status_null, _, _ = _http_request(
        core_server.url,
        "PUT",
        "/local/remote-access/lan/config",
        body={"port": None},
    )
    assert status_null in (400, 422)

    # Loopback / non-private LAN host rejected with 400
    status_host, _, _ = _http_request(
        core_server.url,
        "PUT",
        "/local/remote-access/lan/config",
        body={"host": "127.0.0.1"},
    )
    assert status_host == 400


# ---------------------------------------------------------------------------
# /lan/* live pairing + approve/reject/revoke returning full snapshot (P0-1)
# ---------------------------------------------------------------------------


def test_lan_pairing_approve_reject_revoke_and_protocol(core_server: LiveServer) -> None:
    # Ensure LAN is enabled if host has private interfaces
    _, state = _json_request(
        core_server.url,
        "POST",
        "/local/remote-access/lan/enabled",
        expected_status=200,
        body={"enabled": True},
    )
    _assert_snapshot_shape(state)
    lan_url = state["lan"].get("pairingUrl")
    if not lan_url:
        # Host environment has no usable private IPv4 interface; skip live LAN listener checks.
        return

    try:
        # 1. /lan/access unauthenticated -> unpaired
        hdrs_acc, acc = _json_request(lan_url, "GET", "/lan/access", expected_status=200)
        assert acc["mode"] == "lan"
        assert acc["state"] == "unpaired"
        assert acc["serverDeviceId"]
        assert "no-store" in hdrs_acc.get("cache-control", "")

        # 2. 405 Method Not Allowed returns JSON envelope with X-Request-Id & no-store
        status_405, hdrs_405, raw_405 = _http_request(lan_url, "DELETE", "/lan/access")
        assert status_405 == 405
        assert hdrs_405.get("x-request-id")
        assert "no-store" in hdrs_405.get("cache-control", "")
        err_405 = json.loads(raw_405.decode("utf-8"))
        assert err_405["code"] == "method_not_allowed"

        # 3. Non-string deviceLabel rejected with 400
        status_bad_label, _, _ = _http_request(
            lan_url,
            "POST",
            "/lan/pairing",
            body={"deviceLabel": 12345},
        )
        assert status_bad_label == 400

        # 4. Invalid requestId chars on /lan/pairing/{id} -> 404
        status_bad_id, _, _ = _http_request(lan_url, "GET", "/lan/pairing/bad.id!")
        assert status_bad_id == 404

        # 5. /local/* via LAN gate rejected with 403 local_only
        status_local, _, raw_local = _http_request(lan_url, "GET", "/local/remote-access/state")
        assert status_local == 403
        assert json.loads(raw_local.decode("utf-8"))["code"] == "local_only"

        # 6. /api/* without grant -> 401 grant_missing
        status_api, _, raw_api = _http_request(lan_url, "GET", "/api/app")
        assert status_api == 401
        assert json.loads(raw_api.decode("utf-8"))["code"] == "grant_missing"

        # 7. Create pairing + REJECT -> returns full bridge snapshot (P0-1)
        claim_rej = f"claim_reject_{uuid4().hex}_{uuid4().hex}"
        _, ticket_rej = _json_request(
            lan_url,
            "POST",
            "/lan/pairing",
            expected_status=201,
            body={"deviceLabel": "Contract Reject Peer"},
            headers={"X-Conflua-Pairing-Claim": claim_rej},
        )
        req_id_rej = ticket_rej["requestId"]
        _, snap_after_rej = _json_request(
            core_server.url,
            "POST",
            f"/local/remote-access/pairings/{req_id_rej}/reject",
            expected_status=200,
        )
        _assert_snapshot_shape(snap_after_rej)
        assert all(p["requestId"] != req_id_rej for p in snap_after_rej["pendingPairings"])

        # 8. Create pairing + APPROVE -> returns full bridge snapshot (P0-1), then claim token
        claim_ok = f"claim_approve_{uuid4().hex}_{uuid4().hex}"
        _, ticket_ok = _json_request(
            lan_url,
            "POST",
            "/lan/pairing",
            expected_status=201,
            body={"deviceLabel": "Contract Approve Peer"},
            headers={"X-Conflua-Pairing-Claim": claim_ok},
        )
        req_id_ok = ticket_ok["requestId"]
        _, snap_after_app = _json_request(
            core_server.url,
            "POST",
            f"/local/remote-access/pairings/{req_id_ok}/approve",
            expected_status=200,
        )
        _assert_snapshot_shape(snap_after_app)
        assert len(snap_after_app["grants"]) >= 1
        grant_id = snap_after_app["grants"][0]["grantId"]

        _, claimed = _json_request(
            lan_url,
            "POST",
            f"/lan/pairing/{req_id_ok}/claim",
            expected_status=200,
            headers={
                "X-Conflua-Pairing-Claim": claim_ok,
                "X-Conflua-Claim-Format": "token",
            },
        )
        grant_token = claimed["grantToken"]
        assert isinstance(grant_token, str) and grant_token

        # 9. Authenticated /api/app succeeds via LAN gate
        _, app_info = _json_request(
            lan_url,
            "GET",
            "/api/app",
            expected_status=200,
            headers={"Authorization": f"Bearer {grant_token}"},
        )
        assert "version" in app_info

        # 10. REVOKE grant -> returns full bridge snapshot (P0-1) & invalidates token
        _, snap_after_rev = _json_request(
            core_server.url,
            "POST",
            f"/local/remote-access/grants/{grant_id}/revoke",
            expected_status=200,
        )
        _assert_snapshot_shape(snap_after_rev)
        revoked_entry = next(
            (g for g in snap_after_rev["grants"] if g["grantId"] == grant_id), None
        )
        assert revoked_entry is not None
        assert revoked_entry["status"] == "revoked"

        status_revoked, _, raw_revoked = _http_request(
            lan_url,
            "GET",
            "/api/app",
            headers={"Authorization": f"Bearer {grant_token}"},
        )
        assert status_revoked == 401
        assert json.loads(raw_revoked.decode("utf-8"))["code"] == "grant_revoked"
    finally:
        # Leave LAN disabled to keep server clean for subsequent tests
        _http_request(
            core_server.url,
            "POST",
            "/local/remote-access/lan/enabled",
            body={"enabled": False},
        )


# ---------------------------------------------------------------------------
# /local/remote-peers/* & /local/remote-proxy/*
# ---------------------------------------------------------------------------


def test_remote_peers_headers_validation_and_proxy_guards(core_server: LiveServer) -> None:
    # GET /local/remote-peers returns Cache-Control: no-store
    hdrs, peers = _json_request(
        core_server.url,
        "GET",
        "/local/remote-peers",
        expected_status=200,
    )
    assert "no-store" in hdrs.get("cache-control", "")
    assert isinstance(peers["targets"], list)
    assert isinstance(peers["localLabel"], str)

    # GET /local/remote-peers/projects returns Cache-Control: no-store & localDevice
    hdrs_proj, proj = _json_request(
        core_server.url,
        "GET",
        "/local/remote-peers/projects",
        expected_status=200,
    )
    assert "no-store" in hdrs_proj.get("cache-control", "")
    assert "localDevice" in proj and "peers" in proj
    assert isinstance(proj["localDevice"]["rooms"], list)

    # POST /local/remote-peers/prepare validation: empty baseUrl -> 400, >2048 chars -> 422
    status_empty, _, raw_empty = _http_request(
        core_server.url,
        "POST",
        "/local/remote-peers/prepare",
        body={"mode": "lan", "baseUrl": ""},
    )
    assert status_empty == 400
    assert json.loads(raw_empty.decode("utf-8"))["code"] == "invalid_peer_origin"

    status_long, _, raw_long = _http_request(
        core_server.url,
        "POST",
        "/local/remote-peers/prepare",
        body={"mode": "lan", "baseUrl": "http://192.168.1.2/" + "a" * 2050},
    )
    assert status_long == 422
    assert json.loads(raw_long.decode("utf-8"))["code"] == "validation_error"

    # PATCH /local/remote-peers/{id} validation: empty label -> 422
    status_rename, _, raw_rename = _http_request(
        core_server.url,
        "PATCH",
        "/local/remote-peers/nonexistent",
        body={"label": ""},
    )
    assert status_rename == 422
    assert json.loads(raw_rename.decode("utf-8"))["code"] == "validation_error"

    # DELETE /local/remote-peers/{id}?scope=invalid -> 422 validation_error (P1-7)
    status_scope, _, raw_scope = _http_request(
        core_server.url,
        "DELETE",
        "/local/remote-peers/nonexistent?scope=invalid",
    )
    assert status_scope == 422
    assert json.loads(raw_scope.decode("utf-8"))["code"] == "validation_error"

    # DELETE missing peer with valid scope -> 404 peer_not_found
    status_del404, _, raw_del404 = _http_request(
        core_server.url,
        "DELETE",
        "/local/remote-peers/nonexistent?scope=endpoint",
    )
    assert status_del404 == 404
    assert json.loads(raw_del404.decode("utf-8"))["code"] == "peer_not_found"

    # Proxy rejects dangerous sec-fetch-dest & service-worker headers -> 403 peer_resource_forbidden
    status_dest, _, raw_dest = _http_request(
        core_server.url,
        "GET",
        "/local/remote-proxy/any-target/api/app",
        headers={"Sec-Fetch-Dest": "document"},
    )
    assert status_dest == 403
    assert json.loads(raw_dest.decode("utf-8"))["code"] == "peer_resource_forbidden"

    status_sw, _, raw_sw = _http_request(
        core_server.url,
        "GET",
        "/local/remote-proxy/any-target/api/app",
        headers={"Service-Worker": "script"},
    )
    assert status_sw == 403
    assert json.loads(raw_sw.decode("utf-8"))["code"] == "peer_resource_forbidden"


# ---------------------------------------------------------------------------
# /local/desktop/*
# ---------------------------------------------------------------------------


def test_desktop_shell_window_state_and_activation_guard(core_server: LiveServer) -> None:
    # Missing desktop token -> 403
    status_no_tok, _, _ = _http_request(core_server.url, "GET", "/local/desktop/shell")
    assert status_no_tok == 403

    # Valid desktop token -> GET /local/desktop/shell
    _, shell = _json_request(
        core_server.url,
        "GET",
        "/local/desktop/shell",
        expected_status=200,
        headers=_desktop_headers(core_server),
    )
    for key in (
        "trayAvailable",
        "closeBehavior",
        "platform",
        "language",
        "backgroundColor",
        "messages",
    ):
        assert key in shell, f"missing shell key {key!r}: {shell!r}"

    # DELETE /local/desktop/shell/portable-migration
    _, mig = _json_request(
        core_server.url,
        "DELETE",
        "/local/desktop/shell/portable-migration",
        expected_status=200,
        headers=_desktop_headers(core_server),
    )
    assert mig["dismissed"] is True

    # PUT /local/desktop/shell/close-behavior (valid + invalid 400)
    _, cb = _json_request(
        core_server.url,
        "PUT",
        "/local/desktop/shell/close-behavior",
        expected_status=200,
        body={"behavior": "minimize_to_tray"},
        headers=_desktop_headers(core_server),
    )
    assert cb["closeBehavior"] == "minimize_to_tray"

    status_bad_cb, _, _ = _http_request(
        core_server.url,
        "PUT",
        "/local/desktop/shell/close-behavior",
        body={"behavior": "invalid-mode"},
        headers=_desktop_headers(core_server),
    )
    assert status_bad_cb == 400

    # PUT /local/desktop/window/geometry persists to user_root/desktop-window.json FILE (P0-2)
    _, geom = _json_request(
        core_server.url,
        "PUT",
        "/local/desktop/window/geometry",
        expected_status=200,
        body={"width": 1280, "height": 820, "x": 100, "y": 80, "maximized": False},
        headers=_desktop_headers(core_server),
    )
    assert geom["width"] == 1280
    assert geom["height"] == 820
    window_file = core_server.user_root / "desktop-window.json"
    assert window_file.is_file(), f"expected file at {window_file}, got dir={window_file.is_dir()}"

    # POST /local/desktop/activate uses X-Conflua-Activation-Token, NOT desktop token (P0-3)
    status_wrong_tok, _, _ = _http_request(
        core_server.url,
        "POST",
        "/local/desktop/activate",
        headers=_desktop_headers(core_server),
    )
    assert status_wrong_tok == 403

    activation_token = _read_activation_token(core_server.user_root)
    _, act = _json_request(
        core_server.url,
        "POST",
        "/local/desktop/activate",
        expected_status=200,
        headers={ACTIVATION_TOKEN_HEADER: activation_token},
    )
    assert act["status"] == "activated"


def test_desktop_tray_workspace_exit_update_and_events(core_server: LiveServer) -> None:
    headers = _desktop_headers(core_server)

    # GET /local/desktop/tray/icon: 0, 1 -> PNG; invalid -> 422 (P2-2)
    for query in ("", "?unread=0", "?unread=1"):
        status, hdrs, raw = _http_request(
            core_server.url,
            "GET",
            f"/local/desktop/tray/icon{query}",
            headers=headers,
        )
        assert status == 200
        assert hdrs.get("content-type") == "image/png"
        assert raw.startswith(b"\x89PNG\r\n\x1a\n")

    status_bad_tray, _, _ = _http_request(
        core_server.url,
        "GET",
        "/local/desktop/tray/icon?unread=abc",
        headers=headers,
    )
    assert status_bad_tray == 422

    # POST /local/desktop/workspace/* validation (P2-2) & not_found
    for path in (
        "/local/desktop/workspace/explorer",
        "/local/desktop/workspace/terminal",
        "/local/desktop/workspace/editor",
    ):
        st_empty, _, _ = _http_request(
            core_server.url, "POST", path, body={"roomId": ""}, headers=headers
        )
        assert st_empty == 422

    st_bad_line, _, _ = _http_request(
        core_server.url,
        "POST",
        "/local/desktop/workspace/editor",
        body={"roomId": "missing-room", "line": 0},
        headers=headers,
    )
    assert st_bad_line == 422

    st_bad_col, _, _ = _http_request(
        core_server.url,
        "POST",
        "/local/desktop/workspace/editor",
        body={"roomId": "missing-room", "column": 0},
        headers=headers,
    )
    assert st_bad_col == 422

    _, ed_nf = _json_request(
        core_server.url,
        "POST",
        "/local/desktop/workspace/editor",
        expected_status=200,
        body={"roomId": "nonexistent-room"},
        headers=headers,
    )
    assert ed_nf["status"] == "not_found"
    assert ed_nf["code"] == "room_not_found"

    # POST /local/desktop/dialog/initial-directory
    _, init_dir = _json_request(
        core_server.url,
        "POST",
        "/local/desktop/dialog/initial-directory",
        expected_status=200,
        body={"initialPath": str(core_server.root), "resolveCommand": False},
        headers=headers,
    )
    assert isinstance(init_dir["path"], str) and init_dir["path"]

    # Exit & update read endpoints
    _, active_sess = _json_request(
        core_server.url,
        "GET",
        "/local/desktop/exit/active-sessions",
        expected_status=200,
        headers=headers,
    )
    assert isinstance(active_sess["count"], int)
    assert isinstance(active_sess["sessionIds"], list)

    _, offline = _json_request(
        core_server.url,
        "POST",
        "/local/desktop/exit/notify-offline",
        expected_status=200,
        headers=headers,
    )
    assert offline["status"] == "ok"

    _, upd = _json_request(
        core_server.url,
        "GET",
        "/local/desktop/update/state",
        expected_status=200,
        headers=headers,
    )
    assert "status" in upd and "currentVersion" in upd

    # GET /local/desktop/events streams initial `: connected` SSE comment
    parsed = urllib.parse.urlparse(core_server.url)
    assert parsed.hostname is not None
    conn = http.client.HTTPConnection(parsed.hostname, parsed.port, timeout=5.0)
    try:
        conn.request("GET", "/local/desktop/events", headers=headers)
        resp = conn.getresponse()
        assert resp.status == 200
        assert "text/event-stream" in (resp.getheader("Content-Type") or "")
        first_line = resp.readline().decode("utf-8")
        assert first_line.strip() == ": connected"
    finally:
        conn.close()
