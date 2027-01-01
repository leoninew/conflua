from __future__ import annotations

import contextlib
import functools
import hashlib
import json
import os
import shlex
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import tomllib
import urllib.error
import urllib.request
from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path
from typing import Any
from uuid import uuid4

import pytest


def _read_workspace_version() -> str:
    cargo_toml = Path(__file__).resolve().parents[2] / "Cargo.toml"
    with cargo_toml.open("rb") as file:
        data = tomllib.load(file)
    workspace = data.get("workspace")
    package = workspace.get("package") if isinstance(workspace, dict) else None
    version = package.get("version") if isinstance(package, dict) else None
    if not isinstance(version, str) or not version.strip():
        raise RuntimeError(f"Missing [workspace.package].version in {cargo_toml}")
    return version.strip()


EXPECTED_VERSION = _read_workspace_version()
EXPECTED_SQLITE_REVISION = "sqlite_session_reasoning_effort_20261231"
RUST_SQLITE_REVISION = EXPECTED_SQLITE_REVISION
EXPECTED_SQLITE_TABLES = frozenset(
    {
        "alembic_version",
        "channels",
        "deliveries",
        "dispatch_leases",
        "member_context_messages",
        "member_context_queries",
        "member_groups",
        "members",
        "message_group_mentions",
        "message_mentions",
        "message_recipients",
        "messages",
        "room_events",
        "rooms",
        "sessions",
        "task_dependencies",
        "tasks",
    }
)
MCP_PROTOCOL_VERSION = "2025-03-26"
FULL_MCP_TOOL_COUNT = 55
RUST_EXTRA_MCP_TOOLS = frozenset({"inbox_pull", "inbox_ack"})
RUST_FULL_MCP_TOOL_COUNT = FULL_MCP_TOOL_COUNT + len(RUST_EXTRA_MCP_TOOLS)
RUST_EXTRA_MCP_TOOL_ARGS: dict[str, frozenset[str]] = {
    "member_add": frozenset({"hosting_mode"}),
    "member_bind": frozenset({"hosting_mode"}),
    "member_update": frozenset({"hosting_mode"}),
}
_AMBIENT_CONTEXT_ENV_KEYS = (
    "CONFLUA_SESSION_ID",
    "CODEX_THREAD_ID",
    "ANTIGRAVITY_CONVERSATION_ID",
    "CONFLUA_CHANNEL_ID",
    "CONFLUA_URL",
    "CONFLUA_DATABASE__URL",
)


def default_rust_cli_command() -> tuple[str, ...]:
    repo_root = Path(__file__).resolve().parents[2]
    exe_names = ("conflua-cli.exe", "conflua-cli")
    for profile in ("release", "debug"):
        for name in exe_names:
            candidate = repo_root / "target" / profile / name
            if candidate.is_file():
                return (str(candidate),)
    resolved = shutil.which("conflua-cli") or shutil.which("conflua")
    if resolved is not None:
        return (resolved,)
    raise RuntimeError(
        "Could not locate Rust conflua-cli executable; run `cargo build -p conflua-cli --locked` "
        "or set CONFLUA_CONTRACT_CMD"
    )


def default_server_command() -> tuple[str, ...]:
    raw = os.environ.get("CONFLUA_CONTRACT_SERVER_CMD", "").strip()
    if raw:
        command = tuple(shlex.split(raw))
        if not command:
            raise RuntimeError("CONFLUA_CONTRACT_SERVER_CMD must not be empty")
        return command
    repo_root = Path(__file__).resolve().parents[2]
    exe_names = ("conflua-server.exe", "conflua-server")
    for profile in ("release", "debug"):
        for name in exe_names:
            candidate = repo_root / "target" / profile / name
            if candidate.is_file():
                return (str(candidate),)
    resolved = shutil.which("conflua-server")
    if resolved is not None:
        return (resolved,)
    raise RuntimeError(
        "Could not locate Rust conflua-server executable; run "
        "`cargo build -p conflua-server --locked` or set CONFLUA_CONTRACT_SERVER_CMD"
    )


def write_python_cli_stub(path: Path, body: str) -> Path:
    """Write a Python CLI stub script that is directly executable on POSIX and Windows."""
    if os.name == "nt":
        py_path = path.with_suffix(".py")
        py_path.write_text(body, encoding="utf-8")
        cmd_path = path.with_suffix(".cmd")
        cmd_path.write_text(
            f'@echo off\r\n"{sys.executable}" "%~dp0{py_path.name}" %*\r\n',
            encoding="utf-8",
            newline="",
        )
        return cmd_path
    path.write_text(body, encoding="utf-8")
    path.chmod(0o755)
    return path


@functools.lru_cache(maxsize=1)
def _build_windows_python_stub_launcher() -> Path | None:
    """Compile a tiny native .exe launcher once per process for runtimes that reject .cmd shims."""
    rustc = shutil.which("rustc")
    if rustc is None:
        return None
    launcher_src = (
        "use std::env;\n"
        "use std::process::{Command, ExitCode};\n"
        "fn main() -> ExitCode {\n"
        '    let exe = env::current_exe().expect("current_exe");\n'
        '    let py = exe.with_extension("py");\n'
        '    let py_file = exe.with_extension("python");\n'
        '    let python = std::fs::read_to_string(py_file).expect("python");\n'
        "    let status = Command::new(python.trim())\n"
        "        .arg(&py)\n"
        "        .args(env::args_os().skip(1))\n"
        "        .status()\n"
        '        .expect("spawn python");\n'
        "    ExitCode::from(status.code().unwrap_or(1) as u8)\n"
        "}\n"
    )
    src_hash = hashlib.sha256(launcher_src.encode("utf-8")).hexdigest()[:12]
    cache_dir = Path(tempfile.gettempdir()) / "conflua-contract-win-launcher"
    cache_dir.mkdir(parents=True, exist_ok=True)
    exe_path = cache_dir / f"py-stub-launcher-{src_hash}.exe"
    if exe_path.is_file():
        return exe_path
    pid = os.getpid()
    src_path = cache_dir / f"py-stub-launcher-{src_hash}-{pid}.rs"
    tmp_exe = cache_dir / f"py-stub-launcher-{src_hash}-{pid}.exe"
    tmp_pdb = tmp_exe.with_suffix(".pdb")
    try:
        src_path.write_text(launcher_src, encoding="utf-8")
        proc = subprocess.run(
            [rustc, "-O", str(src_path), "-o", str(tmp_exe)],
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode != 0 or not tmp_exe.is_file():
            return None
        with contextlib.suppress(OSError):
            tmp_exe.replace(exe_path)
        return exe_path if exe_path.is_file() else tmp_exe
    finally:
        with contextlib.suppress(OSError):
            src_path.unlink()
        with contextlib.suppress(OSError):
            tmp_pdb.unlink()
        if exe_path.is_file() and tmp_exe.is_file():
            with contextlib.suppress(OSError):
                tmp_exe.unlink()


def write_native_python_cli_stub(path: Path, body: str) -> Path:
    """Write a native-executable Python CLI stub (native .exe on Windows for Claude parity)."""
    if os.name != "nt":
        return write_python_cli_stub(path, body)
    launcher = _build_windows_python_stub_launcher()
    if launcher is None:
        pytest.skip("rustc is required on Windows to build native .exe stub for Claude tests")
    py_path = path.with_suffix(".py")
    py_path.write_text(body, encoding="utf-8")
    path.with_suffix(".python").write_text(sys.executable, encoding="utf-8")
    exe_path = path.with_suffix(".exe")
    shutil.copy2(launcher, exe_path)
    return exe_path


def _parse_bool_env(name: str) -> bool:
    return os.environ.get(name, "").strip().lower() in {"1", "true", "yes"}


def _build_clean_env(home: Path, static_dir: Path) -> dict[str, str]:
    env = dict(os.environ)
    for key in _AMBIENT_CONTEXT_ENV_KEYS:
        env.pop(key, None)
    for key in list(env):
        if key.startswith("CONFLUA_CONTRACT_"):
            env.pop(key, None)
    env["HOME"] = str(home)
    env["USERPROFILE"] = str(home)
    env["CONFLUA_PROFILE"] = ""
    env["CONFLUA_SERVER__PORT"] = "0"
    env["CONFLUA_REMOTE_ACCESS__ENABLED"] = "false"
    env["CONFLUA_REMOTE_ACCESS__VISIBLE"] = "true"
    env["CONFLUA_PLUGIN_SYNC__ENABLED"] = "false"
    env["CONFLUA_STATIC__DIRECTORY"] = str(static_dir)
    env["PYTHONUTF8"] = "1"
    env["PYTHONUNBUFFERED"] = "1"
    return env


def _prepare_isolated_dirs(root: Path) -> tuple[Path, Path, Path, dict[str, str]]:
    home = root / "home"
    user_root = home / ".conflua"
    static_dir = root / "static"
    user_root.mkdir(parents=True, exist_ok=True)
    static_dir.mkdir(parents=True, exist_ok=True)
    (static_dir / "index.html").write_text(
        "<!doctype html><html><body>contract</body></html>",
        encoding="utf-8",
    )
    (user_root / ".env").write_text(
        "CONFLUA_SERVER__PORT=0\nCONFLUA_REMOTE_ACCESS__ENABLED=false\n",
        encoding="utf-8",
    )
    return home, user_root, static_dir, _build_clean_env(home, static_dir)


@dataclass(frozen=True)
class ContractTarget:
    command: tuple[str, ...]
    is_poc: bool

    @property
    def is_rust(self) -> bool:
        if not self.command:
            return False
        return Path(self.command[0]).stem.lower() == "conflua-cli"

    def run(
        self,
        args: list[str],
        *,
        env: dict[str, str],
        cwd: Path,
        stdin_text: str | None = None,
        timeout: float = 30.0,
    ) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [*self.command, *args],
            input=stdin_text,
            env=env,
            cwd=cwd,
            capture_output=True,
            text=True,
            encoding="utf-8",
            timeout=timeout,
            check=False,
        )

    def popen(
        self,
        args: list[str],
        *,
        env: dict[str, str],
        cwd: Path,
    ) -> subprocess.Popen[str]:
        return subprocess.Popen(
            [*self.command, *args],
            env=env,
            cwd=cwd,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            bufsize=1,
        )


@dataclass(frozen=True)
class IsolatedEnv:
    root: Path
    home: Path
    user_root: Path
    static_dir: Path
    db_path: Path
    env: dict[str, str]

    def with_overrides(self, **overrides: str) -> dict[str, str]:
        return {**self.env, **overrides}


@dataclass(frozen=True)
class LiveServer:
    url: str
    root: Path
    user_root: Path
    db_path: Path
    desktop_token: str
    base_env: dict[str, str]

    def cli_env(self, **overrides: str) -> dict[str, str]:
        env = {**self.base_env, "CONFLUA_URL": self.url}
        for key, value in overrides.items():
            env[key] = value
        return env

    def bind_test_session(
        self,
        *,
        room_id: str,
        channel_id: str,
        member_id: str,
        session_id: str,
        name: str = "contract-session",
        runtime: str = "codex",
        hosting_mode: str = "managed",
    ) -> None:
        """Bind a synthetic session row directly in the isolated temp SQLite DB."""
        with sqlite3.connect(self.db_path) as connection:
            connection.execute("PRAGMA foreign_keys = ON")
            connection.execute(
                """
                INSERT OR IGNORE INTO sessions (id, room_id, name, provider, runtime, presence)
                VALUES (?, ?, ?, ?, ?, 'available')
                """,
                (session_id, room_id, name, runtime, runtime),
            )
            cursor = connection.execute(
                """
                UPDATE members
                SET session_id = ?, presence = 'available', hosting_mode = ?
                WHERE room_id = ? AND channel_id = ? AND id = ?
                """,
                (session_id, hosting_mode, room_id, channel_id, member_id),
            )
            if cursor.rowcount != 1:
                raise AssertionError(
                    f"Expected to bind 1 member row for member_id={member_id}, "
                    f"got {cursor.rowcount}"
                )
            connection.commit()


def read_json_line(
    process: subprocess.Popen[str], *, timeout: float = 20.0, label: str = "stdout"
) -> dict[str, Any]:
    """Read one JSON object line from a subprocess stdout stream with a hard timeout."""
    assert process.stdout is not None
    result: list[str] = []
    error: list[BaseException] = []

    def _reader() -> None:
        assert process.stdout is not None
        try:
            result.append(process.stdout.readline())
        except BaseException as exc:  # pragma: no cover - defensive pipe read guard
            error.append(exc)

    thread = threading.Thread(target=_reader, daemon=True)
    thread.start()
    thread.join(timeout=timeout)
    if thread.is_alive():
        raise TimeoutError(f"Timed out after {timeout:.1f}s waiting for {label}")
    if error:
        raise error[0]
    line = result[0] if result else ""
    if not line:
        stderr_text = ""
        if process.stderr is not None and process.poll() is not None:
            with contextlib.suppress(OSError, ValueError):
                stderr_text = process.stderr.read().strip()
        raise AssertionError(
            f"Process closed stdout before emitting {label} "
            f"(rc={process.poll()}, stderr={stderr_text!r})"
        )
    payload = json.loads(line)
    if not isinstance(payload, dict):
        raise AssertionError(f"Expected JSON object on {label}, got: {payload!r}")
    return payload


def http_request(
    url: str,
    *,
    method: str = "GET",
    headers: dict[str, str] | None = None,
    body: bytes | None = None,
    timeout: float = 10.0,
) -> tuple[int, str]:
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    request = urllib.request.Request(url, data=body, method=method, headers=headers or {})
    try:
        with opener.open(request, timeout=timeout) as response:
            return int(response.status), response.read().decode("utf-8")
    except urllib.error.HTTPError as exc:
        return int(exc.code), exc.read().decode("utf-8")


def terminate_process(process: subprocess.Popen[str]) -> None:
    if process.poll() is None:
        process.kill()
        with contextlib.suppress(subprocess.TimeoutExpired):
            process.wait(timeout=5.0)
    for stream in (process.stdin, process.stdout, process.stderr):
        if stream is not None:
            with contextlib.suppress(OSError, ValueError):
                stream.close()


def _drain_stream_async(stream: Any, *, sink: list[str] | None = None) -> None:
    """Drain a child pipe continuously so long-lived servers never block on full OS buffers."""

    def _drain() -> None:
        with contextlib.suppress(OSError, ValueError):
            for line in stream:
                if sink is not None and len(sink) < 200:
                    sink.append(line)

    threading.Thread(target=_drain, daemon=True).start()


def wait_for_ready_file(
    process: subprocess.Popen[str],
    ready_file: Path,
    *,
    stderr_lines: list[str],
    timeout: float = 30.0,
    label: str = "conflua-server",
) -> str:
    """Wait until ``conflua-server`` atomically writes its ready JSON file and return its URL."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if ready_file.is_file():
            try:
                payload = json.loads(ready_file.read_text(encoding="utf-8"))
            except (OSError, json.JSONDecodeError):
                payload = None
            if isinstance(payload, dict):
                url = str(payload.get("url") or "")
                if url.startswith("http://127.0.0.1:"):
                    return url
        if process.poll() is not None:
            tail = "".join(stderr_lines[-40:]).strip()
            raise AssertionError(
                f"{label} exited before writing ready file {ready_file} "
                f"(rc={process.returncode}, stderr={tail!r})"
            )
        time.sleep(0.05)
    tail = "".join(stderr_lines[-40:]).strip()
    raise TimeoutError(
        f"Timed out after {timeout:.1f}s waiting for {label} ready file {ready_file} "
        f"(rc={process.poll()}, stderr={tail!r})"
    )


@contextlib.contextmanager
def run_conflua_server(
    *,
    root: Path,
    user_root: Path,
    env: dict[str, str],
    command: tuple[str, ...] | None = None,
    label: str = "conflua-server",
) -> Iterator[LiveServer]:
    """Start an isolated ``conflua-server`` instance synchronized via CONFLUA_SERVER__READY_FILE."""
    ready_file = root / f"server-ready-{uuid4().hex[:8]}.json"
    run_env = {
        **env,
        "CONFLUA_SERVER__PORT": "0",
        "CONFLUA_SERVER__READY_FILE": str(ready_file),
        "CONFLUA_REMOTE_ACCESS__VISIBLE": "true",
    }
    stderr_lines: list[str] = []
    process = subprocess.Popen(
        list(command or default_server_command()),
        env=run_env,
        cwd=root,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        bufsize=1,
    )
    if process.stdout is not None:
        _drain_stream_async(process.stdout)
    if process.stderr is not None:
        _drain_stream_async(process.stderr, sink=stderr_lines)
    try:
        url = wait_for_ready_file(
            process,
            ready_file,
            stderr_lines=stderr_lines,
            timeout=30.0,
            label=label,
        )
        yield LiveServer(
            url=url,
            root=root,
            user_root=user_root,
            db_path=user_root / "data" / "conflua.db",
            desktop_token="",
            base_env=env,
        )
        if process.poll() is None:
            with contextlib.suppress(OSError):
                process.terminate()
            with contextlib.suppress(subprocess.TimeoutExpired):
                process.wait(timeout=15.0)
    finally:
        terminate_process(process)
        with contextlib.suppress(OSError):
            ready_file.unlink(missing_ok=True)


@pytest.fixture(scope="session")
def contract_target() -> ContractTarget:
    raw = os.environ.get("CONFLUA_CONTRACT_CMD", "").strip()
    command = tuple(shlex.split(raw)) if raw else default_rust_cli_command()
    if not command:
        raise RuntimeError("CONFLUA_CONTRACT_CMD must not be empty")
    return ContractTarget(command=command, is_poc=_parse_bool_env("CONFLUA_CONTRACT_POC"))


@pytest.fixture
def isolated_env(tmp_path: Path) -> Iterator[IsolatedEnv]:
    home, user_root, static_dir, env = _prepare_isolated_dirs(tmp_path)
    yield IsolatedEnv(
        root=tmp_path,
        home=home,
        user_root=user_root,
        static_dir=static_dir,
        db_path=user_root / "data" / "conflua.db",
        env=env,
    )


def _start_server_fixture(
    tmp_path_factory: pytest.TempPathFactory,
    *,
    prefix: str,
    command: tuple[str, ...],
) -> Iterator[LiveServer]:
    root = tmp_path_factory.mktemp(prefix)
    _home, user_root, _static_dir, env = _prepare_isolated_dirs(root)
    with run_conflua_server(
        root=root,
        user_root=user_root,
        env=env,
        command=command,
        label=prefix,
    ) as server:
        yield server


@pytest.fixture(scope="session")
def live_server(tmp_path_factory: pytest.TempPathFactory) -> Iterator[LiveServer]:
    command = default_server_command()
    yield from _start_server_fixture(
        tmp_path_factory, prefix="conflua-live-server", command=command
    )


@pytest.fixture(scope="session")
def core_server(tmp_path_factory: pytest.TempPathFactory) -> Iterator[LiveServer]:
    command = default_server_command()
    yield from _start_server_fixture(
        tmp_path_factory, prefix="conflua-core-server", command=command
    )
