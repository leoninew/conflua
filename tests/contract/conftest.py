from __future__ import annotations

import contextlib
import json
import os
import shlex
import shutil
import subprocess
import sys
import threading
import urllib.error
import urllib.request
from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import pytest

from conflua import __version__

EXPECTED_VERSION = __version__
EXPECTED_SQLITE_REVISION = "sqlite_channel_base_branch_20261215"
EXPECTED_SQLITE_TABLES = frozenset(
    {
        "alembic_version",
        "channels",
        "deliveries",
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
REQUIRED_READY_KEYS = frozenset(
    {
        "activationToken",
        "backgroundColor",
        "closeBehavior",
        "desktopToken",
        "event",
        "language",
        "messages",
        "url",
        "userRoot",
        "webviewDataDir",
        "window",
        "windowRevealTimeoutSeconds",
    }
)
REQUIRED_WINDOW_KEYS = frozenset(
    {"width", "height", "x", "y", "maximized", "minWidth", "minHeight"}
)
DESKTOP_TOKEN_HEADER = "X-Conflua-Desktop-Token"
MCP_PROTOCOL_VERSION = "2025-03-26"
FULL_MCP_TOOL_COUNT = 55


def _default_cli_command() -> tuple[str, ...]:
    bin_dir = Path(sys.executable).resolve().parent
    for name in ("conflua", "conflua.exe"):
        candidate = bin_dir / name
        if candidate.is_file():
            return (str(candidate),)
    resolved = shutil.which("conflua")
    if resolved is not None:
        return (resolved,)
    raise RuntimeError("Could not locate conflua CLI executable; set CONFLUA_CONTRACT_CMD")


def _parse_bool_env(name: str) -> bool:
    return os.environ.get(name, "").strip().lower() in {"1", "true", "yes"}


@dataclass(frozen=True)
class ContractTarget:
    command: tuple[str, ...]
    is_poc: bool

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
            stream.close()


@pytest.fixture(scope="session")
def contract_target() -> ContractTarget:
    raw = os.environ.get("CONFLUA_CONTRACT_CMD", "").strip()
    command = tuple(shlex.split(raw)) if raw else _default_cli_command()
    if not command:
        raise RuntimeError("CONFLUA_CONTRACT_CMD must not be empty")
    return ContractTarget(command=command, is_poc=_parse_bool_env("CONFLUA_CONTRACT_POC"))


@pytest.fixture
def isolated_env(tmp_path: Path) -> Iterator[IsolatedEnv]:
    home = tmp_path / "home"
    user_root = home / ".conflua"
    static_dir = tmp_path / "static"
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
    env = dict(os.environ)
    env["HOME"] = str(home)
    env["USERPROFILE"] = str(home)
    env["CONFLUA_PROFILE"] = ""
    env["CONFLUA_SERVER__PORT"] = "0"
    env["CONFLUA_REMOTE_ACCESS__ENABLED"] = "false"
    env["CONFLUA_STATIC__DIRECTORY"] = str(static_dir)
    env["PYTHONUTF8"] = "1"
    env["PYTHONUNBUFFERED"] = "1"
    env.pop("CONFLUA_DATABASE__URL", None)
    yield IsolatedEnv(
        root=tmp_path,
        home=home,
        user_root=user_root,
        static_dir=static_dir,
        db_path=user_root / "data" / "conflua.db",
        env=env,
    )
