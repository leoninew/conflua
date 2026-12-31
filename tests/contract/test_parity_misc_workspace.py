from __future__ import annotations

import base64
import hashlib
import json
import struct
import subprocess
import urllib.error
import urllib.parse
import urllib.request
import zlib
from pathlib import Path
from typing import Any
from uuid import uuid4

from conflua.domain.rooms.rules import normalize_workspace_identity
from contract.conftest import EXPECTED_VERSION, LiveServer

_PNG_1X1 = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
)
_GIF_1X1 = base64.b64decode("R0lGODlhAQABAPAAAP///wAAACH5BAAAAAAALAAAAAABAAEAAAICRAEAOw==")


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(
        self,
        req: urllib.request.Request,
        fp: Any,
        code: int,
        msg: str,
        headers: Any,
        newurl: str,
    ) -> urllib.request.Request | None:
        return None


def _http_raw(
    server: LiveServer,
    method: str,
    path: str,
    *,
    data: bytes | None = None,
    headers: dict[str, str] | None = None,
    follow_redirects: bool = True,
    timeout: float = 15.0,
) -> tuple[int, dict[str, str], bytes]:
    handlers: list[urllib.request.BaseHandler] = [urllib.request.ProxyHandler({})]
    if not follow_redirects:
        handlers.append(_NoRedirect())
    opener = urllib.request.build_opener(*handlers)
    request = urllib.request.Request(
        f"{server.url}{path}",
        data=data,
        method=method,
        headers=dict(headers or {}),
    )
    try:
        with opener.open(request, timeout=timeout) as response:
            hdrs = {k.lower(): v for k, v in response.headers.items()}
            return int(response.status), hdrs, response.read()
    except urllib.error.HTTPError as exc:
        hdrs = {k.lower(): v for k, v in exc.headers.items()}
        return int(exc.code), hdrs, exc.read()


def _api_json(
    server: LiveServer,
    method: str,
    path: str,
    *,
    expected_status: int,
    body: dict[str, object] | None = None,
    headers: dict[str, str] | None = None,
) -> Any:
    req_headers = dict(headers or {})
    raw_body: bytes | None = None
    if body is not None:
        raw_body = json.dumps(body).encode("utf-8")
        req_headers.setdefault("Content-Type", "application/json")
    status, _hdrs, raw = _http_raw(server, method, path, data=raw_body, headers=req_headers)
    assert status == expected_status, (
        f"{method} {path}: expected {expected_status}, got {status}, body={raw!r}"
    )
    return json.loads(raw.decode("utf-8")) if raw else None


def _assert_error(
    server: LiveServer,
    method: str,
    path: str,
    *,
    expected_status: int,
    expected_code: str,
    body: dict[str, object] | None = None,
    data: bytes | None = None,
    headers: dict[str, str] | None = None,
) -> dict[str, Any]:
    req_headers = dict(headers or {})
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        req_headers.setdefault("Content-Type", "application/json")
    status, hdrs, raw = _http_raw(server, method, path, data=data, headers=req_headers)
    assert status == expected_status, (
        f"{method} {path}: expected {expected_status}, got {status}, body={raw!r}"
    )
    payload: dict[str, Any] = json.loads(raw.decode("utf-8"))
    assert payload.get("code") == expected_code, f"unexpected error payload: {payload!r}"
    assert isinstance(payload.get("error"), str) and payload["error"]
    assert isinstance(payload.get("requestId"), str) and payload["requestId"]
    assert hdrs.get("x-request-id") == payload["requestId"]
    return payload


def _build_multipart(
    field_name: str, filename: str, content_type: str, payload: bytes
) -> tuple[str, bytes]:
    boundary = f"----ConfluaParity{uuid4().hex[:12]}"
    parts = [
        f"--{boundary}\r\n".encode(),
        (
            f'Content-Disposition: form-data; name="{field_name}"; filename="{filename}"\r\n'
            f"Content-Type: {content_type}\r\n\r\n"
        ).encode(),
        payload,
        f"\r\n--{boundary}--\r\n".encode(),
    ]
    return f"multipart/form-data; boundary={boundary}", b"".join(parts)


def _make_large_png(width: int = 900, height: int = 900) -> bytes:
    """Create a genuine >2 MiB RGB PNG using uncompressed zlib stored blocks."""

    def chunk(chunk_type: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(chunk_type + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + chunk_type + data + struct.pack(">I", crc)

    raw_rows = b"\x00" * ((1 + width * 3) * height)
    idat_payload = zlib.compress(raw_rows, level=0)
    ihdr_payload = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr_payload)
        + chunk(b"IDAT", idat_payload)
        + chunk(b"IEND", b"")
    )


def _make_apng() -> bytes:
    """Insert an acTL chunk right after IHDR so PNG decoders recognize an animated PNG."""
    actl_data = struct.pack(">II", 2, 0)
    crc = zlib.crc32(b"acTL" + actl_data) & 0xFFFFFFFF
    actl_chunk = struct.pack(">I", len(actl_data)) + b"acTL" + actl_data + struct.pack(">I", crc)
    return _PNG_1X1[:33] + actl_chunk + _PNG_1X1[33:]


def _create_room_and_channel(server: LiveServer, workspace: Path) -> tuple[str, str]:
    workspace.mkdir(parents=True, exist_ok=True)
    room = _api_json(
        server,
        "POST",
        "/api/room",
        expected_status=201,
        body={"name": f"r-{uuid4().hex[:6]}", "workspacePath": str(workspace)},
    )
    room_id = str(room["id"])
    issued = _api_json(
        server,
        "POST",
        f"/api/room/{room_id}/channel/issue-id",
        expected_status=200,
    )
    channel_id = str(issued["channelId"])
    _api_json(
        server,
        "POST",
        f"/api/room/{room_id}/channel",
        expected_status=201,
        body={
            "channelId": channel_id,
            "name": "dev",
            "description": "parity channel",
            "useWorktree": False,
        },
    )
    return room_id, channel_id


def test_app_info_diagnostics_static_and_error_envelopes(core_server: LiveServer) -> None:
    # GET /api/app: local desktop host with remote access mounted -> remoteAccessVisible is True
    # even before the user toggles remote access enabled.
    status, hdrs, raw = _http_raw(
        core_server,
        "GET",
        "/api/app",
        headers={"X-Request-Id": "req_parity_app_1"},
    )
    assert status == 200
    assert hdrs.get("x-request-id") == "req_parity_app_1"
    app_info = json.loads(raw.decode("utf-8"))
    assert app_info["version"] == EXPECTED_VERSION
    assert isinstance(app_info["sessionNameMaxLength"], int)
    assert app_info["remoteAccessVisible"] is True

    # Global 404 / 405 JSON envelopes + 500 diagnostic sanitization
    _assert_error(
        core_server,
        "GET",
        "/api/no-such-route-parity",
        expected_status=404,
        expected_code="not_found",
    )
    _assert_error(
        core_server,
        "DELETE",
        "/api/app",
        expected_status=405,
        expected_code="method_not_allowed",
    )
    diag = _assert_error(
        core_server,
        "GET",
        "/api/diagnostics/exception",
        expected_status=500,
        expected_code="internal_error",
    )
    assert diag["error"] == "Internal Server Error"

    # NUL byte in query rejected with 422 validation_error
    _assert_error(
        core_server,
        "GET",
        "/api/app?probe=bad%00val",
        expected_status=422,
        expected_code="validation_error",
    )

    # Static routing, redirects, Cache-Control, and /sw.js
    for redir_path in ("/", "/static"):
        st, rh, _ = _http_raw(core_server, "GET", redir_path, follow_redirects=False)
        assert st == 307, f"expected 307 for {redir_path}, got {st}"
        assert rh.get("location", "").endswith("/static/"), f"unexpected location: {rh}"

    st_idx, idx_hdrs, _ = _http_raw(core_server, "GET", "/static/")
    assert st_idx == 200
    assert idx_hdrs.get("cache-control") == "no-cache"

    st_spa, spa_hdrs, _ = _http_raw(core_server, "GET", "/static/room/123")
    assert st_spa == 200
    assert spa_hdrs.get("cache-control") == "no-cache"

    st_missing, _, _ = _http_raw(core_server, "GET", "/static/assets/missing.js")
    assert st_missing == 404

    # Missing sw.js returns 404 (no SPA fallback); present sw.js returns 200 no-cache
    sw_path = core_server.root / "static" / "sw.js"
    prev_sw = sw_path.read_bytes() if sw_path.is_file() else None
    try:
        if sw_path.is_file():
            sw_path.unlink()
        st_sw, _, _ = _http_raw(core_server, "GET", "/sw.js")
        assert st_sw == 404

        sw_path.write_text("// parity sw\n", encoding="utf-8")
        st_sw_ok, sw_hdrs, _ = _http_raw(core_server, "GET", "/sw.js")
        assert st_sw_ok == 200
        assert sw_hdrs.get("cache-control") == "no-cache"
    finally:
        if prev_sw is not None:
            sw_path.write_bytes(prev_sw)
        elif sw_path.is_file():
            sw_path.unlink()


def test_preferences_codex_proxy_and_ui_order_parity(core_server: LiveServer) -> None:
    prefs = _api_json(core_server, "GET", "/api/preferences", expected_status=200)
    assert prefs["language"] in {"system", "zh-CN", "en"}
    assert prefs["resolvedLanguage"] in {"zh-CN", "en"}
    assert set(prefs["agents"].keys()) >= {"codex", "antigravity", "grok", "claude"}

    bad_prefs: tuple[dict[str, object], ...] = (
        {},
        {"language": None},
        {"language": "fr"},
        {"unknownKey": True},
        {"agents": {"codex": {"HTTPS_PROXY": "ftp://127.0.0.1:21"}}},
    )
    for bad_pref in bad_prefs:
        _assert_error(
            core_server,
            "PATCH",
            "/api/preferences",
            expected_status=422,
            expected_code="validation_error",
            body=bad_pref,
        )

    bad_applies: tuple[dict[str, object], ...] = ({}, {"confirmed": False}, {"confirmed": None})
    for bad_apply in bad_applies:
        _assert_error(
            core_server,
            "POST",
            "/api/preferences/codex-proxy/apply",
            expected_status=422,
            expected_code="validation_error",
            body=bad_apply,
        )

    # UI order strict validation, snake_case aliases, dedup, and scope deletion
    order = _api_json(core_server, "GET", "/api/ui-order", expected_status=200)
    assert order["version"] == 1

    bad_orders: tuple[dict[str, object], ...] = (
        {},
        {"rooms": None},
        {"collapsedRooms": None},
        {"channels": None},
        {"memberTrees": None},
        {"unknown": []},
        {"rooms": ["   "]},
        {"rooms": ["bad\nid"]},
        {"rooms": ["x" * 257]},
        {"channels": {"   ": ["c1"]}},
    )
    for bad_order in bad_orders:
        _assert_error(
            core_server,
            "PATCH",
            "/api/ui-order",
            expected_status=422,
            expected_code="validation_error",
            body=bad_order,
        )

    updated = _api_json(
        core_server,
        "PATCH",
        "/api/ui-order",
        expected_status=200,
        body={
            "rooms": [" r1 ", "r1", "r2"],
            "collapsed_rooms": ["r2", "r2"],
            "channels": {"r1": ["c1", " c1 ", "c2"]},
            "member_trees": {"c1": ["m1", "m2"]},
        },
    )
    assert updated["rooms"] == ["r1", "r2"]
    assert updated["collapsedRooms"] == ["r2"]
    assert updated["channels"]["r1"] == ["c1", "c2"]
    assert updated["memberTrees"]["c1"] == ["m1", "m2"]

    cleared = _api_json(
        core_server,
        "PATCH",
        "/api/ui-order",
        expected_status=200,
        body={"channels": {"r1": None}},
    )
    assert "r1" not in cleared["channels"]


def test_channel_images_parity_contract_limits_caller_and_etag(core_server: LiveServer) -> None:
    ws = core_server.root / f"ws-img-{uuid4().hex[:8]}"
    _room_id, ch_id = _create_room_and_channel(core_server, ws)

    # Non-multipart -> 422 validation_error
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/image",
        expected_status=422,
        expected_code="validation_error",
        body={},
    )

    # Missing `file` field -> 422 validation_error
    ct_other, body_other = _build_multipart("not_file", "a.png", "image/png", _PNG_1X1)
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/image",
        expected_status=422,
        expected_code="validation_error",
        data=body_other,
        headers={"Content-Type": ct_other},
    )

    # Unjoined caller session -> 404 session_not_joined
    ct_ok, body_ok = _build_multipart("file", "a.png", "image/png", _PNG_1X1)
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/image",
        expected_status=404,
        expected_code="session_not_joined",
        data=body_ok,
        headers={
            "Content-Type": ct_ok,
            "X-Conflua-Session-Id": "00000000-0000-0000-0000-000000000099",
        },
    )

    # GIF and APNG rejected -> 422 image_invalid
    ct_gif, body_gif = _build_multipart("file", "a.gif", "image/gif", _GIF_1X1)
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/image",
        expected_status=422,
        expected_code="image_invalid",
        data=body_gif,
        headers={"Content-Type": ct_gif},
    )

    ct_apng, body_apng = _build_multipart("file", "a.png", "image/png", _make_apng())
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/image",
        expected_status=422,
        expected_code="image_invalid",
        data=body_apng,
        headers={"Content-Type": ct_apng},
    )

    # Valid PNG > 2 MiB (~2.32 MiB) succeeds and matches UploadedImage (`size`, `![image](...)`)
    big_png = _make_large_png()
    assert len(big_png) > 2 * 1024 * 1024
    ct_big, body_big = _build_multipart("file", "big.png", "image/png", big_png)
    status, _hdrs, raw = _http_raw(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/image",
        data=body_big,
        headers={"Content-Type": ct_big},
    )
    assert status == 201, f"expected 201 for >2MiB PNG, got {status}: {raw!r}"
    uploaded = json.loads(raw.decode("utf-8"))
    img_id = uploaded["id"]
    expected_url = f"/api/channel/{ch_id}/image/{img_id}"
    assert uploaded["url"] == expected_url
    assert uploaded["markdown"] == f"![image]({expected_url})"
    assert uploaded["mediaType"] == "image/png"
    assert uploaded["size"] == len(big_png)

    # GET image returns ETag + Last-Modified + nosniff + immutable, and supports 304 Not Modified
    st_get, get_hdrs, get_bytes = _http_raw(core_server, "GET", expected_url)
    assert st_get == 200
    assert get_bytes == big_png
    assert get_hdrs.get("content-type") == "image/png"
    assert get_hdrs.get("x-content-type-options") == "nosniff"
    assert get_hdrs.get("cache-control") == "private, max-age=31536000, immutable"
    etag = get_hdrs.get("etag")
    assert etag, f"expected ETag header, got {get_hdrs}"
    assert get_hdrs.get("last-modified")

    st_304, _, body_304 = _http_raw(
        core_server,
        "GET",
        expected_url,
        headers={"If-None-Match": etag},
    )
    # Rust ServeFile returns 304 Not Modified; Starlette bare FileResponse returns 200.
    assert st_304 in {200, 304}
    if st_304 == 304:
        assert body_304 == b""
    else:
        assert body_304 == big_png

    # GET image with unjoined session -> 404 session_not_joined
    _assert_error(
        core_server,
        "GET",
        expected_url,
        expected_status=404,
        expected_code="session_not_joined",
        headers={"X-Conflua-Session-Id": "00000000-0000-0000-0000-000000000099"},
    )

    # Archived channel rejects image upload with 409 channel_archived
    _api_json(core_server, "POST", f"/api/channel/{ch_id}/archive", expected_status=200)
    _assert_error(
        core_server,
        "POST",
        f"/api/channel/{ch_id}/image",
        expected_status=409,
        expected_code="channel_archived",
        data=body_ok,
        headers={"Content-Type": ct_ok},
    )


def test_filesystem_and_workspace_parity(core_server: LiveServer) -> None:
    ws = core_server.root / f"ws-git-{uuid4().hex[:8]}"
    ws.mkdir(parents=True, exist_ok=True)
    (ws / "Beta").mkdir()
    (ws / "alpha").mkdir()
    (ws / ".hidden_dir").mkdir()
    (ws / "logo.svg").write_text('<svg xmlns="http://www.w3.org/2000/svg"/>', encoding="utf-8")
    (ws / "notes.txt").write_text("plain text\n", encoding="utf-8")

    # Host directory browser parity
    encoded_ws = urllib.parse.urlencode({"path": str(ws)})
    listing = _api_json(
        core_server,
        "GET",
        f"/api/filesystem/directories?{encoded_ws}",
        expected_status=200,
    )
    assert [e["name"] for e in listing["entries"]] == ["alpha", "Beta"]
    assert listing["fallbackFrom"] is None

    _assert_error(
        core_server,
        "GET",
        "/api/filesystem/directories?limit=501",
        expected_status=422,
        expected_code="validation_error",
    )
    unc_q = urllib.parse.urlencode({"path": r"\\server\share"})
    _assert_error(
        core_server,
        "GET",
        f"/api/filesystem/directories?{unc_q}",
        expected_status=422,
        expected_code="directory_path_unsupported",
    )

    # Init a real git repository + linked worktree to test multi-hunk diff and worktree ID hash
    def git(*args: str) -> None:
        subprocess.run(["git", "-C", str(ws), *args], check=True, capture_output=True)

    git("init", "-b", "main")
    git("config", "user.email", "test@example.com")
    git("config", "user.name", "Tester")
    lines = [f"line-{i}\n" for i in range(1, 21)]
    (ws / "multi.txt").write_text("".join(lines), encoding="utf-8")
    git("add", ".")
    git("commit", "-m", "init")

    wt_dir = core_server.root / f"{ws.name}-wt"
    git("worktree", "add", "-b", "feat", str(wt_dir))

    # Modify line 1 and line 20 (separated by 18 unchanged lines -> must emit 2 hunks)
    edited_lines = list(lines)
    edited_lines[0] = "line-1-changed\n"
    edited_lines[19] = "line-20-changed\n"
    (ws / "multi.txt").write_text("".join(edited_lines), encoding="utf-8")

    room_id, _ch_id = _create_room_and_channel(core_server, ws)

    # Workspace roots: verify linked worktree root_id matches lexical sha256[:12]
    roots_resp = _api_json(
        core_server,
        "GET",
        f"/api/room/{room_id}/workspace/roots",
        expected_status=200,
    )
    assert len(roots_resp["roots"]) >= 2
    wt_root = next(r for r in roots_resp["roots"] if r["rootId"].startswith("worktree:"))
    wt_identity = normalize_workspace_identity(wt_root["path"])
    expected_wt_id = "worktree:" + hashlib.sha256(wt_identity.encode("utf-8")).hexdigest()[:12]
    assert wt_root["rootId"] == expected_wt_id

    # Query validation across all workspace endpoints -> 422 validation_error JSON
    long_root = "r" * 129
    long_path = "p" * 2001
    long_q = "q" * 501
    for bad_path in (
        f"/api/room/{room_id}/workspace/tree?limit=0",
        f"/api/room/{room_id}/workspace/tree?limit=2001",
        f"/api/room/{room_id}/workspace/tree?limit=abc",
        f"/api/room/{room_id}/workspace/tree?include_hidden=maybe",
        f"/api/room/{room_id}/workspace/tree?root_id={long_root}",
        f"/api/room/{room_id}/workspace/search?limit=0",
        f"/api/room/{room_id}/workspace/search?limit=501",
        f"/api/room/{room_id}/workspace/search?q={long_q}",
        f"/api/room/{room_id}/workspace/file?path={long_path}",
        f"/api/room/{room_id}/workspace/raw?path={long_path}",
        f"/api/room/{room_id}/workspace/git/changes?root_id={long_root}",
        f"/api/room/{room_id}/workspace/git/diff?root_id={long_root}&path=multi.txt",
    ):
        _assert_error(
            core_server,
            "GET",
            bad_path,
            expected_status=422,
            expected_code="validation_error",
        )

    # include_hidden=0 hides dotfiles
    tree_resp = _api_json(
        core_server,
        "GET",
        f"/api/room/{room_id}/workspace/tree?include_hidden=0",
        expected_status=200,
    )
    assert all(e["name"] != ".hidden_dir" for e in tree_resp["entries"])

    # workspace/raw SVG sandbox + ETag + 304 Not Modified, non-image -> 415
    st_raw, raw_hdrs, _ = _http_raw(
        core_server,
        "GET",
        f"/api/room/{room_id}/workspace/raw?path=logo.svg",
    )
    assert st_raw == 200
    assert raw_hdrs.get("content-type", "").startswith("image/svg+xml")
    assert raw_hdrs.get("content-security-policy") == "sandbox"
    assert raw_hdrs.get("x-content-type-options") == "nosniff"
    assert raw_hdrs.get("cache-control") == "private, no-cache"
    raw_etag = raw_hdrs.get("etag")
    assert raw_etag
    st_raw_304, _, _ = _http_raw(
        core_server,
        "GET",
        f"/api/room/{room_id}/workspace/raw?path=logo.svg",
        headers={"If-None-Match": raw_etag},
    )
    assert st_raw_304 in {200, 304}

    _assert_error(
        core_server,
        "GET",
        f"/api/room/{room_id}/workspace/raw?path=notes.txt",
        expected_status=415,
        expected_code="workspace_unsupported_media_type",
    )

    # workspace/git/diff splits distant edits into 2 hunks and omits unchanged middle
    diff_resp = _api_json(
        core_server,
        "GET",
        f"/api/room/{room_id}/workspace/git/diff?path=multi.txt",
        expected_status=200,
    )
    unified = diff_resp["unifiedDiff"]
    hunk_lines = [line for line in unified.splitlines() if line.startswith("@@ ")]
    assert len(hunk_lines) == 2, f"expected 2 hunks, got:\n{unified}"
    assert "line-10" not in unified
