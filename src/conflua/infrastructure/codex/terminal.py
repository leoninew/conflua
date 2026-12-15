from __future__ import annotations

import json
import logging
from collections import OrderedDict
from dataclasses import dataclass, field
from threading import Lock
from typing import Any

from conflua.application.dto.terminal import (
    AssistantCompletedEvent,
    AssistantDeltaEvent,
    ErrorEvent,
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
    TerminalTurnStatus,
    TurnFinishedEvent,
    TurnStartedEvent,
)
from conflua.infrastructure.codex.driver import CodexDriver
from conflua.infrastructure.terminal import ansi
from conflua.infrastructure.terminal.conflua_mcp import summarize_conflua_mcp
from conflua.infrastructure.terminal.hub import MAX_SESSION_BYTES, MAX_SESSIONS, SessionTerminalHub

logger = logging.getLogger(__name__)

MAX_ITEM_OUTPUT_BYTES = 16 * 1024
_OUTPUT_DELTAS = frozenset({"item/commandExecution/outputDelta", "item/fileChange/outputDelta"})
_THOUGHT_DELTAS = frozenset({"item/reasoning/summaryTextDelta", "item/reasoning/textDelta"})
_TEXT_DELTAS = frozenset({"item/agentMessage/delta", "item/plan/delta"})
_LINE_EVENTS = frozenset(
    {
        "turn/started",
        "turn/completed",
        "turn/plan/updated",
        "item/started",
        "item/completed",
        "item/mcpToolCall/progress",
        "error",
    }
)
_EVENTS = _OUTPUT_DELTAS | _THOUGHT_DELTAS | _TEXT_DELTAS | _LINE_EVENTS


def _error_text(error: Any) -> str:
    value = error.get("message") if isinstance(error, dict) else error
    return ansi.text_value(value)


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
        elif (
            "image" in block_type
            or block.get("image_url") is not None
            or block.get("imageUrl") is not None
        ):
            has_images = True
    return ("\n".join(texts) if texts else None), has_images


def _normalize_file_action(raw: Any) -> TerminalFileAction:
    if isinstance(raw, dict):
        raw = raw.get("type")
    value = ansi.text_value(raw).strip().lower()
    if value in ("add", "added", "create", "created", "new"):
        return "add"
    if value in ("update", "updated", "modify", "modified", "edit", "edited"):
        return "update"
    if value in ("delete", "deleted", "remove", "removed"):
        return "delete"
    if value in ("rename", "renamed", "move", "moved"):
        return "rename"
    return "other"


def _extract_files(changes: Any) -> tuple[TerminalFileChange, ...]:
    if not isinstance(changes, list):
        return ()
    files: list[TerminalFileChange] = []
    for change in changes[: ansi.MAX_STEP_FILES]:
        if not isinstance(change, dict):
            continue
        path = ansi.text_value(change.get("path"))
        if not path:
            continue
        action = _normalize_file_action(change.get("kind"))
        diff = ansi.text_value(change.get("diff")) or None
        files.append(TerminalFileChange(path=path, action=action, diff=diff))
    return tuple(files)


def _normalize_plan_status(raw: Any) -> TerminalPlanStatus:
    value = ansi.text_value(raw).strip().lower()
    if value in ("completed", "done"):
        return "completed"
    if value in ("in_progress", "inprogress", "running", "active"):
        return "in_progress"
    return "pending"


def _extract_plan_entries(entries: Any) -> tuple[TerminalPlanEntry, ...]:
    if not isinstance(entries, list):
        return ()
    result: list[TerminalPlanEntry] = []
    for entry in entries[: ansi.MAX_PLAN_ENTRIES]:
        if not isinstance(entry, dict):
            continue
        text = ansi.text_value(entry.get("step") or entry.get("text") or entry.get("content"))
        if text:
            result.append(
                TerminalPlanEntry(text=text, status=_normalize_plan_status(entry.get("status")))
            )
    return tuple(result)


def _extract_reasoning_text(item: dict[str, Any]) -> str | None:
    for key in ("summary", "content"):
        raw = item.get(key)
        if isinstance(raw, str) and raw:
            return raw
        if isinstance(raw, list):
            parts: list[str] = []
            for entry in raw[:32]:
                if isinstance(entry, str) and entry:
                    parts.append(entry)
                elif isinstance(entry, dict):
                    text = ansi.text_value(entry.get("text"))
                    if text:
                        parts.append(text)
            if parts:
                return "\n".join(parts)
    return None


def _extract_tool_output(result: Any) -> str | None:
    if result is None:
        return None
    if isinstance(result, str):
        return result or None
    if isinstance(result, dict):
        content = result.get("content")
        if isinstance(content, list):
            texts = [
                ansi.text_value(block.get("text"))
                for block in content
                if isinstance(block, dict) and block.get("type") == "text"
            ]
            joined = "\n".join(text for text in texts if text)
            if joined:
                return joined
        structured = result.get("structuredContent") or result.get("structured_content")
        if structured is not None:
            return json.dumps(structured, ensure_ascii=False)
        return json.dumps(result, ensure_ascii=False)
    if isinstance(result, list):
        return json.dumps(result, ensure_ascii=False)
    return str(result)


def _normalize_turn_status(raw: Any) -> TerminalTurnStatus:
    value = ansi.text_value(raw).strip().lower()
    if value in ("failed", "error"):
        return "failed"
    if value in ("cancelled", "canceled", "interrupted", "aborted"):
        return "cancelled"
    return "completed"


@dataclass
class _McpContext:
    server: str | None
    tool: str | None
    arguments: Any


@dataclass
class _TurnState:
    turn_id: str | None = None
    turn_counter: int = 0
    item_counter: int = 0
    streamed_output: dict[str, int] = field(default_factory=dict)
    streamed_text: set[str] = field(default_factory=set)
    open_reasoning: list[str] = field(default_factory=list)
    open_assistant: list[str] = field(default_factory=list)
    mcp_contexts: dict[str, _McpContext] = field(default_factory=dict)

    def ensure_turn_id(self, explicit: str | None = None) -> str:
        if explicit:
            self.turn_id = explicit
            return explicit
        if self.turn_id is None:
            self.turn_counter += 1
            self.turn_id = f"codex-turn-{self.turn_counter}"
        return self.turn_id

    def next_item_id(self, explicit: str | None, prefix: str) -> str:
        if explicit:
            return explicit
        self.item_counter += 1
        return f"{self.ensure_turn_id()}-{prefix}-{self.item_counter}"

    def reset_for_turn(self, turn_id: str) -> None:
        self.turn_id = turn_id
        self.streamed_output.clear()
        self.streamed_text.clear()
        self.open_reasoning.clear()
        self.open_assistant.clear()
        self.mcp_contexts.clear()

    def close_open_blocks(self) -> list[TerminalActivityEvent]:
        events: list[TerminalActivityEvent] = []
        turn_id = self.turn_id
        if turn_id is not None:
            for item_id in self.open_reasoning:
                events.append(ReasoningCompletedEvent(turn_id=turn_id, item_id=item_id))
            for item_id in self.open_assistant:
                events.append(AssistantCompletedEvent(turn_id=turn_id, item_id=item_id))
        self.open_reasoning.clear()
        self.open_assistant.clear()
        return events


def _step_started_from_item(
    turn_id: str,
    item_id: str,
    item: dict[str, Any],
) -> tuple[StepStartedEvent | None, _McpContext | None]:
    kind = item.get("type")
    if kind == "commandExecution":
        command = ansi.text_value(item.get("command"))
        step_input: dict[str, Any] | None = {"command": command} if command else None
        cwd = ansi.text_value(item.get("cwd"))
        if cwd:
            step_input = {**(step_input or {}), "cwd": cwd}
        return (
            StepStartedEvent(
                turn_id=turn_id,
                item_id=item_id,
                kind="command",
                title=command or "command",
                input=step_input,
            ),
            None,
        )
    if kind == "fileChange":
        files = _extract_files(item.get("changes"))
        title = files[0].path if len(files) == 1 else "file change"
        return (
            StepStartedEvent(
                turn_id=turn_id,
                item_id=item_id,
                kind="file_change",
                title=title,
            ),
            None,
        )
    if kind == "mcpToolCall":
        server = ansi.text_value(item.get("server")) or None
        tool = ansi.text_value(item.get("tool")) or None
        arguments = item.get("arguments")
        title = f"{server}.{tool}" if server and tool else (tool or server or "mcp")
        summary = summarize_conflua_mcp(tool, server=server, title=title, arguments=arguments)
        return (
            StepStartedEvent(
                turn_id=turn_id,
                item_id=item_id,
                kind="mcp",
                title=title,
                server=server,
                tool=tool,
                input=arguments,
                conflua_summary=summary,
            ),
            _McpContext(server=server, tool=tool, arguments=arguments),
        )
    if kind in ("dynamicToolCall", "collabAgentToolCall"):
        tool = ansi.text_value(item.get("tool")) or str(kind)
        return (
            StepStartedEvent(
                turn_id=turn_id,
                item_id=item_id,
                kind="tool",
                title=tool,
                tool=tool,
                input=item.get("arguments"),
            ),
            None,
        )
    if kind == "webSearch":
        query = ansi.text_value(item.get("query"))
        return (
            StepStartedEvent(
                turn_id=turn_id,
                item_id=item_id,
                kind="web_search",
                title=query or "web search",
                input={"query": query} if query else None,
            ),
            None,
        )
    return None, None


def _step_finished_from_item(
    turn_id: str,
    item_id: str,
    item: dict[str, Any],
    *,
    streamed_output: bool,
    mcp_context: _McpContext | None,
) -> StepFinishedEvent | None:
    kind = item.get("type")
    if kind == "commandExecution":
        exit_code = item.get("exitCode") if type(item.get("exitCode")) is int else None
        duration_ms = item.get("durationMs") if type(item.get("durationMs")) is int else None
        raw_status = ansi.text_value(item.get("status")).lower()
        error = _error_text(item.get("error")) or None
        failed = (
            (exit_code is not None and exit_code != 0)
            or raw_status in ("failed", "error", "declined", "cancelled")
            or bool(error)
        )
        aggregated = ansi.text_value(item.get("aggregatedOutput"))
        output = aggregated if aggregated and not streamed_output else None
        return StepFinishedEvent(
            turn_id=turn_id,
            item_id=item_id,
            kind="command",
            status="failed" if failed else "completed",
            title=ansi.text_value(item.get("command")) or None,
            exit_code=exit_code,
            duration_ms=duration_ms,
            output=output,
            error=error,
        )
    if kind == "fileChange":
        files = _extract_files(item.get("changes"))
        raw_status = ansi.text_value(item.get("status")).lower()
        error = _error_text(item.get("error")) or None
        failed = raw_status in ("failed", "error", "declined") or bool(error)
        return StepFinishedEvent(
            turn_id=turn_id,
            item_id=item_id,
            kind="file_change",
            status="failed" if failed else "completed",
            error=error,
            files=files or None,
        )
    if kind == "mcpToolCall":
        server = ansi.text_value(item.get("server")) or (
            mcp_context.server if mcp_context else None
        )
        tool = ansi.text_value(item.get("tool")) or (mcp_context.tool if mcp_context else None)
        arguments = (
            item.get("arguments")
            if item.get("arguments") is not None
            else (mcp_context.arguments if mcp_context else None)
        )
        result = item.get("result")
        error = _error_text(item.get("error")) or None
        failed = ansi.text_value(item.get("status")).lower() == "failed" or bool(error)
        duration_ms = item.get("durationMs") if type(item.get("durationMs")) is int else None
        title = f"{server}.{tool}" if server and tool else (tool or server or None)
        summary = summarize_conflua_mcp(
            tool,
            server=server,
            title=title,
            arguments=arguments,
            output=result,
            error=error,
        )
        return StepFinishedEvent(
            turn_id=turn_id,
            item_id=item_id,
            kind="mcp",
            status="failed" if failed else "completed",
            title=title,
            duration_ms=duration_ms,
            output=_extract_tool_output(result),
            error=error,
            conflua_summary=summary,
        )
    if kind in ("dynamicToolCall", "collabAgentToolCall"):
        error = _error_text(item.get("error")) or None
        failed = ansi.text_value(item.get("status")).lower() == "failed" or bool(error)
        duration_ms = item.get("durationMs") if type(item.get("durationMs")) is int else None
        return StepFinishedEvent(
            turn_id=turn_id,
            item_id=item_id,
            kind="tool",
            status="failed" if failed else "completed",
            title=ansi.text_value(item.get("tool")) or str(kind),
            duration_ms=duration_ms,
            output=_extract_tool_output(item.get("result") or item.get("output")),
            error=error,
        )
    if kind == "webSearch":
        error = _error_text(item.get("error")) or None
        failed = ansi.text_value(item.get("status")).lower() == "failed" or bool(error)
        return StepFinishedEvent(
            turn_id=turn_id,
            item_id=item_id,
            kind="web_search",
            status="failed" if failed else "completed",
            title=ansi.text_value(item.get("query")) or None,
            output=_extract_tool_output(item.get("result") or item.get("output")),
            error=error,
        )
    return None


class CodexEventNormalizer:
    def __init__(
        self,
        *,
        max_sessions: int = MAX_SESSIONS,
        max_session_bytes: int = MAX_SESSION_BYTES,
    ) -> None:
        self._max_sessions = max_sessions
        self._max_session_bytes = max_session_bytes
        self._lock = Lock()
        self._threads: OrderedDict[str, _TurnState] = OrderedDict()

    def normalize_notification(
        self, method: str, params: dict[str, Any]
    ) -> list[TerminalActivityEvent]:
        thread_id = params.get("threadId")
        if not isinstance(thread_id, str) or not thread_id or method not in _EVENTS:
            return []
        with self._lock:
            if method == "turn/started":
                state = self._get_or_create_thread(thread_id)
                events = state.close_open_blocks()
                turn = params.get("turn")
                explicit_id = (
                    ansi.text_value(turn.get("id")) if isinstance(turn, dict) else ""
                ) or ansi.text_value(params.get("turnId"))
                if not explicit_id:
                    state.turn_counter += 1
                    explicit_id = f"codex-turn-{state.turn_counter}"
                state.reset_for_turn(explicit_id)
                events.append(TurnStartedEvent(turn_id=explicit_id))
                return events

            if method == "turn/completed":
                state = self._threads.pop(thread_id) if thread_id in self._threads else _TurnState()
                events = state.close_open_blocks()
                turn = params.get("turn")
                turn_dict = turn if isinstance(turn, dict) else {}
                turn_id = state.ensure_turn_id(ansi.text_value(turn_dict.get("id")) or None)
                raw_status = ansi.text_value(turn_dict.get("status"))
                if raw_status != "inProgress":
                    status = _normalize_turn_status(raw_status)
                    error = _error_text(turn_dict.get("error")) or None
                    duration_ms = (
                        turn_dict.get("durationMs")
                        if type(turn_dict.get("durationMs")) is int
                        else None
                    )
                    events.append(
                        TurnFinishedEvent(
                            turn_id=turn_id,
                            status=status,
                            error=error,
                            duration_ms=duration_ms,
                        )
                    )
                return events

            state = self._get_or_create_thread(thread_id)
            return self._normalize_active_event(state, method, params)

    def _get_or_create_thread(self, thread_id: str) -> _TurnState:
        state = self._threads.get(thread_id)
        if state is None:
            state = _TurnState()
            self._threads[thread_id] = state
        self._threads.move_to_end(thread_id)
        if len(self._threads) > self._max_sessions:
            self._threads.popitem(last=False)
        return state

    @staticmethod
    def _normalize_active_event(
        state: _TurnState, method: str, params: dict[str, Any]
    ) -> list[TerminalActivityEvent]:
        turn_id = state.ensure_turn_id(ansi.text_value(params.get("turnId")) or None)
        if method in _OUTPUT_DELTAS:
            delta = ansi.text_value(params.get("delta"))
            if not delta:
                return []
            item_id = state.next_item_id(ansi.text_value(params.get("itemId")) or None, "step")
            used = state.streamed_output.get(item_id, 0)
            if used > MAX_ITEM_OUTPUT_BYTES:
                return []
            clipped, truncated = ansi.bound_utf8_text(delta, MAX_ITEM_OUTPUT_BYTES - used)
            state.streamed_output[item_id] = (
                MAX_ITEM_OUTPUT_BYTES + 1 if truncated else used + len(clipped.encode("utf-8"))
            )
            if not clipped and not truncated:
                return []
            return [
                StepOutputDeltaEvent(
                    turn_id=turn_id,
                    item_id=item_id,
                    stream="output",
                    delta=clipped,
                    truncated=True if truncated else None,
                )
            ]

        if method in _THOUGHT_DELTAS:
            delta = ansi.text_value(params.get("delta"))
            if not delta:
                return []
            item_id = state.next_item_id(ansi.text_value(params.get("itemId")) or None, "reason")
            state.streamed_text.add(item_id)
            if item_id not in state.open_reasoning:
                state.open_reasoning.append(item_id)
            return [ReasoningDeltaEvent(turn_id=turn_id, item_id=item_id, delta=delta)]

        if method in _TEXT_DELTAS:
            delta = ansi.text_value(params.get("delta"))
            if not delta:
                return []
            item_id = state.next_item_id(ansi.text_value(params.get("itemId")) or None, "msg")
            state.streamed_text.add(item_id)
            if item_id not in state.open_assistant:
                state.open_assistant.append(item_id)
            return [AssistantDeltaEvent(turn_id=turn_id, item_id=item_id, delta=delta)]

        if method == "item/started":
            item = params.get("item")
            if not isinstance(item, dict):
                return []
            kind = item.get("type")
            if kind == "userMessage":
                prompt, has_images = _extract_prompt(item.get("content"))
                if prompt is not None or has_images:
                    return [
                        TurnStartedEvent(
                            turn_id=turn_id,
                            prompt=prompt,
                            has_images=True if has_images else None,
                        )
                    ]
                return []
            item_id = state.next_item_id(ansi.text_value(item.get("id")) or None, "item")
            if kind == "reasoning":
                if item_id not in state.open_reasoning:
                    state.open_reasoning.append(item_id)
                return []
            if kind in ("agentMessage", "plan"):
                if item_id not in state.open_assistant:
                    state.open_assistant.append(item_id)
                return []
            started, mcp_ctx = _step_started_from_item(turn_id, item_id, item)
            if mcp_ctx is not None:
                state.mcp_contexts[item_id] = mcp_ctx
            return [started] if started is not None else []

        if method == "item/completed":
            item = params.get("item")
            if not isinstance(item, dict):
                return []
            item_id = state.next_item_id(ansi.text_value(item.get("id")) or None, "item")
            kind = item.get("type")
            streamed_output = state.streamed_output.pop(item_id, None) is not None
            was_streamed_text = item_id in state.streamed_text
            state.streamed_text.discard(item_id)
            if kind == "reasoning":
                if item_id in state.open_reasoning:
                    state.open_reasoning.remove(item_id)
                text = None if was_streamed_text else _extract_reasoning_text(item)
                if was_streamed_text or text:
                    return [ReasoningCompletedEvent(turn_id=turn_id, item_id=item_id, text=text)]
                return []
            if kind in ("agentMessage", "plan"):
                if item_id in state.open_assistant:
                    state.open_assistant.remove(item_id)
                text = None if was_streamed_text else (ansi.text_value(item.get("text")) or None)
                if was_streamed_text or text:
                    return [AssistantCompletedEvent(turn_id=turn_id, item_id=item_id, text=text)]
                return []
            mcp_ctx = state.mcp_contexts.pop(item_id, None)
            finished = _step_finished_from_item(
                turn_id,
                item_id,
                item,
                streamed_output=streamed_output,
                mcp_context=mcp_ctx,
            )
            return [finished] if finished is not None else []

        if method == "turn/plan/updated":
            entries = _extract_plan_entries(params.get("plan"))
            if not entries:
                return []
            return [PlanUpdatedEvent(turn_id=turn_id, entries=entries)]

        if method == "item/mcpToolCall/progress":
            message = ansi.text_value(params.get("message"))
            if not message:
                return []
            item_id = state.next_item_id(ansi.text_value(params.get("itemId")) or None, "mcp")
            return [
                StepOutputDeltaEvent(
                    turn_id=turn_id,
                    item_id=item_id,
                    stream="progress",
                    delta=message,
                )
            ]

        if method == "error":
            message = _error_text(params.get("error")) or "error"
            will_retry = bool(params.get("willRetry")) if "willRetry" in params else None
            return [ErrorEvent(message=message, turn_id=turn_id, will_retry=will_retry)]

        return []

    @staticmethod
    def normalize_turns(turns: list[dict[str, Any]]) -> list[TerminalActivityEvent]:
        events: list[TerminalActivityEvent] = []
        for turn_index, turn in enumerate(turns, start=1):
            if not isinstance(turn, dict):
                continue
            turn_id = ansi.text_value(turn.get("id")) or f"codex-history-{turn_index}"
            items = turn.get("items")
            item_list = (
                [item for item in items if isinstance(item, dict)]
                if isinstance(items, list)
                else []
            )

            prompt: str | None = None
            has_images = False
            for item in item_list:
                if item.get("type") == "userMessage":
                    prompt, has_images = _extract_prompt(item.get("content"))
                    break
            events.append(
                TurnStartedEvent(
                    turn_id=turn_id,
                    prompt=prompt,
                    has_images=True if has_images else None,
                )
            )

            for item_index, item in enumerate(item_list, start=1):
                kind = item.get("type")
                if kind == "userMessage":
                    continue
                item_id = ansi.text_value(item.get("id")) or f"{turn_id}-item-{item_index}"
                if kind == "reasoning":
                    text = _extract_reasoning_text(item)
                    if text:
                        events.append(
                            ReasoningCompletedEvent(turn_id=turn_id, item_id=item_id, text=text)
                        )
                    continue
                if kind in ("agentMessage", "plan"):
                    text = ansi.text_value(item.get("text")) or None
                    if text:
                        events.append(
                            AssistantCompletedEvent(turn_id=turn_id, item_id=item_id, text=text)
                        )
                    continue
                started, mcp_ctx = _step_started_from_item(turn_id, item_id, item)
                if started is not None:
                    events.append(started)
                finished = _step_finished_from_item(
                    turn_id,
                    item_id,
                    item,
                    streamed_output=False,
                    mcp_context=mcp_ctx,
                )
                if finished is not None:
                    events.append(finished)

            raw_status = ansi.text_value(turn.get("status"))
            if raw_status and raw_status != "inProgress":
                duration_ms = (
                    turn.get("durationMs") if type(turn.get("durationMs")) is int else None
                )
                events.append(
                    TurnFinishedEvent(
                        turn_id=turn_id,
                        status=_normalize_turn_status(raw_status),
                        error=_error_text(turn.get("error")) or None,
                        duration_ms=duration_ms,
                    )
                )
        return events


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
        self._normalizer = CodexEventNormalizer(
            max_sessions=max_sessions, max_session_bytes=max_session_bytes
        )

    def __call__(self, method: str, params: dict[str, Any]) -> None:
        try:
            thread_id = params.get("threadId")
            if isinstance(thread_id, str) and thread_id:
                events = self._normalizer.normalize_notification(method, params)
                if events:
                    self._hub.append_events(thread_id, events)
        except Exception:
            logger.warning(
                "Codex terminal event normalization failed method=%s", method, exc_info=True
            )

    def prepare(self, session_id: str) -> None:
        try:
            limit = 0 if self._hub.has_buffer(session_id) else 3
            turns = self._driver.ensure_stream_ready(session_id, backfill_turns=limit)
            if turns:
                events = self._normalizer.normalize_turns(turns)
                if events:
                    self._hub.seed_events_if_empty(session_id, events)
        except Exception:
            logger.warning(
                "Codex terminal preparation failed for session=%s", session_id, exc_info=True
            )
