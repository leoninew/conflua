from pathlib import Path
from unittest.mock import Mock

import pytest

from conflua.application.runtimes.ports import CodexRuntimeConfig
from conflua.infrastructure.codex.driver import CodexDriver
from conflua.infrastructure.codex.processes import (
    resumed_session_id,
    resumed_session_ids_in_directory,
)
from conflua.infrastructure.codex.rpc import (
    PersistentProxyRpc,
    _ProxyTransport,
    restart_codex_daemon,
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
    assert env["HTTPS_PROXY"] == env["https_proxy"] == proxy
    assert env["NO_PROXY"] == "localhost"


def test_proxy_transport_and_codex_driver_forward_proxy_env(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    proxy = "http://127.0.0.1:7890"
    popen_envs: list[dict[str, str] | None] = []
    monkeypatch.setenv("NO_PROXY", "localhost")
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

    assert popen_envs[0] is None
    assert popen_envs[1] is not None
    assert popen_envs[1]["HTTPS_PROXY"] == popen_envs[1]["https_proxy"] == proxy
    assert popen_envs[1]["NO_PROXY"] == "localhost"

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
            "cwd": "D:/SourceCodes/mywork/conflua",
            "status": {"type": "notLoaded"},
        }
    )

    assert session.cwd == "D:/SourceCodes/mywork/conflua"
