from concurrent.futures import Future
from typing import Any
from unittest.mock import Mock

from conflua.infrastructure.acp.adapter import AcpLaunchConfig, AcpRuntimeAdapter
from conflua.infrastructure.acp.rpc import AcpRpcClient
from conflua.infrastructure.acp.terminal import MAX_TOOL_OUTPUT_BYTES, AcpAnsiFormatter
from conflua.infrastructure.antigravity.dialect import AntigravityDialect
from conflua.infrastructure.terminal import ansi
from conflua.infrastructure.terminal.hub import SessionTerminalHub


def test_formats_acp_events_and_isolates_session_output() -> None:
    hub = SessionTerminalHub()
    formatter = AcpAnsiFormatter(hub)
    session_id = "agy-session"
    first = hub.subscribe(session_id)
    formatter(session_id, "prompt_submitted", {"prompt": [{"type": "text", "text": "run\nrest"}]})
    frame = first.get(timeout=0)
    assert frame is not None and b"run" in frame and b"rest" not in frame

    def update(kind: str, **fields: Any) -> bytes:
        formatter(session_id, "session_update", {"sessionUpdate": kind, **fields})
        frame = first.get(timeout=0)
        assert frame is not None
        return frame

    assert ansi.THOUGHT + b"check" in update(
        "agent_thought_chunk", content={"type": "text", "text": "check"}
    )
    assert update("agent_message_chunk", content={"type": "text", "text": "ok"}) == b"\r\nok"
    assert ansi.YELLOW in update("tool_call", title="Read")
    result = update(
        "tool_call_update",
        status="completed",
        content=[{"type": "content", "content": {"type": "text", "text": "a" * 6000}}],
    )
    assert (
        result
        == ansi.line("✓", ansi.GREEN) + b"a" * MAX_TOOL_OUTPUT_BYTES + ansi.TRUNCATED + ansi.NEWLINE
    )
    assert ansi.RED in update("tool_call_update", status="failed", rawOutput="permission denied")
    assert "✓ Check".encode() in update(
        "plan", entries=[{"content": "Check", "status": "completed"}]
    )
    formatter("other", "prompt_finished", {"status": "cancelled"})
    formatter(session_id, "prompt_finished", {"status": "completed"})
    assert first.get(timeout=0) == ansi.line("completed", ansi.DIM)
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
    formatter = AcpAnsiFormatter(hub)
    callback = Mock(side_effect=formatter)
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
    snapshot = hub.subscribe("session").initial_bytes
    assert snapshot.index(b"prompt") < snapshot.index(b"answer") < snapshot.index(b"completed")

    adapter.set_terminal_event_callback(Mock(side_effect=RuntimeError("formatter failed")))
    notify("session/update", {"update": {"sessionUpdate": "session_info_update", "title": "New"}})
    assert worker.snapshot().name == "New"
