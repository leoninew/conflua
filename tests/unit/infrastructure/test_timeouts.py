from __future__ import annotations

import subprocess
from unittest.mock import MagicMock, Mock

import pytest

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
