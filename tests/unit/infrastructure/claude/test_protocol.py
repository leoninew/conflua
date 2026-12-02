import shutil
import sys
from pathlib import Path
from threading import Event

import pytest

from conflua.infrastructure.claude.errors import ClaudeConfigurationError
from conflua.infrastructure.claude.protocol import ClaudeStreamClient, resolve_claude_command
from conflua.infrastructure.claude.terminal import ClaudeAnsiFormatter
from conflua.infrastructure.terminal import ansi
from conflua.infrastructure.terminal.hub import SessionTerminalHub


def test_full_duplex_stdio_under_pipe_pressure(tmp_path: Path) -> None:
    script = """
import json, os, sys, threading
watchdog = threading.Timer(8, lambda: os._exit(2))
watchdog.start()
prefix = sys.stdin.buffer.read(1)
response = {'request_id':'older','subtype':'success'}
print(json.dumps({'type':'control_response','response':response}), flush=True)
print(json.dumps({'type':'stream_event','padding':'x' * (2**20)}), flush=True)
frame = json.loads(prefix + sys.stdin.buffer.readline())
print(json.dumps({'type':'control_response','response':{'request_id':frame['request_id'],
      'subtype':'success','response':{'size':len(frame['request']['padding'])}}}), flush=True)
watchdog.cancel()
"""
    received = Event()
    callback_finished = Event()

    def on_event(frame: dict[str, object]) -> None:
        received.set()
        callback_finished.wait(timeout=8)

    client = ClaudeStreamClient(
        [sys.executable, "-u", "-c", script],
        5,
        cwd=str(tmp_path),
        env={},
        on_event=on_event,
        on_close=lambda: None,
    )
    try:
        assert client.call("large_request", padding="x" * 2**20) == {"size": 2**20}
        assert received.wait(2)
    finally:
        callback_finished.set()
        client.close()


@pytest.mark.parametrize("extension", [".ps1", ".cmd"])
def test_resolve_native_shim(tmp_path: Path, extension: str) -> None:
    command = (str(tmp_path / ("claude" + extension)), "-p")
    with pytest.raises(ClaudeConfigurationError):
        resolve_claude_command(command)
    native = tmp_path / "node_modules/@anthropic-ai/claude-code/bin/claude.exe"
    native.parent.mkdir(parents=True)
    native.touch()
    assert resolve_claude_command(command) == [str(native), "-p"]


def test_default_command_falls_back_to_local_bin(monkeypatch: pytest.MonkeyPatch) -> None:
    fallback = str(Path.home() / ".local/bin/claude")
    monkeypatch.setattr(shutil, "which", lambda path: fallback if path == fallback else None)
    assert resolve_claude_command(["claude"]) == [fallback]


def test_terminal_delta_tool_and_result() -> None:
    hub = SessionTerminalHub()
    formatter = ClaudeAnsiFormatter(hub)
    for typ, field in (("thinking_delta", "thinking"), ("text_delta", "text")):
        formatter("sid", "stream_event", {"event": {"delta": {"type": typ, field: "line\n"}}})
    formatter(
        "sid",
        "assistant",
        {
            "message": {
                "content": [
                    {"type": "tool_use", "name": "Read"},
                    {"type": "text", "text": "duplicate"},
                ]
            }
        },
    )
    formatter("sid", "result", {"is_error": True, "terminal_reason": "aborted_streaming"})
    data = hub.subscribe("sid").initial_bytes
    assert ansi.THOUGHT in data and data.count(b"line\r\n") == 2
    assert b"Read" in data and b"duplicate" not in data
    assert ansi.RED in data and b"aborted_streaming" in data
