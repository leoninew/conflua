from __future__ import annotations

import base64
import subprocess
from collections.abc import Callable, Mapping, Sequence
from concurrent.futures import Future
from pathlib import Path
from typing import Any
from unittest.mock import Mock

import pytest

from conflua.application.dto.delivery import DeliveryImage, DirectReceipt, QueueRequest
from conflua.application.dto.preferences import AntigravityPermission
from conflua.application.errors.members import SessionCloseRejectedError, SessionResumeRejectedError
from conflua.application.runtimes.ports import AntigravityRuntimeConfig
from conflua.domain.rooms.models import SkillReference
from conflua.infrastructure.antigravity.driver import (
    AntigravityRuntimeAdapter,
    permission_launch_options,
)
from conflua.infrastructure.antigravity.models import parse_cli_models_output
from conflua.infrastructure.runtimes.hosted import CONFLUA_SYSTEM_PROMPT_APPEND


@pytest.mark.parametrize(
    ("permission", "expected_flags", "expected_mode"),
    [
        ("full-access", ["--dangerously-skip-permissions"], None),
        ("sandbox-auto", ["--sandbox"], "auto"),
        ("accept-edits", [], "accept-edits"),
        ("plan", [], "plan"),
    ],
)
def test_permission_launch_options(
    permission: AntigravityPermission, expected_flags: list[str], expected_mode: str | None
) -> None:
    assert permission_launch_options(permission) == (expected_flags, expected_mode)


def test_parse_cli_models_output() -> None:
    stdout = (
        "Fetching models...\n"
        "gemini-4-neon-high\tGemini 4 Neon (High)\n"
        "gemini-4-neon-xhigh\tGemini 4 Neon (XHigh)\n"
        "gemini-4-neon-medium\tGemini 4 Neon (Medium)\n"
        "gemini-4-neon-low\tGemini 4 Neon (Low)\n"
        "gemini-pro-orchestrator-neon\tOrchestrator (Neon)\n"
        "gpt-oss-120b-medium\tGPT-OSS 120B (Medium)\n"
        "invalid line without tab\n"
    )
    parsed = parse_cli_models_output(stdout)
    assert [m.model_id for m in parsed] == [
        "gemini-4-neon",
        "gemini-pro-orchestrator-neon",
        "gpt-oss-120b-medium",
    ]
    assert parsed[0].name == "Gemini 4 Neon"
    assert parsed[0].default_reasoning_effort == "high"
    assert parsed[0].supported_reasoning_efforts == ("low", "medium", "high", "xhigh")
    assert parsed[1].supported_reasoning_efforts == ()
    assert parsed[2].name == "GPT-OSS 120B (Medium)"
    assert parsed[2].supported_reasoning_efforts == ()


class ScriptedAcpRpc:
    """In-memory stand-in for AcpRpcClient capturing every launch and RPC call."""

    def __init__(
        self,
        command: Sequence[str],
        timeout: float,
        *,
        env: Mapping[str, str] | None = None,
        on_notification: Callable[[str, dict[str, Any]], None] | None = None,
        on_request: Callable[[str, dict[str, Any]], dict[str, Any]] | None = None,
        on_close: Callable[[], None] | None = None,
        allocated_id: str = "22222222-2222-2222-2222-222222222222",
        sessions_list: list[dict[str, Any]] | None = None,
    ) -> None:
        self.command = list(command)
        self.timeout = timeout
        self.env = dict(env or {})
        self.on_notification = on_notification
        self.on_request = on_request
        self.on_close = on_close
        self.allocated_id = allocated_id
        self.sessions_list = sessions_list or []
        self.alive = False
        self.counter = 0
        self.calls: list[tuple[str, dict[str, Any]]] = []
        self.notifications: list[tuple[str, dict[str, Any]]] = []
        self.prompts: list[dict[str, Any]] = []

    @property
    def is_alive(self) -> bool:
        return self.alive

    def start(self) -> None:
        self.alive = True

    def __enter__(self) -> ScriptedAcpRpc:
        self.start()
        return self

    def __exit__(self, *args: object) -> None:
        self.close()

    def call(
        self, method: str, params: dict[str, Any], *, timeout: float | None = None
    ) -> dict[str, Any]:
        del timeout
        payload = dict(params)
        self.calls.append((method, payload))
        if method == "initialize":
            return {"protocolVersion": 1, "agentCapabilities": {"loadSession": True}}
        if method == "session/new":
            return {
                "sessionId": self.allocated_id,
                "models": {
                    "currentModelId": "gemini-3-flash",
                    "availableModels": [
                        {"modelId": "gemini-3-flash", "name": "Gemini 3 Flash"},
                        {"modelId": "gemini-3-pro", "name": "Gemini 3 Pro"},
                    ],
                },
            }
        if method == "session/resume":
            return {
                "sessionId": payload["sessionId"],
                "models": {
                    "currentModelId": "gemini-3-flash",
                    "availableModels": [
                        {"modelId": "gemini-3-flash", "name": "Gemini 3 Flash"},
                        {"modelId": "gemini-3-pro", "name": "Gemini 3 Pro"},
                    ],
                },
            }
        if method == "session/list":
            return {"sessions": self.sessions_list}
        if method in {"session/close", "session/set_config_option", "session/set_model"}:
            return {}
        raise AssertionError(f"Unexpected RPC method: {method}")

    def send_request(
        self, method: str, params: dict[str, Any]
    ) -> tuple[int, Future[dict[str, Any]]]:
        self.counter += 1
        payload = dict(params)
        self.calls.append((method, payload))
        self.prompts.append(payload)
        future: Future[dict[str, Any]] = Future()
        future.set_result({"stopReason": "end_turn"})
        return self.counter, future

    def notify(self, method: str, params: dict[str, Any]) -> None:
        self.notifications.append((method, dict(params)))

    def close(self) -> None:
        self.alive = False


def test_create_session_injects_mcp_env_system_prompt_mode_and_model(tmp_path: Path) -> None:
    launched: list[ScriptedAcpRpc] = []
    proxy = "http://127.0.0.1:7890"

    def factory(command: Sequence[str], timeout: float, **kwargs: Any) -> ScriptedAcpRpc:
        client = ScriptedAcpRpc(command, timeout, **kwargs)
        launched.append(client)
        return client

    adapter = AntigravityRuntimeAdapter(
        ["agy"],
        10.0,
        conflua_url="http://127.0.0.1:9081",
        config_provider=lambda: AntigravityRuntimeConfig(
            command=("agy",), timeout=10.0, permission="sandbox-auto", https_proxy=proxy
        ),
        rpc_factory=factory,  # type: ignore[arg-type]
    )
    try:
        info = adapter.create_session(str(tmp_path), "gemini-3-pro")
        assert info.id == "22222222-2222-2222-2222-222222222222"
        assert info.runtime == "antigravity"
        assert info.provider == "antigravity"
        assert info.model == "gemini-3-pro"

        assert len(launched) == 2
        alloc_rpc, worker_rpc = launched
        assert not alloc_rpc.is_alive
        assert worker_rpc.is_alive
        assert "--sandbox" in worker_rpc.command
        assert (
            alloc_rpc.env
            == worker_rpc.env
            == {
                "AGY_CLI_DISABLE_AUTO_UPDATE": "true",
                "HTTPS_PROXY": proxy,
                "https_proxy": proxy,
            }
        )

        resume_calls = [params for method, params in worker_rpc.calls if method == "session/resume"]
        assert len(resume_calls) == 1
        resume = resume_calls[0]
        assert resume["sessionId"] == info.id
        assert resume["_meta"] == {
            "antigravity": {"systemPrompt": {"append": CONFLUA_SYSTEM_PROMPT_APPEND}}
        }
        mcp_servers = resume["mcpServers"]
        assert len(mcp_servers) == 1
        assert mcp_servers[0]["name"] == "conflua"
        env_map = {entry["name"]: entry["value"] for entry in mcp_servers[0]["env"]}
        assert env_map["CONFLUA_SESSION_ID"] == info.id
        assert env_map["CONFLUA_URL"] == "http://127.0.0.1:9081"

        assert (
            "session/set_config_option",
            {"sessionId": info.id, "configId": "mode", "value": "auto"},
        ) in worker_rpc.calls
        assert (
            "session/set_model",
            {"sessionId": info.id, "modelId": "gemini-3-pro"},
        ) in worker_rpc.calls
    finally:
        adapter.close()
    assert not launched[-1].is_alive


@pytest.mark.parametrize("batch", [False, True])
def test_presence_cache_tracks_create_close_and_authoritative_lookup(
    tmp_path: Path, batch: bool
) -> None:
    session_id = "22222222-2222-2222-2222-222222222222"
    rows: list[dict[str, Any]] = []
    launched: list[ScriptedAcpRpc] = []

    def factory(command: Sequence[str], timeout: float, **kwargs: Any) -> ScriptedAcpRpc:
        client = ScriptedAcpRpc(command, timeout, sessions_list=rows, **kwargs)
        launched.append(client)
        return client

    adapter = AntigravityRuntimeAdapter(
        ["agy"],
        10.0,
        conflua_url="http://test.local",
        rpc_factory=factory,  # type: ignore[arg-type]
    )
    try:
        assert adapter.find_session(session_id) is None
        live = adapter.create_session(str(tmp_path), "gemini-3-pro")
        worker = launched[-1]
        rows.append({"sessionId": live.id, "title": "created", "cwd": str(tmp_path)})
        assert adapter.inspect_sessions([live.id, "unmanaged"], include_offline=False) == {
            live.id: live
        }
        assert len(launched) == 3
        worker.alive = False
        dead = (
            adapter.inspect_sessions([live.id, "unmanaged"], include_offline=False)[live.id]
            if batch
            else adapter.find_session(live.id)
        )
        assert dead is not None and not isinstance(dead, Exception)
        assert (dead.status, dead.name, dead.cwd) == ("offline", live.name, live.cwd)
        assert adapter.inspect_sessions([live.id], include_offline=False) == {}
        assert len(launched) == 3
        assert adapter.inspect(live.id).name == "created"
        rows.clear()
        with pytest.raises(SessionResumeRejectedError, match="不存在"):
            adapter.resume_session(live.id)
        rows.append({"sessionId": live.id, "title": "restored", "cwd": str(tmp_path)})
        assert adapter.list_sessions()[0].name == "restored"
        rows.clear()
        with pytest.raises(SessionCloseRejectedError, match="不存在"):
            adapter.close_session(live.id)
        rows.append({"sessionId": live.id, "title": "restored", "cwd": str(tmp_path)})
        assert adapter.close_session(live.id).status == "closed"
        rows.clear()
        assert adapter.find_session(live.id) is None
    finally:
        adapter.close()


def test_submit_lazy_recovery_images_and_skills(tmp_path: Path) -> None:
    launched: list[ScriptedAcpRpc] = []

    def factory(command: Sequence[str], timeout: float, **kwargs: Any) -> ScriptedAcpRpc:
        client = ScriptedAcpRpc(command, timeout, **kwargs)
        launched.append(client)
        return client

    adapter = AntigravityRuntimeAdapter(
        ["agy"],
        10.0,
        conflua_url="http://127.0.0.1:9081",
        rpc_factory=factory,  # type: ignore[arg-type]
    )
    img_path = tmp_path / "shot.png"
    img_bytes = b"\x89PNG\r\n\x1a\nfake"
    img_path.write_bytes(img_bytes)

    sid = "33333333-3333-3333-3333-333333333333"
    try:
        receipt = adapter.submit(
            sid,
            "client-msg-1",
            QueueRequest(
                text="Check screenshot",
                workspace_path=str(tmp_path),
                capabilities=(SkillReference(id="s1", name="dev-check"),),
                images=(DeliveryImage(path=str(img_path), media_type="image/png"),),
            ),
        )
        assert isinstance(receipt, DirectReceipt)
        assert receipt.item_id == "client-msg-1"
        assert len(launched) == 1
        assert "--dangerously-skip-permissions" in launched[0].command

        prompt_blocks = launched[0].prompts[0]["prompt"]
        assert prompt_blocks[0]["type"] == "text"
        assert "/dev-check" in prompt_blocks[0]["text"]
        assert "Check screenshot" in prompt_blocks[0]["text"]
        assert prompt_blocks[1] == {
            "type": "image",
            "data": base64.b64encode(img_bytes).decode("ascii"),
            "mimeType": "image/png",
        }

        closed = adapter.close_session(sid)
        assert closed.status == "closed"
        assert not launched[0].is_alive
    finally:
        adapter.close()


def test_list_models_falls_back_to_cli_and_caches(monkeypatch: pytest.MonkeyPatch) -> None:
    completed = subprocess.CompletedProcess(
        args=["agy", "models"],
        returncode=0,
        stdout="gemini-3-flash\tGemini 3 Flash\ngemini-3-pro\tGemini 3 Pro\n",
        stderr="",
    )
    run_mock = Mock(return_value=completed)
    monkeypatch.setattr("conflua.infrastructure.antigravity.dialect.subprocess.run", run_mock)
    monkeypatch.setattr(
        "conflua.infrastructure.antigravity.dialect.resolve_acp_command",
        lambda command, **_kwargs: [command[0], "models"],
    )

    adapter = AntigravityRuntimeAdapter(["agy"], 10.0)
    first = adapter.list_models()
    second = adapter.list_models()

    assert [m.model for m in first] == ["gemini-3-flash", "gemini-3-pro"]
    assert first[0].display_name == "Gemini 3 Flash"
    assert second == first
    run_mock.assert_called_once()


def test_create_session_applies_config_options_model_and_thought_level(tmp_path: Path) -> None:
    from conflua.application.errors.members import SessionCreationRejectedError

    class ConfigOptionsAcpRpc(ScriptedAcpRpc):
        def call(
            self, method: str, params: dict[str, Any], *, timeout: float | None = None
        ) -> dict[str, Any]:
            if method == "session/resume":
                self.calls.append((method, dict(params)))
                return {
                    "sessionId": params["sessionId"],
                    "models": {
                        "currentModelId": "gemini-4-neon-high",
                        "availableModels": [
                            {"modelId": "gemini-4-neon-high", "name": "Gemini 4 Neon (High)"},
                            {"modelId": "gemini-4-neon-low", "name": "Gemini 4 Neon (Low)"},
                            {"modelId": "claude-opus-5-5-low", "name": "Claude Opus 5.5 (Low)"},
                            {
                                "modelId": "claude-opus-5-5-medium",
                                "name": "Claude Opus 5.5 (Medium)",
                            },
                            {"modelId": "claude-opus-5-5-high", "name": "Claude Opus 5.5 (High)"},
                            {
                                "modelId": "gemini-pro-orchestrator-neon",
                                "name": "Orchestrator (Neon)",
                            },
                        ],
                    },
                    "configOptions": [
                        {
                            "id": "model",
                            "currentValue": "gemini-4-neon",
                            "options": [
                                {"value": "gemini-4-neon", "name": "Gemini 4 Neon"},
                                {"value": "claude-opus-5-5", "name": "Claude Opus 5.5"},
                                {
                                    "value": "gemini-pro-orchestrator-neon",
                                    "name": "Orchestrator (Neon)",
                                },
                            ],
                        },
                        {
                            "id": "thought_level",
                            "currentValue": "high",
                            "options": [
                                {"value": "low", "name": "Low"},
                                {"value": "high", "name": "High"},
                            ],
                        },
                    ],
                }
            if method == "session/set_config_option":
                self.calls.append((method, dict(params)))
                if params["configId"] == "model":
                    val = params["value"]
                    if val == "claude-opus-5-5":
                        return {
                            "configOptions": [
                                {
                                    "id": "model",
                                    "currentValue": "claude-opus-5-5",
                                    "options": [
                                        {"value": "gemini-4-neon", "name": "Gemini 4 Neon"},
                                        {"value": "claude-opus-5-5", "name": "Claude Opus 5.5"},
                                    ],
                                },
                                {
                                    "id": "thought_level",
                                    "currentValue": "high",
                                    "options": [
                                        {"value": "low", "name": "Low"},
                                        {"value": "medium", "name": "Medium"},
                                        {"value": "high", "name": "High"},
                                    ],
                                },
                            ]
                        }
                    if val == "gemini-pro-orchestrator-neon":
                        return {
                            "configOptions": [
                                {
                                    "id": "model",
                                    "currentValue": "gemini-pro-orchestrator-neon",
                                    "options": [
                                        {
                                            "value": "gemini-pro-orchestrator-neon",
                                            "name": "Orchestrator (Neon)",
                                        }
                                    ],
                                }
                            ]
                        }
                if params["configId"] == "thought_level":
                    return {
                        "configOptions": [
                            {
                                "id": "thought_level",
                                "currentValue": params["value"],
                                "options": [
                                    {"value": "low", "name": "Low"},
                                    {"value": "medium", "name": "Medium"},
                                    {"value": "high", "name": "High"},
                                ],
                            }
                        ]
                    }
                return {}
            return super().call(method, params, timeout=timeout)

    launched: list[ConfigOptionsAcpRpc] = []

    def factory(command: Sequence[str], timeout: float, **kwargs: Any) -> ConfigOptionsAcpRpc:
        client = ConfigOptionsAcpRpc(command, timeout, **kwargs)
        launched.append(client)
        return client

    adapter = AntigravityRuntimeAdapter(
        ["agy"],
        10.0,
        conflua_url="http://test.local",
        rpc_factory=factory,  # type: ignore[arg-type]
    )
    try:
        info = adapter.create_session(str(tmp_path), "claude-opus-5-5", reasoning_effort="medium")
        assert info.model == "claude-opus-5-5"
        assert info.reasoning_effort == "medium"
        worker_rpc = launched[-1]
        assert (
            "session/set_config_option",
            {"sessionId": info.id, "configId": "model", "value": "claude-opus-5-5"},
        ) in worker_rpc.calls
        assert (
            "session/set_config_option",
            {"sessionId": info.id, "configId": "thought_level", "value": "medium"},
        ) in worker_rpc.calls

        models = adapter.list_models()
        claude = next(item for item in models if item.model == "claude-opus-5-5")
        assert claude.supported_reasoning_efforts == ["low", "medium", "high"]

        from conflua.application.dto.session_models import UpdateSessionModel

        catalog = adapter.model_catalog(info.id)
        assert catalog.current_model == "claude-opus-5-5"
        assert catalog.current_reasoning_effort == "medium"

        updated = adapter.update_model(
            info.id,
            UpdateSessionModel(session_id=info.id, model="claude-opus-5-5", reasoning_effort="low"),
        )
        assert updated.current_model == "claude-opus-5-5"
        assert updated.current_reasoning_effort == "low"
        assert (
            "session/set_config_option",
            {"sessionId": info.id, "configId": "thought_level", "value": "low"},
        ) in worker_rpc.calls

        with pytest.raises(SessionCreationRejectedError):
            adapter.create_session(
                str(tmp_path), "gemini-pro-orchestrator-neon", reasoning_effort="high"
            )
    finally:
        adapter.close()


def test_unhosted_antigravity_sessions_report_offline_and_resume_explicitly(tmp_path: Path) -> None:
    from conflua.application.dto.members import SessionInfo

    existing_id = "55555555-5555-5555-5555-555555555555"
    missing_id = "66666666-6666-6666-6666-666666666666"
    launched: list[ScriptedAcpRpc] = []

    def factory(command: Sequence[str], timeout: float, **kwargs: Any) -> ScriptedAcpRpc:
        client = ScriptedAcpRpc(
            command,
            timeout,
            sessions_list=[
                {
                    "sessionId": existing_id,
                    "title": "Dormant Agy",
                    "cwd": str(tmp_path),
                }
            ],
            **kwargs,
        )
        launched.append(client)
        return client

    adapter = AntigravityRuntimeAdapter(
        ["agy"],
        10.0,
        conflua_url="http://test.local",
        rpc_factory=factory,  # type: ignore[arg-type]
    )
    try:
        listed = adapter.list_sessions(str(tmp_path))
        assert len(listed) == 1
        assert listed[0].status == "offline"
        assert listed[0].usable is True
        assert listed[0].presence == "offline"

        found = adapter.find_session(existing_id)
        assert found is not None and found.status == "offline" and found.presence == "offline"

        inspected = adapter.inspect_sessions([existing_id])
        inspected_info = inspected[existing_id]
        assert isinstance(inspected_info, SessionInfo)
        assert inspected_info.status == "offline"
        assert inspected_info.presence == "offline"

        with pytest.raises(SessionResumeRejectedError) as missing_err:
            adapter.resume_session(missing_id, cwd=str(tmp_path))
        assert missing_err.value.code == "session_not_found"

        resumed = adapter.resume_session(existing_id, cwd=str(tmp_path))
        assert resumed.id == existing_id
        assert resumed.status == "idle"
        assert resumed.presence == "available"
        assert resumed.model == "gemini-3-flash"
        worker_count_after_first = len(launched)

        # Idempotent resume on alive worker does not spawn a second worker
        again = adapter.resume_session(existing_id, cwd=str(tmp_path))
        assert again.id == existing_id
        assert again.status == "idle"
        assert len(launched) == worker_count_after_first
    finally:
        adapter.close()


def test_close_session_on_removal_skips_acp_spawn_when_offline_and_closes_live_worker(
    tmp_path: Path,
) -> None:
    launched: list[ScriptedAcpRpc] = []
    offline_id = "66666666-6666-6666-6666-666666666666"
    rows: list[dict[str, Any]] = [
        {"sessionId": offline_id, "title": "Offline Chat", "cwd": str(tmp_path)}
    ]

    def factory(command: Sequence[str], timeout: float, **kwargs: Any) -> ScriptedAcpRpc:
        client = ScriptedAcpRpc(command, timeout, sessions_list=rows, **kwargs)
        launched.append(client)
        return client

    adapter = AntigravityRuntimeAdapter(
        ["agy"],
        10.0,
        conflua_url="http://127.0.0.1:9081",
        rpc_factory=factory,  # type: ignore[arg-type]
    )
    try:
        # Warm summary cache first.
        assert adapter.find_session(offline_id) is not None
        assert len(launched) == 1

        # Removal close on an offline session spawns zero ACP subprocesses and keeps cache warm.
        closed = adapter.close_session_on_removal(offline_id)
        assert closed.session_id == offline_id and closed.status == "closed"
        assert len(launched) == 1
        assert adapter.find_session(offline_id) is not None
        assert len(launched) == 1

        # Removal close on a live worker closes the worker process.
        adapter.resume_session(offline_id, cwd=str(tmp_path))
        live_rpc = launched[-1]
        assert live_rpc.is_alive
        assert adapter.close_session_on_removal(offline_id).status == "closed"
        assert not live_rpc.is_alive
    finally:
        adapter.close()
