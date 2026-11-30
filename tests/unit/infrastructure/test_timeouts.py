from __future__ import annotations

import subprocess
from collections.abc import Callable, Mapping, Sequence
from concurrent.futures import Future
from concurrent.futures import wait as real_wait
from typing import Any
from unittest.mock import MagicMock, Mock

import pytest

from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.acp.dialect import AcpOpenState
from conflua.infrastructure.acp.models import AcpModelOption
from conflua.infrastructure.acp.session import ManagedAcpSession
from conflua.infrastructure.codex import rpc as codex_rpc_module
from conflua.infrastructure.git.worktrees import GitWorktrees
from conflua.infrastructure.timeouts import (
    ACP_CANCEL_MAX_TIMEOUT_SECONDS,
    ACP_CLOSE_TIMEOUT_SECONDS,
    CODEX_CONFIG_COMMAND_TIMEOUT_SECONDS,
    GIT_WORKTREE_TIMEOUT_SECONDS,
    codex_daemon_restart_timeout,
    codex_daemon_start_timeout,
)


def test_infrastructure_timeout_constants() -> None:
    assert GIT_WORKTREE_TIMEOUT_SECONDS == 30.0
    assert CODEX_CONFIG_COMMAND_TIMEOUT_SECONDS == 8.0
    assert ACP_CANCEL_MAX_TIMEOUT_SECONDS == 5.0
    assert ACP_CLOSE_TIMEOUT_SECONDS == 5.0


@pytest.mark.parametrize(
    ("rpc_timeout", "expected"),
    [
        (1.0, 10.0),
        (10.0, 10.0),
        (22.5, 22.5),
        (30.0, 30.0),
        (60.0, 30.0),
    ],
)
def test_codex_daemon_start_timeout_bounds(rpc_timeout: float, expected: float) -> None:
    assert codex_daemon_start_timeout(rpc_timeout) == expected


@pytest.mark.parametrize(
    ("rpc_timeout", "expected"),
    [
        (5.0, 30.0),
        (20.0, 30.0),
        (30.0, 45.0),
        (35.0, 52.5),
        (40.0, 55.0),
        (120.0, 55.0),
    ],
)
def test_codex_daemon_restart_timeout_stays_below_client_runtime(
    rpc_timeout: float, expected: float
) -> None:
    resolved = codex_daemon_restart_timeout(rpc_timeout)
    assert resolved == expected
    assert resolved < 60.0


def test_git_worktrees_run_uses_shared_timeout(monkeypatch: pytest.MonkeyPatch) -> None:
    run = Mock(return_value=subprocess.CompletedProcess([], 0, "ok\n", ""))
    monkeypatch.setattr("conflua.infrastructure.git.worktrees.subprocess.run", run)

    assert GitWorktrees.run("d:/repo", "status") == "ok"
    assert run.call_args.kwargs["timeout"] == GIT_WORKTREE_TIMEOUT_SECONDS


def test_write_codex_config_uses_default_command_timeout(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    rpc = MagicMock()
    rpc.__enter__.return_value = rpc
    rpc.__exit__.return_value = None
    rpc.call.side_effect = [{}, {"status": "ok"}]
    client_cls = Mock(return_value=rpc)
    monkeypatch.setattr(codex_rpc_module, "AcpRpcClient", client_cls)
    monkeypatch.setattr(codex_rpc_module, "resolve_codex_command", list)

    codex_rpc_module.write_codex_config("codex", "plugins.conflua.enabled", True)

    assert client_cls.call_args.kwargs["timeout"] == CODEX_CONFIG_COMMAND_TIMEOUT_SECONDS
    assert all(
        call_item.kwargs["timeout"] == CODEX_CONFIG_COMMAND_TIMEOUT_SECONDS
        for call_item in rpc.call.call_args_list
    )


def test_managed_acp_session_uses_shared_cancel_and_close_timeouts(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    recorded_calls: list[tuple[str, dict[str, Any], float | None]] = []

    class FakeRpc:
        def __init__(
            self,
            _command: Sequence[str],
            _timeout: float,
            *,
            env: Mapping[str, str] | None = None,
            on_notification: Callable[[str, dict[str, Any]], None] | None = None,
            on_request: Callable[[str, dict[str, Any]], dict[str, Any]] | None = None,
            on_close: Callable[[], None] | None = None,
        ) -> None:
            del env, on_notification, on_request, on_close
            self.is_alive = False
            self.prompt_future: Future[dict[str, Any]] = Future()

        def start(self) -> None:
            self.is_alive = True

        def call(
            self, method: str, params: dict[str, Any], *, timeout: float | None = None
        ) -> dict[str, Any]:
            recorded_calls.append((method, dict(params), timeout))
            return {}

        def send_request(
            self, method: str, params: dict[str, Any]
        ) -> tuple[int, Future[dict[str, Any]]]:
            recorded_calls.append((method, dict(params), None))
            return 1, self.prompt_future

        def notify(self, method: str, params: dict[str, Any]) -> None:
            del method, params
            self.prompt_future.set_result({"stopReason": "cancelled"})

        def close(self) -> None:
            self.is_alive = False

    class FakeDialect:
        runtime: AgentRuntime = "antigravity"
        display_name = "DemoACP"
        unavailable_error_code = "demo_unavailable"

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
            _init_result: dict[str, Any],
            _resume_result: dict[str, Any],
        ) -> AcpOpenState:
            return AcpOpenState(
                current_model_id="demo-model",
                available_models=(AcpModelOption("demo-model", "Demo"),),
            )

        def apply_mode(self, *_args: object, **_kwargs: object) -> None:
            raise AssertionError("not used")

        def apply_model_and_effort(self, *_args: object, **_kwargs: object) -> Any:
            raise AssertionError("not used")

    created: list[FakeRpc] = []

    def factory(command: Sequence[str], timeout: float, **kwargs: Any) -> FakeRpc:
        client = FakeRpc(command, timeout, **kwargs)
        created.append(client)
        return client

    session = ManagedAcpSession(
        session_id="11111111-1111-1111-1111-111111111111",
        cwd="d:/project",
        command=["demo-acp", "--stdio"],
        timeout=30.0,
        dialect=FakeDialect(),  # type: ignore[arg-type]
        mcp_server={"name": "conflua", "command": "conflua", "args": ["mcp"], "env": []},
        rpc_factory=factory,  # type: ignore[arg-type]
    )
    session.open()
    session.submit_prompt([{"type": "text", "text": "hello"}])

    observed_wait_timeouts: list[float | None] = []

    def spy_wait(
        futures: Sequence[Future[dict[str, Any]]], *, timeout: float | None = None
    ) -> tuple[set[Future[dict[str, Any]]], set[Future[dict[str, Any]]]]:
        observed_wait_timeouts.append(timeout)
        return real_wait(futures, timeout=timeout)

    monkeypatch.setattr("conflua.infrastructure.acp.session.wait_futures", spy_wait)
    result = session.cancel(timeout=25.0)
    assert result.status == "interrupted"
    assert observed_wait_timeouts == [ACP_CANCEL_MAX_TIMEOUT_SECONDS]

    session.close(close_remote=True)
    assert (
        "session/close",
        {"sessionId": session.session_id},
        ACP_CLOSE_TIMEOUT_SECONDS,
    ) in recorded_calls
    assert not created[0].is_alive
