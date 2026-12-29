from __future__ import annotations

import subprocess
import sys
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
        exe=str(package_dir / "conflua-cli.exe"),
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

    mac_dir = tmp_path / "dist" / "Conflua.app"
    assert restart_script.is_locking_process(
        pid=205,
        name="conflua-cli",
        exe=str(mac_dir / "Contents" / "Resources" / "backend" / "conflua-cli"),
        cmdline=(),
        package_dir=mac_dir,
        platform_name="darwin",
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
        exe=str(package_dir / "conflua-cli.exe"),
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


def test_stop_locking_processes_gives_macos_children_grace_period(
    restart_script: ModuleType, tmp_path: Path
) -> None:
    package_dir = tmp_path / "Applications" / "Conflua.app"
    primary = restart_script.ProcessMatch(
        pid=10,
        name="conflua",
        exe=str(package_dir / "Contents" / "MacOS" / "conflua"),
        cmdline=(),
    )
    child = restart_script.ProcessMatch(
        pid=20,
        name="conflua-cli",
        exe=str(package_dir / "Contents" / "Resources" / "backend" / "conflua-cli"),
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
            platform_name="darwin",
            find_fn=lambda _: snapshots.pop(0) if snapshots else [],
            terminate_fn=lambda pid, force: calls.append((pid, force)),
            sleep_fn=sleeps.append,
        )

    assert calls == [(10, False), (20, False)]
    assert sleeps == [0.6, 0.6]


def test_resolve_macos_install_app_path_defaults_fallback_and_explicit(
    restart_script: ModuleType, tmp_path: Path
) -> None:
    apps_dir = tmp_path / "Applications"
    apps_dir.mkdir()
    home_dir = tmp_path / "Home"

    assert (
        restart_script.resolve_macos_install_app_path(
            None,
            home_dir=home_dir,
            applications_dir=apps_dir,
            writable_check=lambda path: path == apps_dir,
        )
        == apps_dir / "Conflua.app"
    )

    assert (
        restart_script.resolve_macos_install_app_path(
            None,
            home_dir=home_dir,
            applications_dir=apps_dir,
            writable_check=lambda _path: False,
        )
        == home_dir / "Applications" / "Conflua.app"
    )

    custom_dir = tmp_path / "CustomApps"
    assert (
        restart_script.resolve_macos_install_app_path(custom_dir)
        == custom_dir.resolve() / "Conflua.app"
    )

    explicit_bundle = tmp_path / "CustomApps" / "Conflua Dev.app"
    assert (
        restart_script.resolve_macos_install_app_path(explicit_bundle) == explicit_bundle.resolve()
    )


def test_install_macos_app_bundle_replaces_atomically_and_rolls_back_on_error(
    restart_script: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    source_app = tmp_path / "dist" / "Conflua.app"
    (source_app / "Contents" / "MacOS").mkdir(parents=True)
    (source_app / "Contents" / "MacOS" / "conflua").write_bytes(b"new-binary")

    target_app = tmp_path / "Applications" / "Conflua.app"
    (target_app / "Contents" / "MacOS").mkdir(parents=True)
    (target_app / "Contents" / "MacOS" / "conflua").write_bytes(b"old-binary")

    commands: list[list[str]] = []

    def fake_runner(command: Sequence[str], **_kwargs: object) -> subprocess.CompletedProcess[str]:
        cmd = list(command)
        commands.append(cmd)
        if cmd[0] == "/usr/bin/ditto":
            restart_script.shutil.copytree(cmd[1], cmd[2])
        return subprocess.CompletedProcess(cmd, 0)

    with restart_script.Logger(None) as logger:
        installed = restart_script.install_macos_app_bundle(
            source_app, target_app, logger, runner=fake_runner
        )

    assert installed == target_app
    assert (target_app / "Contents" / "MacOS" / "conflua").read_bytes() == b"new-binary"
    assert commands[0][0] == "/usr/bin/ditto"
    assert commands[1][:3] == ["/usr/bin/xattr", "-dr", "com.apple.quarantine"]
    assert not any(p.name.startswith(".Conflua.app.") for p in target_app.parent.iterdir())

    # Rollback restores previous bundle when promoting staged bundle fails
    (source_app / "Contents" / "MacOS" / "conflua").write_bytes(b"broken-release")
    real_rename = restart_script.os.rename

    def flaky_rename(src: Path | str, dst: Path | str) -> None:
        if ".new-" in Path(src).name and Path(dst) == target_app:
            raise OSError("simulated rename failure")
        real_rename(src, dst)

    monkeypatch.setattr(restart_script.os, "rename", flaky_rename)
    with (
        restart_script.Logger(None) as logger,
        pytest.raises(OSError, match="simulated rename failure"),
    ):
        restart_script.install_macos_app_bundle(source_app, target_app, logger, runner=fake_runner)

    assert (target_app / "Contents" / "MacOS" / "conflua").read_bytes() == b"new-binary"
    assert not any(".new-" in p.name for p in target_app.parent.iterdir())

    # Same bundle skips copy; overlapping paths are rejected
    monkeypatch.setattr(restart_script.os, "rename", real_rename)
    commands.clear()
    with restart_script.Logger(None) as logger:
        assert (
            restart_script.install_macos_app_bundle(
                source_app, source_app, logger, runner=fake_runner
            )
            == source_app
        )
        assert commands == []
        with pytest.raises(ValueError, match="cannot overlap"):
            restart_script.install_macos_app_bundle(
                source_app,
                source_app / "Nested.app",
                logger,
                runner=fake_runner,
            )


@pytest.mark.skipif(sys.platform == "win32", reason="POSIX symlink macOS app bundle test")
def test_install_macos_app_bundle_replaces_symlink_target_cleanly(
    restart_script: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    source_app = tmp_path / "dist" / "Conflua.app"
    (source_app / "Contents" / "MacOS").mkdir(parents=True)
    (source_app / "Contents" / "MacOS" / "conflua").write_bytes(b"new-binary")

    linked_old_app = tmp_path / "OldBundle" / "Conflua.app"
    (linked_old_app / "Contents" / "MacOS").mkdir(parents=True)
    (linked_old_app / "Contents" / "MacOS" / "conflua").write_bytes(b"linked-old-binary")

    apps_dir = tmp_path / "Applications"
    apps_dir.mkdir()
    target_app = apps_dir / "Conflua.app"
    target_app.symlink_to(linked_old_app)

    def fake_runner(command: Sequence[str], **_kwargs: object) -> subprocess.CompletedProcess[str]:
        cmd = list(command)
        if cmd[0] == "/usr/bin/ditto":
            restart_script.shutil.copytree(cmd[1], cmd[2])
        return subprocess.CompletedProcess(cmd, 0)

    # 1. Symlink pointing to an existing directory is replaced without deleting its target
    #    and leaves no stale .Conflua.app.bak-* symlink behind.
    with restart_script.Logger(None) as logger:
        installed = restart_script.install_macos_app_bundle(
            source_app, target_app, logger, runner=fake_runner
        )

    assert installed == target_app
    assert not target_app.is_symlink()
    assert (target_app / "Contents" / "MacOS" / "conflua").read_bytes() == b"new-binary"
    assert (linked_old_app / "Contents" / "MacOS" / "conflua").read_bytes() == b"linked-old-binary"
    assert not any(p.name.startswith(".Conflua.app.") for p in apps_dir.iterdir())

    # 2. Dangling symlink target is also replaced cleanly with no leftover backup symlink.
    dangling_target = apps_dir / "Dangling.app"
    dangling_target.symlink_to(tmp_path / "missing" / "Conflua.app")
    assert dangling_target.is_symlink() and not dangling_target.exists()

    with restart_script.Logger(None) as logger:
        restart_script.install_macos_app_bundle(
            source_app, dangling_target, logger, runner=fake_runner
        )

    assert not dangling_target.is_symlink()
    assert (dangling_target / "Contents" / "MacOS" / "conflua").read_bytes() == b"new-binary"
    assert not any(p.name.startswith(".Dangling.app.") for p in apps_dir.iterdir())

    # 3. Failed promotion rolls back a dangling symlink cleanly.
    rollback_target = apps_dir / "Rollback.app"
    missing_dest = tmp_path / "missing" / "Rollback.app"
    rollback_target.symlink_to(missing_dest)
    real_rename = restart_script.os.rename

    def flaky_rename(src: Path | str, dst: Path | str) -> None:
        if ".new-" in Path(src).name and Path(dst) == rollback_target:
            raise OSError("simulated symlink promotion failure")
        real_rename(src, dst)

    monkeypatch.setattr(restart_script.os, "rename", flaky_rename)
    with (
        restart_script.Logger(None) as logger,
        pytest.raises(OSError, match="simulated symlink promotion failure"),
    ):
        restart_script.install_macos_app_bundle(
            source_app, rollback_target, logger, runner=fake_runner
        )

    assert rollback_target.is_symlink()
    assert rollback_target.readlink() == missing_dest
    assert not any(p.name.startswith(".Rollback.app.") for p in apps_dir.iterdir())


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
        [
            "--detach",
            "--fast",
            "--skip-web-build",
            "--install-dir",
            str(tmp_path / "Applications"),
            "--log-file",
            str(log_path),
        ]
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
    assert "--edition" not in cmd
    assert "--delay" in cmd
    assert str(restart_script.DEFAULT_DETACH_DELAY_SECONDS) in cmd
    assert "--fast" in cmd
    assert "--skip-web-build" in cmd
    assert "--install-dir" in cmd
    assert str(tmp_path / "Applications") in cmd


def test_rebuild_and_restart_delegates_to_tauri_build_on_windows(
    restart_script: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    log_path = tmp_path / "rebuild.log"
    args = restart_script.parse_args(["--no-restart", "--log-file", str(log_path)])

    monkeypatch.setattr(restart_script, "build_toolchain_env", lambda: {"PATH": "/tools"})
    monkeypatch.setattr(restart_script, "resolve_uv_executable", lambda env: "/tools/uv")
    stop_mock = Mock()
    monkeypatch.setattr(restart_script, "stop_locking_processes", stop_mock)

    build_calls: list[dict[str, object]] = []

    def fake_build_tauri_package(
        *,
        repo_root: Path,
        skip_web_build: bool,
        sidecar: str | None = None,
        env: Mapping[str, str],
        run_step: Callable[[str, Sequence[str], Path, dict[str, str]], None],
        system: str | None = None,
        macos_signing: object = None,
    ) -> Path:
        build_calls.append(
            {
                "repo_root": repo_root,
                "skip_web_build": skip_web_build,
                "sidecar": sidecar,
                "system": system,
            }
        )
        return repo_root / "dist" / "conflua"

    monkeypatch.setattr(restart_script, "build_tauri_package", fake_build_tauri_package)
    recorded_cmds: list[tuple[str, list[str]]] = []

    def fake_run_checked(
        label: str,
        command: Sequence[str],
        *,
        cwd: Path,
        env: dict[str, str],
        logger: object,
    ) -> None:
        recorded_cmds.append((label, list(command)))

    monkeypatch.setattr(restart_script, "run_checked", fake_run_checked)
    launch_mock = Mock()
    monkeypatch.setattr(restart_script, "launch_desktop_app", launch_mock)

    rc = restart_script.rebuild_and_restart(args, repo_root=tmp_path, platform_name="win32")

    assert rc == 0
    assert stop_mock.call_count == 1
    assert build_calls == [
        {
            "repo_root": tmp_path,
            "skip_web_build": False,
            "sidecar": "rust",
            "system": "windows",
        }
    ]
    assert launch_mock.call_count == 0
    assert recorded_cmds == [
        (
            "Validating package and archiving release ZIP (scripts/desktop_build.py)...",
            [
                "/tools/uv",
                "run",
                "--locked",
                "--no-sync",
                "python",
                "scripts/desktop_build.py",
                "--sidecar",
                "rust",
            ],
        )
    ]
    assert log_path.is_file()


def test_rebuild_and_restart_macos_forwards_signing_env_without_secret_leak(
    restart_script: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    log_path = tmp_path / "rebuild-tauri.log"
    cert = tmp_path / "data" / "conflua-macos-codesign.p12"
    cert.parent.mkdir(parents=True)
    cert.write_bytes(b"p12-bytes")
    (tmp_path / ".env.release").write_text(
        "\n".join(
            [
                "CONFLUA_MACOS_SIGNING_P12_PATH=data/conflua-macos-codesign.p12",
                "CONFLUA_MACOS_SIGNING_P12_PASSWORD=top-secret-password",
                "CONFLUA_MACOS_REQUIRE_SIGNED=1",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    install_dir = tmp_path / "Applications"
    args = restart_script.parse_args(
        [
            "--fast",
            "--no-restart",
            "--install-dir",
            str(install_dir),
            "--log-file",
            str(log_path),
        ]
    )

    monkeypatch.setattr(restart_script, "build_toolchain_env", lambda: {"PATH": "/tools"})
    monkeypatch.setattr(restart_script, "resolve_uv_executable", lambda env: "/tools/uv")
    stop_mock = Mock()
    monkeypatch.setattr(restart_script, "stop_locking_processes", stop_mock)
    install_mock = Mock(return_value=install_dir.resolve() / "Conflua.app")
    monkeypatch.setattr(restart_script, "install_macos_app_bundle", install_mock)

    captured: dict[str, object] = {}

    def fake_build_tauri_package(
        *,
        repo_root: Path,
        skip_web_build: bool,
        sidecar: str | None = None,
        env: Mapping[str, str],
        run_step: Callable[[str, Sequence[str], Path, dict[str, str]], None],
        system: str | None = None,
        macos_signing: object = None,
    ) -> Path:
        captured["env"] = dict(env)
        captured["sidecar"] = sidecar
        captured["system"] = system
        captured["signing"] = macos_signing
        return repo_root / "dist" / "Conflua.app"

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
        "--sidecar",
        "rust",
        "--smoke",
    ]
    assert captured["sidecar"] == "rust"
    assert recorded_finalize[0][1]["CONFLUA_MACOS_REQUIRE_SIGNED"] == "1"
    install_mock.assert_called_once()
    assert install_mock.call_args.args[:2] == (
        tmp_path / "dist" / "Conflua.app",
        install_dir.resolve() / "Conflua.app",
    )
    log_text = log_path.read_text(encoding="utf-8")
    assert "macOS signing mode: p12" in log_text
    assert "top-secret-password" not in log_text


def test_rebuild_and_restart_macos_builds_before_stopping_installed_app_and_launches_target(
    restart_script: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    install_dir = tmp_path / "Applications"
    expected_install_app = install_dir.resolve() / "Conflua.app"
    expected_install_exe = expected_install_app / "Contents" / "MacOS" / "conflua"
    args = restart_script.parse_args(
        ["--fast", "--install-dir", str(install_dir), "--log-file", str(tmp_path / "mac.log")]
    )

    monkeypatch.setattr(restart_script, "build_toolchain_env", lambda: {"PATH": "/tools"})
    monkeypatch.setattr(restart_script, "resolve_uv_executable", lambda env: "/tools/uv")
    monkeypatch.setattr(
        restart_script,
        "resolve_macos_signing_config",
        lambda *_a, **_kw: restart_script.MacosSigningConfig(mode="adhoc"),
    )

    events: list[tuple[str, object]] = []

    def fake_stop(package_dir: Path, _logger: object, **_kw: object) -> None:
        events.append(("stop", package_dir))

    def fake_build(**_kw: object) -> Path:
        events.append(("build", tmp_path / "dist" / "Conflua.app"))
        return tmp_path / "dist" / "Conflua.app"

    def fake_run_checked(_label: str, command: Sequence[str], **_kw: object) -> None:
        events.append(("finalize", list(command)))

    def fake_install(source_app: Path, target_app: Path, _logger: object) -> Path:
        events.append(("install", (source_app, target_app)))
        return target_app

    def fake_launch(package_dir: Path, executable: Path, _logger: object, **kwargs: object) -> None:
        events.append(("launch", (package_dir, executable, kwargs.get("step_prefix"))))

    monkeypatch.setattr(restart_script, "stop_locking_processes", fake_stop)
    monkeypatch.setattr(restart_script, "build_tauri_package", fake_build)
    monkeypatch.setattr(restart_script, "run_checked", fake_run_checked)
    monkeypatch.setattr(restart_script, "install_macos_app_bundle", fake_install)
    monkeypatch.setattr(restart_script, "launch_desktop_app", fake_launch)

    rc = restart_script.rebuild_and_restart(args, repo_root=tmp_path, platform_name="darwin")

    assert rc == 0
    assert events == [
        ("stop", tmp_path / "dist" / "Conflua.app"),
        ("build", tmp_path / "dist" / "Conflua.app"),
        (
            "finalize",
            [
                "/tools/uv",
                "run",
                "--locked",
                "--no-sync",
                "python",
                "scripts/desktop_build.py",
                "--sidecar",
                "rust",
                "--smoke",
            ],
        ),
        ("stop", expected_install_app),
        ("install", (tmp_path / "dist" / "Conflua.app", expected_install_app)),
        ("launch", (expected_install_app, expected_install_exe, "Step 4/4")),
    ]

    # A build failure must never stop or replace the running installed macOS app
    events.clear()

    def failing_build(**_kw: object) -> Path:
        events.append(("build-fail", None))
        raise RuntimeError("compile failed")

    monkeypatch.setattr(restart_script, "build_tauri_package", failing_build)
    with pytest.raises(RuntimeError, match="compile failed"):
        restart_script.rebuild_and_restart(args, repo_root=tmp_path, platform_name="darwin")

    assert events == [
        ("stop", tmp_path / "dist" / "Conflua.app"),
        ("build-fail", None),
    ]


def test_build_desktop_launch_env_strips_orca_make_and_orca_term_program(
    restart_script: ModuleType, monkeypatch: MonkeyPatch
) -> None:
    orca_env = restart_script.build_desktop_launch_env(
        {
            "PATH": r"C:\Tools;C:\Windows\System32",
            "CONFLUA_PROFILE": "prod",
            "HTTPS_PROXY": "http://127.0.0.1:7890",
            "ORCA": "keep-without-underscore",
            "MY_ORCA_VAR": "keep-non-prefix",
            "ORCA_PANE_KEY": "pane-1",
            "orca_tab_id": "tab-2",
            "Orca_Agent_Hook_Endpoint": "http://127.0.0.1:9999",
            "MAKE_TERMOUT": "/dev/pts/1",
            "make_termerr": "/dev/pts/2",
            "TERM_PROGRAM": " Orca ",
            "TERM_PROGRAM_VERSION": "1.2.3",
        }
    )

    assert orca_env == {
        "PATH": r"C:\Tools;C:\Windows\System32",
        "CONFLUA_PROFILE": "prod",
        "HTTPS_PROXY": "http://127.0.0.1:7890",
        "ORCA": "keep-without-underscore",
        "MY_ORCA_VAR": "keep-non-prefix",
    }

    non_orca_env = restart_script.build_desktop_launch_env(
        {
            "PATH": "/usr/local/bin:/usr/bin",
            "ORCA_PANE_KEY": "pane-2",
            "MAKE_TERMOUT": "/dev/ttys001",
            "TERM_PROGRAM": "WezTerm",
            "TERM_PROGRAM_VERSION": "20260101",
        }
    )
    assert non_orca_env == {
        "PATH": "/usr/local/bin:/usr/bin",
        "TERM_PROGRAM": "WezTerm",
        "TERM_PROGRAM_VERSION": "20260101",
    }

    monkeypatch.setenv("ORCA_PANE_KEY", "from-os-env")
    monkeypatch.setenv("MAKE_TERMOUT", "/dev/pts/9")
    monkeypatch.setenv("TERM_PROGRAM", "Orca")
    monkeypatch.setenv("TERM_PROGRAM_VERSION", "9.9.9")
    monkeypatch.setenv("CONFLUA_TEST_KEEP", "preserved")

    from_os = restart_script.build_desktop_launch_env()
    assert not any(key.upper().startswith("ORCA_") for key in from_os)
    assert not any(key.upper() in {"MAKE_TERMOUT", "MAKE_TERMERR"} for key in from_os)
    assert not any(key.upper() in {"TERM_PROGRAM", "TERM_PROGRAM_VERSION"} for key in from_os)
    assert from_os["CONFLUA_TEST_KEEP"] == "preserved"
    assert any(key.upper() == "PATH" for key in from_os)


def test_launch_desktop_app_passes_sanitized_env_on_windows(
    restart_script: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    package_dir = tmp_path / "dist" / "conflua"
    package_dir.mkdir(parents=True)
    executable = package_dir / "conflua.exe"
    executable.write_bytes(b"stub")

    monkeypatch.setenv("ORCA_PANE_KEY", "pane-win")
    monkeypatch.setenv("orca_agent_hook_port", "4567")
    monkeypatch.setenv("MAKE_TERMOUT", "/dev/pts/1")
    monkeypatch.setenv("MAKE_TERMERR", "/dev/pts/2")
    monkeypatch.setenv("TERM_PROGRAM", "Orca")
    monkeypatch.setenv("TERM_PROGRAM_VERSION", "1.0.0")
    monkeypatch.setenv("CONFLUA_TEST_KEEP", "win-ok")

    captured: dict[str, object] = {}

    class DummyProcess:
        pid = 54321

    def fake_popen(command: Sequence[str], **kwargs: object) -> DummyProcess:
        captured["command"] = list(command)
        captured["kwargs"] = dict(kwargs)
        return DummyProcess()

    monkeypatch.setattr(restart_script.subprocess, "Popen", fake_popen)
    monkeypatch.setattr(restart_script.psutil, "pid_exists", lambda pid: pid == 54321)

    with restart_script.Logger(None) as logger:
        pid = restart_script.launch_desktop_app(
            package_dir,
            executable,
            logger,
            platform_name="win32",
            sleep_fn=lambda _: None,
        )

    assert pid == 54321
    assert captured["command"] == [str(executable)]
    kwargs = captured["kwargs"]
    assert isinstance(kwargs, dict)
    assert kwargs["cwd"] == package_dir
    env = kwargs["env"]
    assert isinstance(env, dict)
    assert not any(key.upper().startswith("ORCA_") for key in env)
    assert not any(key.upper() in {"MAKE_TERMOUT", "MAKE_TERMERR"} for key in env)
    assert not any(key.upper() in {"TERM_PROGRAM", "TERM_PROGRAM_VERSION"} for key in env)
    assert env["CONFLUA_TEST_KEEP"] == "win-ok"
    assert any(key.upper() == "PATH" for key in env)


def test_launch_desktop_app_passes_sanitized_env_on_macos(
    restart_script: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    package_dir = tmp_path / "dist" / "Conflua.app"
    executable = package_dir / "Contents" / "MacOS" / "conflua"
    executable.parent.mkdir(parents=True)
    executable.write_bytes(b"stub")

    monkeypatch.setenv("ORCA_PANE_KEY", "pane-mac")
    monkeypatch.setenv("MAKE_TERMOUT", "/dev/ttys001")
    monkeypatch.setenv("TERM_PROGRAM", "Orca")
    monkeypatch.setenv("TERM_PROGRAM_VERSION", "2.0.0")
    monkeypatch.setenv("CONFLUA_TEST_KEEP", "mac-ok")

    recorded: list[tuple[list[str], dict[str, object]]] = []

    def fake_run(command: Sequence[str], **kwargs: object) -> None:
        recorded.append((list(command), dict(kwargs)))

    monkeypatch.setattr(restart_script.subprocess, "run", fake_run)

    with restart_script.Logger(None) as logger:
        result = restart_script.launch_desktop_app(
            package_dir,
            executable,
            logger,
            platform_name="darwin",
        )

    assert result is None
    assert len(recorded) == 1
    cmd, kwargs = recorded[0]
    assert cmd == ["/usr/bin/open", "-a", str(package_dir)]
    assert kwargs["check"] is True
    env = kwargs["env"]
    assert isinstance(env, dict)
    assert not any(key.upper().startswith("ORCA_") for key in env)
    assert not any(key.upper() in {"MAKE_TERMOUT", "MAKE_TERMERR"} for key in env)
    assert not any(key.upper() in {"TERM_PROGRAM", "TERM_PROGRAM_VERSION"} for key in env)
    assert env["CONFLUA_TEST_KEEP"] == "mac-ok"
    assert any(key.upper() == "PATH" for key in env)
