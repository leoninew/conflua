from __future__ import annotations

import json
import os
from typing import Any

from contract.conftest import (
    REQUIRED_READY_KEYS,
    REQUIRED_WINDOW_KEYS,
    ContractTarget,
    IsolatedEnv,
    http_request,
    read_json_line,
    terminate_process,
)


def _assert_ready_payload(ready: dict[str, Any]) -> str:
    assert ready.get("event") == "ready"
    missing = REQUIRED_READY_KEYS - ready.keys()
    assert not missing, f"Missing required D02 ready fields: {sorted(missing)}"

    url = ready["url"]
    assert isinstance(url, str) and url.startswith("http://127.0.0.1:")

    window = ready["window"]
    assert isinstance(window, dict)
    missing_window = REQUIRED_WINDOW_KEYS - window.keys()
    assert not missing_window, f"Missing required ready.window fields: {sorted(missing_window)}"
    return url


def test_desktop_host_rejects_invalid_shell(
    contract_target: ContractTarget,
    isolated_env: IsolatedEnv,
) -> None:
    result = contract_target.run(
        ["desktop-host", "--shell", "pywebview", "--parent-pid", str(os.getpid())],
        env=isolated_env.env,
        cwd=isolated_env.root,
        timeout=15.0,
    )
    assert result.returncode != 0
    combined = (result.stdout + result.stderr).lower()
    assert "pywebview" in combined or "shell" in combined


def test_desktop_host_d02_ready_omits_legacy_local_desktop_routes(
    contract_target: ContractTarget,
    isolated_env: IsolatedEnv,
) -> None:
    process = contract_target.popen(
        ["desktop-host", "--shell", "tauri", "--parent-pid", str(os.getpid())],
        env=isolated_env.env,
        cwd=isolated_env.root,
    )
    try:
        ready = read_json_line(process, timeout=30.0, label="D02 ready")
        url = _assert_ready_payload(ready)

        status_health, body_health = http_request(f"{url}/healthz")
        assert status_health == 200
        assert json.loads(body_health)["status"] == "ok"

        status_remote, _ = http_request(f"{url}/local/remote-access/state")
        assert status_remote == 200

        # Legacy /local/desktop/* HTTP routes are retired (migrated to Tauri native IPC).
        status_legacy, _ = http_request(f"{url}/local/desktop/shell")
        assert status_legacy == 404

        assert process.stdin is not None
        process.stdin.close()

        stopped = read_json_line(process, timeout=15.0, label="D02 stopped")
        assert stopped == {"event": "stopped"}

        assert process.stdout is not None
        trailing = process.stdout.read()
        assert trailing == "", f"Unexpected trailing stdout after stopped: {trailing!r}"
        exit_code = process.wait(timeout=15.0)
        assert exit_code == 0, f"Unexpected desktop-host exit code: {exit_code}"
    finally:
        terminate_process(process)


def test_desktop_host_stdin_eof_emits_stopped(
    contract_target: ContractTarget,
    isolated_env: IsolatedEnv,
) -> None:
    process = contract_target.popen(
        ["desktop-host", "--shell", "tauri", "--parent-pid", str(os.getpid())],
        env=isolated_env.env,
        cwd=isolated_env.root,
    )
    try:
        ready = read_json_line(process, timeout=30.0, label="D02 ready")
        _assert_ready_payload(ready)

        assert process.stdin is not None
        process.stdin.close()

        stopped = read_json_line(process, timeout=15.0, label="D02 stopped on stdin EOF")
        assert stopped == {"event": "stopped"}

        assert process.stdout is not None
        trailing = process.stdout.read()
        assert trailing == "", f"Unexpected trailing stdout after stopped: {trailing!r}"
        exit_code = process.wait(timeout=15.0)
        assert exit_code == 0, f"Unexpected desktop-host exit code: {exit_code}"
    finally:
        terminate_process(process)
