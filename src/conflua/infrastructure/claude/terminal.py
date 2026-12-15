from __future__ import annotations

import difflib
import json
import logging
from collections import OrderedDict
from dataclasses import dataclass, field
from threading import Lock
from typing import Any

from conflua.application.dto.terminal import (
    AssistantCompletedEvent,
    AssistantDeltaEvent,
    ConfluaMcpSummary,
    ReasoningCompletedEvent,
    ReasoningDeltaEvent,
    StepFinishedEvent,
    StepStartedEvent,
    TerminalActivityEvent,
    TerminalFileAction,
    TerminalFileChange,
    TerminalStepKind,
    TerminalTurnStatus,
    TurnFinishedEvent,
    TurnStartedEvent,
)
from conflua.infrastructure.terminal import ansi
from conflua.infrastructure.terminal.conflua_mcp import summarize_conflua_mcp
from conflua.infrastructure.terminal.hub import MAX_SESSIONS, SessionTerminalHub

logger = logging.getLogger(__name__)

MAX_DIFF_BYTES = 16 * 1024
_FILE_CHANGE_TOOLS = frozenset({"Edit", "MultiEdit", "Write", "NotebookEdit"})
_WEB_SEARCH_TOOLS = frozenset({"WebSearch", "WebFetch"})
_CANCEL_REASONS = frozenset({"aborted_streaming", "interrupted", "cancelled", "canceled"})
_TITLE_HINT_KEYS = ("file_path", "notebook_path", "pattern", "path", "description", "query", "url")


def _extract_prompt(blocks: Any) -> tuple[str | None, bool]:
    if isinstance(blocks, str):
        return (blocks if blocks else None), False
    if not isinstance(blocks, list):
        return None, False
    texts: list[str] = []
    has_images = False
    for block in blocks:
        if not isinstance(block, dict):
            continue
        block_type = ansi.text_value(block.get("type")).lower()
        if block_type in ("text", "input_text"):
            text = ansi.text_value(block.get("text"))
            if text:
                texts.append(text)
        elif "image" in block_type:
            has_images = True
    return ("\n".join(texts) if texts else None), has_images


def _str_field(mapping: Any, key: str) -> str:
    if isinstance(mapping, dict):
        return ansi.text_value(mapping.get(key)).strip()
    return ""


def _truncate_hint(text: str, max_chars: int = 120) -> str:
    first_line = text.splitlines()[0].strip() if text else ""
    if len(first_line) > max_chars:
        return first_line[: max_chars - 1] + "…"
    return first_line


def _classify_claude_tool(
    name: str,
    tool_input: Any,
) -> tuple[TerminalStepKind, str, str | None, str | None, ConfluaMcpSummary | None]:
    if name == "Bash":
        command = _str_field(tool_input, "command") or _str_field(tool_input, "description")
        return "command", command or "Bash", None, None, None

    if name in _FILE_CHANGE_TOOLS:
        path = _str_field(tool_input, "file_path") or _str_field(tool_input, "notebook_path")
        title = f"{name} {path}" if path else name
        return "file_change", title, None, None, None

    if name in _WEB_SEARCH_TOOLS:
        hint = _str_field(tool_input, "query") or _str_field(tool_input, "url")
        return "web_search", _truncate_hint(hint) or name, None, None, None

    if name.startswith("mcp__"):
        parts = name.split("__", 2)
        server = parts[1] if len(parts) >= 3 and parts[1] else None
        tool = parts[2] if len(parts) >= 3 and parts[2] else None
        title = f"{server}.{tool}" if server and tool else name
        summary = summarize_conflua_mcp(name, server=server, title=title, arguments=tool_input)
        return "mcp", title, server, tool, summary

    hint = ""
    for key in _TITLE_HINT_KEYS:
        candidate = _str_field(tool_input, key)
        if candidate:
            hint = _truncate_hint(candidate)
            break
    title = f"{name} {hint}" if hint else name
    return "tool", title, None, name, None


def _extract_tool_result_text(content: Any) -> str | None:
    if content is None:
        return None
    if isinstance(content, str):
        return content or None
    if isinstance(content, list):
        parts: list[str] = []
        for block in content:
            if isinstance(block, str) and block:
                parts.append(block)
            elif isinstance(block, dict):
                if block.get("type") == "text":
                    text = ansi.text_value(block.get("text"))
                    if text:
                        parts.append(text)
                else:
                    parts.append(json.dumps(block, ensure_ascii=False))
        return "\n".join(parts) if parts else None
    if isinstance(content, dict):
        return json.dumps(content, ensure_ascii=False)
    return str(content)


def _unified_diff(path: str, old_text: str, new_text: str, budget: int) -> tuple[str | None, int]:
    if budget <= 0:
        return None, 0
    lines = list(
        difflib.unified_diff(
            old_text.splitlines(),
            new_text.splitlines(),
            fromfile=f"a/{path}",
            tofile=f"b/{path}",
            lineterm="",
            n=2,
        )
    )
    if not lines:
        return None, 0
    bounded, _ = ansi.bound_utf8_text("\n".join(lines), budget)
    return (bounded or None), len(bounded.encode("utf-8"))


def _build_files_from_tool(name: str, tool_input: Any) -> tuple[TerminalFileChange, ...]:
    if name not in _FILE_CHANGE_TOOLS or not isinstance(tool_input, dict):
        return ()
    path = _str_field(tool_input, "file_path") or _str_field(tool_input, "notebook_path")
    if not path:
        return ()

    if name == "Edit":
        old_str = ansi.text_value(tool_input.get("old_string"))
        new_str = ansi.text_value(tool_input.get("new_string"))
        diff, _ = _unified_diff(path, old_str, new_str, MAX_DIFF_BYTES)
        action: TerminalFileAction = "add" if (not old_str and new_str) else "update"
        return (TerminalFileChange(path=path, action=action, diff=diff),)

    if name == "MultiEdit":
        edits = tool_input.get("edits")
        diffs: list[str] = []
        remaining = MAX_DIFF_BYTES
        if isinstance(edits, list):
            for edit in edits[:32]:
                if not isinstance(edit, dict) or remaining <= 0:
                    continue
                old_str = ansi.text_value(edit.get("old_string"))
                new_str = ansi.text_value(edit.get("new_string"))
                part, used = _unified_diff(path, old_str, new_str, remaining)
                if part:
                    diffs.append(part)
                    remaining = max(0, remaining - used)
        return (TerminalFileChange(path=path, action="update", diff="\n".join(diffs) or None),)

    if name == "Write":
        content = ansi.text_value(tool_input.get("content"))
        diff, _ = _unified_diff(path, "", content, MAX_DIFF_BYTES) if content else (None, 0)
        return (TerminalFileChange(path=path, action="add", diff=diff),)

    return (TerminalFileChange(path=path, action="update"),)


@dataclass
class _ActiveClaudeTool:
    item_id: str
    name: str
    kind: TerminalStepKind
    title: str
    server: str | None = None
    tool: str | None = None
    input: Any = None


@dataclass
class _ClaudeSessionState:
    turn_id: str | None = None
    turn_counter: int = 0
    item_counter: int = 0
    blocks_by_index: dict[int, tuple[str, str]] = field(default_factory=dict)
    open_reasoning: list[str] = field(default_factory=list)
    open_assistant: list[str] = field(default_factory=list)
    streamed_text_in_turn: bool = False
    emitted_tool_ids: set[str] = field(default_factory=set)
    active_tools: dict[str, _ActiveClaudeTool] = field(default_factory=dict)

    def ensure_turn_id(self) -> str:
        if self.turn_id is None:
            self.turn_counter += 1
            self.turn_id = f"claude-turn-{self.turn_counter}"
        return self.turn_id

    def next_item_id(self, prefix: str) -> str:
        self.item_counter += 1
        return f"{self.ensure_turn_id()}-{prefix}-{self.item_counter}"

    def close_reasoning(self) -> list[TerminalActivityEvent]:
        if not self.open_reasoning:
            return []
        turn_id = self.ensure_turn_id()
        events: list[TerminalActivityEvent] = [
            ReasoningCompletedEvent(turn_id=turn_id, item_id=item_id)
            for item_id in self.open_reasoning
        ]
        self.open_reasoning.clear()
        return events

    def close_assistant(self) -> list[TerminalActivityEvent]:
        if not self.open_assistant:
            return []
        turn_id = self.ensure_turn_id()
        events: list[TerminalActivityEvent] = [
            AssistantCompletedEvent(turn_id=turn_id, item_id=item_id)
            for item_id in self.open_assistant
        ]
        self.open_assistant.clear()
        return events

    def close_open_streams(self) -> list[TerminalActivityEvent]:
        return [*self.close_reasoning(), *self.close_assistant()]

    def clear_turn(self) -> None:
        self.blocks_by_index.clear()
        self.open_reasoning.clear()
        self.open_assistant.clear()
        self.streamed_text_in_turn = False
        self.emitted_tool_ids.clear()
        self.active_tools.clear()


class ClaudeEventNormalizer:
    def __init__(self, hub: SessionTerminalHub, *, max_sessions: int = MAX_SESSIONS) -> None:
        self._hub = hub
        self._max_sessions = max_sessions
        self._lock = Lock()
        self._sessions: OrderedDict[str, _ClaudeSessionState] = OrderedDict()

    def __call__(self, session_id: str, event: str, data: dict[str, Any]) -> None:
        try:
            events = self.normalize_event(session_id, event, data)
            if events:
                self._hub.append_events(session_id, events)
        except Exception:
            logger.warning(
                "Claude terminal event normalization failed session=%s event=%s",
                session_id,
                event,
                exc_info=True,
            )

    def normalize_event(
        self, session_id: str, event: str, data: dict[str, Any]
    ) -> list[TerminalActivityEvent]:
        with self._lock:
            state = self._get_state(session_id)
            if event == "prompt_submitted":
                events = state.close_open_streams()
                state.clear_turn()
                state.turn_counter += 1
                state.turn_id = f"claude-turn-{state.turn_counter}"
                prompt, has_images = _extract_prompt(data.get("prompt"))
                events.append(
                    TurnStartedEvent(
                        turn_id=state.turn_id,
                        prompt=prompt,
                        has_images=True if has_images else None,
                    )
                )
                return events

            if event == "stream_event":
                return self._normalize_stream_event(state, data)

            if event == "assistant":
                return self._normalize_assistant(state, data)

            if event == "user":
                return self._normalize_user(state, data)

            if event == "result":
                events = state.close_open_streams()
                turn_id = state.ensure_turn_id()
                is_error = bool(data.get("is_error"))
                reason = ansi.text_value(data.get("terminal_reason") or data.get("subtype"))
                duration_ms = (
                    data.get("duration_ms") if type(data.get("duration_ms")) is int else None
                )
                status: TerminalTurnStatus
                error: str | None = None
                if is_error:
                    status = "failed"
                    error = (
                        ansi.text_value(data.get("error"))
                        or reason
                        or ansi.text_value(data.get("result"))
                        or "error"
                    )
                elif reason in _CANCEL_REASONS:
                    status = "cancelled"
                else:
                    status = "completed"
                events.append(
                    TurnFinishedEvent(
                        turn_id=turn_id,
                        status=status,
                        error=error,
                        duration_ms=duration_ms,
                    )
                )
                state.clear_turn()
                state.turn_id = None
                return events

            return []

    def _get_state(self, session_id: str) -> _ClaudeSessionState:
        state = self._sessions.get(session_id)
        if state is None:
            state = _ClaudeSessionState()
            self._sessions[session_id] = state
        self._sessions.move_to_end(session_id)
        if len(self._sessions) > self._max_sessions:
            self._sessions.popitem(last=False)
        return state

    @staticmethod
    def _normalize_stream_event(
        state: _ClaudeSessionState, data: dict[str, Any]
    ) -> list[TerminalActivityEvent]:
        stream = data.get("event")
        if not isinstance(stream, dict):
            return []
        turn_id = state.ensure_turn_id()
        stream_type = ansi.text_value(stream.get("type"))
        raw_index = stream.get("index")
        index = raw_index if type(raw_index) is int else None

        if stream_type == "content_block_start":
            block = stream.get("content_block")
            if not isinstance(block, dict):
                return []
            block_type = ansi.text_value(block.get("type"))
            if block_type == "thinking":
                item_id = state.next_item_id("reason")
                if index is not None:
                    state.blocks_by_index[index] = ("thinking", item_id)
                state.open_reasoning.append(item_id)
                return []
            if block_type == "text":
                events = state.close_reasoning()
                item_id = state.next_item_id("msg")
                if index is not None:
                    state.blocks_by_index[index] = ("text", item_id)
                state.open_assistant.append(item_id)
                return events
            if block_type == "tool_use":
                events = state.close_reasoning()
                tool_id = ansi.text_value(block.get("id")) or state.next_item_id("tool")
                if index is not None:
                    state.blocks_by_index[index] = ("tool_use", tool_id)
                return events
            return []

        if stream_type == "content_block_stop":
            if index is not None and index in state.blocks_by_index:
                block_kind, item_id = state.blocks_by_index.pop(index)
                if block_kind == "thinking":
                    if item_id in state.open_reasoning:
                        state.open_reasoning.remove(item_id)
                        return [ReasoningCompletedEvent(turn_id=turn_id, item_id=item_id)]
                    return []
                if block_kind == "text":
                    if item_id in state.open_assistant:
                        state.open_assistant.remove(item_id)
                        return [AssistantCompletedEvent(turn_id=turn_id, item_id=item_id)]
                    return []
                return []
            if index is None:
                return state.close_open_streams()
            return []

        delta = stream.get("delta")
        if not isinstance(delta, dict):
            return []
        delta_type = ansi.text_value(delta.get("type"))
        if delta_type == "thinking_delta":
            text = ansi.text_value(delta.get("thinking"))
            if not text:
                return []
            item_id = ClaudeEventNormalizer._resolve_stream_item_id(
                state, index, "thinking", state.open_reasoning, "reason"
            )
            return [ReasoningDeltaEvent(turn_id=turn_id, item_id=item_id, delta=text)]

        if delta_type == "text_delta":
            text = ansi.text_value(delta.get("text"))
            if not text:
                return []
            events = state.close_reasoning()
            item_id = ClaudeEventNormalizer._resolve_stream_item_id(
                state, index, "text", state.open_assistant, "msg"
            )
            state.streamed_text_in_turn = True
            events.append(AssistantDeltaEvent(turn_id=turn_id, item_id=item_id, delta=text))
            return events

        return []

    @staticmethod
    def _resolve_stream_item_id(
        state: _ClaudeSessionState,
        index: int | None,
        expected_kind: str,
        open_list: list[str],
        prefix: str,
    ) -> str:
        if index is not None:
            existing = state.blocks_by_index.get(index)
            if existing is not None and existing[0] == expected_kind:
                if existing[1] not in open_list:
                    open_list.append(existing[1])
                return existing[1]
            item_id = state.next_item_id(prefix)
            state.blocks_by_index[index] = (expected_kind, item_id)
            open_list.append(item_id)
            return item_id
        if open_list:
            return open_list[-1]
        item_id = state.next_item_id(prefix)
        open_list.append(item_id)
        return item_id

    @staticmethod
    def _normalize_assistant(
        state: _ClaudeSessionState, data: dict[str, Any]
    ) -> list[TerminalActivityEvent]:
        message = data.get("message")
        content = message.get("content") if isinstance(message, dict) else None
        if not isinstance(content, list):
            return []
        turn_id = state.ensure_turn_id()
        events = state.close_reasoning()
        if state.streamed_text_in_turn:
            events.extend(state.close_assistant())

        for block in content:
            if not isinstance(block, dict):
                continue
            block_type = block.get("type")
            if block_type == "tool_use":
                tool_id = ansi.text_value(block.get("id")) or state.next_item_id("tool")
                if tool_id in state.emitted_tool_ids:
                    continue
                state.emitted_tool_ids.add(tool_id)
                name = ansi.text_value(block.get("name")) or "tool"
                tool_input = block.get("input")
                kind, title, server, tool_name, summary = _classify_claude_tool(name, tool_input)
                state.active_tools[tool_id] = _ActiveClaudeTool(
                    item_id=tool_id,
                    name=name,
                    kind=kind,
                    title=title,
                    server=server,
                    tool=tool_name,
                    input=tool_input,
                )
                events.append(
                    StepStartedEvent(
                        turn_id=turn_id,
                        item_id=tool_id,
                        kind=kind,
                        title=title,
                        server=server,
                        tool=tool_name,
                        input=tool_input,
                        conflua_summary=summary,
                    )
                )
            elif block_type == "text" and not state.streamed_text_in_turn:
                text = ansi.text_value(block.get("text"))
                if text:
                    events.append(
                        AssistantCompletedEvent(
                            turn_id=turn_id,
                            item_id=state.next_item_id("msg"),
                            text=text,
                        )
                    )

        state.streamed_text_in_turn = False
        return events

    @staticmethod
    def _normalize_user(
        state: _ClaudeSessionState, data: dict[str, Any]
    ) -> list[TerminalActivityEvent]:
        message = data.get("message")
        content = message.get("content") if isinstance(message, dict) else None
        if not isinstance(content, list):
            return []
        turn_id = state.ensure_turn_id()
        events: list[TerminalActivityEvent] = []
        for block in content:
            if not isinstance(block, dict) or block.get("type") != "tool_result":
                continue
            tool_use_id = ansi.text_value(block.get("tool_use_id"))
            cached = state.active_tools.pop(tool_use_id, None) if tool_use_id else None
            item_id = tool_use_id or state.next_item_id("tool")
            is_error = bool(block.get("is_error"))
            raw_content = block.get("content")
            output_text = _extract_tool_result_text(raw_content)

            kind: TerminalStepKind = cached.kind if cached is not None else "tool"
            files = _build_files_from_tool(cached.name, cached.input) if cached is not None else ()
            summary = summarize_conflua_mcp(
                cached.name if cached is not None else None,
                server=cached.server if cached is not None else None,
                title=cached.title if cached is not None else None,
                arguments=cached.input if cached is not None else None,
                output=raw_content,
                error=output_text if is_error else None,
            )
            if summary is not None:
                kind = "mcp"

            events.append(
                StepFinishedEvent(
                    turn_id=turn_id,
                    item_id=item_id,
                    kind=kind,
                    status="failed" if is_error else "completed",
                    title=None if cached is not None else "tool",
                    output=output_text,
                    error=(output_text or "tool error") if is_error else None,
                    files=files or None,
                    conflua_summary=summary,
                )
            )
        return events
