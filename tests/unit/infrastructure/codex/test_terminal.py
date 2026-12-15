import json
from typing import Any
from unittest.mock import Mock, call

import pytest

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
    TurnFinishedEvent,
    TurnStartedEvent,
)
from conflua.infrastructure.codex.driver import CodexDriver
from conflua.infrastructure.codex.rpc import PersistentProxyRpc
from conflua.infrastructure.codex.terminal import (
    MAX_ITEM_OUTPUT_BYTES,
    CodexEventNormalizer,
    CodexTerminalBridge,
)
from conflua.infrastructure.terminal import ansi
from conflua.infrastructure.terminal.hub import SessionTerminalHub


def test_normalizes_codex_turn_items_conflua_mcp_and_avoids_duplicate_text() -> None:
    normalizer = CodexEventNormalizer()

    def notify(method: str, **params: Any) -> list[Any]:
        return normalizer.normalize_notification(method, {"threadId": "thread", **params})

    started = notify("turn/started", turn={"id": "turn-1"})
    assert started == [TurnStartedEvent(turn_id="turn-1")]

    user_msg = notify(
        "item/started",
        item={
            "type": "userMessage",
            "content": [{"type": "text", "text": "hello"}, {"type": "input_image"}],
        },
    )
    assert user_msg == [TurnStartedEvent(turn_id="turn-1", prompt="hello", has_images=True)]

    assert notify("item/started", item={"type": "reasoning", "id": "r1"}) == []
    assert notify("item/reasoning/summaryTextDelta", itemId="r1", delta="inspect") == [
        ReasoningDeltaEvent(turn_id="turn-1", item_id="r1", delta="inspect")
    ]
    assert notify(
        "item/completed",
        item={"type": "reasoning", "id": "r1", "summary": ["inspect"]},
    ) == [ReasoningCompletedEvent(turn_id="turn-1", item_id="r1", text=None)]

    cmd_start = notify(
        "item/started",
        item={"type": "commandExecution", "id": "cmd", "command": "pytest -q", "cwd": "/repo"},
    )
    assert cmd_start == [
        StepStartedEvent(
            turn_id="turn-1",
            item_id="cmd",
            kind="command",
            title="pytest -q",
            input={"command": "pytest -q", "cwd": "/repo"},
        )
    ]
    assert notify("item/commandExecution/outputDelta", itemId="cmd", delta="1 failed\n") == [
        StepOutputDeltaEvent(turn_id="turn-1", item_id="cmd", stream="output", delta="1 failed\n")
    ]
    cmd_done = notify(
        "item/completed",
        item={
            "type": "commandExecution",
            "id": "cmd",
            "command": "pytest -q",
            "exitCode": 1,
            "durationMs": 35,
            "aggregatedOutput": "1 failed\n",
        },
    )
    assert cmd_done == [
        StepFinishedEvent(
            turn_id="turn-1",
            item_id="cmd",
            kind="command",
            status="failed",
            title="pytest -q",
            exit_code=1,
            duration_ms=35,
            output=None,
        )
    ]

    assert notify("item/started", item={"type": "fileChange", "id": "fc1"}) == [
        StepStartedEvent(turn_id="turn-1", item_id="fc1", kind="file_change", title="file change")
    ]
    fc_done = notify(
        "item/completed",
        item={
            "type": "fileChange",
            "id": "fc1",
            "status": "completed",
            "changes": [{"kind": {"type": "update"}, "path": "src.py", "diff": "+new\n-old"}],
        },
    )
    assert len(fc_done) == 1
    assert isinstance(fc_done[0], StepFinishedEvent)
    assert fc_done[0].files is not None
    assert fc_done[0].files[0].path == "src.py"
    assert fc_done[0].files[0].action == "update"
    assert fc_done[0].files[0].diff == "+new\n-old"

    mcp_start = notify(
        "item/started",
        item={
            "type": "mcpToolCall",
            "id": "mcp1",
            "server": "conflua",
            "tool": "message_publish",
            "arguments": {"content": "shipped!", "mentioned_member_ids": ["u1"]},
        },
    )
    assert len(mcp_start) == 1
    assert isinstance(mcp_start[0], StepStartedEvent)
    assert mcp_start[0].conflua_summary is not None
    assert mcp_start[0].conflua_summary.action_key == "message_publish"
    assert mcp_start[0].conflua_summary.fields["preview"] == "shipped!"

    assert notify("item/mcpToolCall/progress", itemId="mcp1", message="working") == [
        StepOutputDeltaEvent(turn_id="turn-1", item_id="mcp1", stream="progress", delta="working")
    ]
    mcp_done = notify(
        "item/completed",
        item={
            "type": "mcpToolCall",
            "id": "mcp1",
            "status": "completed",
            "result": {
                "content": [
                    {
                        "type": "text",
                        "text": json.dumps(
                            {
                                "requestId": "req_1",
                                "data": {"seq": 9, "recipientIds": ["u1", "u2"]},
                            }
                        ),
                    }
                ]
            },
        },
    )
    assert len(mcp_done) == 1
    assert isinstance(mcp_done[0], StepFinishedEvent)
    assert mcp_done[0].conflua_summary is not None
    assert mcp_done[0].conflua_summary.fields["seq"] == 9
    assert mcp_done[0].conflua_summary.fields["recipientCount"] == 2

    plan_ev = notify(
        "turn/plan/updated",
        plan=[{"status": "completed", "step": "Done"}, {"status": "in_progress", "step": "Next"}],
    )
    assert len(plan_ev) == 1 and isinstance(plan_ev[0], PlanUpdatedEvent)
    assert [(e.text, e.status) for e in plan_ev[0].entries] == [
        ("Done", "completed"),
        ("Next", "in_progress"),
    ]

    assert notify("item/agentMessage/delta", itemId="answer", delta="yes") == [
        AssistantDeltaEvent(turn_id="turn-1", item_id="answer", delta="yes")
    ]
    assert notify(
        "item/completed", item={"type": "agentMessage", "id": "answer", "text": "yes"}
    ) == [AssistantCompletedEvent(turn_id="turn-1", item_id="answer", text=None)]
    assert notify(
        "item/completed", item={"type": "agentMessage", "id": "other", "text": "fallback"}
    ) == [AssistantCompletedEvent(turn_id="turn-1", item_id="other", text="fallback")]

    assert notify("error", error={"message": "retryable"}, willRetry=True) == [
        ErrorEvent(message="retryable", turn_id="turn-1", will_retry=True)
    ]
    assert notify(
        "turn/completed",
        turn={"id": "turn-1", "status": "failed", "error": {"message": "failed to build"}},
    ) == [TurnFinishedEvent(turn_id="turn-1", status="failed", error="failed to build")]


def test_cumulative_output_limit_keeps_utf8_and_strips_controls() -> None:
    normalizer = CodexEventNormalizer()
    first = normalizer.normalize_notification(
        "item/fileChange/outputDelta",
        {"threadId": "thread", "itemId": "file", "delta": "a" * (MAX_ITEM_OUTPUT_BYTES - 3)},
    )
    second = normalizer.normalize_notification(
        "item/fileChange/outputDelta",
        {"threadId": "thread", "itemId": "file", "delta": "界界"},
    )
    assert len(first) == 1 and isinstance(first[0], StepOutputDeltaEvent)
    assert len(second) == 1 and isinstance(second[0], StepOutputDeltaEvent)
    assert second[0].delta == "界"
    assert second[0].truncated is True
    assert len((first[0].delta + second[0].delta).encode("utf-8")) == MAX_ITEM_OUTPUT_BYTES
    assert (
        normalizer.normalize_notification(
            "item/fileChange/outputDelta",
            {"threadId": "thread", "itemId": "file", "delta": "discarded"},
        )
        == []
    )
    assert ansi.render("a\x1b]52;c;unsafe\x07b\x1b[2J\nc\r\nd") == b"ab\r\nc\r\nd"


def test_bridge_backfills_structured_history_and_prefers_live_output(
    caplog: pytest.LogCaptureFixture,
) -> None:
    hub = SessionTerminalHub()
    driver = Mock(spec=CodexDriver)
    bridge = CodexTerminalBridge(driver, hub)
    older = {
        "id": "turn-old",
        "status": "completed",
        "items": [
            {"type": "userMessage", "content": [{"type": "text", "text": "older prompt"}]},
            {
                "type": "commandExecution",
                "id": "c1",
                "command": "echo hi",
                "exitCode": 0,
                "durationMs": 12,
                "aggregatedOutput": "hi",
            },
        ],
    }
    newer = {
        "id": "turn-new",
        "status": "completed",
        "items": [
            {
                "type": "mcpToolCall",
                "id": "m1",
                "server": "conflua",
                "tool": "task_update",
                "arguments": {"task_seq": 3, "status": "done"},
                "status": "completed",
                "result": {
                    "content": [
                        {
                            "type": "text",
                            "text": json.dumps(
                                {"requestId": "req_t", "data": {"seq": 3, "status": "done"}}
                            ),
                        }
                    ]
                },
            },
            {"type": "agentMessage", "id": "a2", "text": "newer reply"},
        ],
    }
    driver.ensure_stream_ready.return_value = [older, newer]
    bridge.prepare("history")

    events = hub.subscribe_events("history").initial_events
    assert any(isinstance(e, TurnStartedEvent) and e.prompt == "older prompt" for e in events)
    assert any(
        isinstance(e, StepFinishedEvent)
        and e.conflua_summary is not None
        and e.conflua_summary.action_key == "task_update"
        for e in events
    )
    assert any(isinstance(e, AssistantCompletedEvent) and e.text == "newer reply" for e in events)

    ansi_snapshot = hub.subscribe("history").initial_bytes
    assert ansi_snapshot.index(b"older prompt") < ansi_snapshot.index(b"newer reply")

    bridge.prepare("history")
    assert driver.ensure_stream_ready.call_args_list == [
        call("history", backfill_turns=3),
        call("history", backfill_turns=0),
    ]

    def with_live(session_id: str, *, backfill_turns: int) -> list[dict[str, Any]]:
        assert backfill_turns == 3
        bridge("item/agentMessage/delta", {"threadId": session_id, "itemId": "a", "delta": "live"})
        return [older, newer]

    driver.ensure_stream_ready.side_effect = with_live
    bridge.prepare("race")
    race_events = hub.subscribe_events("race").initial_events
    assert len(race_events) == 1
    assert isinstance(race_events[0], AssistantDeltaEvent) and race_events[0].delta == "live"
    assert hub.subscribe("race").initial_bytes == b"live"

    driver.ensure_stream_ready.side_effect = RuntimeError("RPC failed")
    bridge.prepare("failure")
    assert hub.subscribe_events("failure").initial_events == ()
    assert "Codex terminal preparation failed" in caplog.text


def test_driver_uses_existing_proxy_and_fetches_history_in_forward_order() -> None:
    rpc = Mock(spec=PersistentProxyRpc, is_alive=True)
    factory = Mock(return_value=rpc)
    driver = CodexDriver(["codex"], 1, persistent=True, persistent_rpc_factory=factory)
    assert driver.ensure_stream_ready("thread") == []
    factory.assert_not_called()

    callback = Mock()
    driver.set_notification_callback(callback)
    driver._ensure_persistent(driver._active_config())
    rpc.set_notification_callback.assert_called_once_with(callback)
    metadata = {"thread": {"id": "thread", "modelProvider": "test", "status": {"type": "idle"}}}
    rpc.call.side_effect = [metadata, metadata, {"data": [{"id": "last"}, {"id": "first"}]}]
    assert driver.ensure_stream_ready("thread") == [{"id": "first"}, {"id": "last"}]
    assert rpc.call.call_args_list == [
        call("thread/read", {"threadId": "thread", "includeTurns": False}),
        call("thread/resume", {"threadId": "thread", "excludeTurns": True}),
        call(
            "thread/turns/list",
            {"threadId": "thread", "limit": 3, "sortDirection": "desc", "itemsView": "full"},
        ),
    ]
    rpc.call.reset_mock()
    assert driver.ensure_stream_ready("thread", backfill_turns=0) == []
    rpc.call.assert_not_called()

    offline = {
        "thread": {"id": "offline", "modelProvider": "test", "status": {"type": "notLoaded"}}
    }
    rpc.call.side_effect = [offline, {"data": []}]
    assert driver.ensure_stream_ready("offline") == []
    assert [request.args[0] for request in rpc.call.call_args_list] == [
        "thread/read",
        "thread/turns/list",
    ]


def test_proxy_keeps_activity_handling_when_notification_callback_raises() -> None:
    activity = Mock()
    notify = Mock(side_effect=RuntimeError("formatter failed"))
    client = PersistentProxyRpc(["codex"], 1, on_activity_change=activity, on_notification=notify)
    params = {"threadId": "thread"}
    client._handle_incoming_message({"method": "thread/status/changed", "params": params})
    activity.assert_called_once_with("thread")
    notify.assert_called_once_with("thread/status/changed", params)
    client._handle_incoming_message({"method": "with/id", "id": 2, "params": params})
    client._handle_incoming_message({"method": "with/invalid/params", "params": []})
    assert notify.call_count == 1
