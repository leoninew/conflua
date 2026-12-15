from __future__ import annotations

import difflib
import json
import logging
import re
from collections import OrderedDict
from dataclasses import dataclass, field
from threading import Lock
from typing import Any

from conflua.application.dto.terminal import (
    AssistantCompletedEvent,
    AssistantDeltaEvent,
    ConfluaMcpSummary,
    PlanUpdatedEvent,
    ReasoningCompletedEvent,
    ReasoningDeltaEvent,
    StepFinishedEvent,
    StepOutputDeltaEvent,
    StepStartedEvent,
    TerminalActivityEvent,
    TerminalFileAction,
    TerminalFileChange,
    TerminalPlanEntry,
    TerminalPlanStatus,
    TerminalStepKind,
    TerminalTurnStatus,
    TurnFinishedEvent,
    TurnStartedEvent,
)
from conflua.infrastructure.terminal import ansi
from conflua.infrastructure.terminal.conflua_mcp import summarize_conflua_mcp
from conflua.infrastructure.terminal.hub import MAX_SESSIONS, SessionTerminalHub

logger = logging.getLogger(__name__)

MAX_TOOL_OUTPUT_BYTES = 16 * 1024
MAX_DIFF_BYTES = 16 * 1024

_MCP_TITLE_RE = re.compile(
    r"^(?:mcp__([A-Za-z0-9_-]+)__([A-Za-z0-9_.-]+)|mcp\s+tool\s+([A-Za-z0-9_.-]+)|"
    r"([A-Za-z0-9_-]+)[.:]([A-Za-z][A-Za-z0-9_]*))$",
    re.IGNORECASE,
)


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


def _normalize_plan_status(raw: Any) -> TerminalPlanStatus:
    value = ansi.text_value(raw).strip().lower()
    if value in ("completed", "done"):
        return "completed"
    if value in ("in_progress", "inprogress", "running", "active"):
        return "in_progress"
    return "pending"


def _normalize_turn_status(raw: Any) -> TerminalTurnStatus:
    value = ansi.text_value(raw).strip().lower()
    if value in ("cancelled", "canceled", "interrupted", "aborted"):
        return "cancelled"
    if value in ("failed", "error"):
        return "failed"
    return "completed"


def _build_unified_diff(
    path: str, old_text: str | None, new_text: str | None, budget: int
) -> tuple[str | None, int]:
    if budget <= 0 or (old_text is None and new_text is None):
        return None, 0
    old_lines = (old_text or "").splitlines()
    new_lines = (new_text or "").splitlines()
    diff_lines = list(
        difflib.unified_diff(
            old_lines,
            new_lines,
            fromfile=f"a/{path}",
            tofile=f"b/{path}",
            lineterm="",
            n=2,
        )
    )
    if not diff_lines:
        return None, 0
    raw_diff = "\n".join(diff_lines)
    bounded, _ = ansi.bound_utf8_text(raw_diff, budget)
    return (bounded or None), len(bounded.encode("utf-8"))


def _infer_diff_action(old_text: str | None, new_text: str | None) -> TerminalFileAction:
    has_old = bool(old_text)
    has_new = bool(new_text)
    if not has_old and has_new:
        return "add"
    if has_old and not has_new:
        return "delete"
    return "update"


def _parse_mcp_identity(title: str) -> tuple[str | None, str | None]:
    stripped = title.strip()
    if not stripped:
        return None, None
    match = _MCP_TITLE_RE.match(stripped)
    if match is None:
        return None, None
    if match.group(1) and match.group(2):
        return match.group(1), match.group(2)
    if match.group(3):
        return None, match.group(3)
    if match.group(4) and match.group(5):
        server = match.group(4)
        tool = match.group(5)
        if server.lower() == "conflua" or "_" in tool:
            return server, tool
    return None, None


def _classify_acp_tool(
    raw_kind: str,
    title: str,
    arguments: Any,
    *,
    output: Any = None,
    error: Any = None,
) -> tuple[TerminalStepKind, str | None, str | None, ConfluaMcpSummary | None]:
    server, parsed_tool = _parse_mcp_identity(title)
    summary = summarize_conflua_mcp(
        parsed_tool,
        server=server,
        title=title,
        arguments=arguments,
        output=output,
        error=error,
    )
    if summary is not None:
        return "mcp", "conflua", summary.tool, summary

    lowered_kind = raw_kind.strip().lower()
    lowered_title = title.strip().lower()
    if lowered_title.startswith("mcp__") or lowered_title.startswith("mcp tool "):
        return "mcp", server, parsed_tool, None
    if lowered_kind in ("execute", "command", "shell", "bash", "terminal"):
        return "command", None, None, None
    if lowered_kind in ("edit", "write", "delete", "move", "file_change"):
        return "file_change", None, None, None
    if lowered_kind in ("fetch", "web_search") or (
        lowered_kind == "search"
        and any(token in lowered_title for token in ("web", "url", "http", "search_web"))
    ):
        return "web_search", None, None, None
    return "tool", server, parsed_tool, None


def _stringify_raw_output(raw_output: Any) -> str:
    if raw_output is None:
        return ""
    if isinstance(raw_output, str):
        return raw_output
    if isinstance(raw_output, dict | list):
        return json.dumps(raw_output, ensure_ascii=False)
    return str(raw_output)


def _extract_update_output_and_files(
    update: dict[str, Any],
) -> tuple[str | None, tuple[TerminalFileChange, ...], Any]:
    raw_output = update.get("rawOutput")
    text_parts: list[str] = []
    files: list[TerminalFileChange] = []
    remaining_diff = MAX_DIFF_BYTES

    raw_text = _stringify_raw_output(raw_output)
    if raw_text:
        text_parts.append(raw_text)

    content = update.get("content")
    if isinstance(content, list):
        for block in content:
            if not isinstance(block, dict):
                continue
            block_type = block.get("type")
            if block_type == "diff":
                path = ansi.text_value(block.get("path"))
                if path and len(files) < ansi.MAX_STEP_FILES:
                    old_text = (
                        block.get("oldText") if isinstance(block.get("oldText"), str) else None
                    )
                    new_text = (
                        block.get("newText") if isinstance(block.get("newText"), str) else None
                    )
                    diff, used = _build_unified_diff(path, old_text, new_text, remaining_diff)
                    remaining_diff = max(0, remaining_diff - used)
                    files.append(
                        TerminalFileChange(
                            path=path,
                            action=_infer_diff_action(old_text, new_text),
                            diff=diff,
                        )
                    )
                continue
            if raw_text:
                continue
            payload = block.get("content")
            if isinstance(payload, dict) and payload.get("type") == "text":
                piece = ansi.text_value(payload.get("text"))
                if piece:
                    text_parts.append(piece)
            elif block_type == "text":
                piece = ansi.text_value(block.get("text"))
                if piece:
                    text_parts.append(piece)

    output_text = "\n".join(text_parts) if text_parts else None
    summary_source: Any = raw_output if raw_output is not None else output_text
    return output_text, tuple(files), summary_source


@dataclass
class _ActiveToolCall:
    item_id: str
    kind: TerminalStepKind
    title: str
    raw_kind: str
    server: str | None = None
    tool: str | None = None
    input: Any = None


@dataclass
class _SessionState:
    turn_id: str | None = None
    turn_counter: int = 0
    item_counter: int = 0
    open_reasoning_id: str | None = None
    open_assistant_id: str | None = None
    active_tools: dict[str, _ActiveToolCall] = field(default_factory=dict)

    def ensure_turn_id(self) -> str:
        if self.turn_id is None:
            self.turn_counter += 1
            self.turn_id = f"acp-turn-{self.turn_counter}"
        return self.turn_id

    def next_item_id(self, prefix: str) -> str:
        self.item_counter += 1
        return f"{self.ensure_turn_id()}-{prefix}-{self.item_counter}"

    def close_reasoning(self) -> list[TerminalActivityEvent]:
        if self.open_reasoning_id is None:
            return []
        item_id = self.open_reasoning_id
        self.open_reasoning_id = None
        return [ReasoningCompletedEvent(turn_id=self.ensure_turn_id(), item_id=item_id)]

    def close_assistant(self) -> list[TerminalActivityEvent]:
        if self.open_assistant_id is None:
            return []
        item_id = self.open_assistant_id
        self.open_assistant_id = None
        return [AssistantCompletedEvent(turn_id=self.ensure_turn_id(), item_id=item_id)]

    def close_open_streams(self) -> list[TerminalActivityEvent]:
        return [*self.close_reasoning(), *self.close_assistant()]


class AcpEventNormalizer:
    def __init__(self, hub: SessionTerminalHub, *, max_sessions: int = MAX_SESSIONS) -> None:
        self._hub = hub
        self._max_sessions = max_sessions
        self._lock = Lock()
        self._sessions: OrderedDict[str, _SessionState] = OrderedDict()

    def __call__(self, session_id: str, event: str, data: dict[str, Any]) -> None:
        try:
            events = self.normalize_event(session_id, event, data)
            if events:
                self._hub.append_events(session_id, events)
        except Exception:
            logger.warning(
                "ACP terminal event normalization failed session=%s event=%s",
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
                state.active_tools.clear()
                state.turn_counter += 1
                state.turn_id = f"acp-turn-{state.turn_counter}"
                prompt, has_images = _extract_prompt(data.get("prompt"))
                events.append(
                    TurnStartedEvent(
                        turn_id=state.turn_id,
                        prompt=prompt,
                        has_images=True if has_images else None,
                    )
                )
                return events

            if event == "prompt_finished":
                events = state.close_open_streams()
                state.active_tools.clear()
                turn_id = state.ensure_turn_id()
                status = _normalize_turn_status(data.get("status"))
                error = ansi.text_value(data.get("error")) or None
                events.append(TurnFinishedEvent(turn_id=turn_id, status=status, error=error))
                state.turn_id = None
                return events

            if event == "session_update":
                return self._normalize_session_update(state, data)

            return []

    def _get_state(self, session_id: str) -> _SessionState:
        state = self._sessions.get(session_id)
        if state is None:
            state = _SessionState()
            self._sessions[session_id] = state
        self._sessions.move_to_end(session_id)
        if len(self._sessions) > self._max_sessions:
            self._sessions.popitem(last=False)
        return state

    @staticmethod
    def _normalize_session_update(
        state: _SessionState, update: dict[str, Any]
    ) -> list[TerminalActivityEvent]:
        kind = ansi.text_value(update.get("sessionUpdate"))
        turn_id = state.ensure_turn_id()

        if kind == "agent_thought_chunk":
            content = update.get("content")
            if not isinstance(content, dict) or content.get("type") != "text":
                return []
            delta = ansi.text_value(content.get("text"))
            if not delta:
                return []
            events = state.close_assistant()
            if state.open_reasoning_id is None:
                state.open_reasoning_id = state.next_item_id("reason")
            events.append(
                ReasoningDeltaEvent(turn_id=turn_id, item_id=state.open_reasoning_id, delta=delta)
            )
            return events

        if kind == "agent_message_chunk":
            content = update.get("content")
            if not isinstance(content, dict) or content.get("type") != "text":
                return []
            delta = ansi.text_value(content.get("text"))
            if not delta:
                return []
            events = state.close_reasoning()
            if state.open_assistant_id is None:
                state.open_assistant_id = state.next_item_id("msg")
            events.append(
                AssistantDeltaEvent(turn_id=turn_id, item_id=state.open_assistant_id, delta=delta)
            )
            return events

        if kind == "tool_call":
            events = state.close_open_streams()
            tool_call_id = ansi.text_value(update.get("toolCallId")) or state.next_item_id("tool")
            title = ansi.text_value(update.get("title")) or "tool"
            raw_kind = ansi.text_value(update.get("kind"))
            raw_input = update.get("rawInput")
            step_kind, server, tool_name, summary = _classify_acp_tool(raw_kind, title, raw_input)
            active = _ActiveToolCall(
                item_id=tool_call_id,
                kind=step_kind,
                title=title,
                raw_kind=raw_kind,
                server=server,
                tool=tool_name,
                input=raw_input,
            )
            state.active_tools[tool_call_id] = active
            events.append(
                StepStartedEvent(
                    turn_id=turn_id,
                    item_id=tool_call_id,
                    kind=step_kind,
                    title=title,
                    server=server,
                    tool=tool_name,
                    input=raw_input,
                    conflua_summary=summary,
                )
            )
            status = ansi.text_value(update.get("status")).lower()
            if status in ("completed", "failed", "error"):
                events.extend(AcpEventNormalizer._finish_tool_call(state, turn_id, update, status))
            return events

        if kind == "tool_call_update":
            events = state.close_open_streams()
            status = ansi.text_value(update.get("status")).lower()
            if status in ("completed", "failed", "error"):
                events.extend(AcpEventNormalizer._finish_tool_call(state, turn_id, update, status))
                return events

            tool_call_id = ansi.text_value(update.get("toolCallId")) or state.next_item_id("tool")
            cached = state.active_tools.get(tool_call_id)
            if cached is not None:
                new_title = ansi.text_value(update.get("title"))
                if new_title:
                    cached.title = new_title
                if update.get("rawInput") is not None and cached.input is None:
                    cached.input = update.get("rawInput")
            output_text, _files, _source = _extract_update_output_and_files(update)
            if output_text:
                clipped, truncated = ansi.bound_utf8_text(output_text, MAX_TOOL_OUTPUT_BYTES)
                if clipped or truncated:
                    events.append(
                        StepOutputDeltaEvent(
                            turn_id=turn_id,
                            item_id=tool_call_id,
                            stream="output",
                            delta=clipped,
                            truncated=True if truncated else None,
                        )
                    )
            return events

        if kind == "plan":
            raw_entries = update.get("entries")
            if not isinstance(raw_entries, list):
                return []
            entries = tuple(
                TerminalPlanEntry(
                    text=text,
                    status=_normalize_plan_status(entry.get("status")),
                )
                for entry in raw_entries[: ansi.MAX_PLAN_ENTRIES]
                if isinstance(entry, dict)
                and (text := ansi.text_value(entry.get("content") or entry.get("text")))
            )
            if not entries:
                return []
            events = state.close_reasoning()
            events.append(PlanUpdatedEvent(turn_id=turn_id, entries=entries))
            return events

        return []

    @staticmethod
    def _finish_tool_call(
        state: _SessionState,
        turn_id: str,
        update: dict[str, Any],
        status: str,
    ) -> list[TerminalActivityEvent]:
        explicit_id = ansi.text_value(update.get("toolCallId"))
        cached = state.active_tools.pop(explicit_id, None) if explicit_id else None
        item_id = explicit_id or (cached.item_id if cached else state.next_item_id("tool"))
        title = ansi.text_value(update.get("title")) or (cached.title if cached else "tool")
        raw_kind = ansi.text_value(update.get("kind")) or (cached.raw_kind if cached else "")
        arguments = (
            update.get("rawInput")
            if update.get("rawInput") is not None
            else (cached.input if cached else None)
        )
        output_text, files, summary_source = _extract_update_output_and_files(update)
        failed = status in ("failed", "error")
        error_msg = ansi.text_value(update.get("error")) or (output_text if failed else "") or None

        step_kind, server, tool_name, summary = _classify_acp_tool(
            raw_kind,
            title,
            arguments,
            output=summary_source,
            error=error_msg if failed else None,
        )
        if cached is not None:
            if summary is None:
                step_kind = cached.kind
            if cached.server and server is None:
                server = cached.server
            if cached.tool and tool_name is None:
                tool_name = cached.tool
        if files and step_kind == "tool":
            step_kind = "file_change"

        clipped_output: str | None = None
        truncated: bool | None = None
        if output_text:
            clipped_output, was_clipped = ansi.bound_utf8_text(output_text, MAX_TOOL_OUTPUT_BYTES)
            if was_clipped:
                truncated = True

        return [
            StepFinishedEvent(
                turn_id=turn_id,
                item_id=item_id,
                kind=step_kind,
                status="failed" if failed else "completed",
                title=title if cached is None else None,
                output=clipped_output,
                truncated=truncated,
                error=error_msg if failed else None,
                files=files or None,
                conflua_summary=summary,
            )
        ]
