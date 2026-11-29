from typing import Any
from unittest.mock import Mock, call

import pytest

from conflua.infrastructure.codex.driver import CodexDriver
from conflua.infrastructure.codex.rpc import PersistentProxyRpc
from conflua.infrastructure.codex.terminal import (
    MAX_ITEM_OUTPUT_BYTES,
    CodexAnsiFormatter,
    CodexTerminalBridge,
)
from conflua.infrastructure.terminal import ansi
from conflua.infrastructure.terminal.hub import SessionTerminalHub


def test_formats_turn_and_interleaved_items_without_duplicate_final_text() -> None:
    formatter = CodexAnsiFormatter()

    def frame(method: str, **params: Any) -> bytes:
        return formatter.format_notification(method, {"threadId": "thread", **params})

    assert ansi.DIM in frame("turn/started")
    assert b"hello" in frame(
        "item/started", item={"type": "userMessage", "content": [{"type": "text", "text": "hello"}]}
    )
    assert b"Thinking:" in frame("item/started", item={"type": "reasoning"})
    assert ansi.THOUGHT + b"inspect" in frame(
        "item/reasoning/summaryTextDelta", itemId="thought", delta="inspect"
    )
    assert b"\r\n" + ansi.YELLOW + b"$ build" in frame(
        "item/started", item={"type": "commandExecution", "command": "build"}
    )
    assert frame("item/commandExecution/outputDelta", itemId="cmd", delta="done\n") == b"done\r\n"
    assert "✗ exit 1 (35 ms)".encode() in frame(
        "item/completed",
        item={"type": "commandExecution", "id": "cmd", "exitCode": 1, "durationMs": 35},
    )
    assert b"file change" in frame("item/started", item={"type": "fileChange"})
    assert b"update src.py" in frame(
        "item/completed",
        item={"type": "fileChange", "changes": [{"kind": {"type": "update"}, "path": "src.py"}]},
    )
    assert b"mcp search.lookup" in frame(
        "item/started", item={"type": "mcpToolCall", "server": "search", "tool": "lookup"}
    )
    assert ansi.DIM + b"working" in frame("item/mcpToolCall/progress", message="working")
    assert ansi.RED in frame("item/completed", item={"type": "mcpToolCall", "status": "failed"})
    assert "✓ Done".encode() in frame(
        "turn/plan/updated", plan=[{"status": "completed", "step": "Done"}]
    )
    assert frame("item/plan/delta", itemId="plan", delta="more") == b"more"
    assert frame("item/agentMessage/delta", itemId="answer", delta="yes") == b"\r\nyes"
    assert (
        frame("item/completed", item={"type": "agentMessage", "id": "answer", "text": "yes"})
        == ansi.NEWLINE
    )
    assert (
        frame("item/completed", item={"type": "agentMessage", "id": "other", "text": "fallback"})
        == b"fallback\r\n"
    )
    assert b"retrying" in frame("error", error={"message": "retryable"}, willRetry=True)
    assert b"failed to build" in frame(
        "turn/completed", turn={"status": "failed", "error": {"message": "failed to build"}}
    )


def test_cumulative_output_limit_keeps_utf8_and_ignores_terminal_controls() -> None:
    formatter = CodexAnsiFormatter()
    first = formatter.format_notification(
        "item/fileChange/outputDelta",
        {"threadId": "thread", "itemId": "file", "delta": "a" * (MAX_ITEM_OUTPUT_BYTES - 3)},
    )
    second = formatter.format_notification(
        "item/fileChange/outputDelta",
        {"threadId": "thread", "itemId": "file", "delta": "界界"},
    )
    assert len(first + second.removesuffix(ansi.TRUNCATED)) == MAX_ITEM_OUTPUT_BYTES
    assert second == "界".encode() + ansi.TRUNCATED
    assert (
        formatter.format_notification(
            "item/fileChange/outputDelta",
            {"threadId": "thread", "itemId": "file", "delta": "discarded"},
        )
        == b""
    )
    assert ansi.render("a\x1b]52;c;unsafe\x07b\x1b[2J\nc\r\nd") == b"ab\r\nc\r\nd"


def test_bridge_backfills_only_empty_and_prefers_live_output(
    caplog: pytest.LogCaptureFixture,
) -> None:
    hub = SessionTerminalHub()
    driver = Mock(spec=CodexDriver)
    bridge = CodexTerminalBridge(driver, hub)
    older = {"items": [{"type": "userMessage", "content": [{"type": "text", "text": "older"}]}]}
    newer = {"items": [{"type": "agentMessage", "text": "newer"}]}
    driver.ensure_stream_ready.return_value = [older, newer]
    bridge.prepare("history")
    snapshot = hub.subscribe("history").initial_bytes
    assert snapshot.index(b"older") < snapshot.index(b"newer")
    bridge.prepare("history")
    assert driver.ensure_stream_ready.call_args_list == [
        call("history", backfill_turns=3),
        call("history", backfill_turns=0),
    ]

    def with_live(session_id: str, *, backfill_turns: int) -> list[dict[str, Any]]:
        assert backfill_turns == 3
        bridge("item/agentMessage/delta", {"threadId": session_id, "delta": "live"})
        return [older, newer]

    driver.ensure_stream_ready.side_effect = with_live
    bridge.prepare("race")
    assert hub.subscribe("race").initial_bytes == b"live"
    driver.ensure_stream_ready.side_effect = RuntimeError("RPC failed")
    bridge.prepare("failure")
    assert hub.subscribe("failure").initial_bytes == b""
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
