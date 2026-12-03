from collections import OrderedDict
from threading import Lock
from typing import Any

from conflua.infrastructure.terminal import ansi
from conflua.infrastructure.terminal.hub import MAX_SESSIONS, SessionTerminalHub

MAX_TOOL_OUTPUT_BYTES = 4 * 1024
_CHUNK_EVENTS = {"agent_thought_chunk", "agent_message_chunk"}


def _tool_output(update: dict[str, Any]) -> bytes:
    output = ansi.text_value(update.get("rawOutput"))
    content = update.get("content")
    if not output and isinstance(content, list):
        parts = []
        remaining = MAX_TOOL_OUTPUT_BYTES + 1
        for block in content:
            if not isinstance(block, dict):
                continue
            payload = block.get("content")
            if isinstance(payload, dict) and payload.get("type") == "text":
                piece = ansi.text_value(payload.get("text"))[:remaining]
            elif block.get("type") == "diff":
                piece = ansi.text_value(block.get("path"))[:remaining]
            else:
                continue
            if piece:
                parts.append(piece)
                remaining -= len(piece) + 1
                if remaining <= 0:
                    break
        output = "\n".join(parts)
    return ansi.render(output, max_bytes=MAX_TOOL_OUTPUT_BYTES)


def _format_update(update: dict[str, Any]) -> bytes:
    kind = update.get("sessionUpdate")
    if kind == "tool_call":
        title = ansi.text_value(update.get("title")) or "tool"
        return ansi.line(f"● {title}", ansi.YELLOW)
    if kind == "tool_call_update":
        status = update.get("status")
        if status == "completed" or status == "failed":
            output = _tool_output(update)
            marker = (
                ansi.line("✓", ansi.GREEN) if status == "completed" else ansi.line("✗", ansi.RED)
            )
            return marker + (output + ansi.NEWLINE if output else b"")
    if kind == "plan":
        return ansi.plan_lines(update.get("entries"), "content")
    return b""


class AcpAnsiFormatter:
    def __init__(self, hub: SessionTerminalHub, *, max_sessions: int = MAX_SESSIONS) -> None:
        self._hub = hub
        self._max_sessions = max_sessions
        self._lock = Lock()
        self._open_lines: OrderedDict[str, str] = OrderedDict()

    def __call__(self, session_id: str, event: str, data: dict[str, Any]) -> None:
        with self._lock:
            self._hub.append(session_id, self._format_event(session_id, event, data))

    def _format_event(self, session_id: str, event: str, data: dict[str, Any]) -> bytes:
        result = b""
        if event == "prompt_submitted":
            result = ansi.separator() + ansi.prompt_line(data.get("prompt"))
        elif event == "prompt_finished":
            status = ansi.text_value(data.get("status")) or "completed"
            error = ansi.text_value(data.get("error"))
            result = ansi.line(f"{status}: {error}" if error else status, ansi.DIM)
        elif event == "session_update":
            kind = ansi.text_value(data.get("sessionUpdate"))
            if kind in _CHUNK_EVENTS:
                return self._chunk(session_id, kind, data.get("content"))
            result = _format_update(data)
        if result and self._open_lines.pop(session_id, None) is not None:
            return ansi.NEWLINE + result
        return result

    def _chunk(self, session_id: str, kind: str, content: Any) -> bytes:
        if not isinstance(content, dict) or content.get("type") != "text":
            return b""
        style = ansi.THOUGHT if kind == "agent_thought_chunk" else b""
        output = ansi.render(ansi.text_value(content.get("text")), style)
        if not output:
            return b""
        previous = self._open_lines.pop(session_id, None)
        if not output.removesuffix(ansi.RESET).endswith(ansi.NEWLINE):
            self._open_lines[session_id] = kind
            if len(self._open_lines) > self._max_sessions:
                self._open_lines.popitem(last=False)
        return (ansi.NEWLINE if previous is not None and previous != kind else b"") + output
