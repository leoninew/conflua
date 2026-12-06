from __future__ import annotations

from collections.abc import Callable, Mapping, Sequence
from concurrent.futures import Future, ThreadPoolExecutor
from dataclasses import replace
from pathlib import Path
from threading import Event, Thread
from typing import Any

import pytest

from conflua.application.dto.delivery import DirectReceipt, QueueRequest
from conflua.application.errors.delivery import SubmissionDeferredError
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.acp.adapter import AcpLaunchConfig, AcpRuntimeAdapter
from conflua.infrastructure.acp.dialect import AcpOpenState, apply_config_option_mode
from conflua.infrastructure.acp.models import AcpModelOption
from conflua.infrastructure.acp.rpc import AcpRpcClient
from conflua.infrastructure.acp.session import ManagedAcpSession

pytestmark = pytest.mark.thread


class StubAcpDialect:
    runtime: AgentRuntime = "antigravity"
    display_name: str = "DemoACP"
    unavailable_error_code: str = "demo_acp_unavailable"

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
            "promptAppend": system_prompt_append,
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
            AcpModelOption(
                model_id=item["modelId"],
                name=item["name"],
                supported_reasoning_efforts=tuple(item.get("efforts", ())),
            )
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


class ScriptedAcpRpc:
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
                    "currentModelId": "model-a",
                    "availableModels": [{"modelId": "model-a", "name": "Model A"}],
                },
            }
        if method == "session/list":
            return {"sessions": []}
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


def test_acp_runtime_adapter_serializes_concurrent_open_and_falls_back_to_offline(
    tmp_path: Path,
) -> None:
    session_id = "55555555-5555-5555-5555-555555555555"
    resume_entered = Event()
    release_resume = Event()
    worker_rpcs: list[ScriptedAcpRpc] = []

    class BlockingResumeRpc(ScriptedAcpRpc):
        def call(
            self, method: str, params: dict[str, Any], *, timeout: float | None = None
        ) -> dict[str, Any]:
            if method == "session/list":
                return {
                    "sessions": [
                        {"sessionId": session_id, "cwd": str(tmp_path), "title": "Main Worker"}
                    ]
                }
            if method == "session/resume":
                worker_rpcs.append(self)
                resume_entered.set()
                release_resume.wait(timeout=2.0)
            return super().call(method, params, timeout=timeout)

    adapter = AcpRuntimeAdapter(
        StubAcpDialect(),
        launch_provider=lambda: AcpLaunchConfig(
            base_command=("demo-cli", "acp"),
            worker_command=("demo-cli", "acp", "--worker"),
            timeout=5.0,
        ),
        conflua_url="http://127.0.0.1:9081",
        rpc_factory=BlockingResumeRpc,  # type: ignore[arg-type]
    )
    results: list[object] = []

    def run_resume() -> None:
        results.append(adapter.resume_session(session_id, cwd=str(tmp_path)))

    def run_submit() -> None:
        assert resume_entered.wait(timeout=2.0)
        results.append(
            adapter.submit(
                session_id,
                "client-1",
                QueueRequest(text="hello", workspace_path=str(tmp_path)),
            )
        )

    try:
        first = Thread(target=run_resume)
        second = Thread(target=run_submit)
        first.start()
        second.start()
        assert resume_entered.wait(timeout=2.0)
        release_resume.set()
        first.join(timeout=3.0)
        second.join(timeout=3.0)

        assert len(worker_rpcs) == 1
        assert any(isinstance(item, DirectReceipt) for item in results)
        assert worker_rpcs[0].is_alive

        worker_rpcs[0].alive = False
        inspected = adapter.inspect_sessions([session_id])
        info = inspected[session_id]
        assert not isinstance(info, Exception) and info.status == "offline"
        found = adapter.find_session(session_id)
        assert found is not None and found.status == "offline"
        assert adapter.connected_sessions(frozenset({session_id})) == []
    finally:
        adapter.close()


def test_serialized_prompt_defers_during_write_and_cancel_waits_for_registration(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    created: list[ScriptedAcpRpc] = []

    def factory(command: Sequence[str], timeout: float, **kwargs: Any) -> ScriptedAcpRpc:
        client = ScriptedAcpRpc(command, timeout, **kwargs)
        created.append(client)
        return client

    session = ManagedAcpSession(
        session_id="11111111-1111-1111-1111-111111111111",
        cwd="d:/project",
        command=["demo-acp", "--stdio"],
        timeout=5.0,
        dialect=StubAcpDialect(),
        mcp_server={"name": "conflua", "command": "conflua", "args": ["mcp"], "env": []},
        initial_name="Demo Worker",
        rpc_factory=factory,  # type: ignore[arg-type]
    )
    session.open()
    rpc = created[0]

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
