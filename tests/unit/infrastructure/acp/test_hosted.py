from __future__ import annotations

import sys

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


def test_resolve_conflua_mcp_command_frozen_prefers_path(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(sys, "frozen", True, raising=False)
    monkeypatch.setattr(
        "conflua.infrastructure.runtimes.hosted.shutil.which", lambda _: "/bin/conflua"
    )
    assert resolve_conflua_mcp_command() == ("/bin/conflua", ["mcp"])


def test_resolve_conflua_mcp_command_frozen_falls_back_to_executable(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(sys, "frozen", True, raising=False)
    monkeypatch.setattr("conflua.infrastructure.runtimes.hosted.shutil.which", lambda _: None)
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
