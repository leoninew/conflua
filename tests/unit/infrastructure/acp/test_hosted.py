from __future__ import annotations

import sys
from pathlib import Path

import pytest

from conflua.infrastructure.runtimes.hosted import (
    CONFLUA_SYSTEM_PROMPT_APPEND,
    build_conflua_mcp_server,
    resolve_conflua_mcp_command,
)


def test_resolve_conflua_mcp_command_dev_mode(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delattr(sys, "frozen", raising=False)
    executable, args = resolve_conflua_mcp_command()
    assert executable == sys.executable
    assert args == ["-m", "conflua.cli", "mcp"]


def test_resolve_conflua_mcp_command_frozen_uses_current_executable(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(sys, "frozen", True, raising=False)
    monkeypatch.setattr("shutil.which", lambda _: "/bin/conflua")
    assert resolve_conflua_mcp_command() == (sys.executable, ["mcp"])


def test_build_conflua_mcp_server_strips_trailing_slash() -> None:
    spec = build_conflua_mcp_server("session-123", "http://127.0.0.1:9081///")
    assert spec["name"] == "conflua"
    assert spec["env"] == [
        {"name": "CONFLUA_SESSION_ID", "value": "session-123"},
        {"name": "CONFLUA_URL", "value": "http://127.0.0.1:9081"},
    ]
    assert "message_publish" in CONFLUA_SYSTEM_PROMPT_APPEND
    assert "正文末尾" in CONFLUA_SYSTEM_PROMPT_APPEND
    assert "key:value" in CONFLUA_SYSTEM_PROMPT_APPEND


@pytest.mark.parametrize(
    ("platform", "name", "use_cli"),
    [("win32", "Conflua.exe", True), ("win32", "other.exe", False), ("darwin", "conflua", False)],
)
def test_frozen_mcp_selects_companion_only_for_windows_gui(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, platform: str, name: str, use_cli: bool
) -> None:
    executable = tmp_path / name
    cli = tmp_path / "_internal/conflua-cli.exe"
    monkeypatch.setattr(sys, "frozen", True, raising=False)
    monkeypatch.setattr(sys, "platform", platform)
    monkeypatch.setattr(sys, "executable", str(executable))
    assert resolve_conflua_mcp_command() == (str(executable), ["mcp"])
    cli.parent.mkdir()
    cli.touch()
    assert resolve_conflua_mcp_command() == (str(cli if use_cli else executable), ["mcp"])
