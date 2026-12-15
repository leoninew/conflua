import json

from conflua.application.dto.terminal import (
    AssistantCompletedEvent,
    AssistantDeltaEvent,
    ReasoningCompletedEvent,
    ReasoningDeltaEvent,
    StepFinishedEvent,
    StepStartedEvent,
    TurnFinishedEvent,
    TurnStartedEvent,
)
from conflua.infrastructure.claude.terminal import ClaudeEventNormalizer
from conflua.infrastructure.terminal.hub import SessionTerminalHub


def test_claude_normalizes_streaming_tools_results_diffs_and_conflua_mcp() -> None:
    hub = SessionTerminalHub()
    normalizer = ClaudeEventNormalizer(hub)
    sid = "claude-s1"

    normalizer(
        sid,
        "prompt_submitted",
        {"prompt": [{"type": "text", "text": "fix tests"}, {"type": "image"}]},
    )
    normalizer(
        sid,
        "stream_event",
        {
            "event": {
                "type": "content_block_start",
                "index": 0,
                "content_block": {"type": "thinking"},
            }
        },
    )
    normalizer(
        sid,
        "stream_event",
        {
            "event": {
                "type": "content_block_delta",
                "index": 0,
                "delta": {"type": "thinking_delta", "thinking": "checking files"},
            }
        },
    )
    normalizer(sid, "stream_event", {"event": {"type": "content_block_stop", "index": 0}})

    normalizer(
        sid,
        "stream_event",
        {"event": {"type": "content_block_start", "index": 1, "content_block": {"type": "text"}}},
    )
    normalizer(
        sid,
        "stream_event",
        {
            "event": {
                "type": "content_block_delta",
                "index": 1,
                "delta": {"type": "text_delta", "text": "Running checks"},
            }
        },
    )
    normalizer(sid, "stream_event", {"event": {"type": "content_block_stop", "index": 1}})

    # Assistant frame with duplicate streamed text + multiple categorized tool_use blocks
    assistant_frame = {
        "message": {
            "content": [
                {"type": "text", "text": "Running checks"},
                {
                    "type": "tool_use",
                    "id": "tu-bash",
                    "name": "Bash",
                    "input": {"command": "pytest -q"},
                },
                {
                    "type": "tool_use",
                    "id": "tu-edit",
                    "name": "Edit",
                    "input": {
                        "file_path": "src/demo.py",
                        "old_string": "x = 1",
                        "new_string": "x = 2",
                    },
                },
                {
                    "type": "tool_use",
                    "id": "tu-web",
                    "name": "WebSearch",
                    "input": {"query": "fastapi websocket"},
                },
                {
                    "type": "tool_use",
                    "id": "tu-mcp",
                    "name": "mcp__conflua__message_publish",
                    "input": {"content": "all green", "mentioned_member_ids": ["m1"]},
                },
                {
                    "type": "tool_use",
                    "id": "tu-read",
                    "name": "Read",
                    "input": {"file_path": "README.md"},
                },
            ]
        }
    }
    normalizer(sid, "assistant", assistant_frame)
    # Re-sending identical tool_use IDs is deduplicated
    normalizer(
        sid, "assistant", {"message": {"content": assistant_frame["message"]["content"][1:]}}
    )

    # Tool results arriving in user frame (success, diff, Conflua MCP JSON, and error)
    normalizer(
        sid,
        "user",
        {
            "message": {
                "content": [
                    {
                        "type": "tool_result",
                        "tool_use_id": "tu-bash",
                        "content": "exit status 1: assertion failed",
                        "is_error": True,
                    },
                    {
                        "type": "tool_result",
                        "tool_use_id": "tu-edit",
                        "content": "Updated src/demo.py",
                        "is_error": False,
                    },
                    {
                        "type": "tool_result",
                        "tool_use_id": "tu-mcp",
                        "content": [
                            {
                                "type": "text",
                                "text": json.dumps(
                                    {
                                        "requestId": "req_c1",
                                        "data": {"seq": 22, "recipientIds": ["m1"]},
                                    }
                                ),
                            }
                        ],
                        "is_error": False,
                    },
                ]
            }
        },
    )
    normalizer(
        sid,
        "result",
        {"is_error": False, "subtype": "success", "duration_ms": 1450},
    )

    events = hub.subscribe_events(sid).initial_events
    assert isinstance(events[0], TurnStartedEvent)
    assert events[0].prompt == "fix tests"
    assert events[0].has_images is True

    # Reasoning delta + stop
    assert isinstance(events[1], ReasoningDeltaEvent) and events[1].delta == "checking files"
    assert isinstance(events[2], ReasoningCompletedEvent) and events[2].item_id == events[1].item_id

    # Assistant delta + stop, with NO duplicate AssistantCompletedEvent(text="Running checks")
    assert isinstance(events[3], AssistantDeltaEvent) and events[3].delta == "Running checks"
    assert isinstance(events[4], AssistantCompletedEvent) and events[4].text is None
    assert not any(
        isinstance(e, AssistantCompletedEvent) and e.text == "Running checks" for e in events
    )

    started_by_id = {e.item_id: e for e in events if isinstance(e, StepStartedEvent)}
    assert set(started_by_id) == {"tu-bash", "tu-edit", "tu-web", "tu-mcp", "tu-read"}
    assert started_by_id["tu-bash"].kind == "command"
    assert started_by_id["tu-bash"].title == "pytest -q"
    assert started_by_id["tu-edit"].kind == "file_change"
    assert started_by_id["tu-web"].kind == "web_search"
    assert started_by_id["tu-mcp"].kind == "mcp"
    assert started_by_id["tu-mcp"].server == "conflua"
    assert started_by_id["tu-mcp"].tool == "message_publish"
    assert started_by_id["tu-mcp"].conflua_summary is not None
    assert started_by_id["tu-read"].kind == "tool"
    assert started_by_id["tu-read"].title == "Read README.md"

    finished_by_id = {e.item_id: e for e in events if isinstance(e, StepFinishedEvent)}
    assert finished_by_id["tu-bash"].status == "failed"
    assert finished_by_id["tu-bash"].error == "exit status 1: assertion failed"

    assert finished_by_id["tu-edit"].status == "completed"
    assert finished_by_id["tu-edit"].files is not None
    assert finished_by_id["tu-edit"].files[0].path == "src/demo.py"
    assert finished_by_id["tu-edit"].files[0].diff is not None
    assert "-x = 1" in finished_by_id["tu-edit"].files[0].diff
    assert "+x = 2" in finished_by_id["tu-edit"].files[0].diff

    assert finished_by_id["tu-mcp"].status == "completed"
    assert finished_by_id["tu-mcp"].conflua_summary is not None
    assert finished_by_id["tu-mcp"].conflua_summary.fields["seq"] == 22
    assert finished_by_id["tu-mcp"].conflua_summary.fields["recipientCount"] == 1

    assert isinstance(events[-1], TurnFinishedEvent)
    assert events[-1].status == "completed"
    assert events[-1].duration_ms == 1450


def test_claude_non_streamed_assistant_text_and_cancelled_result() -> None:
    hub = SessionTerminalHub()
    normalizer = ClaudeEventNormalizer(hub)
    normalizer("s2", "prompt_submitted", {"prompt": [{"type": "text", "text": "hi"}]})
    normalizer(
        "s2",
        "assistant",
        {"message": {"content": [{"type": "text", "text": "plain answer"}]}},
    )
    normalizer("s2", "result", {"is_error": False, "terminal_reason": "aborted_streaming"})

    events = hub.subscribe_events("s2").initial_events
    assert any(isinstance(e, AssistantCompletedEvent) and e.text == "plain answer" for e in events)
    assert isinstance(events[-1], TurnFinishedEvent) and events[-1].status == "cancelled"
