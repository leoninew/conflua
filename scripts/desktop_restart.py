"""Rebuild desktop packages via desktop_build, replace running app, and restart.

On Windows, stops running Conflua desktop/MCP/WebView2 processes under
``dist/conflua``, delegates building and validation to ``scripts/desktop_build.py``,
and launches the newly built ``dist/conflua/conflua.exe``.

On macOS, builds and validates ``dist/Conflua.app`` first (so a failed build
never terminates the running app), stops running processes under the installed
application bundle (default ``/Applications/Conflua.app``, falling back to
``~/Applications/Conflua.app`` when ``/Applications`` is not writable),
atomically replaces the bundle with ``ditto``, and launches the updated app.

Use ``--detach`` when invoking from inside a Conflua-managed agent session so
the rebuild survives stopping the packaged desktop/MCP processes and the
caller's shell exiting.
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
import time
from collections.abc import Callable, Mapping, Sequence
from contextlib import suppress
from dataclasses import dataclass
from datetime import datetime
from pathlib import Path
from typing import Any, TextIO

import psutil
from desktop_build import (
    MacosSigningConfig,
    build_macos_signing_env,
    build_tauri_package,
    describe_macos_signing_config,
    resolve_desktop_sidecar,
    resolve_macos_signing_config,
    resolve_uv_executable,
)

REPO_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_LOG_PATH = REPO_ROOT / "build" / "desktop-restart.log"
DEFAULT_DETACH_DELAY_SECONDS = 4
WINDOWS_DETACHED_FLAGS = 0x00000008 | 0x00000200  # DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
_HOST_TERMINAL_ENV_PREFIX = "ORCA_"
_MAKE_TERMINAL_ENV_KEYS = frozenset({"MAKE_TERMOUT", "MAKE_TERMERR"})
_TERM_PROGRAM_ENV_KEYS = frozenset({"TERM_PROGRAM", "TERM_PROGRAM_VERSION"})


@dataclass(frozen=True)
class ProcessMatch:
    pid: int
    name: str
    exe: str
    cmdline: tuple[str, ...]


def _normalize_path(path: Path | str) -> str:
    text = str(path)
    if text.startswith("\\\\?\\"):
        text = text[4:]
    return os.path.normcase(os.path.normpath(text))


def package_paths(
    repo_root: Path = REPO_ROOT,
    platform_name: str | None = None,
) -> tuple[Path, Path]:
    """Return ``(package_dir, executable_path)`` for the current desktop platform."""
    system = sys.platform if platform_name is None else platform_name
    dist_root = repo_root / "dist"
    if system == "win32":
        package_dir = dist_root / "conflua"
        return package_dir, package_dir / "conflua.exe"
    if system == "darwin":
        package_dir = dist_root / "Conflua.app"
        return package_dir, package_dir / "Contents" / "MacOS" / "conflua"
    raise RuntimeError(f"Unsupported desktop rebuild platform: {system}")


def _directory_is_writable(directory: Path) -> bool:
    return directory.is_dir() and os.access(directory, os.W_OK | os.X_OK)


def resolve_macos_install_app_path(
    install_dir: Path | str | None = None,
    *,
    home_dir: Path | None = None,
    applications_dir: Path = Path("/Applications"),
    writable_check: Callable[[Path], bool] = _directory_is_writable,
) -> Path:
    """Resolve the destination macOS ``.app`` bundle path for local replacement."""
    if install_dir is not None and str(install_dir).strip():
        resolved = Path(str(install_dir).strip()).expanduser().resolve()
        if resolved.name.lower().endswith(".app"):
            return resolved
        return resolved / "Conflua.app"

    if writable_check(applications_dir):
        return applications_dir / "Conflua.app"

    home = Path.home() if home_dir is None else home_dir
    return home / "Applications" / "Conflua.app"


def _remove_bundle_path(path: Path, *, ignore_errors: bool = False) -> None:
    if path.is_symlink() or path.is_file():
        if ignore_errors:
            with suppress(OSError):
                path.unlink(missing_ok=True)
        else:
            path.unlink(missing_ok=True)
    elif path.exists():
        shutil.rmtree(path, ignore_errors=ignore_errors)


def install_macos_app_bundle(
    source_app: Path,
    target_app: Path,
    logger: Logger,
    *,
    runner: Callable[..., subprocess.CompletedProcess[Any]] = subprocess.run,
) -> Path:
    """Atomically replace ``target_app`` with a verified ``ditto`` copy of ``source_app``."""
    if not source_app.is_dir():
        raise FileNotFoundError(f"Built macOS app bundle not found: {source_app}")
    if not target_app.name.lower().endswith(".app"):
        raise ValueError(f"macOS install target must be a .app bundle path: {target_app}")

    resolved_source = source_app.resolve()
    resolved_target = target_app.resolve()
    if resolved_source == resolved_target:
        logger.step(f"Target macOS app matches built bundle ({target_app}); skipping copy.")
        return target_app
    if resolved_source in resolved_target.parents or resolved_target in resolved_source.parents:
        raise ValueError(
            f"macOS install target ({target_app}) cannot overlap source bundle ({source_app})"
        )

    parent_dir = target_app.parent
    parent_dir.mkdir(parents=True, exist_ok=True)
    stamp = f"{int(time.time())}-{os.getpid()}"
    staged_app = parent_dir / f".{target_app.name}.new-{stamp}"
    backup_app = parent_dir / f".{target_app.name}.bak-{stamp}"

    _remove_bundle_path(staged_app)
    _remove_bundle_path(backup_app)

    logger.step(f"Replacing {target_app} from {source_app} via ditto...")
    try:
        runner(["/usr/bin/ditto", str(source_app), str(staged_app)], check=True)
        with suppress(OSError, subprocess.SubprocessError):
            runner(
                ["/usr/bin/xattr", "-dr", "com.apple.quarantine", str(staged_app)],
                check=False,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )

        moved_existing = False
        if target_app.exists() or target_app.is_symlink():
            os.rename(target_app, backup_app)
            moved_existing = True
        try:
            os.rename(staged_app, target_app)
        except Exception:
            if (
                moved_existing
                and (backup_app.exists() or backup_app.is_symlink())
                and not (target_app.exists() or target_app.is_symlink())
            ):
                with suppress(OSError):
                    os.rename(backup_app, target_app)
            raise
    except Exception:
        _remove_bundle_path(staged_app, ignore_errors=True)
        raise

    _remove_bundle_path(backup_app, ignore_errors=True)

    with suppress(OSError):
        os.utime(target_app, None)

    logger.step(f"Installed macOS app bundle: {target_app}")
    return target_app


def _read_windows_registry_paths() -> list[str]:
    if sys.platform != "win32":
        return []
    try:
        import winreg
    except ImportError:
        return []

    paths: list[str] = []
    locations = (
        (winreg.HKEY_CURRENT_USER, r"Environment"),
        (
            winreg.HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        ),
    )
    for hive, subkey in locations:
        try:
            with winreg.OpenKey(hive, subkey) as key:
                raw_value, _ = winreg.QueryValueEx(key, "Path")
        except OSError:
            continue
        if not isinstance(raw_value, str):
            continue
        expanded = os.path.expandvars(raw_value)
        for entry in expanded.split(os.pathsep):
            cleaned = entry.strip()
            if cleaned:
                paths.append(cleaned)
    return paths


def build_toolchain_env(
    base_env: dict[str, str] | None = None,
    *,
    extra_dirs: Sequence[Path | str] = (),
    include_windows_registry: bool = True,
) -> dict[str, str]:
    """Build an environment whose PATH includes user toolchain directories."""
    env = dict(os.environ if base_env is None else base_env)
    raw_entries: list[str] = [str(item) for item in extra_dirs if str(item).strip()]
    current_path = env.get("PATH", "")
    if current_path:
        raw_entries.extend(part for part in current_path.split(os.pathsep) if part.strip())

    if include_windows_registry and sys.platform == "win32":
        raw_entries.extend(_read_windows_registry_paths())

    home = Path.home()
    fallback_dirs = (
        home / ".version-fox" / "cache" / "nodejs" / "current",
        home / ".version-fox" / "cache" / "python" / "current" / "Scripts",
        home / ".version-fox" / "cache" / "python" / "current",
        home / ".version-fox" / "sdks" / "nodejs",
        home / ".local" / "bin",
        home / "AppData" / "Local" / "Microsoft" / "WinGet" / "Links",
    )
    for candidate in fallback_dirs:
        if candidate.is_dir():
            raw_entries.append(str(candidate))

    deduped: list[str] = []
    seen: set[str] = set()
    for entry in raw_entries:
        normalized = _normalize_path(entry)
        if normalized in seen:
            continue
        seen.add(normalized)
        deduped.append(entry)
    env["PATH"] = os.pathsep.join(deduped)
    return env


def is_locking_process(
    *,
    pid: int,
    name: str,
    exe: str,
    cmdline: Sequence[str],
    package_dir: Path,
    platform_name: str | None = None,
    current_pid: int | None = None,
) -> bool:
    """Return True if a process holds binaries or WebView2 state for ``package_dir``."""
    self_pid = os.getpid() if current_pid is None else current_pid
    if pid == self_pid:
        return False

    system = sys.platform if platform_name is None else platform_name
    prefix = _normalize_path(package_dir).rstrip("\\/") + os.sep
    if exe:
        normalized_exe = _normalize_path(exe)
        if normalized_exe.startswith(prefix):
            return True

    if system == "win32" and name.lower() == "msedgewebview2.exe":
        joined = " ".join(cmdline).lower()
        if "--webview-exe-name=conflua.exe" in joined:
            return True
    return False


def find_locking_processes(
    package_dir: Path,
    *,
    platform_name: str | None = None,
    current_pid: int | None = None,
) -> list[ProcessMatch]:
    matches: list[ProcessMatch] = []
    for proc in psutil.process_iter(["pid", "name", "exe", "cmdline"]):
        try:
            info = proc.info
            pid = int(info["pid"])
            name = str(info.get("name") or "")
            exe = str(info.get("exe") or "")
            raw_cmdline = info.get("cmdline") or ()
            cmdline = tuple(str(part) for part in raw_cmdline)
        except (psutil.NoSuchProcess, psutil.AccessDenied, psutil.ZombieProcess, TypeError):
            continue
        if is_locking_process(
            pid=pid,
            name=name,
            exe=exe,
            cmdline=cmdline,
            package_dir=package_dir,
            platform_name=platform_name,
            current_pid=current_pid,
        ):
            matches.append(ProcessMatch(pid=pid, name=name, exe=exe, cmdline=cmdline))
    return matches


class Logger:
    def __init__(self, log_path: Path | None) -> None:
        self._log_path = log_path
        self._handle: TextIO | None = None

    def __enter__(self) -> Logger:
        if self._log_path is not None:
            self._log_path.parent.mkdir(parents=True, exist_ok=True)
            self._handle = self._log_path.open("w", encoding="utf-8", buffering=1)
        return self

    def __exit__(self, *_: object) -> None:
        if self._handle is not None:
            self._handle.close()
            self._handle = None

    def step(self, message: str) -> None:
        stamp = datetime.now().strftime("%H:%M:%S")
        self.write_line(f"[{stamp}] {message}")

    def write_line(self, line: str) -> None:
        with suppress(OSError):
            print(line, flush=True)
        if self._handle is not None:
            self._handle.write(f"{line}\n")
            self._handle.flush()


def _terminate_pid(pid: int, *, force: bool) -> None:
    try:
        proc = psutil.Process(pid)
        if force:
            proc.kill()
        else:
            proc.terminate()
    except (psutil.NoSuchProcess, psutil.AccessDenied, psutil.ZombieProcess):
        pass


def stop_locking_processes(
    package_dir: Path,
    logger: Logger,
    *,
    timeout_seconds: float = 15.0,
    platform_name: str | None = None,
    find_fn: Callable[[Path], list[ProcessMatch]] | None = None,
    terminate_fn: Callable[[int, bool], None] | None = None,
    sleep_fn: Callable[[float], None] = time.sleep,
) -> None:
    system = sys.platform if platform_name is None else platform_name
    finder = (
        find_fn
        if find_fn is not None
        else lambda target: find_locking_processes(target, platform_name=system)
    )
    terminator = (
        terminate_fn
        if terminate_fn is not None
        else lambda pid, force: _terminate_pid(pid, force=force)
    )

    targets = finder(package_dir)
    if not targets:
        logger.step(f"No running Conflua processes found under {package_dir}.")
        return

    primary_name = "conflua.exe" if system == "win32" else "conflua"
    primaries = [item for item in targets if item.name.lower() == primary_name]
    others = [item for item in targets if item.name.lower() != primary_name]
    force_first = system == "win32"

    for item in primaries:
        logger.step(f"Stopping {item.name} (PID {item.pid})...")
        terminator(item.pid, force_first)
    if primaries:
        sleep_fn(0.6)
    for item in others:
        logger.step(f"Stopping {item.name} (PID {item.pid})...")
        terminator(item.pid, force_first)
    if others and not force_first:
        sleep_fn(0.6)

    deadline = time.monotonic() + timeout_seconds
    while time.monotonic() < deadline:
        remaining = finder(package_dir)
        if not remaining:
            logger.step(f"All Conflua processes under {package_dir} have exited.")
            return
        for item in remaining:
            terminator(item.pid, True)
        sleep_fn(0.4)

    still_alive = finder(package_dir)
    if still_alive:
        summary = ", ".join(f"{item.name}(PID {item.pid})" for item in still_alive)
        raise TimeoutError(f"Timed out waiting for Conflua processes to exit: {summary}")


def run_checked(
    label: str,
    command: Sequence[str],
    *,
    cwd: Path,
    env: dict[str, str],
    logger: Logger,
) -> None:
    logger.step(label)
    process = subprocess.Popen(
        list(command),
        cwd=cwd,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    assert process.stdout is not None
    for raw_line in process.stdout:
        logger.write_line(raw_line.rstrip("\r\n"))
    returncode = process.wait()
    if returncode != 0:
        raise RuntimeError(f"{label} failed with exit code {returncode}")


def build_desktop_launch_env(
    base_env: Mapping[str, str] | None = None,
) -> dict[str, str]:
    """Return a sanitized environment for launching the packaged desktop app."""
    source: Mapping[str, str] = os.environ if base_env is None else base_env
    is_orca_terminal = any(
        key.upper() == "TERM_PROGRAM" and value.strip().lower() == "orca"
        for key, value in source.items()
    )
    sanitized: dict[str, str] = {}
    for key, value in source.items():
        upper = key.upper()
        if upper.startswith(_HOST_TERMINAL_ENV_PREFIX):
            continue
        if upper in _MAKE_TERMINAL_ENV_KEYS:
            continue
        if is_orca_terminal and upper in _TERM_PROGRAM_ENV_KEYS:
            continue
        sanitized[key] = value
    return sanitized


def launch_desktop_app(
    package_dir: Path,
    executable: Path,
    logger: Logger,
    *,
    platform_name: str | None = None,
    step_prefix: str = "Step 3/3",
    sleep_fn: Callable[[float], None] = time.sleep,
) -> int | None:
    system = sys.platform if platform_name is None else platform_name
    if not executable.is_file():
        raise FileNotFoundError(f"Build completed but executable not found at: {executable}")

    launch_env = build_desktop_launch_env()
    logger.step(f"{step_prefix}: Launching newly built Conflua ({executable})...")
    if system == "darwin":
        subprocess.run(["/usr/bin/open", "-a", str(package_dir)], check=True, env=launch_env)
        logger.step(f"Conflua launch command completed: {package_dir}")
        return None

    started = subprocess.Popen(
        [str(executable)],
        cwd=package_dir,
        env=launch_env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        creationflags=WINDOWS_DETACHED_FLAGS,
        close_fds=True,
    )
    sleep_fn(3.0)
    if psutil.pid_exists(started.pid):
        logger.step(f"Conflua started successfully (PID {started.pid}): {executable}")
        return started.pid
    logger.step(f"Conflua launch command completed ({executable}). Check window or system tray.")
    return None


def _build_worker_args(args: argparse.Namespace, log_path: Path) -> list[str]:
    delay = DEFAULT_DETACH_DELAY_SECONDS if args.delay is None else args.delay
    command = [
        sys.executable,
        str(Path(__file__).resolve()),
        "--delay",
        str(delay),
        "--log-file",
        str(log_path),
    ]
    if args.fast:
        command.append("--fast")
    if args.skip_web_build:
        command.append("--skip-web-build")
    if args.no_restart:
        command.append("--no-restart")
    if args.sidecar is not None:
        command.extend(["--sidecar", args.sidecar])
    if getattr(args, "install_dir", None) is not None:
        command.extend(["--install-dir", str(args.install_dir)])
    return command


def _quote_powershell(value: str) -> str:
    return "'" + value.replace("'", "''") + "'"


def _spawn_windows_wmi(command: Sequence[str], cwd: Path) -> int:
    shell = shutil.which("pwsh") or shutil.which("powershell.exe") or "powershell.exe"
    command_line = subprocess.list2cmdline(list(command))
    ps_script = (
        "$res = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ "
        f"CommandLine = {_quote_powershell(command_line)}; "
        f"CurrentDirectory = {_quote_powershell(str(cwd))} "
        "}; "
        "if ($res.ReturnValue -ne 0) { "
        "Write-Error ('Win32_Process.Create failed with code ' + $res.ReturnValue); exit 1 "
        "}; "
        "Write-Output $res.ProcessId"
    )
    completed = subprocess.run(
        [shell, "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", ps_script],
        cwd=cwd,
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )
    if completed.returncode != 0:
        detail = (completed.stderr or completed.stdout).strip()
        raise RuntimeError(f"Failed to launch detached worker via WMI: {detail}")
    lines = [line.strip() for line in completed.stdout.splitlines() if line.strip()]
    if not lines or not lines[-1].isdigit():
        raise RuntimeError(f"Unexpected WMI ProcessId output: {completed.stdout!r}")
    return int(lines[-1])


def launch_detached_worker(
    args: argparse.Namespace,
    *,
    repo_root: Path = REPO_ROOT,
    platform_name: str | None = None,
    wmi_spawner: Callable[[Sequence[str], Path], int] = _spawn_windows_wmi,
    sleep_fn: Callable[[float], None] = time.sleep,
) -> int:
    system = sys.platform if platform_name is None else platform_name
    log_path = Path(args.log_file).resolve()
    log_path.parent.mkdir(parents=True, exist_ok=True)
    if log_path.exists():
        log_path.unlink()

    worker_cmd = _build_worker_args(args, log_path)
    if system == "win32":
        pid = wmi_spawner(worker_cmd, repo_root)
    else:
        proc = subprocess.Popen(
            worker_cmd,
            cwd=repo_root,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
            close_fds=True,
        )
        pid = proc.pid

    deadline = time.monotonic() + 5.0
    while time.monotonic() < deadline:
        if log_path.is_file() and log_path.stat().st_size > 0:
            break
        if not psutil.pid_exists(pid):
            break
        sleep_fn(0.2)

    print(f"Launched detached rebuild worker (PID {pid})")
    print(f"Log file: {log_path}")
    return pid


def rebuild_and_restart(
    args: argparse.Namespace,
    *,
    repo_root: Path = REPO_ROOT,
    platform_name: str | None = None,
) -> int:
    system = sys.platform if platform_name is None else platform_name
    package_dir, executable = package_paths(repo_root, platform_name=system)
    install_dir_arg = getattr(args, "install_dir", None)
    install_app = (
        resolve_macos_install_app_path(install_dir_arg) if system == "darwin" else package_dir
    )
    launch_executable = (
        install_app / "Contents" / "MacOS" / "conflua" if system == "darwin" else executable
    )
    log_path = Path(args.log_file).resolve() if args.log_file else None
    delay = 0 if args.delay is None else args.delay

    with Logger(log_path) as logger:
        logger.step(f"Repo root: {repo_root}")
        logger.step(f"Built package: {package_dir}")
        if system == "darwin":
            logger.step(f"macOS install target: {install_app}")
        elif install_dir_arg is not None:
            logger.step("Note: --install-dir is macOS-only and ignored on Windows.")
        logger.step(f"Target executable: {launch_executable}")
        if log_path is not None:
            logger.step(f"Log file: {log_path}")

        env = build_toolchain_env()
        macos_signing: MacosSigningConfig | None = None
        if system == "darwin":
            env = build_macos_signing_env(repo_root, base_env=env)
            macos_signing = resolve_macos_signing_config(repo_root, env=env)
            logger.step(f"macOS signing mode: {describe_macos_signing_config(macos_signing)}")
        uv = resolve_uv_executable(env)

        if delay > 0:
            logger.step(f"Waiting {delay} second(s) before starting rebuild/restart...")
            time.sleep(delay)

        def _run_logged_step(
            label: str,
            command: Sequence[str],
            cwd: Path,
            step_env: dict[str, str],
        ) -> None:
            run_checked(label, command, cwd=cwd, env=step_env, logger=logger)

        effective_sidecar = resolve_desktop_sidecar(args.sidecar, env=env)
        logger.step(f"Backend sidecar mode: {effective_sidecar}")

        finalize_cmd = [
            uv,
            "run",
            "--locked",
            "--no-sync",
            "python",
            "scripts/desktop_build.py",
            "--sidecar",
            effective_sidecar,
        ]
        if args.fast:
            finalize_cmd.append("--smoke")
            finalize_label = (
                "Validating package and running smoke checks (scripts/desktop_build.py --smoke)..."
            )
        else:
            finalize_label = (
                "Validating package and archiving release ZIP (scripts/desktop_build.py)..."
            )

        if system == "darwin":
            same_bundle = package_dir.resolve() == install_app.resolve()
            logger.step(f"Step 1/4: Building and validating {package_dir}...")
            stop_locking_processes(package_dir, logger, timeout_seconds=15.0, platform_name=system)
            build_tauri_package(
                repo_root=repo_root,
                skip_web_build=args.skip_web_build,
                sidecar=effective_sidecar,
                env=env,
                run_step=_run_logged_step,
                system="macos",
                macos_signing=macos_signing,
            )
            run_checked(finalize_label, finalize_cmd, cwd=repo_root, env=env, logger=logger)

            if same_bundle:
                logger.step(
                    f"Step 2/4: Running processes under {install_app} were already stopped."
                )
            else:
                logger.step(f"Step 2/4: Closing running Conflua processes under {install_app}...")
                stop_locking_processes(
                    install_app, logger, timeout_seconds=15.0, platform_name=system
                )

            logger.step(f"Step 3/4: Installing {package_dir} into {install_app}...")
            install_macos_app_bundle(package_dir, install_app, logger)

            if args.no_restart:
                logger.step("Step 4/4: Skipping desktop launch (--no-restart).")
            else:
                launch_desktop_app(
                    install_app,
                    launch_executable,
                    logger,
                    platform_name=system,
                    step_prefix="Step 4/4",
                )
            return 0

        logger.step(f"Step 1/3: Closing running Conflua processes under {package_dir}...")
        stop_locking_processes(package_dir, logger, timeout_seconds=15.0, platform_name=system)

        logger.step("Step 2/3: Building Conflua desktop application...")
        build_tauri_package(
            repo_root=repo_root,
            skip_web_build=args.skip_web_build,
            sidecar=effective_sidecar,
            env=env,
            run_step=_run_logged_step,
            system="windows",
            macos_signing=macos_signing,
        )
        run_checked(finalize_label, finalize_cmd, cwd=repo_root, env=env, logger=logger)

        if args.no_restart:
            logger.step("Step 3/3: Skipping desktop launch (--no-restart).")
        else:
            launch_desktop_app(
                package_dir,
                launch_executable,
                logger,
                platform_name=system,
                step_prefix="Step 3/3",
            )

    return 0


def parse_args(argv: Sequence[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--detach",
        action="store_true",
        help=(
            "Launch the rebuild in an independent detached process (via WMI on Windows) "
            "so it survives stopping Conflua or the caller's shell exiting"
        ),
    )
    parser.add_argument(
        "--delay",
        type=int,
        default=None,
        help=(
            "Seconds to wait before stopping running Conflua processes "
            f"(default: 0 in foreground, {DEFAULT_DETACH_DELAY_SECONDS} with --detach)"
        ),
    )
    parser.add_argument(
        "--fast",
        action="store_true",
        help="Run `scripts/desktop_build.py --smoke` instead of archiving the release ZIP",
    )
    parser.add_argument(
        "--skip-web-build",
        action="store_true",
        help="Skip building `web/dist` and reuse existing frontend build output",
    )
    parser.add_argument(
        "--sidecar",
        choices=("rust", "python"),
        default=None,
        help="Backend sidecar implementation (default: rust, or CONFLUA_DESKTOP_SIDECAR)",
    )
    parser.add_argument(
        "--install-dir",
        type=Path,
        default=None,
        help=(
            "macOS install directory or .app bundle path "
            "(default: /Applications/Conflua.app, fallback ~/Applications/Conflua.app)"
        ),
    )
    parser.add_argument(
        "--no-restart",
        action="store_true",
        help="Rebuild, validate (and install on macOS) without launching the desktop app afterward",
    )
    parser.add_argument(
        "--log-file",
        type=Path,
        default=DEFAULT_LOG_PATH,
        help=f"Transcript log path (default: {DEFAULT_LOG_PATH})",
    )
    args = parser.parse_args(argv)
    if args.delay is not None and args.delay < 0:
        parser.error("--delay must be >= 0")
    return args


def main(argv: Sequence[str] | None = None) -> int:
    args = parse_args(argv)
    if args.detach:
        launch_detached_worker(args)
        return 0
    return rebuild_and_restart(args)


if __name__ == "__main__":
    raise SystemExit(main())
