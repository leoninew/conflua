from __future__ import annotations

import io
import json
import os
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any
from unittest.mock import Mock

import pytest
from click.testing import CliRunner

from conflua.bootstrap.config import load_settings
from conflua.bootstrap.desktop.host.lifecycle import prepare_desktop_host
from conflua.bootstrap.desktop.host.runtime import (
    LOCK_FILENAME,
    RUNTIME_FILENAME,
    DesktopInstanceAlreadyRunningError,
    DesktopInstanceLock,
    is_desktop_lock_held,
)
from conflua.bootstrap.desktop.host.security import DESKTOP_TOKEN_HEADER
from conflua.bootstrap.desktop.host.server import PortBindError
from conflua.bootstrap.desktop.host.sidecar import (
    EXIT_ALREADY_RUNNING,
    EXIT_ERROR,
    EXIT_OK,
    SidecarController,
    build_error_payload,
    build_ready_payload,
    format_sidecar_event,
    run_desktop_host,
)
from conflua.bootstrap.desktop.host.window_state import (
    MIN_WINDOW_HEIGHT,
    MIN_WINDOW_WIDTH,
    DesktopWindowState,
    DesktopWindowStateStore,
)
from conflua.interfaces.cli import cli
from conflua.interfaces.cli import main as cli_main


def _parse_lines(buf: io.StringIO) -> list[dict[str, Any]]:
    raw = buf.getvalue()
    return [json.loads(line) for line in raw.splitlines() if line.strip()]


def test_format_sidecar_event_is_compact_utf8_json_line() -> None:
    line = format_sidecar_event("error", {"code": "startup_failed", "message": "启动失败"})
    assert line.endswith("\n")
    assert line.count("\n") == 1
    assert "启动失败" in line
    assert json.loads(line) == {
        "event": "error",
        "code": "startup_failed",
        "message": "启动失败",
    }
    assert json.loads(format_sidecar_event("activate")) == {"event": "activate"}
    assert json.loads(format_sidecar_event("stopped")) == {"event": "stopped"}


def test_build_ready_and_error_payloads_match_d02(tmp_path: Path) -> None:
    (tmp_path / "index.html").touch()
    base = load_settings()
    settings = base.model_copy(
        update={"static": base.static.model_copy(update={"directory": tmp_path})}
    )
    store = DesktopWindowStateStore(tmp_path)
    store.save(
        DesktopWindowState(
            width=1440, height=900, x=120, y=60, maximized=True, close_behavior="minimize_to_tray"
        )
    )
    context = prepare_desktop_host(
        settings=settings,
        resources=tmp_path,
        user_root=tmp_path,
        configure_logging_fn=lambda _root: None,
    )
    ready = build_ready_payload(context, "http://127.0.0.1:19081")
    assert ready["url"] == "http://127.0.0.1:19081"
    assert ready["activationToken"] == context.activation_token
    assert ready["desktopToken"] == context.desktop_token
    assert ready["userRoot"] == str(tmp_path.resolve())
    assert ready["webviewDataDir"] == str((tmp_path / "webview").resolve())
    assert ready["backgroundColor"] in {"#f5f7fa", "#101216"}
    assert ready["window"] == {
        "width": 1440,
        "height": 900,
        "x": 120,
        "y": 60,
        "maximized": True,
        "minWidth": MIN_WINDOW_WIDTH,
        "minHeight": MIN_WINDOW_HEIGHT,
    }
    assert ready["closeBehavior"] == "minimize_to_tray"
    assert ready["language"] in {"zh-CN", "en"}
    assert ready["windowRevealTimeoutSeconds"] == settings.desktop.window_reveal_timeout_seconds
    assert "trayOpen" in ready["messages"]
    assert "trayQuit" in ready["messages"]
    assert "exitTitle" in ready["messages"]
    assert "offline" in ready["messages"]

    port_err = build_error_payload(
        PortBindError(9081, "in use"), "zh-CN", active_user_root=tmp_path
    )
    assert port_err["code"] == "port_bind_failed"
    assert "9081" in port_err["message"]
    assert port_err["logPath"] == str(tmp_path / "logs" / "conflua.log")

    running_err = build_error_payload(
        DesktopInstanceAlreadyRunningError("http://127.0.0.1:9081"),
        "en",
        active_user_root=tmp_path,
    )
    assert running_err["code"] == "already_running"
    assert "http://127.0.0.1:9081/static/" in running_err["message"]


def test_sidecar_controller_finalize_once_is_idempotent() -> None:
    controller = SidecarController()
    notify = Mock()
    close = Mock()
    emit_stopped = Mock()

    threads = [
        threading.Thread(
            target=lambda flag=index == 0: controller.request_shutdown(notify_offline=flag),
        )
        for index in range(4)
    ]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join(timeout=2)

    assert controller.wait(timeout=1) is True
    first = controller.finalize_once(
        notify_offline_fn=notify,
        close_resources_fn=close,
        emit_stopped_fn=emit_stopped,
    )
    second = controller.finalize_once(
        notify_offline_fn=notify,
        close_resources_fn=close,
        emit_stopped_fn=emit_stopped,
    )
    assert first is True
    assert second is False
    notify.assert_called_once_with()
    close.assert_called_once_with()
    emit_stopped.assert_called_once_with()


def test_run_desktop_host_rejects_invalid_args_and_cli_hides_command() -> None:
    with pytest.raises(ValueError, match="Unsupported desktop host shell"):
        run_desktop_host(shell="pywebview", parent_pid=1234)
    with pytest.raises(ValueError, match="Unsupported desktop updater mode"):
        run_desktop_host(shell="tauri", parent_pid=1234, updater_mode="invalid")
    with pytest.raises(ValueError, match="Invalid parent PID"):
        run_desktop_host(shell="tauri", parent_pid=0)

    runner = CliRunner()
    help_result = runner.invoke(cli, ["--help"])
    assert help_result.exit_code == 0
    assert "desktop-host" not in help_result.output

    assert cli_main(["desktop-host", "--shell", "invalid", "--parent-pid", "123"]) == 2
    assert (
        cli_main(
            ["desktop-host", "--shell", "tauri", "--parent-pid", "123", "--updater-mode", "invalid"]
        )
        == 2
    )
    assert cli_main(["desktop-host", "--shell", "tauri", "--parent-pid", "0"]) == 2


def test_run_desktop_host_lock_conflict_activation_and_startup_error(tmp_path: Path) -> None:
    static_dir = tmp_path / "static"
    static_dir.mkdir()
    (static_dir / "index.html").touch()
    base = load_settings()
    settings = base.model_copy(
        update={
            "static": base.static.model_copy(update={"directory": static_dir}),
            "remote_access": base.remote_access.model_copy(update={"enabled": False}),
        }
    )

    with DesktopInstanceLock(tmp_path):
        # Activation succeeded -> exit code 3, no error event
        stdout_ok = io.StringIO()
        code_ok = run_desktop_host(
            shell="tauri",
            parent_pid=os.getpid(),
            settings=settings,
            resources=tmp_path,
            user_root=tmp_path,
            stdout=stdout_ok,
            stdin=io.StringIO(""),
            configure_logging_fn=lambda _root: None,
            activation_requester=lambda _root: True,
        )
        assert code_ok == EXIT_ALREADY_RUNNING
        assert _parse_lines(stdout_ok) == []

        # Activation failed -> exit code 1, localized error event
        stdout_fail = io.StringIO()
        code_fail = run_desktop_host(
            shell="tauri",
            parent_pid=os.getpid(),
            settings=settings,
            resources=tmp_path,
            user_root=tmp_path,
            stdout=stdout_fail,
            stdin=io.StringIO(""),
            configure_logging_fn=lambda _root: None,
            activation_requester=lambda _root: False,
        )
        assert code_fail == EXIT_ERROR
        events = _parse_lines(stdout_fail)
        assert len(events) == 1
        assert events[0]["event"] == "error"
        assert events[0]["code"] == "already_running"
        assert events[0]["logPath"] == str(tmp_path.resolve() / "logs" / "conflua.log")

    # Missing index.html -> exit code 1, startup_failed error event
    empty_dir = tmp_path / "empty-static"
    empty_dir.mkdir()
    bad_settings = settings.model_copy(
        update={"static": settings.static.model_copy(update={"directory": empty_dir})}
    )
    stdout_missing = io.StringIO()
    code_missing = run_desktop_host(
        shell="tauri",
        parent_pid=os.getpid(),
        settings=bad_settings,
        resources=tmp_path,
        user_root=tmp_path,
        stdout=stdout_missing,
        stdin=io.StringIO(""),
        configure_logging_fn=lambda _root: None,
    )
    assert code_missing == EXIT_ERROR
    missing_events = _parse_lines(stdout_missing)
    assert len(missing_events) == 1
    assert missing_events[0]["event"] == "error"
    assert missing_events[0]["code"] == "startup_failed"
    assert "index.html" in missing_events[0]["message"]


def test_run_desktop_host_watchdog_triggers_clean_shutdown(tmp_path: Path) -> None:
    static_dir = tmp_path / "static"
    static_dir.mkdir()
    (static_dir / "index.html").write_text("<html>ok</html>", encoding="utf-8")
    base = load_settings()
    settings = base.model_copy(
        update={
            "server": base.server.model_copy(update={"port": 0}),
            "static": base.static.model_copy(update={"directory": static_dir}),
            "remote_access": base.remote_access.model_copy(update={"enabled": False}),
            "data": base.data.model_copy(update={"directory": tmp_path / "data"}),
        }
    )
    stdout = io.StringIO()
    alive = {"flag": True}
    # Keep stdin open (no EOF) so only the watchdog can trigger exit.
    r_fd, w_fd = os.pipe()
    stdin_pipe = os.fdopen(r_fd, "r", encoding="utf-8")
    stdin_writer = os.fdopen(w_fd, "w", encoding="utf-8")

    def flip_dead() -> None:
        alive["flag"] = False

    timer = threading.Timer(0.25, flip_dead)
    timer.start()
    try:
        code = run_desktop_host(
            shell="tauri",
            parent_pid=os.getpid(),
            settings=settings,
            resources=tmp_path,
            user_root=tmp_path,
            stdout=stdout,
            stdin=stdin_pipe,
            is_alive_fn=lambda _pid: alive["flag"],
            watchdog_interval_seconds=0.05,
            configure_logging_fn=lambda _root: None,
        )
    finally:
        timer.cancel()
        stdin_writer.close()
        stdin_pipe.close()

    assert code == EXIT_OK
    events = _parse_lines(stdout)
    assert [e["event"] for e in events] == ["ready", "stopped"]
    assert not (tmp_path / RUNTIME_FILENAME).exists()
    assert not is_desktop_lock_held(tmp_path)


def _read_next_event(proc: subprocess.Popen[str], timeout: float = 20.0) -> dict[str, Any]:
    assert proc.stdout is not None
    result: list[str] = []

    def _read() -> None:
        assert proc.stdout is not None
        result.append(proc.stdout.readline())

    reader = threading.Thread(target=_read, daemon=True)
    reader.start()
    reader.join(timeout=timeout)
    assert not reader.is_alive(), "Timed out waiting for sidecar event line"
    assert result and result[0], f"Sidecar closed stdout early (code={proc.poll()})"
    return json.loads(result[0])  # type: ignore[no-any-return]


def _make_isolated_env(home_dir: Path) -> dict[str, str]:
    env = dict(os.environ)
    env["HOME"] = str(home_dir)
    env["USERPROFILE"] = str(home_dir)
    env["CONFLUA_PROFILE"] = ""
    env["PYTHONUTF8"] = "1"
    env["PYTHONUNBUFFERED"] = "1"
    return env


def _write_isolated_app_env(home_dir: Path, static_dir: Path) -> Path:
    user_root = home_dir / ".conflua"
    user_root.mkdir(parents=True, exist_ok=True)
    (user_root / ".env").write_text(
        "\n".join(
            [
                "CONFLUA_SERVER__PORT=0",
                f"CONFLUA_STATIC__DIRECTORY={static_dir.as_posix()}",
                "CONFLUA_REMOTE_ACCESS__ENABLED=false",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    return user_root


@pytest.mark.thread
def test_desktop_host_subprocess_handshake_activation_and_stdin_eof(tmp_path: Path) -> None:
    home_dir = tmp_path / "home"
    static_dir = tmp_path / "static"
    static_dir.mkdir(parents=True, exist_ok=True)
    (static_dir / "index.html").write_text("<html>conflua-sidecar-test</html>", encoding="utf-8")
    user_root = _write_isolated_app_env(home_dir, static_dir)
    env = _make_isolated_env(home_dir)

    cmd = [
        sys.executable,
        "-m",
        "conflua.cli",
        "desktop-host",
        "--shell",
        "tauri",
        "--parent-pid",
        str(os.getpid()),
    ]
    proc = subprocess.Popen(
        cmd,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        env=env,
    )
    try:
        ready = _read_next_event(proc, timeout=30.0)
        assert ready["event"] == "ready"
        url = ready["url"]
        desktop_token = ready["desktopToken"]
        assert url.startswith("http://127.0.0.1:")
        assert desktop_token
        assert ready["activationToken"]
        assert ready["userRoot"] == str(user_root.resolve())
        assert ready["webviewDataDir"] == str((user_root / "webview").resolve())

        # runtime.json must NOT contain desktopToken
        runtime_data = json.loads((user_root / RUNTIME_FILENAME).read_text(encoding="utf-8"))
        assert "desktopToken" not in runtime_data
        assert runtime_data["activationToken"] == ready["activationToken"]
        assert (user_root / LOCK_FILENAME).is_file()

        # Ready URL serves static page and protects /local/desktop/* with token
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        with opener.open(f"{url}/static/", timeout=5) as static_res:
            assert static_res.status == 200
            assert "conflua-sidecar-test" in static_res.read().decode("utf-8")

        with pytest.raises(urllib.error.HTTPError) as denied:
            opener.open(f"{url}/local/desktop/shell", timeout=5)
        assert denied.value.code == 403

        authed_req = urllib.request.Request(
            f"{url}/local/desktop/shell",
            headers={DESKTOP_TOKEN_HEADER: desktop_token},
        )
        with opener.open(authed_req, timeout=5) as shell_res:
            assert shell_res.status == 200
            shell_payload = json.loads(shell_res.read().decode("utf-8"))
            assert shell_payload["trayAvailable"] is True
            assert shell_payload["backgroundColor"] == ready["backgroundColor"]

        # Sidecar mounts /local/remote-access/* backed by remote_runtime.bridge for Tauri
        with opener.open(f"{url}/local/remote-access/state?refresh=true", timeout=5) as ra_res:
            assert ra_res.status == 200
            ra_payload = json.loads(ra_res.read().decode("utf-8"))
            assert "config" in ra_payload
            assert "gateways" in ra_payload

        # Second instance exits with code 3 and triggers activate on first instance
        second = subprocess.run(
            cmd,
            input="",
            capture_output=True,
            text=True,
            encoding="utf-8",
            env=env,
            timeout=20.0,
        )
        assert second.returncode == EXIT_ALREADY_RUNNING
        assert second.stdout.strip() == ""
        activate = _read_next_event(proc, timeout=5.0)
        assert activate == {"event": "activate"}

        # Closing stdin triggers graceful shutdown and emits stopped
        assert proc.stdin is not None
        proc.stdin.close()
        stopped = _read_next_event(proc, timeout=15.0)
        assert stopped == {"event": "stopped"}
        assert proc.wait(timeout=10.0) == EXIT_OK
        assert not (user_root / RUNTIME_FILENAME).exists()

        # Token must never appear in logs or runtime files
        log_file = user_root / "logs" / "conflua.log"
        if log_file.is_file():
            assert desktop_token not in log_file.read_text(encoding="utf-8")
        assert desktop_token not in (proc.stderr.read() if proc.stderr is not None else "")
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=5)


@pytest.mark.thread
def test_desktop_host_subprocess_parent_watchdog_exits_cleanly(tmp_path: Path) -> None:
    home_dir = tmp_path / "home"
    static_dir = tmp_path / "static"
    static_dir.mkdir(parents=True, exist_ok=True)
    (static_dir / "index.html").write_text("<html>watchdog</html>", encoding="utf-8")
    user_root = _write_isolated_app_env(home_dir, static_dir)
    env = _make_isolated_env(home_dir)

    dummy_parent = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"])
    proc = subprocess.Popen(
        [
            sys.executable,
            "-m",
            "conflua.cli",
            "desktop-host",
            "--shell",
            "tauri",
            "--parent-pid",
            str(dummy_parent.pid),
        ],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        env=env,
    )
    try:
        ready = _read_next_event(proc, timeout=30.0)
        assert ready["event"] == "ready"
        dummy_parent.terminate()
        dummy_parent.wait(timeout=5)

        deadline = time.monotonic() + 10.0
        stopped = _read_next_event(proc, timeout=10.0)
        assert stopped == {"event": "stopped"}
        remaining = max(0.5, deadline - time.monotonic())
        assert proc.wait(timeout=remaining) == EXIT_OK
        assert not (user_root / RUNTIME_FILENAME).exists()
    finally:
        if dummy_parent.poll() is None:
            dummy_parent.kill()
            dummy_parent.wait(timeout=5)
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=5)


def test_run_desktop_host_startup_failure_emits_only_error_without_stopped(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    from conflua.bootstrap.desktop.host.server import LocalApiServer, PortBindError

    static_dir = tmp_path / "static"
    static_dir.mkdir()
    (static_dir / "index.html").write_text("<html>ok</html>", encoding="utf-8")
    base = load_settings()
    settings = base.model_copy(
        update={
            "server": base.server.model_copy(update={"port": 0}),
            "static": base.static.model_copy(update={"directory": static_dir}),
            "remote_access": base.remote_access.model_copy(update={"enabled": False}),
            "data": base.data.model_copy(update={"directory": tmp_path / "data"}),
        }
    )

    def _boom(self: Any) -> None:
        raise PortBindError(9081, "in use")

    monkeypatch.setattr(LocalApiServer, "start", _boom)
    stdout = io.StringIO()
    code = run_desktop_host(
        shell="tauri",
        parent_pid=os.getpid(),
        settings=settings,
        resources=tmp_path,
        user_root=tmp_path,
        stdout=stdout,
        stdin=io.StringIO(""),
        configure_logging_fn=lambda _root: None,
    )
    assert code == EXIT_ERROR
    events = _parse_lines(stdout)
    assert len(events) == 1
    assert events[0]["event"] == "error"
    assert events[0]["code"] == "port_bind_failed"
    assert events[0]["logPath"] == str(tmp_path.resolve() / "logs" / "conflua.log")


@pytest.mark.thread
def test_desktop_host_updater_mode_tauri_disables_python_update_manager(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    import conflua.bootstrap.desktop.host.sidecar as sidecar_mod

    home_dir = tmp_path / "home"
    static_dir = tmp_path / "static"
    static_dir.mkdir(parents=True, exist_ok=True)
    (static_dir / "index.html").write_text("<html>updater-mode-tauri</html>", encoding="utf-8")
    user_root = _write_isolated_app_env(home_dir, static_dir)
    env = _make_isolated_env(home_dir)

    # 1. Verify in-process wiring never instantiates DesktopUpdateManager under updater_mode="tauri"
    def _forbid_update_manager(*_args: Any, **_kwargs: Any) -> Any:
        raise AssertionError("DesktopUpdateManager must not be instantiated in updater_mode=tauri")

    monkeypatch.setattr(sidecar_mod, "DesktopUpdateManager", _forbid_update_manager)
    base = load_settings()
    settings = base.model_copy(
        update={
            "server": base.server.model_copy(update={"port": 0}),
            "static": base.static.model_copy(update={"directory": static_dir}),
            "remote_access": base.remote_access.model_copy(update={"enabled": False}),
            "data": base.data.model_copy(update={"directory": tmp_path / "inproc-data"}),
        }
    )
    stdout_buf = io.StringIO()
    inproc_code = run_desktop_host(
        shell="tauri",
        parent_pid=os.getpid(),
        updater_mode="tauri",
        settings=settings,
        resources=tmp_path,
        user_root=tmp_path / "inproc-user",
        stdout=stdout_buf,
        stdin=io.StringIO(""),
        configure_logging_fn=lambda _root: None,
    )
    assert inproc_code == EXIT_OK
    assert [e["event"] for e in _parse_lines(stdout_buf)] == ["ready", "stopped"]

    # 2. Subprocess check with CLI --updater-mode tauri returns shell-managed update snapshots
    proc = subprocess.Popen(
        [
            sys.executable,
            "-m",
            "conflua.cli",
            "desktop-host",
            "--shell",
            "tauri",
            "--parent-pid",
            str(os.getpid()),
            "--updater-mode",
            "tauri",
        ],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        env=env,
    )
    try:
        ready = _read_next_event(proc, timeout=30.0)
        assert ready["event"] == "ready"
        url = ready["url"]
        token = ready["desktopToken"]
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

        for method, path, data in (
            ("GET", "/local/desktop/update/state", None),
            ("POST", "/local/desktop/update/check", b'{"manual":true}'),
            ("POST", "/local/desktop/update/download", b""),
            ("POST", "/local/desktop/update/cancel", b""),
            ("POST", "/local/desktop/update/install", b""),
            ("POST", "/local/desktop/update/open-download", b""),
        ):
            req = urllib.request.Request(
                f"{url}{path}",
                data=data,
                method=method,
                headers={
                    DESKTOP_TOKEN_HEADER: token,
                    **({"Content-Type": "application/json"} if data else {}),
                },
            )
            with opener.open(req, timeout=5) as res:
                assert res.status == 200
                body = json.loads(res.read().decode("utf-8"))
                assert body["status"] == "idle"
                assert body["managedByShell"] is True
                assert body["canApplyInPlace"] is False

        assert proc.stdin is not None
        proc.stdin.close()
        assert _read_next_event(proc, timeout=15.0) == {"event": "stopped"}
        assert proc.wait(timeout=10.0) == EXIT_OK
        assert not (user_root / RUNTIME_FILENAME).exists()
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=5)


def test_detach_cwd_from_install_dir_moves_only_frozen_sidecar_inside_install_dir(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    import conflua.bootstrap.desktop.host.sidecar as sidecar_mod

    install_dir = tmp_path / "portable" / "conflua"
    nested_dir = install_dir / "_internal"
    user_root = tmp_path / "user-home" / ".conflua"
    outside_dir = tmp_path / "workspace"
    nested_dir.mkdir(parents=True)
    outside_dir.mkdir(parents=True)
    fake_exe = install_dir / "conflua-cli.exe"

    chdirs: list[Path] = []
    monkeypatch.setattr(os, "chdir", lambda target: chdirs.append(Path(target)))

    # Non-frozen dev mode never changes CWD
    assert (
        sidecar_mod._detach_cwd_from_install_dir(
            user_root, frozen=False, executable=fake_exe, cwd=install_dir
        )
        is None
    )
    assert chdirs == []

    # Frozen mode outside install_dir keeps CWD unchanged
    assert (
        sidecar_mod._detach_cwd_from_install_dir(
            user_root, frozen=True, executable=fake_exe, cwd=outside_dir
        )
        is None
    )
    assert chdirs == []

    # Frozen mode inside install_dir or subdirectory detaches to user_root
    moved = sidecar_mod._detach_cwd_from_install_dir(
        user_root, frozen=True, executable=fake_exe, cwd=nested_dir
    )
    assert moved == user_root.resolve()
    assert user_root.is_dir()
    assert chdirs == [user_root.resolve()]

    # User root placed inside install_dir is skipped rather than chdir'ing inside install_dir
    chdirs.clear()
    assert (
        sidecar_mod._detach_cwd_from_install_dir(
            install_dir / "data", frozen=True, executable=fake_exe, cwd=install_dir
        )
        is None
    )
    assert chdirs == []

    # macOS .app ancestor is treated as install root
    app_bundle = tmp_path / "Conflua.app"
    backend_dir = app_bundle / "Contents" / "Resources" / "backend"
    backend_dir.mkdir(parents=True)
    mac_moved = sidecar_mod._detach_cwd_from_install_dir(
        user_root,
        frozen=True,
        executable=backend_dir / "conflua-cli",
        cwd=app_bundle,
    )
    assert mac_moved == user_root.resolve()
    assert chdirs == [user_root.resolve()]
