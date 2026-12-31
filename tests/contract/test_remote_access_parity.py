from __future__ import annotations

import contextlib
import http.cookiejar
import json
import os
import re
import shutil
import socket
import subprocess
import time
import urllib.error
import urllib.request
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest

from contract.conftest import (
    _prepare_isolated_dirs,
    default_server_command,
    run_conflua_server,
    terminate_process,
)
from contract.support import (
    public_key_fingerprint,
    seed_remote_access_grant,
    seed_remote_access_identity,
)

REPO_ROOT = Path(__file__).resolve().parents[2]
_SIX_DIGIT_RE = re.compile(r"^[0-9]{6}$")


def _find_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])


def _target_server_command() -> tuple[str, ...]:
    return default_server_command()


def _http_call(
    url: str,
    *,
    method: str = "GET",
    headers: dict[str, str] | None = None,
    json_body: dict[str, Any] | None = None,
    timeout: float = 10.0,
    opener: urllib.request.OpenerDirector | None = None,
) -> tuple[int, dict[str, str], str]:
    active_opener = opener or urllib.request.build_opener(urllib.request.ProxyHandler({}))
    merged_headers = dict(headers or {})
    data: bytes | None = None
    if json_body is not None:
        data = json.dumps(json_body).encode("utf-8")
        merged_headers.setdefault("Content-Type", "application/json")
    request = urllib.request.Request(url, data=data, method=method, headers=merged_headers)
    try:
        with active_opener.open(request, timeout=timeout) as response:
            resp_headers = {k.lower(): v for k, v in response.headers.items()}
            return int(response.status), resp_headers, response.read().decode("utf-8")
    except urllib.error.HTTPError as exc:
        resp_headers = {k.lower(): v for k, v in exc.headers.items()}
        return int(exc.code), resp_headers, exc.read().decode("utf-8")


def _new_cookie_opener() -> tuple[http.cookiejar.CookieJar, urllib.request.OpenerDirector]:
    jar = http.cookiejar.CookieJar()
    opener = urllib.request.build_opener(
        urllib.request.ProxyHandler({}),
        urllib.request.HTTPCookieProcessor(jar),
    )
    return jar, opener


def _wait_until(predicate: Any, *, timeout: float = 15.0, interval: float = 0.1, desc: str) -> Any:
    deadline = time.monotonic() + timeout
    last_value: Any = None
    while time.monotonic() < deadline:
        last_value = predicate()
        if last_value:
            return last_value
        time.sleep(interval)
    raise AssertionError(f"Timed out waiting for {desc} (last={last_value!r})")


@contextlib.contextmanager
def _run_server(root: Path, *, extra_env: dict[str, str] | None = None) -> Iterator[dict[str, Any]]:
    _home, user_root, _static_dir, env = _prepare_isolated_dirs(root)
    if extra_env:
        env.update(extra_env)
    with run_conflua_server(
        root=root,
        user_root=user_root,
        env=env,
        command=_target_server_command(),
        label="remote-parity server",
    ) as server:
        yield {
            "url": server.url,
            "user_root": user_root,
            "root": root,
            "env": env,
        }


@pytest.fixture(scope="module")
def gate_binary() -> Path:
    override = os.environ.get("CONFLUA_GATE_BIN", "").strip()
    if override:
        override_path = Path(override).expanduser().resolve()
        if not override_path.is_file():
            raise AssertionError(f"CONFLUA_GATE_BIN points to missing executable: {override_path}")
        return override_path

    binary_name = "conflua-gate.exe" if os.name == "nt" else "conflua-gate"
    for profile in ("release", "debug"):
        candidate = REPO_ROOT / "target" / profile / binary_name
        if candidate.is_file():
            return candidate

    if shutil.which("cargo") is None:
        pytest.skip("Rust cargo toolchain is required for real gate end-to-end parity test")

    result = subprocess.run(
        ["cargo", "build", "-p", "conflua-gate", "--locked"],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        timeout=300.0,
        check=False,
    )
    if result.returncode != 0:
        raise AssertionError(
            f"Failed to build Rust conflua-gate (rc={result.returncode}): "
            f"{result.stderr or result.stdout}"
        )
    built_path = REPO_ROOT / "target" / "debug" / binary_name
    assert built_path.is_file(), f"Expected built binary at {built_path}"
    return built_path


@contextlib.contextmanager
def _run_gate(binary: Path, work_dir: Path) -> Iterator[str]:
    port = _find_free_port()
    origin = f"http://127.0.0.1:{port}"
    static_dir = work_dir / "gate-static"
    static_dir.mkdir(parents=True, exist_ok=True)
    (static_dir / "index.html").write_text("<html><body>gate</body></html>", encoding="utf-8")
    instances_file = work_dir / "gate-instances.json"
    process = subprocess.Popen(
        [
            str(binary),
            "serve",
            "--listen",
            f"127.0.0.1:{port}",
            "--public-origin",
            origin,
            "--static-dir",
            str(static_dir),
            "--instances-file",
            str(instances_file),
            "--allow-insecure-http",
            "--auto-register",
        ],
        cwd=work_dir,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
    )
    try:

        def _gate_ready() -> bool:
            try:
                status, _hdrs, _body = _http_call(f"{origin}/", timeout=2.0)
                return status == 200
            except (urllib.error.URLError, OSError, TimeoutError):
                return False

        _wait_until(_gate_ready, timeout=15.0, desc=f"conflua-gate on {origin}")
        yield origin
    finally:
        terminate_process(process)


def test_remote_access_state_etag_and_local_config(tmp_path: Path) -> None:
    with _run_server(tmp_path / "srv") as srv:
        base_url = srv["url"]
        status, headers, body = _http_call(f"{base_url}/local/remote-access/state")
        assert status == 200, body
        etag = headers.get("etag")
        assert etag

        state = json.loads(body)
        assert "config" in state
        assert "gateways" in state
        assert "connectionStatus" in state
        assert "pendingPairings" in state
        assert "grants" in state
        assert state["connectionStatus"] == "disabled"

        status_304, _hdrs_304, _body_304 = _http_call(
            f"{base_url}/local/remote-access/state",
            headers={"If-None-Match": etag},
        )
        assert status_304 == 304

        save_status, _hdrs, save_body = _http_call(
            f"{base_url}/local/remote-access/config",
            method="PUT",
            json_body={
                "gateUrl": "https://gate.example.com",
                "serverDeviceId": "parity-pc-0001",
                "enabled": False,
            },
        )
        assert save_status == 200, save_body
        saved_state = json.loads(save_body)
        assert saved_state["config"]["serverDeviceId"] == "parity-pc-0001"
        assert saved_state["config"]["gateUrl"] == "https://gate.example.com"
        assert saved_state["connectionStatus"] == "disabled"

        device_json_path = srv["user_root"] / "device.json"
        assert device_json_path.is_file()
        device_doc = json.loads(device_json_path.read_text(encoding="utf-8"))
        assert device_doc["deviceId"] == "parity-pc-0001"
        assert device_doc["keyAlgorithm"] == "ecdsa-p256"
        assert device_doc["publicKey"]
        assert device_doc["privateKey"]
        assert (srv["user_root"] / "remote_access.db").is_file()


def test_real_gate_pairing_proxy_and_revocation(gate_binary: Path, tmp_path: Path) -> None:
    gate_dir = tmp_path / "gate"
    gate_dir.mkdir(parents=True, exist_ok=True)
    with _run_gate(gate_binary, gate_dir) as gate_url, _run_server(tmp_path / "srv") as srv:
        base_url = srv["url"]
        server_device_id = "parity-gate-01"

        status, _hdrs, body = _http_call(
            f"{base_url}/local/remote-access/config",
            method="PUT",
            json_body={
                "gateUrl": gate_url,
                "serverDeviceId": server_device_id,
                "enabled": True,
            },
        )
        assert status == 200, body

        def _is_connected() -> bool:
            st, _h, b = _http_call(f"{base_url}/local/remote-access/state")
            return st == 200 and json.loads(b).get("connectionStatus") == "connected"

        _wait_until(_is_connected, timeout=15.0, desc="tunnel connected to real conflua-gate")

        _jar, browser = _new_cookie_opener()
        gate_headers = {
            "X-Conflua-Device": server_device_id,
            "Origin": gate_url,
        }

        st, _h, b = _http_call(f"{gate_url}/gate/access", headers=gate_headers, opener=browser)
        assert st == 200, b
        assert json.loads(b)["state"] == "unpaired"

        # Create 6-digit pairing request via real conflua-gate.
        st, _h, b = _http_call(
            f"{gate_url}/gate/pairing",
            method="POST",
            headers=gate_headers,
            json_body={"deviceLabel": "Contract Browser"},
            opener=browser,
        )
        assert st == 200, b
        ticket = json.loads(b)
        request_id = str(ticket["requestId"])
        confirm_code = str(ticket["confirmCode"])
        assert _SIX_DIGIT_RE.fullmatch(confirm_code)
        assert ticket["status"] == "pending"

        def _find_pending() -> dict[str, Any] | None:
            s_code, _h, raw = _http_call(f"{base_url}/local/remote-access/state")
            if s_code != 200:
                return None
            pending = json.loads(raw).get("pendingPairings", [])
            for item in pending:
                if item.get("requestId") == request_id:
                    return dict(item)
            return None

        pending_item = _wait_until(_find_pending, timeout=10.0, desc="pending pairing on server")
        assert pending_item["confirmCode"] == confirm_code

        # Approve locally and claim grant cookie through real conflua-gate.
        st, _h, b = _http_call(
            f"{base_url}/local/remote-access/pairings/{request_id}/approve",
            method="POST",
        )
        assert st == 200, b

        def _claim_approved() -> tuple[int, str] | None:
            c_status, _h, c_body = _http_call(
                f"{gate_url}/gate/pairing/{request_id}/claim",
                method="POST",
                headers=gate_headers,
                opener=browser,
            )
            if c_status == 200:
                return c_status, c_body
            return None

        _claim_status, claim_body = _wait_until(
            _claim_approved, timeout=10.0, desc="claim pairing through conflua-gate"
        )
        claimed = json.loads(claim_body)
        assert claimed["status"] == "claimed"
        grant_id = str(claimed["grantId"])

        # Access state now reports authorized, and /api/app proxies through real conflua-gate.
        st, _h, b = _http_call(f"{gate_url}/gate/access", headers=gate_headers, opener=browser)
        assert st == 200, b
        assert json.loads(b)["state"] == "authorized"

        st, _h, b = _http_call(
            f"{gate_url}/api/app?device={server_device_id}",
            headers=gate_headers,
            opener=browser,
        )
        assert st == 200, b
        app_payload = json.loads(b)
        assert isinstance(app_payload, dict)

        # Grant appears in local remote-access state.
        st, _h, b = _http_call(f"{base_url}/local/remote-access/state")
        assert st == 200, b
        grants = json.loads(b).get("grants", [])
        assert any(g.get("grantId") == grant_id and g.get("status") == "active" for g in grants)

        # Revoke locally and verify old credential is rejected immediately.
        st, _h, b = _http_call(
            f"{base_url}/local/remote-access/grants/{grant_id}/revoke",
            method="POST",
        )
        assert st == 200, b

        st, _h, b = _http_call(f"{gate_url}/gate/access", headers=gate_headers, opener=browser)
        assert st == 200, b
        assert json.loads(b)["state"] == "revoked"

        st, _h, _b = _http_call(
            f"{gate_url}/api/app?device={server_device_id}",
            headers=gate_headers,
            opener=browser,
        )
        assert st == 401


def test_python_seeded_identity_and_db_continue_working_through_gate(
    gate_binary: Path, tmp_path: Path
) -> None:
    gate_dir = tmp_path / "gate"
    gate_dir.mkdir(parents=True, exist_ok=True)
    srv_root = tmp_path / "srv"
    _home, user_root, _static_dir, _env = _prepare_isolated_dirs(srv_root)

    # Seed v2 device.json and remote_access.db with a pre-existing active grant.
    server_device_id, public_key = seed_remote_access_identity(user_root, hostname="legacy-py")
    expected_fp = public_key_fingerprint(public_key)
    raw_grant_token = "legacy-python-grant-token-1234567890"
    seed_remote_access_grant(
        user_root / "remote_access.db",
        grant_id="grant_py_seeded",
        server_device_id=server_device_id,
        device_label="Seeded Phone",
        raw_token=raw_grant_token,
        access_mode="gate",
    )

    with _run_gate(gate_binary, gate_dir) as gate_url:
        # Enable remote access pointing at the live conflua-gate via preferences.json.
        prefs_path = user_root / "preferences.json"
        prefs_path.write_text(
            json.dumps(
                {
                    "language": "en",
                    "theme": "system",
                    "remoteAccess": {
                        "enabled": True,
                        "gateUrl": gate_url,
                        "gateways": [
                            {
                                "id": "gw_seeded",
                                "label": "Local Gate",
                                "url": gate_url,
                                "enabled": True,
                            }
                        ],
                    },
                }
            ),
            encoding="utf-8",
        )

        with _run_server(
            srv_root,
            extra_env={"CONFLUA_REMOTE_ACCESS__ENABLED": "true"},
        ) as srv:
            base_url = srv["url"]

            def _is_connected() -> bool:
                st, _h, b = _http_call(f"{base_url}/local/remote-access/state")
                return st == 200 and json.loads(b).get("connectionStatus") == "connected"

            _wait_until(_is_connected, timeout=15.0, desc="seeded server connected to gate")

            st, _h, b = _http_call(f"{base_url}/local/remote-access/state")
            assert st == 200, b
            state = json.loads(b)
            assert state["config"]["serverDeviceId"] == server_device_id
            assert any(
                g.get("grantId") == "grant_py_seeded" and g.get("status") == "active"
                for g in state.get("grants", [])
            )

            # Verify pre-seeded grant token authorizes immediately through conflua-gate.
            gate_headers = {
                "X-Conflua-Device": server_device_id,
                "Origin": gate_url,
                "Cookie": f"conflua_grant_{server_device_id}={raw_grant_token}",
            }
            st, _h, b = _http_call(f"{gate_url}/gate/access", headers=gate_headers)
            assert st == 200, b
            assert json.loads(b)["state"] == "authorized"

            st, _h, b = _http_call(
                f"{gate_url}/api/app?device={server_device_id}",
                headers=gate_headers,
            )
            assert st == 200, b

            # Confirm device.json public key fingerprint was preserved intact.
            after_doc = json.loads((user_root / "device.json").read_text(encoding="utf-8"))
            assert public_key_fingerprint(after_doc["publicKey"]) == expected_fp
