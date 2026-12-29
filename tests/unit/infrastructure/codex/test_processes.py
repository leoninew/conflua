import os
import subprocess
from pathlib import Path
from unittest.mock import Mock

import pytest

from conflua.application.errors.members import SessionUnavailableError
from conflua.application.runtimes.ports import CodexRuntimeConfig
from conflua.infrastructure.codex.driver import CodexDriver
from conflua.infrastructure.codex.errors import CodexDaemonNotRunningError
from conflua.infrastructure.codex.processes import (
    resumed_session_id,
    resumed_session_ids_in_directory,
)
from conflua.infrastructure.codex.rpc import (
    PersistentProxyRpc,
    _ProxyTransport,
    restart_codex_daemon,
    start_codex_daemon,
)
from conflua.infrastructure.timeouts import (
    codex_daemon_restart_timeout,
    codex_daemon_start_timeout,
)


def test_restart_codex_daemon_with_proxy_environment(monkeypatch: pytest.MonkeyPatch) -> None:
    proxy = "http://127.0.0.1:7890"
    run = Mock()
    monkeypatch.setenv("NO_PROXY", "localhost")
    monkeypatch.setattr("conflua.infrastructure.codex.rpc._launch_command", list)
    monkeypatch.setattr("conflua.infrastructure.codex.rpc.subprocess.run", run)
    config = CodexRuntimeConfig(("codex", "app-server", "proxy"), 5, https_proxy=proxy)

    restart_codex_daemon(config)

    run.assert_called_once()
    command = run.call_args.args[0]
    env = run.call_args.kwargs["env"]
    assert command == ["codex", "app-server", "daemon", "restart"]
    assert run.call_args.kwargs["timeout"] == codex_daemon_restart_timeout(5) == 30.0
    assert env["HTTPS_PROXY"] == env["https_proxy"] == proxy
    assert env["NO_PROXY"] == "localhost"


@pytest.mark.parametrize(
    ("rpc_timeout", "expected_start_timeout", "expected_restart_timeout"),
    [
        (5.0, 10.0, 30.0),
        (25.0, 25.0, 37.5),
        (30.0, 30.0, 45.0),
        (60.0, 30.0, 55.0),
    ],
)
def test_codex_daemon_commands_forward_derived_timeouts(
    monkeypatch: pytest.MonkeyPatch,
    rpc_timeout: float,
    expected_start_timeout: float,
    expected_restart_timeout: float,
) -> None:
    run = Mock(return_value=subprocess.CompletedProcess([], 0, b"", b""))
    monkeypatch.setattr("conflua.infrastructure.codex.rpc._launch_command", list)
    monkeypatch.setattr("conflua.infrastructure.codex.rpc.subprocess.run", run)
    config = CodexRuntimeConfig(("codex", "app-server", "proxy"), rpc_timeout)

    assert start_codex_daemon(config) is True
    assert run.call_args.kwargs["timeout"] == expected_start_timeout

    restart_codex_daemon(config)
    assert run.call_args.kwargs["timeout"] == expected_restart_timeout


def test_proxy_transport_and_codex_driver_forward_proxy_env(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    proxy = "http://127.0.0.1:7890"
    popen_envs: list[dict[str, str] | None] = []
    monkeypatch.delenv("HTTPS_PROXY", raising=False)
    monkeypatch.delenv("https_proxy", raising=False)
    monkeypatch.setenv("NO_PROXY", "localhost")
    monkeypatch.setenv("ORCA_PANE_KEY", "pane-leak")
    monkeypatch.setenv("TERM_PROGRAM", "Orca")
    monkeypatch.setenv("TERM_PROGRAM_VERSION", "1.0.0")
    monkeypatch.setattr("conflua.infrastructure.codex.rpc._launch_command", list)

    def fake_popen(*_args: object, **kwargs: object) -> object:
        popen_envs.append(kwargs.get("env"))  # type: ignore[arg-type]
        raise RuntimeError("stop before socketpair")

    monkeypatch.setattr("conflua.infrastructure.codex.rpc.subprocess.Popen", fake_popen)

    with pytest.raises(RuntimeError, match="stop before socketpair"):
        _ProxyTransport(["codex", "app-server", "proxy"], 5).open()
    with pytest.raises(RuntimeError, match="stop before socketpair"):
        _ProxyTransport(
            ["codex", "app-server", "proxy"],
            5,
            env={"HTTPS_PROXY": proxy, "https_proxy": proxy},
        ).open()

    assert popen_envs[0] is not None
    assert popen_envs[0]["NO_PROXY"] == "localhost"
    assert "HTTPS_PROXY" not in popen_envs[0]
    assert not any(key.upper().startswith("ORCA_") for key in popen_envs[0])
    assert not any(key.upper() in {"TERM_PROGRAM", "TERM_PROGRAM_VERSION"} for key in popen_envs[0])
    assert popen_envs[1] is not None
    assert popen_envs[1]["HTTPS_PROXY"] == popen_envs[1]["https_proxy"] == proxy
    assert popen_envs[1]["NO_PROXY"] == "localhost"
    assert not any(key.upper().startswith("ORCA_") for key in popen_envs[1])
    assert not any(key.upper() in {"TERM_PROGRAM", "TERM_PROGRAM_VERSION"} for key in popen_envs[1])

    proxy_calls: list[dict[str, object]] = []
    fake_rpc = Mock()
    fake_rpc.__enter__ = Mock(return_value=fake_rpc)
    fake_rpc.__exit__ = Mock(return_value=False)

    def fake_proxy_rpc(command: list[str], timeout: float, **kwargs: object) -> Mock:
        proxy_calls.append({"command": command, "timeout": timeout, **kwargs})
        return fake_rpc

    monkeypatch.setattr("conflua.infrastructure.codex.driver.ProxyRpc", fake_proxy_rpc)
    driver = CodexDriver(
        ["codex", "app-server", "proxy"],
        5,
        config_provider=lambda: CodexRuntimeConfig(
            ("codex", "app-server", "proxy"), 5, https_proxy=proxy
        ),
    )
    with driver._rpc() as rpc:
        assert rpc is fake_rpc
    assert proxy_calls == [
        {
            "command": ["codex", "app-server", "proxy"],
            "timeout": 5,
            "env": {"HTTPS_PROXY": proxy, "https_proxy": proxy},
        }
    ]

    persistent_calls: list[dict[str, object]] = []
    fake_persistent = Mock(spec=PersistentProxyRpc, is_alive=True)

    def fake_persistent_rpc(command: tuple[str, ...], timeout: float, **kwargs: object) -> Mock:
        persistent_calls.append({"command": command, "timeout": timeout, **kwargs})
        return fake_persistent

    persistent_driver = CodexDriver(
        ["codex", "app-server", "proxy"],
        5,
        config_provider=lambda: CodexRuntimeConfig(
            ("codex", "app-server", "proxy"), 5, https_proxy=proxy
        ),
        persistent=True,
        persistent_rpc_factory=fake_persistent_rpc,
    )
    with persistent_driver._rpc() as rpc:
        assert rpc is fake_persistent
    assert persistent_calls[0]["env"] == {"HTTPS_PROXY": proxy, "https_proxy": proxy}


def test_resumed_session_id_reads_codex_resume_command() -> None:
    assert (
        resumed_session_id(
            ["codex.exe", "--model", "gpt-5", "resume", "01234567-89ab-cdef-0123-456789abcdef"]
        )
        == "01234567-89ab-cdef-0123-456789abcdef"
    )


def test_resumed_session_id_ignores_non_resume_commands() -> None:
    assert resumed_session_id(["codex.exe", "app-server", "proxy"]) is None
    assert resumed_session_id(["codex.exe", "--yolo"]) is None
    assert resumed_session_id(["codex.exe", "resume", "latest"]) is None


def test_resumed_session_ids_require_resume_process_in_requested_directory(
    tmp_path: Path,
) -> None:
    session_id = "01234567-89ab-cdef-0123-456789abcdef"
    observations = [
        (str(tmp_path), ["codex.exe", "resume", session_id]),
        (str(tmp_path.parent), ["codex.exe", "resume", session_id]),
        (str(tmp_path), ["codex.exe", "app-server", "proxy"]),
        (str(tmp_path), ["node.exe", "resume", session_id]),
    ]

    assert resumed_session_ids_in_directory(observations, str(tmp_path)) == {session_id}


def test_session_metadata_preserves_working_directory() -> None:
    session = CodexDriver(["unused"], 1)._session(
        {
            "id": "original-id",
            "modelProvider": "codex",
            "name": "Review",
            "cwd": "D:/workspace/projects/conflua",
            "status": {"type": "notLoaded"},
        }
    )

    assert session.cwd == "D:/workspace/projects/conflua"


def test_start_codex_daemon_runs_start_command_and_handles_failures(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    proxy = "http://127.0.0.1:7890"
    monkeypatch.setattr("conflua.infrastructure.codex.rpc._launch_command", list)
    custom_run = Mock()
    monkeypatch.setattr("conflua.infrastructure.codex.rpc.subprocess.run", custom_run)

    assert start_codex_daemon(CodexRuntimeConfig(("codex", "acp"), 5)) is False
    custom_run.assert_not_called()

    ok_run = Mock(return_value=subprocess.CompletedProcess([], 0, b"", b""))
    monkeypatch.setattr("conflua.infrastructure.codex.rpc.subprocess.run", ok_run)
    assert (
        start_codex_daemon(
            CodexRuntimeConfig(("codex", "app-server", "proxy"), 5, https_proxy=proxy)
        )
        is True
    )
    assert ok_run.call_args.args[0] == ["codex", "app-server", "daemon", "start"]
    assert ok_run.call_args.kwargs["timeout"] == codex_daemon_start_timeout(5) == 10.0
    assert ok_run.call_args.kwargs["env"]["HTTPS_PROXY"] == proxy

    fail_run = Mock(
        return_value=subprocess.CompletedProcess([], 1, b"", b"unknown subcommand 'daemon'")
    )
    monkeypatch.setattr("conflua.infrastructure.codex.rpc.subprocess.run", fail_run)
    assert start_codex_daemon(CodexRuntimeConfig(("codex", "app-server", "proxy"), 5)) is False


def test_proxy_transport_classifies_daemon_socket_failure_with_stderr_summary(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    in_r, in_w = os.pipe()
    out_r, out_w = os.pipe()
    err_r, err_w = os.pipe()
    os.close(in_r)
    os.close(out_w)
    os.write(
        err_w,
        b"Error: failed to connect to socket\n"
        b"Caused by:\n    No connection could be made (os error 10061)\n",
    )
    os.close(err_w)

    fake_process = Mock(
        stdin=os.fdopen(in_w, "wb"),
        stdout=os.fdopen(out_r, "rb"),
        stderr=os.fdopen(err_r, "rb"),
        returncode=1,
    )
    fake_process.poll.return_value = 1
    fake_process.wait.return_value = 1
    monkeypatch.setattr("conflua.infrastructure.codex.rpc._launch_command", list)
    monkeypatch.setattr(
        "conflua.infrastructure.codex.rpc.subprocess.Popen",
        lambda *_args, **_kwargs: fake_process,
    )
    transport = _ProxyTransport(["codex", "app-server", "proxy"], 5)

    with pytest.raises(CodexDaemonNotRunningError, match="os error 10061") as caught:
        transport.open()
    assert caught.value.__cause__ is None
    assert transport.process is None


def test_codex_driver_lazy_starts_daemon_and_applies_failure_cooldown(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    attempts = 0
    fake_rpc = Mock()
    fake_rpc.call.return_value = {"data": [], "nextCursor": None}

    class FakeProxyRpc:
        def __init__(self, *_args: object, **_kwargs: object) -> None:
            pass

        def __enter__(self) -> Mock:
            nonlocal attempts
            attempts += 1
            if attempts == 1:
                raise CodexDaemonNotRunningError("Codex 共享 daemon 未运行")
            return fake_rpc

        def __exit__(self, *_args: object) -> None:
            return None

    monkeypatch.setattr("conflua.infrastructure.codex.driver.ProxyRpc", FakeProxyRpc)
    starter = Mock(return_value=True)
    driver = CodexDriver(
        ["codex", "app-server", "proxy"],
        5,
        daemon_starter=starter,
    )

    assert driver.list_models() == []
    assert attempts == 2
    starter.assert_called_once()

    persistent_attempts = 0
    persistent_client = Mock(spec=PersistentProxyRpc, is_alive=True)
    persistent_client.call.return_value = {"data": [], "nextCursor": None}

    def start_or_fail() -> Mock:
        nonlocal persistent_attempts
        persistent_attempts += 1
        if persistent_attempts == 1:
            raise CodexDaemonNotRunningError("Codex 共享 daemon 未运行")
        return persistent_client

    persistent_client.start.side_effect = start_or_fail
    persistent_starter = Mock(return_value=True)
    persistent_driver = CodexDriver(
        ["codex", "app-server", "proxy"],
        5,
        persistent=True,
        persistent_rpc_factory=lambda *_args, **_kwargs: persistent_client,
        daemon_starter=persistent_starter,
    )

    assert persistent_driver.list_models() == []
    assert persistent_attempts == 2
    persistent_starter.assert_called_once()

    failing_starter = Mock(return_value=False)

    class AlwaysDownProxyRpc:
        def __init__(self, *_args: object, **_kwargs: object) -> None:
            pass

        def __enter__(self) -> Mock:
            raise CodexDaemonNotRunningError("Codex 共享 daemon 未运行")

        def __exit__(self, *_args: object) -> None:
            return None

    monkeypatch.setattr("conflua.infrastructure.codex.driver.ProxyRpc", AlwaysDownProxyRpc)
    cooldown_driver = CodexDriver(
        ["codex", "app-server", "proxy"],
        5,
        daemon_starter=failing_starter,
    )
    with pytest.raises(SessionUnavailableError):
        cooldown_driver.list_models()
    with pytest.raises(SessionUnavailableError):
        cooldown_driver.list_models()
    failing_starter.assert_called_once()

    custom_starter = Mock(return_value=True)
    custom_driver = CodexDriver(["unused"], 5, daemon_starter=custom_starter)
    with pytest.raises(SessionUnavailableError):
        custom_driver.list_models()
    custom_starter.assert_not_called()
