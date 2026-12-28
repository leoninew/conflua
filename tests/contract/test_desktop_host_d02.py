from __future__ import annotations

import json
import os
from typing import Any

from contract.conftest import (
    DESKTOP_TOKEN_HEADER,
    REQUIRED_READY_KEYS,
    REQUIRED_WINDOW_KEYS,
    ContractTarget,
    IsolatedEnv,
    http_request,
    read_json_line,
    terminate_process,
)


def _assert_ready_payload(ready: dict[str, Any]) -> tuple[str, str]:
    assert ready.get("event") == "ready"
    missing = REQUIRED_READY_KEYS - ready.keys()
    assert not missing, f"Missing required D02 ready fields: {sorted(missing)}"

    url = ready["url"]
    token = ready["desktopToken"]
    assert isinstance(url, str) and url.startswith("http://127.0.0.1:")
    assert isinstance(token, str) and token
    assert isinstance(ready["activationToken"], str) and ready["activationToken"]

    window = ready["window"]
    assert isinstance(window, dict)
    missing_window = REQUIRED_WINDOW_KEYS - window.keys()
    assert not missing_window, f"Missing required ready.window fields: {sorted(missing_window)}"
    return url, token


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


def test_desktop_host_d02_ready_guards_and_http_shutdown(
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
        url, token = _assert_ready_payload(ready)

        status_missing, _ = http_request(f"{url}/local/desktop/shell")
        assert status_missing == 403

        status_wrong, _ = http_request(
            f"{url}/local/desktop/shell",
            headers={DESKTOP_TOKEN_HEADER: "invalid-token"},
        )
        assert status_wrong == 403

        status_evil_origin, _ = http_request(
            f"{url}/local/desktop/shell",
            headers={
                DESKTOP_TOKEN_HEADER: token,
                "Origin": "https://evil.example",
            },
        )
        assert status_evil_origin == 403

        status_loopback_origin, _ = http_request(
            f"{url}/local/desktop/shell",
            headers={
                DESKTOP_TOKEN_HEADER: token,
                "Origin": "http://127.0.0.1:1420",
            },
        )
        assert status_loopback_origin == 200

        status_valid, body_valid = http_request(
            f"{url}/local/desktop/shell",
            headers={DESKTOP_TOKEN_HEADER: token},
        )
        assert status_valid == 200
        shell_payload = json.loads(body_valid)
        assert isinstance(shell_payload, dict)
        assert shell_payload.get("trayAvailable") is True
        assert isinstance(shell_payload.get("closeBehavior"), str)
        assert isinstance(shell_payload.get("platform"), str)

        status_shutdown, body_shutdown = http_request(
            f"{url}/local/desktop/shutdown",
            method="POST",
            headers={
                DESKTOP_TOKEN_HEADER: token,
                "Content-Type": "application/json",
            },
            body=b'{"notifyOffline":false}',
        )
        assert status_shutdown == 200
        assert json.loads(body_shutdown) == {"status": "stopping"}

        stopped = read_json_line(process, timeout=15.0, label="D02 stopped")
        assert stopped == {"event": "stopped"}

        assert process.stdout is not None
        trailing = process.stdout.read()
        assert trailing == "", f"Unexpected trailing stdout after stopped: {trailing!r}"
        exit_code = process.wait(timeout=15.0)
        assert exit_code == 0, f"Unexpected desktop-host exit code: {exit_code}"

        log_file = isolated_env.user_root / "logs" / "conflua.log"
        if log_file.is_file():
            assert token not in log_file.read_text(encoding="utf-8")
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
