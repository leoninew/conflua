from __future__ import annotations

from collections.abc import Iterator
from contextlib import contextmanager
from typing import Any, cast
from unittest.mock import Mock

import pytest

from conflua.application.dto.members import SessionInfo
from conflua.application.errors.members import SessionResumeRejectedError
from conflua.infrastructure.codex.driver import CodexDriver
from conflua.infrastructure.codex.errors import RpcRejectedError
from conflua.infrastructure.codex.rpc import PersistentProxyRpc


class _ScriptedCodexRpc:
    def __init__(self, responses: dict[str, Any]) -> None:
        self.responses = responses
        self.calls: list[tuple[str, dict[str, Any]]] = []
        self.timeouts: list[tuple[str, float | None]] = []

    def call(
        self, method: str, params: dict[str, Any], *, timeout: float | None = None
    ) -> dict[str, Any]:
        self.calls.append((method, dict(params)))
        self.timeouts.append((method, timeout))
        handler = self.responses[method]
        if callable(handler):
            return cast(dict[str, Any], handler(params))
        if isinstance(handler, Exception):
            raise handler
        return cast(dict[str, Any], handler)


def _driver_with_rpc(rpc: _ScriptedCodexRpc, *, persistent: bool = False) -> CodexDriver:
    driver = CodexDriver(["codex"], 5.0, persistent=persistent)

    @contextmanager
    def fake_rpc(
        _config: object = None, *, deadline: float | None = None
    ) -> Iterator[_ScriptedCodexRpc]:
        del _config, deadline
        yield rpc

    driver._rpc = fake_rpc  # type: ignore[assignment,method-assign]
    return driver


def test_session_info_offline_semantics() -> None:
    info = SessionInfo(
        id="0194f1c1-1111-7000-8000-000000000001",
        provider="antigravity",
        runtime="antigravity",
        name="Dormant",
        status="offline",
    )
    assert info.usable is True
    assert info.presence == "offline"
    assert info.unavailable_reason is None
    assert info.unavailable_reason_code is None


def test_codex_resume_session_resumes_unloaded_thread() -> None:
    sid = "0194f1c1-1111-7000-8000-000000000001"
    rpc = _ScriptedCodexRpc(
        {
            "thread/read": {
                "thread": {
                    "id": sid,
                    "modelProvider": "openai",
                    "name": "Worker",
                    "status": {"type": "notLoaded"},
                    "model": "gpt-5.4",
                    "cwd": "D:/project",
                }
            },
            "thread/list": lambda params: {"data": [], "nextCursor": None},
            "thread/resume": {
                "thread": {
                    "id": sid,
                    "modelProvider": "openai",
                    "name": "Worker",
                    "status": {"type": "idle"},
                    "model": "gpt-5.4",
                    "cwd": "D:/project",
                }
            },
        }
    )
    driver = _driver_with_rpc(rpc, persistent=True)

    info = driver.resume_session(sid, cwd="D:/project")

    assert info.id == sid
    assert info.status == "idle"
    assert info.presence == "available"
    assert ("thread/resume", {"threadId": sid, "excludeTurns": True}) in rpc.calls


def test_codex_resume_session_is_idempotent_when_already_loaded() -> None:
    sid = "0194f1c1-1111-7000-8000-000000000002"
    rpc = _ScriptedCodexRpc(
        {
            "thread/read": {
                "thread": {
                    "id": sid,
                    "modelProvider": "openai",
                    "name": "Busy Worker",
                    "status": {"type": "active"},
                    "model": "gpt-5.4",
                }
            },
            "thread/list": lambda params: {"data": [], "nextCursor": None},
        }
    )
    driver = _driver_with_rpc(rpc, persistent=False)

    info = driver.resume_session(sid)

    assert info.status == "active"
    assert info.presence == "busy"
    assert all(method != "thread/resume" for method, _ in rpc.calls)


def test_codex_resume_session_unarchives_and_resumes_archived_thread() -> None:
    sid = "0194f1c1-1111-7000-8000-000000000004"
    rpc = _ScriptedCodexRpc(
        {
            "thread/read": RpcRejectedError("archived thread not loaded", -32602),
            "thread/list": lambda params: {
                "data": [
                    {
                        "id": sid,
                        "modelProvider": "openai",
                        "name": "Archived Worker",
                        "status": {"type": "notLoaded"},
                    }
                ]
                if params.get("archived")
                else [],
                "nextCursor": None,
            },
            "thread/unarchive": {
                "thread": {
                    "id": sid,
                    "modelProvider": "openai",
                    "name": "Archived Worker",
                    "status": {"type": "notLoaded"},
                }
            },
            "thread/resume": {
                "thread": {
                    "id": sid,
                    "modelProvider": "openai",
                    "name": "Archived Worker",
                    "status": {"type": "idle"},
                    "model": "gpt-5.4",
                }
            },
        }
    )
    driver = _driver_with_rpc(rpc, persistent=True)

    info = driver.resume_session(sid)

    assert info.id == sid
    assert info.status == "idle"
    assert info.presence == "available"
    assert [method for method, _ in rpc.calls] == [
        "thread/read",
        "thread/list",
        "thread/unarchive",
        "thread/resume",
    ]
    assert all(timeout is not None and 0 < timeout <= 5.0 for _, timeout in rpc.timeouts)


def test_codex_resume_session_propagates_budget_without_mutating_persistent_timeout() -> None:
    sid = "0194f1c1-1111-7000-8000-000000000005"
    client = Mock(spec=PersistentProxyRpc, timeout=120.0)
    client.call.return_value = {
        "thread": {"id": sid, "modelProvider": "openai", "status": {"type": "idle"}}
    }

    driver = CodexDriver(
        ["codex", "app-server", "proxy"],
        120.0,
        persistent=True,
        persistent_rpc_factory=Mock(return_value=client),
    )
    try:
        info = driver.resume_session(sid)
        assert info.id == sid
        assert info.status == "idle"
        assert client.timeout == 120.0
        budgets = [
            call.kwargs["timeout"] for call in [client.start.call_args, *client.call.call_args_list]
        ]
        assert 0 < min(budgets) <= max(budgets) < 60
        assert budgets == sorted(budgets, reverse=True)
    finally:
        driver.close()


@pytest.mark.parametrize(
    ("read_result", "archived_rows", "expected_code"),
    [
        (
            RpcRejectedError("not found", -32602),
            [],
            "session_not_found",
        ),
        (
            {
                "thread": {
                    "id": "0194f1c1-1111-7000-8000-000000000003",
                    "modelProvider": "openai",
                    "name": "Broken",
                    "status": {"type": "systemError"},
                }
            },
            [],
            "session_error",
        ),
    ],
)
def test_codex_resume_session_rejects_missing_and_errored_threads(
    read_result: Any, archived_rows: list[dict[str, Any]], expected_code: str
) -> None:
    sid = "0194f1c1-1111-7000-8000-000000000003"
    rpc = _ScriptedCodexRpc(
        {
            "thread/read": read_result,
            "thread/list": lambda params: {
                "data": archived_rows if params.get("archived") else [],
                "nextCursor": None,
            },
        }
    )
    driver = _driver_with_rpc(rpc)

    with pytest.raises(SessionResumeRejectedError) as caught:
        driver.resume_session(sid)

    assert caught.value.code == expected_code
