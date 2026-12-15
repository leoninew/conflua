from collections.abc import Mapping
from dataclasses import dataclass, field
from typing import Any, Literal

from conflua.application.terminal.ports import TerminalEventSubscription, TerminalSubscription
from conflua.domain.rooms.models import AgentRuntime

TerminalStreamFormat = Literal["events", "ansi"]
TerminalTurnStatus = Literal["completed", "cancelled", "failed"]
TerminalStepKind = Literal["command", "file_change", "mcp", "tool", "web_search"]
TerminalStepStream = Literal["output", "progress"]
TerminalStepStatus = Literal["completed", "failed"]
TerminalFileAction = Literal["add", "update", "delete", "rename", "other"]
TerminalPlanStatus = Literal["pending", "in_progress", "completed"]
ConfluaMcpCategory = Literal[
    "message",
    "task",
    "member",
    "channel",
    "room",
    "context",
    "queue",
    "capability",
    "preferences",
    "other",
]
TerminalActivityEventType = Literal[
    "turn_started",
    "turn_finished",
    "reasoning_delta",
    "reasoning_completed",
    "step_started",
    "step_output_delta",
    "step_finished",
    "plan_updated",
    "assistant_delta",
    "assistant_completed",
    "error",
]
ConfluaMcpFieldValue = str | int | bool


@dataclass(frozen=True)
class ConfluaMcpSummary:
    tool: str
    category: ConfluaMcpCategory
    action_key: str
    fields: Mapping[str, ConfluaMcpFieldValue] = field(default_factory=dict)

    def to_wire(self) -> dict[str, Any]:
        return {
            "tool": self.tool,
            "category": self.category,
            "actionKey": self.action_key,
            "fields": dict(self.fields),
        }


@dataclass(frozen=True)
class TerminalFileChange:
    path: str
    action: TerminalFileAction = "other"
    diff: str | None = None

    def to_wire(self) -> dict[str, Any]:
        payload: dict[str, Any] = {"path": self.path, "action": self.action}
        if self.diff is not None:
            payload["diff"] = self.diff
        return payload


@dataclass(frozen=True)
class TerminalPlanEntry:
    text: str
    status: TerminalPlanStatus = "pending"

    def to_wire(self) -> dict[str, Any]:
        return {"text": self.text, "status": self.status}


@dataclass(frozen=True)
class TurnStartedEvent:
    turn_id: str
    prompt: str | None = None
    has_images: bool | None = None
    seq: int = 0
    ts: str = ""
    type: Literal["turn_started"] = field(default="turn_started", init=False)

    def to_wire(self) -> dict[str, Any]:
        payload: dict[str, Any] = {
            "seq": self.seq,
            "ts": self.ts,
            "type": self.type,
            "turnId": self.turn_id,
        }
        if self.prompt is not None:
            payload["prompt"] = self.prompt
        if self.has_images is not None:
            payload["hasImages"] = self.has_images
        return payload


@dataclass(frozen=True)
class TurnFinishedEvent:
    turn_id: str
    status: TerminalTurnStatus
    error: str | None = None
    duration_ms: int | None = None
    seq: int = 0
    ts: str = ""
    type: Literal["turn_finished"] = field(default="turn_finished", init=False)

    def to_wire(self) -> dict[str, Any]:
        payload: dict[str, Any] = {
            "seq": self.seq,
            "ts": self.ts,
            "type": self.type,
            "turnId": self.turn_id,
            "status": self.status,
        }
        if self.error is not None:
            payload["error"] = self.error
        if self.duration_ms is not None:
            payload["durationMs"] = self.duration_ms
        return payload


@dataclass(frozen=True)
class ReasoningDeltaEvent:
    turn_id: str
    item_id: str
    delta: str
    seq: int = 0
    ts: str = ""
    type: Literal["reasoning_delta"] = field(default="reasoning_delta", init=False)

    def to_wire(self) -> dict[str, Any]:
        return {
            "seq": self.seq,
            "ts": self.ts,
            "type": self.type,
            "turnId": self.turn_id,
            "itemId": self.item_id,
            "delta": self.delta,
        }


@dataclass(frozen=True)
class ReasoningCompletedEvent:
    turn_id: str
    item_id: str
    text: str | None = None
    seq: int = 0
    ts: str = ""
    type: Literal["reasoning_completed"] = field(default="reasoning_completed", init=False)

    def to_wire(self) -> dict[str, Any]:
        payload: dict[str, Any] = {
            "seq": self.seq,
            "ts": self.ts,
            "type": self.type,
            "turnId": self.turn_id,
            "itemId": self.item_id,
        }
        if self.text is not None:
            payload["text"] = self.text
        return payload


@dataclass(frozen=True)
class StepStartedEvent:
    turn_id: str
    item_id: str
    kind: TerminalStepKind
    title: str
    server: str | None = None
    tool: str | None = None
    input: Any = None
    conflua_summary: ConfluaMcpSummary | None = None
    seq: int = 0
    ts: str = ""
    type: Literal["step_started"] = field(default="step_started", init=False)

    def to_wire(self) -> dict[str, Any]:
        payload: dict[str, Any] = {
            "seq": self.seq,
            "ts": self.ts,
            "type": self.type,
            "turnId": self.turn_id,
            "itemId": self.item_id,
            "kind": self.kind,
            "title": self.title,
        }
        if self.server is not None:
            payload["server"] = self.server
        if self.tool is not None:
            payload["tool"] = self.tool
        if self.input is not None:
            payload["input"] = self.input
        if self.conflua_summary is not None:
            payload["confluaSummary"] = self.conflua_summary.to_wire()
        return payload


@dataclass(frozen=True)
class StepOutputDeltaEvent:
    turn_id: str
    item_id: str
    stream: TerminalStepStream
    delta: str
    truncated: bool | None = None
    seq: int = 0
    ts: str = ""
    type: Literal["step_output_delta"] = field(default="step_output_delta", init=False)

    def to_wire(self) -> dict[str, Any]:
        payload: dict[str, Any] = {
            "seq": self.seq,
            "ts": self.ts,
            "type": self.type,
            "turnId": self.turn_id,
            "itemId": self.item_id,
            "stream": self.stream,
            "delta": self.delta,
        }
        if self.truncated is not None:
            payload["truncated"] = self.truncated
        return payload


@dataclass(frozen=True)
class StepFinishedEvent:
    turn_id: str
    item_id: str
    kind: TerminalStepKind
    status: TerminalStepStatus
    title: str | None = None
    exit_code: int | None = None
    duration_ms: int | None = None
    output: str | None = None
    truncated: bool | None = None
    error: str | None = None
    files: tuple[TerminalFileChange, ...] | None = None
    conflua_summary: ConfluaMcpSummary | None = None
    seq: int = 0
    ts: str = ""
    type: Literal["step_finished"] = field(default="step_finished", init=False)

    def to_wire(self) -> dict[str, Any]:
        payload: dict[str, Any] = {
            "seq": self.seq,
            "ts": self.ts,
            "type": self.type,
            "turnId": self.turn_id,
            "itemId": self.item_id,
            "kind": self.kind,
            "status": self.status,
        }
        if self.title is not None:
            payload["title"] = self.title
        if self.exit_code is not None:
            payload["exitCode"] = self.exit_code
        if self.duration_ms is not None:
            payload["durationMs"] = self.duration_ms
        if self.output is not None:
            payload["output"] = self.output
        if self.truncated is not None:
            payload["truncated"] = self.truncated
        if self.error is not None:
            payload["error"] = self.error
        if self.files is not None:
            payload["files"] = [entry.to_wire() for entry in self.files]
        if self.conflua_summary is not None:
            payload["confluaSummary"] = self.conflua_summary.to_wire()
        return payload


@dataclass(frozen=True)
class PlanUpdatedEvent:
    turn_id: str
    entries: tuple[TerminalPlanEntry, ...]
    seq: int = 0
    ts: str = ""
    type: Literal["plan_updated"] = field(default="plan_updated", init=False)

    def to_wire(self) -> dict[str, Any]:
        return {
            "seq": self.seq,
            "ts": self.ts,
            "type": self.type,
            "turnId": self.turn_id,
            "entries": [entry.to_wire() for entry in self.entries],
        }


@dataclass(frozen=True)
class AssistantDeltaEvent:
    turn_id: str
    item_id: str
    delta: str
    seq: int = 0
    ts: str = ""
    type: Literal["assistant_delta"] = field(default="assistant_delta", init=False)

    def to_wire(self) -> dict[str, Any]:
        return {
            "seq": self.seq,
            "ts": self.ts,
            "type": self.type,
            "turnId": self.turn_id,
            "itemId": self.item_id,
            "delta": self.delta,
        }


@dataclass(frozen=True)
class AssistantCompletedEvent:
    turn_id: str
    item_id: str
    text: str | None = None
    seq: int = 0
    ts: str = ""
    type: Literal["assistant_completed"] = field(default="assistant_completed", init=False)

    def to_wire(self) -> dict[str, Any]:
        payload: dict[str, Any] = {
            "seq": self.seq,
            "ts": self.ts,
            "type": self.type,
            "turnId": self.turn_id,
            "itemId": self.item_id,
        }
        if self.text is not None:
            payload["text"] = self.text
        return payload


@dataclass(frozen=True)
class ErrorEvent:
    message: str
    turn_id: str | None = None
    will_retry: bool | None = None
    seq: int = 0
    ts: str = ""
    type: Literal["error"] = field(default="error", init=False)

    def to_wire(self) -> dict[str, Any]:
        payload: dict[str, Any] = {
            "seq": self.seq,
            "ts": self.ts,
            "type": self.type,
            "message": self.message,
        }
        if self.turn_id is not None:
            payload["turnId"] = self.turn_id
        if self.will_retry is not None:
            payload["willRetry"] = self.will_retry
        return payload


TerminalActivityEvent = (
    TurnStartedEvent
    | TurnFinishedEvent
    | ReasoningDeltaEvent
    | ReasoningCompletedEvent
    | StepStartedEvent
    | StepOutputDeltaEvent
    | StepFinishedEvent
    | PlanUpdatedEvent
    | AssistantDeltaEvent
    | AssistantCompletedEvent
    | ErrorEvent
)
TerminalEvent = TerminalActivityEvent


@dataclass(frozen=True)
class OpenedMemberTerminal:
    session_id: str
    runtime: AgentRuntime
    subscription: TerminalSubscription


@dataclass(frozen=True)
class OpenedMemberActivityStream:
    session_id: str
    runtime: AgentRuntime
    subscription: TerminalEventSubscription
