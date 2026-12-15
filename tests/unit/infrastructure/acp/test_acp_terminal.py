import json
from concurrent.futures import Future
from typing import Any
from unittest.mock import Mock

from conflua.application.dto.terminal import (
    AssistantCompletedEvent,
    AssistantDeltaEvent,
    PlanUpdatedEvent,
    ReasoningCompletedEvent,
    ReasoningDeltaEvent,
    StepFinishedEvent,
    StepOutputDeltaEvent,
    StepStartedEvent,
    TurnFinishedEvent,
    TurnStartedEvent,
)
from conflua.infrastructure.acp.adapter import AcpLaunchConfig, AcpRuntimeAdapter
from conflua.infrastructure.acp.rpc import AcpRpcClient
from conflua.infrastructure.acp.terminal import AcpEventNormalizer
from conflua.infrastructure.antigravity.dialect import AntigravityDialect
from conflua.infrastructure.terminal.hub import SessionTerminalHub


def test_normalizes_acp_events_tool_correlation_diff_and_conflua_mcp() -> None:
    hub = SessionTerminalHub()
    normalizer = AcpEventNormalizer(hub)
    session_id = "agy-session"

    normalizer(
        session_id,
        "prompt_submitted",
        {"prompt": [{"type": "text", "text": "run\nrest"}, {"type": "image"}]},
    )
    normalizer(
        session_id,
        "session_update",
        {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "check"}},
    )
    normalizer(
        session_id,
        "session_update",
        {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "ok"}},
    )
    normalizer(
        session_id,
        "session_update",
        {
            "sessionUpdate": "tool_call",
            "toolCallId": "tc-edit",
            "kind": "edit",
            "title": "Edit src/app.py",
            "rawInput": {"path": "src/app.py"},
        },
    )
    normalizer(
        session_id,
        "session_update",
        {
            "sessionUpdate": "tool_call_update",
            "toolCallId": "tc-edit",
            "status": "in_progress",
            "rawOutput": "applying patch...",
        },
    )
    normalizer(
        session_id,
        "session_update",
        {
            "sessionUpdate": "tool_call_update",
            "toolCallId": "tc-edit",
            "status": "completed",
            "content": [
                {
                    "type": "diff",
                    "path": "src/app.py",
                    "oldText": "value = 1\n",
                    "newText": "value = 2\n",
                }
            ],
        },
    )
    normalizer(
        session_id,
        "session_update",
        {
            "sessionUpdate": "tool_call",
            "toolCallId": "tc-mcp",
            "title": "MCP Tool message_publish",
            "rawInput": {"content": "done with ACP", "mentioned_member_ids": ["p1"]},
        },
    )
    normalizer(
        session_id,
        "session_update",
        {
            "sessionUpdate": "tool_call_update",
            "toolCallId": "tc-mcp",
            "status": "completed",
            "rawOutput": json.dumps(
                {"requestId": "req_acp", "data": {"seq": 15, "recipientIds": ["p1"]}}
            ),
        },
    )
    # Orphan tool_call_update without prior tool_call safely emits step_finished
    normalizer(
        session_id,
        "session_update",
        {
            "sessionUpdate": "tool_call_update",
            "toolCallId": "tc-orphan",
            "title": "Run check",
            "kind": "execute",
            "status": "failed",
            "rawOutput": "permission denied",
        },
    )
    normalizer(
        session_id,
        "session_update",
        {
            "sessionUpdate": "plan",
            "entries": [{"content": "Check", "status": "completed"}],
        },
    )
    normalizer("other", "prompt_finished", {"status": "cancelled"})
    normalizer(session_id, "prompt_finished", {"status": "completed"})

    events = hub.subscribe_events(session_id).initial_events
    assert isinstance(events[0], TurnStartedEvent)
    assert events[0].prompt == "run\nrest"
    assert events[0].has_images is True

    # Switching from thought chunk to message chunk auto-emits reasoning_completed
    assert isinstance(events[1], ReasoningDeltaEvent) and events[1].delta == "check"
    assert isinstance(events[2], ReasoningCompletedEvent) and events[2].item_id == events[1].item_id
    assert isinstance(events[3], AssistantDeltaEvent) and events[3].delta == "ok"
    assert isinstance(events[4], AssistantCompletedEvent) and events[4].item_id == events[3].item_id

    edit_start = next(
        e for e in events if isinstance(e, StepStartedEvent) and e.item_id == "tc-edit"
    )
    edit_delta = next(
        e for e in events if isinstance(e, StepOutputDeltaEvent) and e.item_id == "tc-edit"
    )
    edit_done = next(
        e for e in events if isinstance(e, StepFinishedEvent) and e.item_id == "tc-edit"
    )
    assert edit_start.kind == "file_change"
    assert edit_delta.delta == "applying patch..."
    assert edit_done.status == "completed"
    assert edit_done.files is not None and len(edit_done.files) == 1
    assert edit_done.files[0].path == "src/app.py"
    assert edit_done.files[0].action == "update"
    assert edit_done.files[0].diff is not None
    assert "-value = 1" in edit_done.files[0].diff and "+value = 2" in edit_done.files[0].diff

    mcp_start = next(e for e in events if isinstance(e, StepStartedEvent) and e.item_id == "tc-mcp")
    mcp_done = next(e for e in events if isinstance(e, StepFinishedEvent) and e.item_id == "tc-mcp")
    assert mcp_start.kind == "mcp"
    assert mcp_start.conflua_summary is not None
    assert mcp_start.conflua_summary.action_key == "message_publish"
    assert mcp_done.conflua_summary is not None
    assert mcp_done.conflua_summary.fields["seq"] == 15
    assert mcp_done.conflua_summary.fields["recipientCount"] == 1

    orphan = next(
        e for e in events if isinstance(e, StepFinishedEvent) and e.item_id == "tc-orphan"
    )
    assert orphan.kind == "command"
    assert orphan.status == "failed"
    assert orphan.title == "Run check"
    assert orphan.error == "permission denied"

    plan = next(e for e in events if isinstance(e, PlanUpdatedEvent))
    assert plan.entries[0].text == "Check" and plan.entries[0].status == "completed"

    assert isinstance(events[-1], TurnFinishedEvent) and events[-1].status == "completed"
    assert b"cancelled" not in hub.subscribe(session_id).initial_bytes


def test_adapter_delivers_events_to_existing_worker_and_isolates_callback_errors() -> None:
    rpc = Mock(spec=AcpRpcClient, is_alive=True)
    rpc.call.return_value = {}
    future: Future[dict[str, Any]] = Future()
    rpc.send_request.return_value = (1, future)
    factory = Mock(return_value=rpc)
    adapter = AcpRuntimeAdapter(
        AntigravityDialect(),
        launch_provider=lambda: AcpLaunchConfig(("agy",), ("agy",), 2),
        conflua_url="http://test.local",
        rpc_factory=factory,
    )
    worker = adapter._open_worker("session", "workspace")
    hub = SessionTerminalHub()
    normalizer = AcpEventNormalizer(hub)
    callback = Mock(side_effect=normalizer)
    adapter.set_terminal_event_callback(callback)
    assert worker.submit_prompt([{"type": "text", "text": "prompt"}]) == "acp-1"
    update = {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "answer"}}
    notify = factory.call_args.kwargs["on_notification"]
    notify("session/update", {"sessionId": "other", "update": update})
    notify("session/update", {"sessionId": "session", "update": update})
    future.set_result({"stopReason": "end_turn"})
    assert [event.args[1] for event in callback.call_args_list] == [
        "prompt_submitted",
        "session_update",
        "prompt_finished",
    ]
    events = hub.subscribe_events("session").initial_events
    assert [e.type for e in events] == [
        "turn_started",
        "assistant_delta",
        "assistant_completed",
        "turn_finished",
    ]
    snapshot = hub.subscribe("session").initial_bytes
    assert snapshot.index(b"prompt") < snapshot.index(b"answer") < snapshot.index(b"completed")

    adapter.set_terminal_event_callback(Mock(side_effect=RuntimeError("formatter failed")))
    notify("session/update", {"update": {"sessionUpdate": "session_info_update", "title": "New"}})
    assert worker.snapshot().name == "New"
