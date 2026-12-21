from __future__ import annotations

import subprocess
from collections.abc import Callable, Mapping, Sequence
from concurrent.futures import Future, ThreadPoolExecutor
from dataclasses import replace
from pathlib import Path
from threading import Barrier, Event, local
from typing import Any
from unittest.mock import Mock

import pytest

from conflua.application.dto.delivery import DirectReceipt, QueueRequest
from conflua.application.dto.session_models import UpdateSessionModel
from conflua.application.errors.delivery import SubmissionUnknownError
from conflua.application.errors.members import (
    SessionCreationRejectedError,
    SessionRenameUnsupportedError,
    SessionUnavailableError,
)
from conflua.application.runtimes.ports import GrokRuntimeConfig
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.acp.adapter import AcpLaunchConfig, AcpRuntimeAdapter
from conflua.infrastructure.acp.dialect import AcpOpenState, apply_config_option_mode
from conflua.infrastructure.acp.errors import AcpConfigurationError, AcpDisconnectedError
from conflua.infrastructure.acp.models import AcpModelOption, AcpSessionSummary
from conflua.infrastructure.acp.rpc import AcpRpcClient
from conflua.infrastructure.grok.driver import GrokRuntimeAdapter


class StubAdapterDialect:
    runtime: AgentRuntime = "antigravity"
    display_name: str = "DemoACP"
    unavailable_error_code: str = "demo_acp_unavailable"

    def __init__(self, cli_models: tuple[AcpModelOption, ...] = ()) -> None:
        self._cli_models = cli_models
        self.cli_calls = 0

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
        self.cli_calls += 1
        return self._cli_models


class ScriptedGenericRpc:
    def __init__(
        self,
        command: Sequence[str],
        timeout: float,
        *,
        env: Mapping[str, str] | None = None,
        on_notification: Callable[[str, dict[str, Any]], None] | None = None,
        on_request: Callable[[str, dict[str, Any]], dict[str, Any]] | None = None,
        on_close: Callable[[], None] | None = None,
        fail_start: Exception | None = None,
        allocated_id: str = "44444444-4444-4444-4444-444444444444",
    ) -> None:
        self.command = list(command)
        self.timeout = timeout
        self.env = env
        self.on_notification = on_notification
        self.on_request = on_request
        self.on_close = on_close
        self.fail_start = fail_start
        self.allocated_id = allocated_id
        self.alive = False
        self.counter = 0
        self.calls: list[tuple[str, dict[str, Any]]] = []
        self.futures: list[Future[dict[str, Any]]] = []

    @property
    def is_alive(self) -> bool:
        return self.alive

    def start(self) -> None:
        if self.fail_start is not None:
            raise self.fail_start
        self.alive = True

    def call(
        self, method: str, params: dict[str, Any], *, timeout: float | None = None
    ) -> dict[str, Any]:
        del timeout
        self.calls.append((method, dict(params)))
        if method == "initialize":
            return {"protocolVersion": 1}
        if method == "session/new":
            return {"sessionId": self.allocated_id}
        if method == "session/resume":
            return {
                "sessionId": params["sessionId"],
                "models": {
                    "currentModelId": "model-a",
                    "availableModels": [
                        {"modelId": "model-a", "name": "Model A", "efforts": ["low", "high"]},
                        {"modelId": "model-b", "name": "Model B", "efforts": ["medium"]},
                    ],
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
        self.futures.append(future)
        return self.counter, future

    def notify(self, method: str, params: dict[str, Any]) -> None:
        self.calls.append((method, dict(params)))

    def close(self) -> None:
        self.alive = False


@pytest.fixture
def summary_adapter() -> AcpRuntimeAdapter:
    return AcpRuntimeAdapter(
        StubAdapterDialect(),
        launch_provider=lambda: AcpLaunchConfig(("demo",), ("demo",), 5),
        conflua_url="http://test.local",
        rpc_factory=ScriptedGenericRpc,  # type: ignore[arg-type]
    )


def test_offline_summary_ttl_and_explicit_refresh(
    summary_adapter: AcpRuntimeAdapter, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    adapter = summary_adapter
    clock = Mock(return_value=0.0)
    monkeypatch.setattr("conflua.infrastructure.acp.adapter.monotonic", clock)
    row = AcpSessionSummary("session", str(tmp_path), "first")
    load = Mock(return_value=[row])
    monkeypatch.setattr(adapter, "_list_summaries", load)

    assert adapter.inspect_sessions([row.session_id]) == {
        row.session_id: adapter.inspect("session")
    }
    clock.return_value = 299.99
    assert adapter.inspect("session").name == "first"
    load.return_value = [replace(row, title="second")]
    assert adapter.find_session("absent") is None
    load.assert_called_once_with(None)
    assert adapter.list_sessions(str(tmp_path))[0].name == "second"
    assert adapter.inspect("session").name == "first"

    clock.return_value = 300.0
    assert adapter.inspect("session").name == "second"
    assert load.call_count == 3
    load.return_value = []
    assert adapter.list_sessions() == []
    assert adapter.find_session("session") is None
    assert load.call_count == 4


def test_concurrent_summary_misses_share_one_list(
    summary_adapter: AcpRuntimeAdapter, monkeypatch: pytest.MonkeyPatch
) -> None:
    adapter = summary_adapter
    barrier = Barrier(2)
    reader = local()
    cached = adapter._cached_summaries

    def simultaneous_first_read() -> dict[str, AcpSessionSummary] | None:
        result = cached()
        if not getattr(reader, "started", False):
            reader.started = True
            barrier.wait(timeout=5)
        return result

    row = AcpSessionSummary("session", None, "offline")
    load = Mock(return_value=[row])
    monkeypatch.setattr(adapter, "_cached_summaries", simultaneous_first_read)
    monkeypatch.setattr(adapter, "_list_summaries", load)
    with ThreadPoolExecutor(max_workers=2) as pool:
        found = pool.submit(adapter.inspect, row.session_id)
        batch = pool.submit(adapter.inspect_sessions, [row.session_id])
        assert batch.result(timeout=5) == {row.session_id: found.result(timeout=5)}
    load.assert_called_once_with(None)


def test_cancelled_inspection_skips_refresh_after_waiting(
    summary_adapter: AcpRuntimeAdapter, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    adapter = summary_adapter
    live = adapter.create_session(str(tmp_path), "model-a")
    missed = Event()
    stopped = Event()

    def miss() -> None:
        missed.set()

    load = Mock()
    monkeypatch.setattr(adapter, "_cached_summaries", miss)
    monkeypatch.setattr(adapter, "_list_summaries", load)
    try:
        with ThreadPoolExecutor(max_workers=1) as pool:
            with adapter._summary_lock:
                result = pool.submit(
                    adapter.inspect_sessions, [live.id, "absent"], cancelled=stopped.is_set
                )
                assert missed.wait(5)
                stopped.set()
            assert result.result(timeout=5) == {live.id: live}
        assert adapter.inspect_sessions(["absent"], cancelled=stopped.is_set) == {}
        load.assert_not_called()
    finally:
        adapter.close()


def test_acp_runtime_adapter_lifecycle_activity_callback_and_models(tmp_path: Path) -> None:
    launched: list[ScriptedGenericRpc] = []
    dialect = StubAdapterDialect(
        cli_models=(AcpModelOption(model_id="cli-model", name="CLI Model"),)
    )

    def factory(command: Sequence[str], timeout: float, **kwargs: Any) -> ScriptedGenericRpc:
        rpc = ScriptedGenericRpc(command, timeout, **kwargs)
        launched.append(rpc)
        return rpc

    adapter = AcpRuntimeAdapter(
        dialect,
        launch_provider=lambda: AcpLaunchConfig(
            base_command=("demo-cli", "acp"),
            worker_command=("demo-cli", "acp", "--worker"),
            timeout=10.0,
            acp_mode="auto",
        ),
        conflua_url="http://127.0.0.1:9081",
        rpc_factory=factory,  # type: ignore[arg-type]
    )
    events: list[str] = []
    try:
        # CLI models fallback + cache before any worker opens
        models = adapter.list_models()
        assert [m.model for m in models] == ["cli-model"]
        assert adapter.list_models() == models
        assert dialect.cli_calls == 1
        assert adapter.active_worker_session_ids() == []

        info = adapter.create_session(str(tmp_path), "model-a", reasoning_effort="low")
        assert info.id == "44444444-4444-4444-4444-444444444444"
        assert info.model == "model-a"
        assert info.reasoning_effort == "low"
        assert launched[-1].command == ["demo-cli", "acp", "--worker"]
        assert not info.can_rename
        with pytest.raises(SessionRenameUnsupportedError) as caught:
            adapter.rename_session(info.id, "New name")
        assert caught.value.code == "session_rename_unsupported"

        # Register activity callback AFTER worker opened; dynamic forwarding still fires it
        adapter.set_activity_callback(events.append)
        receipt = adapter.submit(
            info.id,
            "msg-1",
            QueueRequest(text="Hello ACP", workspace_path=str(tmp_path)),
        )
        assert isinstance(receipt, DirectReceipt)
        assert events == [info.id]
        launched[-1].futures[0].set_result({"stopReason": "end_turn"})
        assert events == [info.id, info.id]

        # Update model via adapter
        updated = adapter.update_model(
            info.id,
            UpdateSessionModel(session_id=info.id, model="model-b", reasoning_effort="medium"),
        )
        assert updated.current_model == "model-b"
        assert updated.current_reasoning_effort == "medium"

        # Connected sessions & skill discovery
        assert [s.id for s in adapter.connected_sessions(frozenset({info.id}))] == [info.id]
        assert launched[-1].on_notification is not None
        launched[-1].on_notification(
            "session/update",
            {
                "sessionId": info.id,
                "update": {
                    "sessionUpdate": "available_commands_update",
                    "availableCommands": [{"name": "lint", "description": "Run lint"}],
                },
            },
        )
        skills = adapter.list_skills(str(tmp_path))
        assert [(skill.name, skill.scope, skill.source) for skill in skills.skills] == [
            ("lint", "system", "system")
        ]
        assert adapter.active_worker_session_ids() == [info.id]
        launched[-1].alive = False
        assert adapter.active_worker_session_ids() == []
    finally:
        adapter.close()
    assert not launched[-1].is_alive


def test_acp_runtime_adapter_list_skills_filters_by_workspace_path(tmp_path: Path) -> None:
    ws_a = tmp_path / "workspace-a"
    ws_b = tmp_path / "workspace-b"
    ws_other = tmp_path / "workspace-other"
    ws_a.mkdir()
    ws_b.mkdir()
    ws_other.mkdir()
    launched: list[ScriptedGenericRpc] = []
    session_ids = iter(
        [
            "11111111-1111-1111-1111-111111111111",
            "11111111-1111-1111-1111-111111111111",
            "22222222-2222-2222-2222-222222222222",
            "22222222-2222-2222-2222-222222222222",
        ]
    )

    def factory(command: Sequence[str], timeout: float, **kwargs: Any) -> ScriptedGenericRpc:
        rpc = ScriptedGenericRpc(command, timeout, allocated_id=next(session_ids), **kwargs)
        launched.append(rpc)
        return rpc

    adapter = AcpRuntimeAdapter(
        StubAdapterDialect(),
        launch_provider=lambda: AcpLaunchConfig(
            base_command=("demo-cli",),
            worker_command=("demo-cli",),
            timeout=5.0,
        ),
        conflua_url="http://127.0.0.1:9081",
        rpc_factory=factory,  # type: ignore[arg-type]
    )
    try:
        info_a = adapter.create_session(str(ws_a), "model-a")
        rpc_a = launched[-1]
        info_b = adapter.create_session(str(ws_b), "model-a")
        rpc_b = launched[-1]

        assert rpc_a.on_notification is not None
        assert rpc_b.on_notification is not None
        rpc_a.on_notification(
            "session/update",
            {
                "sessionId": info_a.id,
                "update": {
                    "sessionUpdate": "available_commands_update",
                    "availableCommands": [{"name": "alpha-cmd", "description": "Alpha command"}],
                },
            },
        )
        rpc_b.on_notification(
            "session/update",
            {
                "sessionId": info_b.id,
                "update": {
                    "sessionUpdate": "available_commands_update",
                    "availableCommands": [{"name": "beta-cmd", "description": "Beta command"}],
                },
            },
        )

        catalog_a = adapter.list_skills(str(ws_a))
        assert [(s.name, s.scope, s.source, s.plugin_id) for s in catalog_a.skills] == [
            ("alpha-cmd", "system", "system", None)
        ]

        catalog_b = adapter.list_skills(str(ws_b))
        assert [(s.name, s.scope, s.source, s.plugin_id) for s in catalog_b.skills] == [
            ("beta-cmd", "system", "system", None)
        ]

        assert adapter.list_skills(str(ws_other)).skills == []
        assert adapter.list_skills("relative/not-absolute").skills == []
    finally:
        adapter.close()


def test_acp_runtime_adapter_uses_dialect_unavailable_error_code(tmp_path: Path) -> None:
    dialect = StubAdapterDialect()

    def failing_factory(
        command: Sequence[str], timeout: float, **kwargs: Any
    ) -> ScriptedGenericRpc:
        return ScriptedGenericRpc(
            command,
            timeout,
            fail_start=AcpConfigurationError("bad binary"),
            **kwargs,
        )

    adapter = AcpRuntimeAdapter(
        dialect,
        launch_provider=lambda: AcpLaunchConfig(
            base_command=("demo-cli",),
            worker_command=("demo-cli",),
            timeout=5.0,
        ),
        rpc_factory=failing_factory,  # type: ignore[arg-type]
    )
    with pytest.raises(SessionCreationRejectedError) as exc_info:
        adapter.create_session(str(tmp_path), "model-a")
    assert exc_info.value.code == "demo_acp_unavailable"
    assert "DemoACP" in str(exc_info.value)


def test_grok_worker_sends_string_model_option_and_closes_remote_on_shutdown(
    tmp_path: Path,
) -> None:
    launched: list[ScriptedGenericRpc] = []

    def factory(command: Sequence[str], timeout: float, **kwargs: Any) -> ScriptedGenericRpc:
        rpc = ScriptedGenericRpc(command, timeout, **kwargs)
        launched.append(rpc)
        return rpc

    adapter = GrokRuntimeAdapter(
        conflua_url="http://127.0.0.1:9081",
        config_provider=lambda: GrokRuntimeConfig(
            command=("grok", "--no-auto-update", "agent", "--no-leader", "stdio"), timeout=5.0
        ),
        rpc_factory=factory,  # type: ignore[arg-type]
    )
    try:
        info = adapter.create_session(str(tmp_path), "grok-4.6")
        worker = launched[-1]
        assert worker.is_alive
        assert not any(method == "session/close" for method, _ in worker.calls)
        assert (
            "session/set_config_option",
            {"sessionId": info.id, "configId": "model", "value": "grok-4.6"},
        ) in worker.calls
    finally:
        adapter.close()

    assert worker.calls[-1] == ("session/close", {"sessionId": info.id})
    assert not worker.is_alive


def test_acp_disconnect_after_prompt_attempt_preserves_unknown_delivery(tmp_path: Path) -> None:
    class DisconnectedRpc(ScriptedGenericRpc):
        def send_request(
            self, method: str, params: dict[str, Any]
        ) -> tuple[int, Future[dict[str, Any]]]:
            request_id, future = super().send_request(method, params)
            self.alive = False
            assert self.on_close is not None
            self.on_close()
            future.set_exception(AcpDisconnectedError("lost response"))
            return request_id, future

    adapter = AcpRuntimeAdapter(
        StubAdapterDialect(),
        launch_provider=lambda: AcpLaunchConfig(
            base_command=("demo-cli",), worker_command=("demo-cli",), timeout=5
        ),
        conflua_url="http://127.0.0.1:9081",
        rpc_factory=DisconnectedRpc,  # type: ignore[arg-type]
    )
    try:
        info = adapter.create_session(str(tmp_path), "model-a")
        with pytest.raises(SubmissionUnknownError) as caught:
            adapter.submit(
                info.id, "msg-1", QueueRequest(text="hello", workspace_path=str(tmp_path))
            )
        assert caught.value.method == "prompt"
        assert adapter.active_worker_session_ids() == []
    finally:
        adapter.close()


@pytest.mark.parametrize(
    ("failure", "recovery"),
    [
        (FileNotFoundError("private path"), "check_grok_cli"),
        (PermissionError("private path"), "check_grok_cli"),
        ("Authentication required: private token", "check_grok_login"),
        ("file not found: private path", None),
        ("network error: private proxy", None),
    ],
)
def test_grok_model_failures_return_actionable_public_messages(
    failure: OSError | str, recovery: str | None, monkeypatch: pytest.MonkeyPatch
) -> None:
    def run(*_args: Any, **_kwargs: Any) -> subprocess.CompletedProcess[str]:
        if isinstance(failure, OSError):
            raise failure
        return subprocess.CompletedProcess([], 1, stdout="", stderr=failure)

    monkeypatch.setattr(subprocess, "run", run)
    adapter = GrokRuntimeAdapter(
        conflua_url="http://127.0.0.1:9081",
        config_provider=lambda: GrokRuntimeConfig(command=("grok", "agent"), timeout=5),
    )
    with pytest.raises(SessionUnavailableError) as caught:
        adapter.list_models()
    assert caught.value.code == "session_model_unavailable"
    assert caught.value.recovery == recovery
    assert "private" not in str(caught.value)


def test_acp_runtime_adapter_invalidates_model_cache_when_launch_config_changes(
    tmp_path: Path,
) -> None:
    class ConfigAwareDialect(StubAdapterDialect):
        def load_cli_models(
            self, command: Sequence[str], timeout: float, *, env: Mapping[str, str] | None = None
        ) -> tuple[AcpModelOption, ...]:
            del timeout
            self.cli_calls += 1
            if command[0] == "broken-cli":
                raise FileNotFoundError(command[0])
            proxy = (env or {}).get("HTTPS_PROXY", "")
            return (AcpModelOption(model_id=f"{command[0]}:{proxy}", name="Model"),)

    current_launch = AcpLaunchConfig(
        base_command=("demo-cli", "acp"),
        worker_command=("demo-cli", "acp", "--worker"),
        timeout=5.0,
    )
    dialect = ConfigAwareDialect()
    adapter = AcpRuntimeAdapter(
        dialect,
        launch_provider=lambda: current_launch,
        conflua_url="http://127.0.0.1:9081",
        rpc_factory=ScriptedGenericRpc,  # type: ignore[arg-type]
    )
    try:
        assert [m.model for m in adapter.list_models()] == ["demo-cli:"]
        assert dialect.cli_calls == 1
        adapter.create_session(str(tmp_path), "model-a")
        # Same launch config still hits cache/worker
        assert [m.model for m in adapter.list_models()] == ["model-a", "model-b"]
        assert dialect.cli_calls == 1

        # Changing env invalidates cache
        current_launch = AcpLaunchConfig(
            base_command=("demo-cli", "acp"),
            worker_command=("demo-cli", "acp", "--worker"),
            timeout=5.0,
            env={"HTTPS_PROXY": "http://127.0.0.1:7890"},
        )
        assert [m.model for m in adapter.list_models()] == ["demo-cli:http://127.0.0.1:7890"]
        assert dialect.cli_calls == 2

        # Changing CLI path to broken executable surfaces the error immediately
        current_launch = AcpLaunchConfig(
            base_command=("broken-cli", "acp"),
            worker_command=("broken-cli", "acp", "--worker"),
            timeout=5.0,
        )
        with pytest.raises(SessionUnavailableError) as caught:
            adapter.list_models()
        assert caught.value.recovery == "check_antigravity_cli"
        assert dialect.cli_calls == 3
    finally:
        adapter.close()


def test_acp_list_and_find_sessions_normalize_leading_slash_windows_cwd_and_refresh_on_miss() -> (
    None
):
    rows: list[dict[str, Any]] = [
        {
            "sessionId": "11111111-1111-4111-8111-111111111111",
            "cwd": "/D:/workspace/projects/conflua",
            "title": "Existing Agy Session",
        },
        {
            "sessionId": "22222222-2222-4222-8222-222222222222",
            "cwd": "/D:/workspace/projects/other-repo",
            "title": "Other Repo Session",
        },
    ]

    class DynamicListRpc(ScriptedGenericRpc):
        def call(
            self, method: str, params: dict[str, Any], *, timeout: float | None = None
        ) -> dict[str, Any]:
            if method == "session/list":
                self.calls.append((method, dict(params)))
                return {"sessions": list(rows)}
            return super().call(method, params, timeout=timeout)

    adapter = AcpRuntimeAdapter(
        StubAdapterDialect(),
        launch_provider=lambda: AcpLaunchConfig(
            base_command=("agy", "acp", "--stdio"),
            worker_command=("agy", "acp", "--stdio"),
            timeout=5.0,
        ),
        conflua_url="http://127.0.0.1:9081",
        rpc_factory=DynamicListRpc,  # type: ignore[arg-type]
    )
    try:
        listed = adapter.list_sessions(r"D:\workspace\projects\conflua")
        assert [item.id for item in listed] == ["11111111-1111-4111-8111-111111111111"]
        assert listed[0].cwd == "D:/workspace/projects/conflua"
        assert listed[0].status == "offline"
        assert listed[0].usable is True

        # Prime the 5-minute summary cache via find_session on the first session
        found_initial = adapter.find_session("11111111-1111-4111-8111-111111111111")
        assert found_initial is not None
        assert found_initial.cwd == "D:/workspace/projects/conflua"

        # A brand-new external session appears after the cache was primed;
        # refreshing the candidate list for the workspace merges it into cache
        # so binding/inspecting immediately succeeds without waiting for TTL.
        rows.append(
            {
                "sessionId": "33333333-3333-4333-8333-333333333333",
                "cwd": "/D:/workspace/projects/conflua",
                "title": "Fresh External Agy Session",
                "updatedAt": "2026-12-13T06:00:00Z",
            }
        )
        rows[0]["updatedAt"] = "2026-12-12T10:00:00Z"
        refreshed = adapter.list_sessions(r"D:\workspace\projects\conflua")
        # Ordered newest updatedAt first rather than by UUID string
        assert [item.id for item in refreshed] == [
            "33333333-3333-4333-8333-333333333333",
            "11111111-1111-4111-8111-111111111111",
        ]
        found_fresh = adapter.find_session("33333333-3333-4333-8333-333333333333")
        assert found_fresh is not None
        assert found_fresh.name == "Fresh External Agy Session"
        assert found_fresh.cwd == "D:/workspace/projects/conflua"
    finally:
        adapter.close()


def test_acp_list_models_singleflights_concurrent_cold_requests() -> None:
    started = Event()
    release = Event()

    class BlockingModelsDialect(StubAdapterDialect):
        def load_cli_models(
            self, command: Sequence[str], timeout: float, *, env: Mapping[str, str] | None = None
        ) -> tuple[AcpModelOption, ...]:
            del command, timeout, env
            self.cli_calls += 1
            started.set()
            assert release.wait(timeout=2.0)
            return (AcpModelOption(model_id="gemini-pro", name="Gemini Pro"),)

    dialect = BlockingModelsDialect()
    adapter = AcpRuntimeAdapter(
        dialect,
        launch_provider=lambda: AcpLaunchConfig(
            base_command=("agy", "acp", "--stdio"),
            worker_command=("agy", "acp", "--stdio"),
            timeout=5.0,
        ),
        conflua_url="http://127.0.0.1:9081",
        rpc_factory=ScriptedGenericRpc,  # type: ignore[arg-type]
    )
    try:
        with ThreadPoolExecutor(max_workers=2) as pool:
            first = pool.submit(adapter.list_models)
            assert started.wait(timeout=2.0)
            second = pool.submit(adapter.list_models)
            release.set()
            models_a = first.result(timeout=2.0)
            models_b = second.result(timeout=2.0)
        assert [item.model for item in models_a] == ["gemini-pro"]
        assert [item.model for item in models_b] == ["gemini-pro"]
        assert dialect.cli_calls == 1
    finally:
        adapter.close()


def test_acp_build_prompt_blocks_renders_slash_inline_and_deduplicates_skill_header(
    tmp_path: Path,
) -> None:
    from conflua.domain.rooms.models import McpServerReference, SkillReference
    from conflua.infrastructure.acp._helpers import build_prompt_blocks

    inline_only = QueueRequest(
        text="暂存并提交，/conflua:commit\n\nchannelId:ch1",
        workspace_path=str(tmp_path),
        capabilities=(SkillReference(id="s-inline", name="conflua:commit"),),
        body_template="暂存并提交，[conflua:commit](skill:s-inline)",
        metadata_line="channelId:ch1",
        inline_skill_ids=frozenset({"s-inline"}),
    )
    assert build_prompt_blocks(inline_only) == [
        {"type": "text", "text": "暂存并提交，/conflua:commit\n\nchannelId:ch1"}
    ]
    assert build_prompt_blocks(inline_only, prompt_prefix="SYSTEM") == [
        {"type": "text", "text": "SYSTEM\n\n暂存并提交，/conflua:commit\n\nchannelId:ch1"}
    ]

    mixed = QueueRequest(
        text="检查 /conflua:check\n\nchannelId:ch1",
        workspace_path=str(tmp_path),
        capabilities=(
            SkillReference(id="s-inline", name="conflua:check"),
            SkillReference(id="s-extra", name="conflua:lead"),
            McpServerReference(id="m1", name="github"),
        ),
        body_template="检查 [conflua:check](skill:s-inline)",
        metadata_line="channelId:ch1",
        inline_skill_ids=frozenset({"s-inline"}),
    )
    assert build_prompt_blocks(mixed) == [
        {
            "type": "text",
            "text": (
                "技能参考：/conflua:lead\nMCP 参考：github\n\n检查 /conflua:check\n\nchannelId:ch1"
            ),
        }
    ]
