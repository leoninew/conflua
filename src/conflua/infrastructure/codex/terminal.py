import logging
from collections import OrderedDict, deque
from collections.abc import Iterator
from dataclasses import dataclass, field
from threading import Lock
from typing import Any

from conflua.infrastructure.codex.driver import CodexDriver
from conflua.infrastructure.terminal import ansi
from conflua.infrastructure.terminal.hub import MAX_SESSION_BYTES, MAX_SESSIONS, SessionTerminalHub

logger = logging.getLogger(__name__)

MAX_ITEM_OUTPUT_BYTES = 16 * 1024
_OUTPUT_DELTAS = {"item/commandExecution/outputDelta", "item/fileChange/outputDelta"}
_THOUGHT_DELTAS = {"item/reasoning/summaryTextDelta", "item/reasoning/textDelta"}
_TEXT_DELTAS = {"item/agentMessage/delta", "item/plan/delta"}
_LINE_EVENTS = {
    "turn/started",
    "turn/completed",
    "turn/plan/updated",
    "item/started",
    "item/completed",
    "item/mcpToolCall/progress",
    "error",
}
_EVENTS = _OUTPUT_DELTAS | _THOUGHT_DELTAS | _TEXT_DELTAS | _LINE_EVENTS


@dataclass
class _TurnOutput:
    segment: tuple[str, str] | None = None
    line_open: bool = False
    streamed: dict[str, int] = field(default_factory=dict)

    def separate(self) -> bytes:
        prefix = ansi.NEWLINE if self.line_open else b""
        self.segment = None
        self.line_open = False
        return prefix

    def delta(self, method: str, item_id: str, text: str) -> bytes:
        if not text:
            return b""
        if method in _OUTPUT_DELTAS:
            used = self.streamed.get(item_id, 0)
            if used > MAX_ITEM_OUTPUT_BYTES:
                return b""
            data, truncated = ansi.bounded_text(text, MAX_ITEM_OUTPUT_BYTES - used)
            self.streamed[item_id] = MAX_ITEM_OUTPUT_BYTES + 1 if truncated else used + len(data)
            if truncated:
                data += ansi.TRUNCATED
        else:
            self.streamed[item_id] = 0
            style = ansi.THOUGHT if method in _THOUGHT_DELTAS else b""
            data = ansi.render(text, style)
        if not data:
            return b""
        segment = (method, item_id)
        prefix = self.separate() if segment != self.segment else b""
        self.segment = segment
        self.line_open = not data.removesuffix(ansi.RESET).endswith(ansi.NEWLINE)
        return prefix + data


def _item_start(item: dict[str, Any]) -> bytes:
    kind = item.get("type")
    if kind == "userMessage":
        return ansi.prompt_line(item.get("content"))
    if kind == "reasoning":
        return ansi.line("Thinking:", ansi.THOUGHT)
    if kind == "commandExecution":
        return ansi.line(f"$ {ansi.text_value(item.get('command'))}", ansi.YELLOW)
    if kind == "fileChange":
        return ansi.line("✎ file change", ansi.MAGENTA)
    if kind == "mcpToolCall":
        server = ansi.text_value(item.get("server"))
        tool = ansi.text_value(item.get("tool"))
        return ansi.line(f"● mcp {server}.{tool}", ansi.YELLOW)
    if kind in ("dynamicToolCall", "collabAgentToolCall"):
        return ansi.line(f"● {ansi.text_value(item.get('tool')) or kind}", ansi.YELLOW)
    if kind == "webSearch":
        return ansi.line(f"● web search {ansi.text_value(item.get('query'))}".rstrip(), ansi.YELLOW)
    return b""


def _command_result(item: dict[str, Any], streamed: bool) -> bytes:
    output = ansi.text_value(item.get("aggregatedOutput"))
    prefix = ansi.line(output) if output and not streamed else b""
    exit_code = item.get("exitCode")
    status = ansi.text_value(item.get("status"))
    if type(exit_code) is int:
        label = f"✗ exit {exit_code}" if exit_code else "✓"
        style = ansi.RED if exit_code else ansi.GREEN
    elif status == "completed":
        label, style = "✓", ansi.GREEN
    else:
        label, style = f"✗ {status or 'failed'}", ansi.RED
    duration = item.get("durationMs")
    if type(duration) is int:
        label += f" ({duration} ms)"
    return prefix + ansi.line(label, style)


def _error_text(error: Any) -> str:
    value = error.get("message") if isinstance(error, dict) else error
    return ansi.text_value(value)


def _item_finish(item: dict[str, Any], streamed: bool) -> bytes:
    kind = item.get("type")
    if kind == "commandExecution":
        return _command_result(item, streamed)
    if kind == "fileChange":
        changes = item.get("changes")
        if not isinstance(changes, list):
            return b""
        paths = []
        for change in changes[:128]:
            if not isinstance(change, dict):
                continue
            path = ansi.text_value(change.get("path"))[:512]
            operation = change.get("kind")
            if isinstance(operation, dict):
                operation = operation.get("type")
            if path:
                paths.append(ansi.line(f"  {ansi.text_value(operation)[:64]} {path}", ansi.MAGENTA))
        return b"".join(paths)
    if kind == "mcpToolCall":
        error = _error_text(item.get("error"))
        if item.get("status") == "failed" or error:
            return ansi.line(f"✗ {error or 'failed'}", ansi.RED)
        return ansi.line("✓", ansi.GREEN)
    if not streamed and (kind == "agentMessage" or kind == "plan"):
        text = ansi.text_value(item.get("text"))
        return ansi.line(text) if text else b""
    if not streamed and kind == "reasoning":
        summary = item.get("summary") or item.get("content")
        if isinstance(summary, list):
            return b"".join(
                ansi.line(text, ansi.THOUGHT) for text in summary[:16] if isinstance(text, str)
            )
    return b""


def _turn_finish(turn: dict[str, Any]) -> bytes:
    status = ansi.text_value(turn.get("status"))
    if status == "failed":
        message = _error_text(turn.get("error"))
        return ansi.line(f"✗ {message or 'failed'}", ansi.RED)
    if status and status != "inProgress":
        return ansi.line(status, ansi.DIM)
    return b""


class CodexAnsiFormatter:
    def __init__(
        self,
        *,
        max_sessions: int = MAX_SESSIONS,
        max_session_bytes: int = MAX_SESSION_BYTES,
    ) -> None:
        self._max_sessions = max_sessions
        self._max_session_bytes = max_session_bytes
        self._lock = Lock()
        self._threads: OrderedDict[str, _TurnOutput] = OrderedDict()

    def format_notification(self, method: str, params: dict[str, Any]) -> bytes:
        thread_id = params.get("threadId")
        if not isinstance(thread_id, str) or not thread_id or method not in _EVENTS:
            return b""
        with self._lock:
            if method == "turn/started":
                previous = self._threads.pop(thread_id, None)
                return (previous.separate() if previous is not None else b"") + ansi.separator()
            if method == "turn/completed":
                previous = self._threads.pop(thread_id, None)
                turn = params.get("turn")
                result = _turn_finish(turn) if isinstance(turn, dict) else b""
                return (previous.separate() if previous is not None else b"") + result
            state = self._threads.setdefault(thread_id, _TurnOutput())
            self._threads.move_to_end(thread_id)
            if len(self._threads) > self._max_sessions:
                self._threads.popitem(last=False)
            return self._format_event(state, method, params)

    @staticmethod
    def _format_event(state: _TurnOutput, method: str, params: dict[str, Any]) -> bytes:
        if method in _OUTPUT_DELTAS or method in _THOUGHT_DELTAS or method in _TEXT_DELTAS:
            return state.delta(
                method, ansi.text_value(params.get("itemId")), ansi.text_value(params.get("delta"))
            )
        result = b""
        if method == "item/started" or method == "item/completed":
            item = params.get("item")
            if not isinstance(item, dict):
                return b""
            if method == "item/started":
                result = _item_start(item)
            else:
                item_id = ansi.text_value(item.get("id"))
                streamed = state.streamed.pop(item_id, None) is not None
                result = _item_finish(item, streamed)
                if state.segment is not None and state.segment[1] == item_id:
                    return state.separate() + result
        elif method == "turn/plan/updated":
            result = ansi.plan_lines(params.get("plan"), "step")
        elif method == "item/mcpToolCall/progress":
            message = ansi.text_value(params.get("message"))
            result = ansi.line(message, ansi.DIM) if message else b""
        elif method == "error":
            message = _error_text(params.get("error"))
            suffix = " (retrying)" if params.get("willRetry") else ""
            result = ansi.line(f"✗ {message or 'error'}{suffix}", ansi.RED)
        return state.separate() + result if result else b""

    @staticmethod
    def format_turns(
        turns: list[dict[str, Any]], *, max_session_bytes: int = MAX_SESSION_BYTES
    ) -> bytes:
        chunks: deque[bytes] = deque()
        size = 0
        for turn in turns:
            for frame in CodexAnsiFormatter._format_turn(turn):
                if not frame:
                    continue
                chunks.append(frame)
                size += len(frame)
                while size > max_session_bytes:
                    size -= len(chunks.popleft())
        return b"".join(chunks)

    @staticmethod
    def _format_turn(turn: dict[str, Any]) -> Iterator[bytes]:
        yield ansi.separator()
        items = turn.get("items")
        if isinstance(items, list):
            for item in items:
                if isinstance(item, dict):
                    yield _item_start(item)
                    yield _item_finish(item, False)
        yield _turn_finish(turn)


class CodexTerminalBridge:
    def __init__(
        self,
        driver: CodexDriver,
        hub: SessionTerminalHub,
        *,
        max_sessions: int = MAX_SESSIONS,
        max_session_bytes: int = MAX_SESSION_BYTES,
    ) -> None:
        self._driver = driver
        self._hub = hub
        self._max_session_bytes = max_session_bytes
        self._formatter = CodexAnsiFormatter(
            max_sessions=max_sessions, max_session_bytes=max_session_bytes
        )

    def __call__(self, method: str, params: dict[str, Any]) -> None:
        thread_id = params.get("threadId")
        if isinstance(thread_id, str) and thread_id:
            self._hub.append(thread_id, self._formatter.format_notification(method, params))

    def prepare(self, session_id: str) -> None:
        try:
            limit = 0 if self._hub.has_buffer(session_id) else 3
            turns = self._driver.ensure_stream_ready(session_id, backfill_turns=limit)
            if turns:
                self._hub.seed_if_empty(
                    session_id,
                    self._formatter.format_turns(turns, max_session_bytes=self._max_session_bytes),
                )
        except Exception:
            logger.warning(
                "Codex terminal preparation failed for session=%s", session_id, exc_info=True
            )
