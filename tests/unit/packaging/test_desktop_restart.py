from __future__ import annotations

from collections.abc import Callable, Mapping, Sequence
from importlib import import_module
from pathlib import Path
from types import ModuleType
from unittest.mock import Mock

import pytest
from pytest import MonkeyPatch


@pytest.fixture
def restart_script(monkeypatch: MonkeyPatch) -> ModuleType:
    monkeypatch.syspath_prepend(str(Path(__file__).resolve().parents[3] / "scripts"))
    return import_module("desktop_restart")


def test_package_paths_for_supported_platforms(restart_script: ModuleType, tmp_path: Path) -> None:
    win_dir, win_exe = restart_script.package_paths(tmp_path, platform_name="win32")
    assert win_dir == tmp_path / "dist" / "conflua"
    assert win_exe == tmp_path / "dist" / "conflua" / "conflua.exe"

    mac_dir, mac_exe = restart_script.package_paths(tmp_path, platform_name="darwin")
    assert mac_dir == tmp_path / "dist" / "Conflua.app"
    assert mac_exe == tmp_path / "dist" / "Conflua.app" / "Contents" / "MacOS" / "conflua"

    tauri_win_dir, tauri_win_exe = restart_script.package_paths(
        tmp_path, platform_name="win32", edition="tauri"
    )
    assert tauri_win_dir == tmp_path / "dist" / "tauri" / "conflua"
    assert tauri_win_exe == tmp_path / "dist" / "tauri" / "conflua" / "conflua.exe"

    tauri_mac_dir, tauri_mac_exe = restart_script.package_paths(
        tmp_path, platform_name="darwin", edition="tauri"
    )
    assert tauri_mac_dir == tmp_path / "dist" / "tauri" / "Conflua.app"
    assert tauri_mac_exe == (
        tmp_path / "dist" / "tauri" / "Conflua.app" / "Contents" / "MacOS" / "conflua"
    )

    with pytest.raises(RuntimeError, match="Unsupported desktop rebuild platform"):
        restart_script.package_paths(tmp_path, platform_name="linux")


def test_is_locking_process_matches_package_tree_and_webview2(
    restart_script: ModuleType, tmp_path: Path
) -> None:
    package_dir = tmp_path / "dist" / "conflua"

    assert restart_script.is_locking_process(
        pid=200,
        name="conflua.exe",
        exe=str(package_dir / "conflua.exe"),
        cmdline=(),
        package_dir=package_dir,
        platform_name="win32",
        current_pid=100,
    )
    assert restart_script.is_locking_process(
        pid=201,
        name="conflua-cli.exe",
        exe=str(package_dir / "_internal" / "conflua-cli.exe"),
        cmdline=(),
        package_dir=package_dir,
        platform_name="win32",
        current_pid=100,
    )
    assert restart_script.is_locking_process(
        pid=202,
        name="msedgewebview2.exe",
        exe=r"C:\Program Files (x86)\Microsoft\EdgeWebView\msedgewebview2.exe",
        cmdline=("msedgewebview2.exe", "--webview-exe-name=conflua.exe"),
        package_dir=package_dir,
        platform_name="win32",
        current_pid=100,
    )

    assert not restart_script.is_locking_process(
        pid=100,
        name="conflua.exe",
        exe=str(package_dir / "conflua.exe"),
        cmdline=(),
        package_dir=package_dir,
        platform_name="win32",
        current_pid=100,
    )
    assert not restart_script.is_locking_process(
        pid=203,
        name="conflua.exe",
        exe=str(tmp_path / "dist" / "conflua-backup" / "conflua.exe"),
        cmdline=(),
        package_dir=package_dir,
        platform_name="win32",
        current_pid=100,
    )
    assert not restart_script.is_locking_process(
        pid=204,
        name="msedgewebview2.exe",
        exe=r"C:\Program Files (x86)\Microsoft\EdgeWebView\msedgewebview2.exe",
        cmdline=("msedgewebview2.exe", "--webview-exe-name=other.exe"),
        package_dir=package_dir,
        platform_name="win32",
        current_pid=100,
    )

    tauri_mac_dir = tmp_path / "dist" / "tauri" / "Conflua.app"
    assert restart_script.is_locking_process(
        pid=205,
        name="conflua-cli",
        exe=str(tauri_mac_dir / "Contents" / "Resources" / "backend" / "conflua-cli"),
        cmdline=(),
        package_dir=tauri_mac_dir,
        platform_name="darwin",
        current_pid=100,
    )
    tauri_win_dir = tmp_path / "dist" / "tauri" / "conflua"
    assert restart_script.is_locking_process(
        pid=206,
        name="conflua-cli.exe",
        exe=str(tauri_win_dir / "conflua-cli.exe"),
        cmdline=(),
        package_dir=tauri_win_dir,
        platform_name="win32",
        current_pid=100,
    )


def test_stop_locking_processes_stops_primary_before_children(
    restart_script: ModuleType, tmp_path: Path
) -> None:
    package_dir = tmp_path / "dist" / "conflua"
    primary = restart_script.ProcessMatch(
        pid=10,
        name="conflua.exe",
        exe=str(package_dir / "conflua.exe"),
        cmdline=(),
    )
    child = restart_script.ProcessMatch(
        pid=20,
        name="conflua-cli.exe",
        exe=str(package_dir / "_internal" / "conflua-cli.exe"),
        cmdline=(),
    )
    snapshots = [[child, primary], []]
    calls: list[tuple[int, bool]] = []
    sleeps: list[float] = []

    with restart_script.Logger(None) as logger:
        restart_script.stop_locking_processes(
            package_dir,
            logger,
            timeout_seconds=5.0,
            platform_name="win32",
            find_fn=lambda _: snapshots.pop(0) if snapshots else [],
            terminate_fn=lambda pid, force: calls.append((pid, force)),
            sleep_fn=sleeps.append,
        )

    assert calls == [(10, True), (20, True)]
    assert sleeps == [0.6]


def test_build_toolchain_env_deduplicates_entries(
    restart_script: ModuleType, tmp_path: Path
) -> None:
    first = str(tmp_path / "bin-a")
    second = str(tmp_path / "bin-b")
    env = restart_script.build_toolchain_env(
        {"PATH": f"{first}{restart_script.os.pathsep}{second}{restart_script.os.pathsep}{first}"},
        extra_dirs=[first],
        include_windows_registry=False,
    )
    parts = env["PATH"].split(restart_script.os.pathsep)
    assert parts[0] == first
    assert parts[1] == second
    assert parts.count(first) == 1


def test_launch_detached_worker_uses_wmi_on_windows(
    restart_script: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    log_path = tmp_path / "rebuild.log"
    args = restart_script.parse_args(
        ["--detach", "--fast", "--skip-web-build", "--log-file", str(log_path)]
    )
    captured: dict[str, object] = {}

    def fake_wmi(command: list[str], cwd: Path) -> int:
        captured["command"] = list(command)
        captured["cwd"] = cwd
        log_path.write_text("started\n", encoding="utf-8")
        return 43210

    monkeypatch.setattr(restart_script.psutil, "pid_exists", lambda pid: pid == 43210)
    pid = restart_script.launch_detached_worker(
        args,
        repo_root=tmp_path,
        platform_name="win32",
        wmi_spawner=fake_wmi,
        sleep_fn=lambda _: None,
    )

    assert pid == 43210
    assert captured["cwd"] == tmp_path
    cmd = captured["command"]
    assert isinstance(cmd, list)
    assert "--detach" not in cmd
    assert "--edition" in cmd
    assert cmd[cmd.index("--edition") + 1] == "pywebview"
    assert "--delay" in cmd
    assert str(restart_script.DEFAULT_DETACH_DELAY_SECONDS) in cmd
    assert "--fast" in cmd
    assert "--skip-web-build" in cmd

    tauri_args = restart_script.parse_args(
        ["--edition", "tauri", "--detach", "--log-file", str(log_path)]
    )
    assert restart_script._build_worker_args(tauri_args, log_path)[2:4] == ["--edition", "tauri"]


def test_rebuild_and_restart_delegates_to_desktop_build(
    restart_script: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    log_path = tmp_path / "rebuild.log"
    args = restart_script.parse_args(["--fast", "--no-restart", "--log-file", str(log_path)])

    monkeypatch.setattr(restart_script, "build_toolchain_env", lambda: {"PATH": "/tools"})
    monkeypatch.setattr(restart_script, "resolve_uv_executable", lambda env: "/tools/uv")
    stop_mock = Mock()
    monkeypatch.setattr(restart_script, "stop_locking_processes", stop_mock)

    build_calls: list[dict[str, object]] = []

    def fake_build_desktop_package(
        *,
        repo_root: Path,
        skip_web_build: bool,
        env: Mapping[str, str],
        run_step: Callable[[str, Sequence[str], Path, dict[str, str]], None],
        before_pyinstaller: Callable[[], None] | None = None,
        system: str | None = None,
        macos_signing: object = None,
    ) -> None:
        build_calls.append({"repo_root": repo_root, "skip_web_build": skip_web_build})
        if before_pyinstaller is not None:
            before_pyinstaller()

    monkeypatch.setattr(restart_script, "build_desktop_package", fake_build_desktop_package)
    recorded_cmds: list[list[str]] = []

    def fake_run_checked(
        label: str,
        command: Sequence[str],
        *,
        cwd: Path,
        env: dict[str, str],
        logger: object,
    ) -> None:
        recorded_cmds.append(list(command))

    monkeypatch.setattr(restart_script, "run_checked", fake_run_checked)
    launch_mock = Mock()
    monkeypatch.setattr(restart_script, "launch_desktop_app", launch_mock)

    rc = restart_script.rebuild_and_restart(args, repo_root=tmp_path, platform_name="win32")

    assert rc == 0
    assert stop_mock.call_count == 2
    assert build_calls == [{"repo_root": tmp_path, "skip_web_build": False}]
    assert launch_mock.call_count == 0
    assert recorded_cmds == [
        [
            "/tools/uv",
            "run",
            "--locked",
            "--no-sync",
            "python",
            "scripts/desktop_build.py",
            "--smoke",
        ]
    ]
    assert log_path.is_file()


def test_rebuild_and_restart_tauri_macos_forwards_signing_env_without_secret_leak(
    restart_script: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    log_path = tmp_path / "rebuild-tauri.log"
    cert = tmp_path / "data" / "conflua-macos-codesign.p12"
    cert.parent.mkdir(parents=True)
    cert.write_bytes(b"p12-bytes")
    (tmp_path / ".env.prod").write_text(
        "\n".join(
            [
                "CONFLUA_MACOS_SIGNING_P12_PASSWORD=top-secret-password",
                "CONFLUA_MACOS_REQUIRE_SIGNED=1",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    args = restart_script.parse_args(
        ["--edition", "tauri", "--fast", "--no-restart", "--log-file", str(log_path)]
    )

    monkeypatch.setattr(restart_script, "build_toolchain_env", lambda: {"PATH": "/tools"})
    monkeypatch.setattr(restart_script, "resolve_uv_executable", lambda env: "/tools/uv")
    stop_mock = Mock()
    monkeypatch.setattr(restart_script, "stop_locking_processes", stop_mock)

    captured: dict[str, object] = {}

    def fake_build_tauri_package(
        *,
        repo_root: Path,
        skip_web_build: bool,
        env: Mapping[str, str],
        run_step: Callable[[str, Sequence[str], Path, dict[str, str]], None],
        system: str | None = None,
        macos_signing: object = None,
    ) -> Path:
        captured["env"] = dict(env)
        captured["system"] = system
        captured["signing"] = macos_signing
        return repo_root / "dist" / "tauri" / "Conflua.app"

    monkeypatch.setattr(restart_script, "build_tauri_package", fake_build_tauri_package)
    recorded_finalize: list[tuple[list[str], dict[str, str]]] = []

    def fake_run_checked(
        label: str,
        command: Sequence[str],
        *,
        cwd: Path,
        env: dict[str, str],
        logger: object,
    ) -> None:
        recorded_finalize.append((list(command), dict(env)))

    monkeypatch.setattr(restart_script, "run_checked", fake_run_checked)
    monkeypatch.setattr(restart_script, "launch_desktop_app", Mock())

    rc = restart_script.rebuild_and_restart(args, repo_root=tmp_path, platform_name="darwin")

    assert rc == 0
    assert captured["system"] == "macos"
    build_env = captured["env"]
    assert isinstance(build_env, dict)
    assert build_env["CONFLUA_MACOS_SIGNING_P12_PASSWORD"] == "top-secret-password"
    assert build_env["CONFLUA_MACOS_REQUIRE_SIGNED"] == "1"
    signing = captured["signing"]
    assert isinstance(signing, restart_script.MacosSigningConfig)
    assert signing.mode == "p12"
    assert signing.p12_path == cert.resolve()
    assert recorded_finalize[0][0] == [
        "/tools/uv",
        "run",
        "--locked",
        "--no-sync",
        "python",
        "scripts/desktop_build.py",
        "--edition",
        "tauri",
        "--smoke",
    ]
    assert recorded_finalize[0][1]["CONFLUA_MACOS_REQUIRE_SIGNED"] == "1"
    log_text = log_path.read_text(encoding="utf-8")
    assert "macOS signing mode: p12" in log_text
    assert "top-secret-password" not in log_text
