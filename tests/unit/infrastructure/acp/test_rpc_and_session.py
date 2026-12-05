from __future__ import annotations

import json
import os
from collections.abc import Callable, Mapping, Sequence
from concurrent.futures import Future, ThreadPoolExecutor
from dataclasses import replace
from threading import Event, Thread
from typing import Any, TextIO

import pytest

from conflua.application.errors.delivery import SubmissionDeferredError
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.acp.dialect import AcpOpenState, apply_config_option_mode
from conflua.infrastructure.acp.errors import (
    AcpConfigurationError,
    AcpDisconnectedError,
    AcpRejectedError,
)
from conflua.infrastructure.acp.models import AcpModelOption
from conflua.infrastructure.acp.rpc import AcpRpcClient, resolve_acp_command
from conflua.infrastructure.acp.session import ManagedAcpSession


class StubDialect:
    runtime: AgentRuntime = "antigravity"
    display_name: str = "DemoACP"
    unavailable_error_code: str = "demo_unavailable"

    def build_resume_params(
        self,
        session_id: str,
        cwd: str,
        mcp_server: dict[str, Any],
        *,
        system_prompt_append: str,
    ) -> dict[str, Any]:
        return {
            "sessionId": session_id,
            "cwd": cwd,
            "mcpServers": [mcp_server],
            "systemPromptAppend": system_prompt_append,
        }

    def parse_open_state(
        self,
        init_result: dict[str, Any],
        resume_result: dict[str, Any],
    ) -> AcpOpenState:
        del init_result
        raw_models = resume_result.get("models")
        if not isinstance(raw_models, dict):
            return AcpOpenState()
        current = raw_models.get("currentModelId")
        items = raw_models.get("availableModels")
        available = tuple(
            AcpModelOption(model_id=item["modelId"], name=item["name"])
            for item in (items if isinstance(items, list) else [])
            if isinstance(item, dict)
        )
        return AcpOpenState(
            current_model_id=current if isinstance(current, str) else None,
            available_models=available,
        )

    def apply_mode(self, rpc: AcpRpcClient, session_id: str, mode: str) -> None:
        apply_config_option_mode(rpc, session_id, mode)

    def apply_model_and_effort(
        self,
        rpc: AcpRpcClient,
        session_id: str,
        state: AcpOpenState,
        *,
        model: str | None,
        reasoning_effort: str | None,
    ) -> AcpOpenState:
        current_model = state.current_model_id
        current_effort = state.current_reasoning_effort
        if model is not None and model != current_model:
            rpc.call("session/set_model", {"sessionId": session_id, "modelId": model})
            current_model = model
        if reasoning_effort is not None and reasoning_effort != current_effort:
            rpc.call(
                "session/set_config_option",
                {"sessionId": session_id, "configId": "thought_level", "value": reasoning_effort},
            )
            current_effort = reasoning_effort
        return replace(
            state,
            current_model_id=current_model,
            current_reasoning_effort=current_effort,
        )

    def load_cli_models(
        self, command: Sequence[str], timeout: float, *, env: Mapping[str, str] | None = None
    ) -> tuple[AcpModelOption, ...]:
        del command, timeout, env
        return ()


def test_resolve_acp_command_uses_runtime_label_for_errors() -> None:
    with pytest.raises(AcpConfigurationError, match="DemoACP ACP command cannot be blank"):
        resolve_acp_command([], runtime_label="DemoACP")
    with pytest.raises(AcpConfigurationError, match="native DemoACP CLI"):
        resolve_acp_command(["demo.ps1"], runtime_label="DemoACP")


def _patch_acp_pipe_process(
    monkeypatch: pytest.MonkeyPatch,
    handler: Callable[[TextIO, TextIO], None],
) -> None:
    def spawn_pipe_process(*_args: Any, **_kwargs: Any) -> Any:
        client_r, server_w = os.pipe()
        server_r, client_w = os.pipe()
        server_in = os.fdopen(server_r, "r", encoding="utf-8", errors="replace", buffering=1)
        server_out = os.fdopen(server_w, "w", encoding="utf-8", errors="replace", buffering=1)

        def run_server() -> None:
            try:
                handler(server_in, server_out)
            finally:
                server_in.close()
                server_out.close()

        thread = Thread(target=run_server, daemon=True)
        thread.start()

        class PipeProcess:
            def __init__(self) -> None:
                self.stdin = os.fdopen(
                    client_w, "w", encoding="utf-8", errors="replace", buffering=1
                )
                self.stdout = os.fdopen(
                    client_r, "r", encoding="utf-8", errors="replace", buffering=1
                )

            def poll(self) -> int | None:
                return None if thread.is_alive() else 0

            def wait(self, timeout: float | None = None) -> int:
                thread.join(timeout=timeout)
                return 0

            def terminate(self) -> None:
                pass

            def kill(self) -> None:
                pass

        return PipeProcess()

    monkeypatch.setattr(
        "conflua.infrastructure.acp.rpc.resolve_acp_command", lambda cmd, **_: list(cmd)
    )
    monkeypatch.setattr("conflua.infrastructure.acp.rpc.subprocess.Popen", spawn_pipe_process)


def test_acp_rpc_client_stdio_roundtrip_notifications_and_server_requests(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def server(server_in: TextIO, server_out: TextIO) -> None:
        for line in server_in:
            line = line.strip()
            if not line:
                continue
            msg = json.loads(line)
            method = msg.get("method")
            req_id = msg.get("id")
            if method == "initialize":
                server_out.write(
                    json.dumps({"jsonrpc": "2.0", "id": req_id, "result": {"protocolVersion": 1}})
                    + "\n"
                )
                server_out.flush()
            elif method == "session/prompt":
                server_out.write(
                    json.dumps(
                        {
                            "jsonrpc": "2.0",
                            "method": "session/update",
                            "params": {
                                "sessionId": "sid-1",
                                "update": {
                                    "sessionUpdate": "session_info_update",
                                    "title": "Updated",
                                },
                            },
                        }
                    )
                    + "\n"
                )
                server_out.write(
                    json.dumps(
                        {
                            "jsonrpc": "2.0",
                            "id": "perm-1",
                            "method": "session/request_permission",
                            "params": {"sessionId": "sid-1"},
                        }
                    )
                    + "\n"
                )
                server_out.flush()
                resp = json.loads(server_in.readline())
                server_out.write(
                    json.dumps(
                        {
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "result": {"stopReason": "end_turn", "permOutcome": resp["result"]},
                        }
                    )
                    + "\n"
                )
                server_out.flush()
            elif method == "error/test":
                server_out.write(
                    json.dumps(
                        {
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "error": {"code": -32000, "message": "boom"},
                        }
                    )
                    + "\n"
                )
                server_out.flush()

    _patch_acp_pipe_process(monkeypatch, server)
    notifications: list[tuple[str, dict[str, Any]]] = []
    notified = Event()

    def on_notify(method: str, params: dict[str, Any]) -> None:
        notifications.append((method, params))
        notified.set()

    def on_server_request(method: str, params: dict[str, Any]) -> dict[str, Any]:
        assert method == "session/request_permission"
        assert params["sessionId"] == "sid-1"
        return {"outcome": {"outcome": "cancelled"}}

    with AcpRpcClient(
        ["fake-acp"],
        timeout=5.0,
        on_notification=on_notify,
        on_request=on_server_request,
        runtime_label="DemoACP",
    ) as client:
        init = client.call("initialize", {"protocolVersion": 1})
        assert init == {"protocolVersion": 1}

        result = client.call("session/prompt", {"sessionId": "sid-1", "prompt": []})
        assert result["stopReason"] == "end_turn"
        assert result["permOutcome"] == {"outcome": {"outcome": "cancelled"}}
        assert notified.wait(timeout=2.0)
        assert notifications[0][0] == "session/update"

        with pytest.raises(AcpRejectedError, match="boom"):
            client.call("error/test", {})
    assert not client.is_alive


def test_managed_acp_prompt_drains_updates_while_writing(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def server(server_in: TextIO, server_out: TextIO) -> None:
        def reply(request: dict[str, Any], result: dict[str, Any]) -> None:
            server_out.write(
                json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}) + "\n"
            )
            server_out.flush()

        def update(payload: dict[str, Any]) -> None:
            server_out.write(
                json.dumps(
                    {
                        "jsonrpc": "2.0",
                        "method": "session/update",
                        "params": {"sessionId": "sid-test", "update": payload},
                    }
                )
                + "\n"
            )
            server_out.flush()

        for method in ("initialize", "session/resume"):
            request = json.loads(server_in.readline())
            assert request["method"] == method
            reply(request, {})

        first = server_in.read(1)
        update({"sessionUpdate": "session_info_update", "title": "Test session"})
        update(
            {
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "x" * (256 * 1024)},
            }
        )
        request = json.loads(first + server_in.readline())
        assert request["method"] == "session/prompt"
        reply(request, {"stopReason": "end_turn"})
        server_in.read()

    _patch_acp_pipe_process(monkeypatch, server)
    finished = Event()

    def on_terminal_event(_session_id: str, event: str, data: dict[str, Any]) -> None:
        if event == "prompt_finished" and data.get("status") == "completed":
            finished.set()

    session = ManagedAcpSession(
        "sid-test",
        "d:/project",
        ["fake-acp"],
        timeout=5,
        dialect=StubDialect(),
        mcp_server={},
        on_terminal_event=on_terminal_event,
    )
    try:
        session.open()
        assert session.submit_prompt([{"type": "text", "text": "x" * (2 * 1024 * 1024)}]) == (
            "acp-3"
        )
        assert finished.wait(3)
        assert session.snapshot().name == "Test session"
        assert session.status == "idle"
    finally:
        session.close()


class FakeAcpRpcClient:
    def __init__(
        self,
        command: Sequence[str],
        timeout: float,
        *,
        env: Mapping[str, str] | None = None,
        on_notification: Callable[[str, dict[str, Any]], None] | None = None,
        on_request: Callable[[str, dict[str, Any]], dict[str, Any]] | None = None,
        on_close: Callable[[], None] | None = None,
    ) -> None:
        self.command = list(command)
        self.timeout = timeout
        self.env = env
        self.on_notification = on_notification
        self.on_request = on_request
        self.on_close = on_close
        self.alive = False
        self.counter = 0
        self.calls: list[tuple[str, dict[str, Any]]] = []
        self.notifications: list[tuple[str, dict[str, Any]]] = []
        self.prompt_futures: list[Future[dict[str, Any]]] = []

    @property
    def is_alive(self) -> bool:
        return self.alive

    def start(self) -> None:
        self.alive = True

    def call(
        self, method: str, params: dict[str, Any], *, timeout: float | None = None
    ) -> dict[str, Any]:
        del timeout
        self.calls.append((method, dict(params)))
        if method == "initialize":
            return {"protocolVersion": 1}
        if method == "session/resume":
            return {
                "sessionId": params["sessionId"],
                "models": {
                    "currentModelId": "demo-flash",
                    "availableModels": [
                        {"modelId": "demo-flash", "name": "Demo Flash"},
                        {"modelId": "demo-pro", "name": "Demo Pro"},
                    ],
                },
            }
        return {}

    def send_request(
        self, method: str, params: dict[str, Any]
    ) -> tuple[int, Future[dict[str, Any]]]:
        self.counter += 1
        self.calls.append((method, dict(params)))
        future: Future[dict[str, Any]] = Future()
        self.prompt_futures.append(future)
        return self.counter, future

    def notify(self, method: str, params: dict[str, Any]) -> None:
        self.notifications.append((method, dict(params)))

    def close(self) -> None:
        self.alive = False


def _open_session(
    events: list[str],
) -> tuple[ManagedAcpSession, FakeAcpRpcClient]:
    created: list[FakeAcpRpcClient] = []

    def factory(
        command: Sequence[str],
        timeout: float,
        **kwargs: Any,
    ) -> FakeAcpRpcClient:
        client = FakeAcpRpcClient(command, timeout, **kwargs)
        created.append(client)
        return client

    session = ManagedAcpSession(
        session_id="11111111-1111-1111-1111-111111111111",
        cwd="d:/project",
        command=["demo-acp", "--stdio"],
        timeout=5.0,
        dialect=StubDialect(),
        mcp_server={"name": "conflua", "command": "conflua", "args": ["mcp"], "env": []},
        initial_name="Demo Worker",
        rpc_factory=factory,  # type: ignore[arg-type]
        on_activity_change=events.append,
    )
    session.open()
    return session, created[0]


def test_managed_acp_session_tracks_mid_turn_steering_until_all_prompts_finish() -> None:
    events: list[str] = []
    session, rpc = _open_session(events)

    assert session.snapshot().status == "idle"
    turn1 = session.submit_prompt([{"type": "text", "text": "Prompt 1"}])
    assert turn1 == "acp-1"
    assert session.snapshot().status == "active"
    assert events == [session.session_id]

    turn2 = session.submit_prompt([{"type": "text", "text": "Prompt 2"}])
    assert turn2 == "acp-2"
    assert session.snapshot().status == "active"
    assert events == [session.session_id]

    rpc.prompt_futures[0].set_result({"stopReason": "end_turn"})
    assert session.snapshot().status == "active"
    assert events == [session.session_id]

    rpc.prompt_futures[1].set_result({"stopReason": "end_turn"})
    assert session.snapshot().status == "idle"
    assert events == [session.session_id, session.session_id]


def test_serialized_prompt_waits_without_submitting_again() -> None:
    session, rpc = _open_session([])
    blocks = [{"type": "text", "text": "Message"}]

    assert session.submit_prompt(blocks, allow_busy=False) == "acp-1"
    with pytest.raises(SubmissionDeferredError):
        session.submit_prompt(blocks, allow_busy=False)
    assert len(rpc.prompt_futures) == 1

    rpc.prompt_futures[0].set_result({"stopReason": "end_turn"})
    assert session.submit_prompt(blocks, allow_busy=False) == "acp-2"


def test_serialized_prompt_defers_during_write_and_cancel_waits_for_registration(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    session, rpc = _open_session([])
    writing = Event()
    finish_write = Event()
    send_request = rpc.send_request
    notify = rpc.notify

    def send(method: str, params: dict[str, Any]) -> tuple[int, Future[dict[str, Any]]]:
        writing.set()
        assert finish_write.wait(3)
        return send_request(method, params)

    def cancel_prompt(method: str, params: dict[str, Any]) -> None:
        notify(method, params)
        rpc.prompt_futures[0].set_result({"stopReason": "cancelled"})

    monkeypatch.setattr(rpc, "send_request", send)
    monkeypatch.setattr(rpc, "notify", cancel_prompt)
    blocks = [{"type": "text", "text": "Message"}]
    with ThreadPoolExecutor(max_workers=2) as executor:
        submitted = executor.submit(session.submit_prompt, blocks, allow_busy=False)
        try:
            assert writing.wait(2)
            assert session.status == session.snapshot().status == "active"
            with pytest.raises(SubmissionDeferredError):
                session.submit_prompt(blocks, allow_busy=False)
            with pytest.raises(TimeoutError, match="session/cancel confirmation"):
                session.cancel(timeout=0.1)
            assert not rpc.notifications
            cancellation = executor.submit(session.cancel, timeout=2.0)
        finally:
            finish_write.set()
        result = cancellation.result(timeout=3)
        assert result.status == "interrupted"
        assert result.turn_id == submitted.result(timeout=3) == "acp-1"
    assert len(rpc.prompt_futures) == 1
    assert session.snapshot().status == "idle"


def test_prompt_releases_sending_state_after_write_error_and_immediate_completion(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    events: list[str] = []
    session, rpc = _open_session(events)
    send_request = rpc.send_request

    def failed_send(*_args: Any) -> Any:
        raise AcpDisconnectedError("write failed")

    def immediate_send(method: str, params: dict[str, Any]) -> tuple[int, Future[dict[str, Any]]]:
        request_id, future = send_request(method, params)
        future.set_result({"stopReason": "end_turn"})
        return request_id, future

    monkeypatch.setattr(rpc, "send_request", failed_send)
    with pytest.raises(AcpDisconnectedError, match="write failed"):
        session.submit_prompt([], allow_busy=False)
    assert session.status == "idle"

    monkeypatch.setattr(rpc, "send_request", immediate_send)
    assert session.submit_prompt([], allow_busy=False) == "acp-1"
    assert session.status == "idle"
    assert events == [session.session_id] * 4


def test_transport_disconnect_during_write_keeps_session_unavailable(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    events: list[str] = []
    session, rpc = _open_session(events)
    send_request = rpc.send_request

    def disconnect(method: str, params: dict[str, Any]) -> tuple[int, Future[dict[str, Any]]]:
        request_id, future = send_request(method, params)
        rpc.alive = False
        assert rpc.on_close is not None
        rpc.on_close()
        future.set_exception(AcpDisconnectedError("transport closed"))
        return request_id, future

    monkeypatch.setattr(rpc, "send_request", disconnect)
    with pytest.raises(AcpDisconnectedError, match="transport closed"):
        session.submit_prompt([], allow_busy=False)
    assert session.status == "unavailable"
    assert events == [session.session_id] * 2


def test_managed_acp_session_cancel_model_updates_and_permission_rejection() -> None:
    events: list[str] = []
    session, rpc = _open_session(events)

    idle_cancel = session.cancel()
    assert idle_cancel.status == "not_running"
    assert rpc.notifications == []

    assert rpc.on_request is not None
    perm_resp = rpc.on_request("session/request_permission", {"sessionId": session.session_id})
    assert perm_resp == {"outcome": {"outcome": "cancelled"}}
    perm_with_opts = rpc.on_request(
        "session/request_permission",
        {
            "sessionId": session.session_id,
            "options": [
                {"kind": "allow_once", "optionId": "allow"},
                {"kind": "reject_once", "optionId": "reject"},
            ],
        },
    )
    assert perm_with_opts == {"outcome": {"outcome": "selected", "optionId": "reject"}}

    assert rpc.on_notification is not None
    rpc.on_notification(
        "session/update",
        {
            "sessionId": session.session_id,
            "update": {"sessionUpdate": "session_info_update", "title": "Renamed Title"},
        },
    )
    rpc.on_notification(
        "session/update",
        {
            "sessionId": session.session_id,
            "update": {
                "sessionUpdate": "available_commands_update",
                "availableCommands": [{"name": "review", "description": "Code review"}],
            },
        },
    )
    assert session.snapshot().name == "Renamed Title"
    assert len(session.available_commands) == 1
    assert session.available_commands[0].name == "review"

    session.set_model("demo-pro", reasoning_effort="high")
    assert session.current_model_id == "demo-pro"
    assert session.current_reasoning_effort == "high"
    assert ("session/set_model", {"sessionId": session.session_id, "modelId": "demo-pro"}) in (
        rpc.calls
    )

    orig_notify = rpc.notify

    def resolving_notify(method: str, params: dict[str, Any]) -> None:
        orig_notify(method, params)
        if method == "session/cancel":
            rpc.prompt_futures[-1].set_result({"stopReason": "cancelled"})

    rpc.notify = resolving_notify  # type: ignore[method-assign]
    turn = session.submit_prompt([{"type": "text", "text": "Interrupt me"}])
    interrupted = session.cancel(timeout=2.0)
    assert interrupted.status == "interrupted"
    assert interrupted.turn_id == turn
    assert session.status == "idle"


def test_managed_acp_idle_disconnect_notifies_activity_change() -> None:
    activity_events: list[str] = []
    created: list[FakeAcpRpcClient] = []

    def factory(*args: Any, **kwargs: Any) -> FakeAcpRpcClient:
        rpc = FakeAcpRpcClient(*args, **kwargs)
        created.append(rpc)
        return rpc

    session = ManagedAcpSession(
        "sid-idle-close",
        "/work",
        ["fake-acp"],
        timeout=5.0,
        dialect=StubDialect(),
        mcp_server={"name": "conflua", "command": "conflua", "args": ["mcp"], "env": []},
        rpc_factory=factory,  # type: ignore[arg-type]
        on_activity_change=activity_events.append,
    )
    session.open()
    assert session.snapshot().status == "idle"
    assert activity_events == []

    rpc = created[0]
    rpc.alive = False
    assert rpc.on_close is not None
    rpc.on_close()
    assert activity_events == ["sid-idle-close"]
    assert session.snapshot().status == "unavailable"
