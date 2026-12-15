import json
import os
import shutil
from pathlib import Path
from threading import Event, Thread

import pytest

from conflua.infrastructure.claude.errors import ClaudeConfigurationError
from conflua.infrastructure.claude.protocol import ClaudeStreamClient, resolve_claude_command
from conflua.infrastructure.claude.terminal import ClaudeEventNormalizer
from conflua.infrastructure.terminal import ansi
from conflua.infrastructure.terminal.hub import SessionTerminalHub


def test_full_duplex_stdio_under_pipe_pressure(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    client_r, server_w = os.pipe()
    server_r, client_w = os.pipe()
    stdin_to_server = os.fdopen(server_r, "rb")
    stdout_from_server = os.fdopen(server_w, "wb")

    def run_server() -> None:
        try:
            prefix = stdin_to_server.read(1)
            for payload in (
                {
                    "type": "control_response",
                    "response": {"request_id": "older", "subtype": "success"},
                },
                {"type": "stream_event", "padding": "x" * (2**20)},
            ):
                stdout_from_server.write(json.dumps(payload).encode() + b"\n")
                stdout_from_server.flush()
            frame = json.loads(prefix + stdin_to_server.readline())
            reply = {
                "type": "control_response",
                "response": {
                    "request_id": frame["request_id"],
                    "subtype": "success",
                    "response": {"size": len(frame["request"]["padding"])},
                },
            }
            stdout_from_server.write(json.dumps(reply).encode() + b"\n")
            stdout_from_server.flush()
        finally:
            stdin_to_server.close()
            stdout_from_server.close()

    server_thread = Thread(target=run_server, daemon=True)

    class PipeProcess:
        def __init__(self) -> None:
            self.stdin = os.fdopen(client_w, "wb")
            self.stdout = os.fdopen(client_r, "rb")
            server_thread.start()

        def poll(self) -> int | None:
            return None if server_thread.is_alive() else 0

        def wait(self, timeout: float | None = None) -> int:
            server_thread.join(timeout=timeout)
            return 0

        def kill(self) -> None:
            pass

    monkeypatch.setattr("conflua.infrastructure.claude.protocol.resolve_claude_command", list)
    monkeypatch.setattr(
        "conflua.infrastructure.claude.protocol.subprocess.Popen",
        lambda *_args, **_kwargs: PipeProcess(),
    )

    received = Event()
    callback_finished = Event()

    def on_event(frame: dict[str, object]) -> None:
        received.set()
        callback_finished.wait(timeout=8)

    client = ClaudeStreamClient(
        ["fake-claude"],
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
    normalizer = ClaudeEventNormalizer(hub)
    for typ, field in (("thinking_delta", "thinking"), ("text_delta", "text")):
        normalizer("sid", "stream_event", {"event": {"delta": {"type": typ, field: "line\n"}}})
    normalizer(
        "sid",
        "assistant",
        {
            "message": {
                "content": [
                    {
                        "type": "tool_use",
                        "id": "tu-1",
                        "name": "Read",
                        "input": {"file_path": "a.py"},
                    },
                    {"type": "text", "text": "duplicate"},
                ]
            }
        },
    )
    normalizer("sid", "result", {"is_error": True, "terminal_reason": "aborted_streaming"})
    data = hub.subscribe("sid").initial_bytes
    assert ansi.THOUGHT in data and data.count(b"line\r\n") == 2
    assert b"Read" in data and b"duplicate" not in data
    assert ansi.RED in data and b"aborted_streaming" in data
