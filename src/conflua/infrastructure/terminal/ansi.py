import json
import re
from collections.abc import Iterable, Mapping, Sequence
from dataclasses import replace
from typing import Any

from conflua.application.dto.terminal import (
    AssistantCompletedEvent,
    AssistantDeltaEvent,
    ConfluaMcpFieldValue,
    ConfluaMcpSummary,
    PlanUpdatedEvent,
    ReasoningCompletedEvent,
    ReasoningDeltaEvent,
    StepFinishedEvent,
    StepOutputDeltaEvent,
    StepStartedEvent,
    TerminalActivityEvent,
    TerminalFileChange,
    TerminalPlanEntry,
    TurnFinishedEvent,
    TurnStartedEvent,
)

RESET = b"\x1b[0m"
DIM = b"\x1b[90m"
THOUGHT = b"\x1b[90;3m"
CYAN = b"\x1b[36m"
YELLOW = b"\x1b[1;33m"
MAGENTA = b"\x1b[35m"
GREEN = b"\x1b[32m"
RED = b"\x1b[31m"
NEWLINE = b"\r\n"
TRUNCATED = DIM + "… (truncated)".encode() + RESET

MAX_EVENT_PROMPT_BYTES = 16 * 1024
MAX_STEP_INPUT_BYTES = 8 * 1024
MAX_STEP_OUTPUT_BYTES = 16 * 1024
MAX_STEP_DIFF_BYTES = 16 * 1024
MAX_COMPLETED_TEXT_BYTES = 64 * 1024
MAX_STEP_FILES = 128
MAX_PLAN_ENTRIES = 128
_MAX_TITLE_BYTES = 1024
_MAX_ID_BYTES = 256
_MAX_JSON_DEPTH = 16

_BARE_LF = re.compile(r"(?<!\r)\n")
_CONTROL = re.compile(
    r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\|$)"
    r"|[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]"
)


def normalize_crlf(text: str) -> str:
    return _BARE_LF.sub("\r\n", text)


def sanitize_text(text: str) -> str:
    cleaned = _CONTROL.sub("", text)
    return cleaned.replace("\r\n", "\n").replace("\r", "")


def bound_utf8_text(text: str, max_bytes: int) -> tuple[str, bool]:
    cleaned = sanitize_text(text)
    if max_bytes <= 0:
        return "", bool(cleaned)
    encoded = cleaned.encode("utf-8", "replace")
    if len(encoded) <= max_bytes:
        return cleaned, False
    clipped = encoded[:max_bytes].decode("utf-8", "ignore")
    return clipped, True


def _sanitize_json_value(value: Any, *, depth: int = 0) -> Any:
    if value is None or isinstance(value, bool | int | float):
        return value
    if isinstance(value, str):
        return sanitize_text(value)
    if depth >= _MAX_JSON_DEPTH:
        return sanitize_text(str(value))
    if isinstance(value, Mapping):
        return {
            sanitize_text(str(key)): _sanitize_json_value(item, depth=depth + 1)
            for key, item in value.items()
        }
    if isinstance(value, Sequence) and not isinstance(value, bytes | bytearray):
        return [_sanitize_json_value(item, depth=depth + 1) for item in value]
    return sanitize_text(str(value))


def bound_json_value(value: Any, max_bytes: int = MAX_STEP_INPUT_BYTES) -> Any:
    sanitized = _sanitize_json_value(value)
    serialized = json.dumps(sanitized, ensure_ascii=False, separators=(",", ":"))
    encoded = serialized.encode("utf-8")
    if len(encoded) <= max_bytes:
        return sanitized
    budget = max(0, max_bytes - 48)
    while budget >= 0:
        preview, _ = bound_utf8_text(serialized, budget)
        wrapper = {"_truncated": True, "preview": preview}
        wrapped_bytes = json.dumps(wrapper, ensure_ascii=False, separators=(",", ":")).encode(
            "utf-8"
        )
        if len(wrapped_bytes) <= max_bytes or budget == 0:
            return wrapper
        budget = max(0, budget - max(32, len(wrapped_bytes) - max_bytes))
    return {"_truncated": True}


def _sanitize_summary(summary: ConfluaMcpSummary | None) -> ConfluaMcpSummary | None:
    if summary is None:
        return None
    fields: dict[str, ConfluaMcpFieldValue] = {}
    for key, value in summary.fields.items():
        clean_key = bound_utf8_text(str(key), 128)[0]
        if not clean_key:
            continue
        if isinstance(value, bool | int):
            fields[clean_key] = value
        elif isinstance(value, str):
            fields[clean_key] = bound_utf8_text(value, 512)[0]
    return ConfluaMcpSummary(
        tool=bound_utf8_text(summary.tool, 128)[0],
        category=summary.category,
        action_key=bound_utf8_text(summary.action_key, 128)[0],
        fields=fields,
    )


def _sanitize_files(
    files: tuple[TerminalFileChange, ...] | None,
) -> tuple[tuple[TerminalFileChange, ...] | None, bool]:
    if files is None:
        return None, False
    truncated = len(files) > MAX_STEP_FILES
    remaining_diff = MAX_STEP_DIFF_BYTES
    sanitized: list[TerminalFileChange] = []
    for entry in files[:MAX_STEP_FILES]:
        path = bound_utf8_text(entry.path, _MAX_TITLE_BYTES)[0]
        if not path:
            continue
        diff: str | None = None
        if entry.diff is not None:
            if remaining_diff > 0:
                clipped_diff, clipped = bound_utf8_text(entry.diff, remaining_diff)
                remaining_diff -= len(clipped_diff.encode("utf-8"))
                diff = clipped_diff
                if clipped:
                    truncated = True
            else:
                truncated = True
        sanitized.append(TerminalFileChange(path=path, action=entry.action, diff=diff))
    return tuple(sanitized), truncated


def sanitize_event(event: TerminalActivityEvent) -> TerminalActivityEvent:
    if isinstance(event, TurnStartedEvent):
        prompt = (
            bound_utf8_text(event.prompt, MAX_EVENT_PROMPT_BYTES)[0]
            if event.prompt is not None
            else None
        )
        return replace(
            event,
            turn_id=bound_utf8_text(event.turn_id, _MAX_ID_BYTES)[0],
            prompt=prompt,
        )
    if isinstance(event, TurnFinishedEvent):
        error = (
            bound_utf8_text(event.error, MAX_STEP_OUTPUT_BYTES)[0]
            if event.error is not None
            else None
        )
        return replace(
            event,
            turn_id=bound_utf8_text(event.turn_id, _MAX_ID_BYTES)[0],
            error=error,
        )
    if isinstance(event, ReasoningDeltaEvent):
        return replace(
            event,
            turn_id=bound_utf8_text(event.turn_id, _MAX_ID_BYTES)[0],
            item_id=bound_utf8_text(event.item_id, _MAX_ID_BYTES)[0],
            delta=bound_utf8_text(event.delta, MAX_STEP_OUTPUT_BYTES)[0],
        )
    if isinstance(event, ReasoningCompletedEvent):
        text = (
            bound_utf8_text(event.text, MAX_COMPLETED_TEXT_BYTES)[0]
            if event.text is not None
            else None
        )
        return replace(
            event,
            turn_id=bound_utf8_text(event.turn_id, _MAX_ID_BYTES)[0],
            item_id=bound_utf8_text(event.item_id, _MAX_ID_BYTES)[0],
            text=text,
        )
    if isinstance(event, StepStartedEvent):
        return replace(
            event,
            turn_id=bound_utf8_text(event.turn_id, _MAX_ID_BYTES)[0],
            item_id=bound_utf8_text(event.item_id, _MAX_ID_BYTES)[0],
            title=bound_utf8_text(event.title, _MAX_TITLE_BYTES)[0],
            server=(
                bound_utf8_text(event.server, _MAX_ID_BYTES)[0]
                if event.server is not None
                else None
            ),
            tool=(
                bound_utf8_text(event.tool, _MAX_ID_BYTES)[0] if event.tool is not None else None
            ),
            input=(
                bound_json_value(event.input, MAX_STEP_INPUT_BYTES)
                if event.input is not None
                else None
            ),
            conflua_summary=_sanitize_summary(event.conflua_summary),
        )
    if isinstance(event, StepOutputDeltaEvent):
        delta, clipped = bound_utf8_text(event.delta, MAX_STEP_OUTPUT_BYTES)
        truncated = True if clipped else event.truncated
        return replace(
            event,
            turn_id=bound_utf8_text(event.turn_id, _MAX_ID_BYTES)[0],
            item_id=bound_utf8_text(event.item_id, _MAX_ID_BYTES)[0],
            delta=delta,
            truncated=truncated,
        )
    if isinstance(event, StepFinishedEvent):
        output: str | None = None
        output_clipped = False
        if event.output is not None:
            output, output_clipped = bound_utf8_text(event.output, MAX_STEP_OUTPUT_BYTES)
        error = (
            bound_utf8_text(event.error, MAX_STEP_OUTPUT_BYTES)[0]
            if event.error is not None
            else None
        )
        title = (
            bound_utf8_text(event.title, _MAX_TITLE_BYTES)[0] if event.title is not None else None
        )
        files, files_clipped = _sanitize_files(event.files)
        truncated = True if (output_clipped or files_clipped) else event.truncated
        return replace(
            event,
            turn_id=bound_utf8_text(event.turn_id, _MAX_ID_BYTES)[0],
            item_id=bound_utf8_text(event.item_id, _MAX_ID_BYTES)[0],
            title=title,
            output=output,
            truncated=truncated,
            error=error,
            files=files,
            conflua_summary=_sanitize_summary(event.conflua_summary),
        )
    if isinstance(event, PlanUpdatedEvent):
        entries = tuple(
            TerminalPlanEntry(
                text=bound_utf8_text(entry.text, _MAX_TITLE_BYTES)[0],
                status=entry.status,
            )
            for entry in event.entries[:MAX_PLAN_ENTRIES]
            if entry.text
        )
        return replace(
            event,
            turn_id=bound_utf8_text(event.turn_id, _MAX_ID_BYTES)[0],
            entries=entries,
        )
    if isinstance(event, AssistantDeltaEvent):
        return replace(
            event,
            turn_id=bound_utf8_text(event.turn_id, _MAX_ID_BYTES)[0],
            item_id=bound_utf8_text(event.item_id, _MAX_ID_BYTES)[0],
            delta=bound_utf8_text(event.delta, MAX_STEP_OUTPUT_BYTES)[0],
        )
    if isinstance(event, AssistantCompletedEvent):
        text = (
            bound_utf8_text(event.text, MAX_COMPLETED_TEXT_BYTES)[0]
            if event.text is not None
            else None
        )
        return replace(
            event,
            turn_id=bound_utf8_text(event.turn_id, _MAX_ID_BYTES)[0],
            item_id=bound_utf8_text(event.item_id, _MAX_ID_BYTES)[0],
            text=text,
        )
    return replace(
        event,
        turn_id=(
            bound_utf8_text(event.turn_id, _MAX_ID_BYTES)[0] if event.turn_id is not None else None
        ),
        message=bound_utf8_text(event.message, MAX_STEP_OUTPUT_BYTES)[0],
    )


def bounded_text(text: str, max_bytes: int) -> tuple[bytes, bool]:
    prefix = text[:max_bytes]
    data = normalize_crlf(_CONTROL.sub("", prefix)).encode("utf-8", "replace")
    if len(data) > max_bytes:
        return data[:max_bytes].decode("utf-8", "ignore").encode(), True
    return data, len(prefix) < len(text)


def truncate_text(text: str, max_chars: int) -> str:
    prefix = normalize_crlf(_CONTROL.sub("", text[:max_chars]))
    return prefix + (TRUNCATED.decode() if len(text) > max_chars else "")


def text_value(value: Any) -> str:
    return value if isinstance(value, str) else ""


def render(text: str, style: bytes = b"", *, max_bytes: int = 16 * 1024) -> bytes:
    data, truncated = bounded_text(text, max_bytes)
    if style and data:
        data = style + data + RESET
    return data + (TRUNCATED if truncated else b"")


def line(text: str, style: bytes = b"") -> bytes:
    return render(text, style) + NEWLINE


def separator() -> bytes:
    return line("─" * 48, DIM)


def prompt_line(blocks: Any) -> bytes:
    if isinstance(blocks, list):
        for block in blocks:
            if isinstance(block, dict) and block.get("type") == "text":
                text = text_value(block.get("text"))
                if text:
                    return _prompt_summary_line(text)
    return line("›", CYAN)


def _prompt_summary_line(text: str) -> bytes:
    first_line = text[:241].partition("\n")[0].rstrip("\r")
    summary = truncate_text(first_line, 240).encode("utf-8", "replace")
    return CYAN + "› ".encode() + summary + RESET + NEWLINE


def plan_lines(entries: Any, text_key: str) -> bytes:
    if not isinstance(entries, list):
        return b""
    result = [line("Plan:", YELLOW)]
    for entry in entries[:128]:
        if not isinstance(entry, dict):
            continue
        text = text_value(entry.get(text_key))[:512]
        if text:
            mark = "✓" if entry.get("status") == "completed" else "·"
            result.append(line(f"  {mark} {text}"))
    return b"".join(result)


def _is_delta_event(event: TerminalActivityEvent) -> bool:
    return isinstance(
        event,
        ReasoningDeltaEvent | AssistantDeltaEvent | StepOutputDeltaEvent,
    ) and not (isinstance(event, StepOutputDeltaEvent) and event.stream == "progress")


def render_event_to_ansi(event: TerminalActivityEvent) -> bytes:
    if isinstance(event, TurnStartedEvent):
        header = separator()
        if event.prompt:
            return header + _prompt_summary_line(event.prompt)
        return header
    if isinstance(event, TurnFinishedEvent):
        if event.status == "failed":
            label = f"✗ {event.error or 'failed'}"
            style = RED
        else:
            label = event.status
            style = DIM
        if event.duration_ms is not None:
            label += f" ({event.duration_ms} ms)"
        return line(label, style)
    if isinstance(event, ReasoningDeltaEvent):
        return render(event.delta, THOUGHT) if event.delta else b""
    if isinstance(event, ReasoningCompletedEvent):
        if event.text:
            return line(event.text, THOUGHT)
        return b""
    if isinstance(event, StepStartedEvent):
        if event.kind == "command":
            return line(f"$ {event.title}", YELLOW)
        if event.kind == "file_change":
            return line(f"✎ {event.title}", MAGENTA)
        if event.kind == "mcp":
            label = f"{event.server}.{event.tool}" if event.server and event.tool else event.title
            return line(f"● mcp {label}", YELLOW)
        if event.kind == "web_search":
            return line(f"● web search {event.title}".rstrip(), YELLOW)
        return line(f"● {event.title}", YELLOW)
    if isinstance(event, StepOutputDeltaEvent):
        if event.stream == "progress":
            return line(event.delta, DIM) if event.delta else b""
        data = render(event.delta) if event.delta else b""
        if event.truncated and not data.endswith(TRUNCATED):
            data += TRUNCATED
        return data
    if isinstance(event, StepFinishedEvent):
        parts: list[bytes] = []
        if event.output:
            parts.append(line(event.output))
            if event.truncated and not parts[-1].endswith(TRUNCATED + NEWLINE):
                parts.append(TRUNCATED + NEWLINE)
        if event.files:
            for file_entry in event.files[:MAX_STEP_FILES]:
                parts.append(line(f"  {file_entry.action} {file_entry.path}", MAGENTA))
        if event.exit_code is not None:
            label = f"✗ exit {event.exit_code}" if event.exit_code else "✓"
            style = RED if event.exit_code else GREEN
        elif event.status == "failed":
            label = f"✗ {event.error or 'failed'}"
            style = RED
        else:
            label = "✓"
            style = GREEN
        if event.duration_ms is not None:
            label += f" ({event.duration_ms} ms)"
        parts.append(line(label, style))
        return b"".join(parts)
    if isinstance(event, PlanUpdatedEvent):
        if not event.entries:
            return b""
        result = [line("Plan:", YELLOW)]
        for entry in event.entries[:MAX_PLAN_ENTRIES]:
            if not entry.text:
                continue
            if entry.status == "completed":
                mark = "✓"
            elif entry.status == "in_progress":
                mark = "▶"
            else:
                mark = "·"
            result.append(line(f"  {mark} {entry.text}"))
        return b"".join(result)
    if isinstance(event, AssistantDeltaEvent):
        return render(event.delta) if event.delta else b""
    if isinstance(event, AssistantCompletedEvent):
        if event.text:
            return line(event.text)
        return b""
    suffix = " (retrying)" if event.will_retry else ""
    return line(f"✗ {event.message or 'error'}{suffix}", RED)


class AnsiEventStreamRenderer:
    """Stateful helper that inserts newlines cleanly between streaming deltas and block events."""

    def __init__(self) -> None:
        self._open_delta_key: tuple[str, str] | None = None
        self._line_open = False

    def render_event(self, event: TerminalActivityEvent) -> bytes:
        rendered = render_event_to_ansi(event)
        if _is_delta_event(event):
            if not rendered:
                return b""
            delta_key = (event.type, getattr(event, "item_id", ""))
            prefix = (
                NEWLINE
                if self._line_open
                and self._open_delta_key is not None
                and self._open_delta_key != delta_key
                else b""
            )
            self._open_delta_key = delta_key
            self._line_open = not rendered.removesuffix(RESET).endswith(NEWLINE)
            return prefix + rendered

        if isinstance(event, ReasoningCompletedEvent | AssistantCompletedEvent) and not rendered:
            if self._line_open:
                self._line_open = False
                self._open_delta_key = None
                return NEWLINE
            return b""

        prefix = NEWLINE if rendered and self._line_open else b""
        if rendered:
            self._line_open = False
            self._open_delta_key = None
        return prefix + rendered


def render_events_to_ansi(events: Iterable[TerminalActivityEvent]) -> bytes:
    renderer = AnsiEventStreamRenderer()
    return b"".join(renderer.render_event(event) for event in events)
