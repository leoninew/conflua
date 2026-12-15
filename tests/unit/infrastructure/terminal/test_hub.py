import json

from conflua.application.dto.terminal import (
    AssistantCompletedEvent,
    AssistantDeltaEvent,
    ConfluaMcpSummary,
    ErrorEvent,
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
from conflua.infrastructure.terminal.ansi import (
    MAX_EVENT_PROMPT_BYTES,
    MAX_PLAN_ENTRIES,
    MAX_STEP_DIFF_BYTES,
    MAX_STEP_FILES,
    MAX_STEP_INPUT_BYTES,
    MAX_STEP_OUTPUT_BYTES,
    render_event_to_ansi,
    render_events_to_ansi,
    sanitize_event,
)
from conflua.infrastructure.terminal.hub import (
    MAX_SESSION_BYTES,
    MAX_SESSIONS,
    SUBSCRIBER_QUEUE_SIZE,
    SessionTerminalHub,
)
from conflua.interfaces.http.terminal.routes import build_snapshot_frames, resolve_stream_format


def test_buffer_limit_and_seed_priority() -> None:
    hub = SessionTerminalHub()
    subscriber = hub.subscribe("seeded")
    assert subscriber.initial_bytes == b""
    assert not hub.has_buffer("seeded")
    assert hub.seed_if_empty("seeded", b"history")
    assert subscriber.get(timeout=0) == b"history"
    assert not hub.seed_if_empty("seeded", b"duplicate")
    hub.append("seeded", b"live")
    assert hub.subscribe("seeded").initial_bytes == b"historylive"

    chunk = b"z" * (MAX_SESSION_BYTES // 2)
    hub.append("live", b"old")
    hub.append("live", chunk)
    hub.append("live", chunk)
    assert hub.subscribe("live").initial_bytes == chunk + chunk
    assert not hub.seed_if_empty("live", b"late history")
    hub.append("live", b"discard this prefix" + b"n" * MAX_SESSION_BYTES)
    assert hub.subscribe("live").initial_bytes == b"n" * MAX_SESSION_BYTES


def test_lru_keeps_active_and_recently_accessed_buffers() -> None:
    hub = SessionTerminalHub()
    hub.append("active", b"pinned")
    subscriber = hub.subscribe("active")
    for index in range(MAX_SESSIONS - 1):
        hub.append(str(index), b"old")
    assert hub.has_buffer("0")
    hub.append("new", b"new")
    assert hub.has_buffer("active")
    assert hub.has_buffer("0")
    assert not hub.has_buffer("1")
    assert hub.has_buffer("new")
    subscriber.close()


def test_slow_subscriber_keeps_newest_frames_and_full_queue_can_close() -> None:
    hub = SessionTerminalHub()
    slow = hub.subscribe("session")
    fast = hub.subscribe("session")
    for index in range(SUBSCRIBER_QUEUE_SIZE + 10):
        frame = str(index).encode()
        hub.append("session", frame)
        assert fast.get(timeout=0) == frame

    for index in range(10, SUBSCRIBER_QUEUE_SIZE + 10):
        assert slow.get(timeout=0) == str(index).encode()

    for index in range(SUBSCRIBER_QUEUE_SIZE):
        hub.append("session", str(index).encode())
    slow.close()
    slow.close()
    assert slow.get(timeout=0) is None
    hub.close_all()
    assert fast.get(timeout=0) is None
    assert fast.get(timeout=0) is None


def test_structured_events_wire_contract_and_ansi_rendering() -> None:
    summary = ConfluaMcpSummary(
        tool="message_publish",
        category="message",
        action_key="message_publish",
        fields={"seq": 5, "recipientCount": 1, "preview": "hello"},
    )
    events: list[TerminalActivityEvent] = [
        TurnStartedEvent(turn_id="t1", prompt="run checks", has_images=False),
        ReasoningDeltaEvent(turn_id="t1", item_id="r1", delta="thinking..."),
        ReasoningCompletedEvent(turn_id="t1", item_id="r1", text="thought done"),
        StepStartedEvent(
            turn_id="t1",
            item_id="s1",
            kind="command",
            title="pytest -q",
            input={"cmd": "pytest -q"},
        ),
        StepOutputDeltaEvent(turn_id="t1", item_id="s1", stream="output", delta="1 passed\n"),
        StepFinishedEvent(
            turn_id="t1",
            item_id="s1",
            kind="command",
            status="completed",
            exit_code=0,
            duration_ms=42,
            output="1 passed",
            files=(TerminalFileChange(path="src/a.py", action="update", diff="+line"),),
        ),
        StepStartedEvent(
            turn_id="t1",
            item_id="s2",
            kind="mcp",
            title="conflua.message_publish",
            server="conflua",
            tool="message_publish",
            conflua_summary=summary,
        ),
        StepFinishedEvent(
            turn_id="t1",
            item_id="s2",
            kind="mcp",
            status="completed",
            conflua_summary=summary,
        ),
        PlanUpdatedEvent(
            turn_id="t1",
            entries=(
                TerminalPlanEntry(text="Implement core", status="completed"),
                TerminalPlanEntry(text="Verify tests", status="in_progress"),
            ),
        ),
        AssistantDeltaEvent(turn_id="t1", item_id="a1", delta="All "),
        AssistantCompletedEvent(turn_id="t1", item_id="a1", text="All done"),
        ErrorEvent(turn_id="t1", message="transient", will_retry=True),
        TurnFinishedEvent(turn_id="t1", status="completed", duration_ms=120),
    ]

    hub = SessionTerminalHub()
    stamped = hub.append_events("sess-1", events)
    assert [event.seq for event in stamped] == list(range(1, len(events) + 1))
    assert all(event.ts.endswith("Z") for event in stamped)

    wires = [event.to_wire() for event in stamped]
    assert wires[0]["type"] == "turn_started"
    assert wires[0]["turnId"] == "t1"
    assert wires[0]["hasImages"] is False
    assert wires[5]["exitCode"] == 0
    assert wires[5]["durationMs"] == 42
    assert wires[5]["files"] == [{"path": "src/a.py", "action": "update", "diff": "+line"}]
    assert wires[6]["confluaSummary"] == {
        "tool": "message_publish",
        "category": "message",
        "actionKey": "message_publish",
        "fields": {"seq": 5, "recipientCount": 1, "preview": "hello"},
    }
    assert wires[8]["entries"] == [
        {"text": "Implement core", "status": "completed"},
        {"text": "Verify tests", "status": "in_progress"},
    ]
    assert wires[11]["willRetry"] is True
    assert wires[12]["durationMs"] == 120

    ansi_snapshot = hub.subscribe("sess-1").initial_bytes
    assert ansi_snapshot == render_events_to_ansi(stamped)
    assert b"$ pytest -q" in ansi_snapshot
    assert b"All done" in ansi_snapshot
    assert b"Plan:" in ansi_snapshot
    assert b"(retrying)" in ansi_snapshot
    assert b"conflua.message_publish" in render_event_to_ansi(stamped[6])


def test_structured_hub_ring_eviction_seed_priority_and_backpressure() -> None:
    hub = SessionTerminalHub(max_session_bytes=400, max_sessions=2, subscriber_queue_size=4)

    event_sub = hub.subscribe_events("s1")
    ansi_sub = hub.subscribe("s1")
    assert event_sub.initial_events == ()
    assert ansi_sub.initial_bytes == b""

    assert hub.seed_events_if_empty(
        "s1",
        [
            TurnStartedEvent(turn_id="t0", prompt="seed"),
            AssistantCompletedEvent(turn_id="t0", item_id="a0", text="seeded reply"),
        ],
    )
    seeded_one = event_sub.get(timeout=0)
    seeded_two = event_sub.get(timeout=0)
    assert seeded_one is not None and seeded_one.seq == 1
    assert seeded_two is not None and seeded_two.seq == 2
    assert b"seeded reply" in (ansi_sub.get(timeout=0) or b"") + (ansi_sub.get(timeout=0) or b"")

    assert not hub.seed_events_if_empty("s1", [TurnStartedEvent(turn_id="dup")])

    for idx in range(6):
        hub.append_event(
            "s1",
            AssistantDeltaEvent(turn_id="t1", item_id="a1", delta=f"chunk-{idx}-" + ("x" * 60)),
        )

    # Ring buffer enforces max_session_bytes by evicting oldest events
    snapshot = hub.subscribe_events("s1").initial_events
    assert len(snapshot) < 8
    total_bytes = sum(
        len(json.dumps(ev.to_wire(), ensure_ascii=False, separators=(",", ":")).encode("utf-8"))
        for ev in snapshot
    )
    assert total_bytes <= 400
    assert [ev.seq for ev in snapshot] == sorted(ev.seq for ev in snapshot)

    # Slow subscriber keeps newest 4 events (seqs 5, 6, 7, 8)
    queued_seqs = []
    for _ in range(4):
        item = event_sub.get(timeout=0)
        assert item is not None
        queued_seqs.append(item.seq)
    assert queued_seqs == [5, 6, 7, 8]

    # Live data blocks late seeding on another session
    hub.append_event("s2", TurnStartedEvent(turn_id="live"))
    assert not hub.seed_events_if_empty("s2", [TurnStartedEvent(turn_id="late")])

    # LRU protects session with active event subscriber (s1) and evicts idle s2
    hub.append_event("s3", TurnStartedEvent(turn_id="new"))
    assert hub.has_buffer("s1")
    assert not hub.has_buffer("s2")
    assert hub.has_buffer("s3")

    event_sub.close()
    event_sub.close()
    assert event_sub.get(timeout=0) is None
    hub.close_all()
    assert ansi_sub.get(timeout=0) is None


def test_sanitize_event_enforces_bounds_and_strips_control_chars() -> None:
    dirty_turn = sanitize_event(
        TurnStartedEvent(
            turn_id="t\x1b[31m1\x00",
            prompt="hello\x1b]0;title\x07\nworld" + ("a" * (MAX_EVENT_PROMPT_BYTES + 100)),
        )
    )
    assert isinstance(dirty_turn, TurnStartedEvent)
    assert dirty_turn.turn_id == "t1"
    assert dirty_turn.prompt is not None
    assert "\x1b" not in dirty_turn.prompt
    assert dirty_turn.prompt.startswith("hello\nworld")
    assert len(dirty_turn.prompt.encode("utf-8")) <= MAX_EVENT_PROMPT_BYTES

    big_input = sanitize_event(
        StepStartedEvent(
            turn_id="t1",
            item_id="i1",
            kind="tool",
            title="run",
            input={"payload": "x" * (MAX_STEP_INPUT_BYTES + 1000)},
        )
    )
    assert isinstance(big_input, StepStartedEvent)
    assert (
        len(json.dumps(big_input.input, ensure_ascii=False, separators=(",", ":")).encode("utf-8"))
        <= MAX_STEP_INPUT_BYTES
    )
    assert big_input.input["_truncated"] is True

    many_files = tuple(
        TerminalFileChange(path=f"file_{idx}.py", action="update", diff="d" * 512)
        for idx in range(MAX_STEP_FILES + 10)
    )
    finished = sanitize_event(
        StepFinishedEvent(
            turn_id="t1",
            item_id="i1",
            kind="file_change",
            status="completed",
            output="中" * (MAX_STEP_OUTPUT_BYTES // 2),
            files=many_files,
        )
    )
    assert isinstance(finished, StepFinishedEvent)
    assert finished.truncated is True
    assert finished.output is not None
    assert len(finished.output.encode("utf-8")) <= MAX_STEP_OUTPUT_BYTES
    assert finished.files is not None
    assert len(finished.files) == MAX_STEP_FILES
    total_diff_bytes = sum(len((f.diff or "").encode("utf-8")) for f in finished.files)
    assert total_diff_bytes <= MAX_STEP_DIFF_BYTES

    big_plan = sanitize_event(
        PlanUpdatedEvent(
            turn_id="t1",
            entries=tuple(
                TerminalPlanEntry(text=f"step {idx}", status="pending")
                for idx in range(MAX_PLAN_ENTRIES + 20)
            ),
        )
    )
    assert isinstance(big_plan, PlanUpdatedEvent)
    assert len(big_plan.entries) == MAX_PLAN_ENTRIES


def test_snapshot_frame_chunking_and_format_resolution() -> None:
    assert resolve_stream_format("events") == "events"
    assert resolve_stream_format("ansi") == "ansi"
    assert resolve_stream_format("invalid") == "ansi"
    assert resolve_stream_format(None) == "ansi"

    hub = SessionTerminalHub()
    stamped = hub.append_events(
        "chunked",
        [
            AssistantDeltaEvent(turn_id="t1", item_id="a1", delta=f"msg-{idx}-" + ("a" * 80))
            for idx in range(6)
        ],
    )
    frames = build_snapshot_frames(stamped, max_frame_bytes=320)
    assert len(frames) >= 2
    decoded_seqs: list[int] = []
    for frame in frames:
        assert len(frame.encode("utf-8")) <= 320
        parsed = json.loads(frame)
        assert parsed["type"] == "snapshot"
        decoded_seqs.extend(item["seq"] for item in parsed["events"])
    assert decoded_seqs == [1, 2, 3, 4, 5, 6]
