from __future__ import annotations

import sys
import textwrap
from collections.abc import Callable, Mapping, Sequence
from concurrent.futures import Future
from threading import Event
from typing import Any

import pytest

from conflua.infrastructure.antigravity.errors import AcpRejectedError
from conflua.infrastructure.antigravity.rpc import AcpRpcClient
from conflua.infrastructure.antigravity.session import ManagedAcpSession


def test_acp_rpc_client_stdio_roundtrip_notifications_and_server_requests() -> None:
    server_script = textwrap.dedent(
        """
        import json, sys

        for line in sys.stdin:
            line = line.strip()
            if not line:
                continue
            msg = json.loads(line)
            method = msg.get("method")
            req_id = msg.get("id")
            if method == "initialize":
                sys.stdout.write(json.dumps({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {"protocolVersion": 1},
                }) + "\\n")
                sys.stdout.flush()
            elif method == "session/prompt":
                sys.stdout.write(json.dumps({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": "sid-1",
                        "update": {"sessionUpdate": "session_info_update", "title": "Updated"},
                    },
                }) + "\\n")
                sys.stdout.write(json.dumps({
                    "jsonrpc": "2.0",
                    "id": "perm-1",
                    "method": "session/request_permission",
                    "params": {"sessionId": "sid-1"},
                }) + "\\n")
                sys.stdout.flush()
                resp_line = sys.stdin.readline()
                resp = json.loads(resp_line)
                sys.stdout.write(json.dumps({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {"stopReason": "end_turn", "permOutcome": resp["result"]},
                }) + "\\n")
                sys.stdout.flush()
            elif method == "error/test":
                sys.stdout.write(json.dumps({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "error": {"code": -32000, "message": "boom"},
                }) + "\\n")
                sys.stdout.flush()
        """
    )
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
        [sys.executable, "-u", "-c", server_script],
        timeout=5.0,
        on_notification=on_notify,
        on_request=on_server_request,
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
                    "currentModelId": "gemini-3-flash",
                    "availableModels": [
                        {"modelId": "gemini-3-flash", "name": "Gemini 3 Flash"},
                        {"modelId": "gemini-3-pro", "name": "Gemini 3 Pro"},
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
        command=["agy", "acp", "--stdio"],
        timeout=5.0,
        mcp_server={"name": "conflua", "command": "conflua", "args": ["mcp"], "env": []},
        initial_name="Agy Worker",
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

    # Mid-turn steering: send Prompt 2 while Prompt 1 is still in flight.
    turn2 = session.submit_prompt([{"type": "text", "text": "Prompt 2"}])
    assert turn2 == "acp-2"
    assert session.snapshot().status == "active"

    # Prompt 1 returns early when ACP hands RPC response ownership to Prompt 2.
    rpc.prompt_futures[0].set_result({"stopReason": "end_turn"})
    assert session.snapshot().status == "active"
    assert events == []

    # Only when Prompt 2 completes should the session return to idle and notify.
    rpc.prompt_futures[1].set_result({"stopReason": "end_turn"})
    assert session.snapshot().status == "idle"
    assert events == [session.session_id]


def test_managed_acp_session_cancel_model_updates_and_permission_rejection() -> None:
    events: list[str] = []
    session, rpc = _open_session(events)

    # Cancel while idle returns not_running without sending RPC.
    idle_cancel = session.cancel()
    assert idle_cancel.status == "not_running"
    assert rpc.notifications == []

    # Permission requests are non-interactively rejected/cancelled.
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

    # Notifications update title and commands.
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

    # Model update calls session/set_model and updates current_model_id.
    session.set_model("gemini-3-pro")
    assert session.current_model_id == "gemini-3-pro"
    assert ("session/set_model", {"sessionId": session.session_id, "modelId": "gemini-3-pro"}) in (
        rpc.calls
    )

    # Cancel while active sends session/cancel and settles cleanly.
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
