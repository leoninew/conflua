import json
import os
import subprocess
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, field, replace
from pathlib import Path
from threading import Event
from typing import Any
from uuid import UUID, uuid4

import pytest

from conflua.application.dto.delivery import DeliveryImage, QueueRequest
from conflua.application.dto.preferences import ClaudePermission
from conflua.application.dto.session_models import UpdateSessionModel
from conflua.application.errors.delivery import SubmissionDeferredError, SubmissionUnknownError
from conflua.application.errors.members import (
    SessionRenameUnsupportedError,
    SessionUnavailableError,
)
from conflua.application.runtimes.ports import ClaudeRuntimeConfig
from conflua.infrastructure.claude.driver import ClaudeRuntimeAdapter
from conflua.infrastructure.claude.errors import ClaudeConfigurationError
from conflua.infrastructure.claude.sessions_store import ClaudeSessionStore

FAKE_CLAUDE_BIN = "fake-claude"


@dataclass
class FakeClaudeLaunch:
    argv: list[str]
    cwd: str
    env: dict[str, str]
    frames: list[dict[str, Any]] = field(default_factory=list)


class FakeClaudeStreamClient:
    """In-memory stand-in for ClaudeStreamClient capturing launches and control/user frames."""

    def __init__(
        self,
        command: Sequence[str],
        timeout: float,
        *,
        cwd: str,
        env: Mapping[str, str],
        on_event: Callable[[dict[str, Any]], None],
        on_close: Callable[[], None],
        projects: Path,
        launches: dict[str, list[FakeClaudeLaunch]],
    ) -> None:
        argv = list(command)
        if not argv or Path(argv[0]).name != FAKE_CLAUDE_BIN:
            raise ClaudeConfigurationError("Unable to start the Claude executable")
        self.timeout = timeout
        self._cwd = cwd
        self._on_event = on_event
        self._on_close = on_close
        self._projects = projects
        self._session_id = env["CONFLUA_SESSION_ID"]
        self._plugin = {"name": "plugin:conflua:conflua", "status": "connected"}
        self._servers = [{"name": "conflua", "status": "connected"}, self._plugin]
        self._alive = True
        self._launch = FakeClaudeLaunch(argv=argv[1:], cwd=cwd, env=dict(env))
        launches.setdefault(self._session_id, []).append(self._launch)

    @property
    def is_alive(self) -> bool:
        return self._alive

    def send(self, frame: dict[str, Any]) -> None:
        self._launch.frames.append(frame)
        if frame["type"] == "user":
            project = self._projects / "encoded-cwd"
            project.mkdir(exist_ok=True)
            with (project / f"{self._session_id}.jsonl").open("a", encoding="utf-8") as file:
                file.write(
                    json.dumps(frame | {"cwd": self._cwd, "sessionId": self._session_id}) + "\n"
                )
            self._on_event({"type": "system", "subtype": "init", "mcp_servers": self._servers})

    def call(self, subtype: str, **params: Any) -> dict[str, Any]:
        self._launch.frames.append(
            {"type": "control_request", "request": {"subtype": subtype, **params}}
        )
        response: dict[str, Any] = {}
        if subtype == "initialize":
            response = {
                "account": {"tokenSource": os.environ.get("TEST_CLAUDE_TOKEN", "apiKey")},
                "models": [
                    {
                        "value": "group/ds",
                        "displayName": "DeepSeek",
                        "description": "custom",
                        "supportedEffortLevels": ["high"],
                    },
                    {
                        "value": "group/ds[1m]",
                        "resolvedModel": "group/ds",
                        "supportedEffortLevels": ["low", "high"],
                    },
                ],
                "commands": [{"name": "conflua:conflua", "description": "Collaborate"}],
            }
        elif subtype == "mcp_status":
            response = {"mcpServers": self._servers}
        elif subtype == "mcp_toggle":
            assert params["serverName"] == self._plugin["name"] and params["enabled"] is False
            self._plugin["status"] = "disabled"
        elif subtype == "interrupt":
            self._on_event(
                {
                    "type": "result",
                    "subtype": "error_during_execution",
                    "terminal_reason": "aborted_streaming",
                    "is_error": True,
                }
            )
        return response

    def close(self) -> None:
        if self._alive:
            self._alive = False
            self._on_close()


@pytest.fixture
def launches(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> dict[str, list[FakeClaudeLaunch]]:
    recorded: dict[str, list[FakeClaudeLaunch]] = {}

    def resolve_command(command: Sequence[str]) -> list[str]:
        if not command or Path(command[0]).name != FAKE_CLAUDE_BIN:
            raise ClaudeConfigurationError("Claude command cannot be blank")
        return list(command)

    def fake_run(command: Sequence[str], **_kwargs: Any) -> subprocess.CompletedProcess[bytes]:
        del command
        payload = {
            "loggedIn": os.environ.get("TEST_CLAUDE_AUTH") != "false",
            "projectsDirectory": str(tmp_path),
        }
        return subprocess.CompletedProcess([], 0, stdout=json.dumps(payload).encode("utf-8"))

    def make_client(
        command: Sequence[str],
        timeout: float,
        *,
        cwd: str,
        env: Mapping[str, str],
        on_event: Callable[[dict[str, Any]], None],
        on_close: Callable[[], None],
    ) -> FakeClaudeStreamClient:
        return FakeClaudeStreamClient(
            command,
            timeout,
            cwd=cwd,
            env=env,
            on_event=on_event,
            on_close=on_close,
            projects=tmp_path,
            launches=recorded,
        )

    monkeypatch.setattr(
        "conflua.infrastructure.claude.driver.resolve_claude_command", resolve_command
    )
    monkeypatch.setattr("conflua.infrastructure.claude.driver.subprocess.run", fake_run)
    monkeypatch.setattr("conflua.infrastructure.claude.session.ClaudeStreamClient", make_client)
    return recorded


@pytest.fixture
def config(launches: dict[str, list[FakeClaudeLaunch]]) -> ClaudeRuntimeConfig:
    del launches
    return ClaudeRuntimeConfig(
        (FAKE_CLAUDE_BIN,),
        5,
        https_proxy="http://proxy:1234",
    )


def test_periodic_worker_presence_uses_memory_and_reaps_dead_worker(
    tmp_path: Path, config: ClaudeRuntimeConfig, monkeypatch: pytest.MonkeyPatch
) -> None:
    adapter = ClaudeRuntimeAdapter(conflua_url="http://server", config_provider=lambda: config)
    try:
        info = adapter.create_session(str(tmp_path), "group/ds")
        monkeypatch.setattr(adapter, "_store", lambda _: pytest.fail("unexpected store lookup"))
        ids = [info.id, "unmanaged"]
        assert adapter.inspect_sessions(ids, include_offline=False) == {info.id: info}
        adapter._workers[info.id][1].client.close()
        assert adapter.inspect_sessions(ids, include_offline=False) == {
            info.id: replace(info, status="offline")
        }
        assert adapter.inspect_sessions(ids, include_offline=False) == {}
    finally:
        adapter.close()


@pytest.mark.parametrize(
    ("permission", "mode"),
    [("default", "dontAsk"), ("accept-edits", "acceptEdits"), ("full-access", "bypassPermissions")],
)
def test_empty_worker_and_launch_contract(
    tmp_path: Path,
    config: ClaudeRuntimeConfig,
    launches: dict[str, list[FakeClaudeLaunch]],
    permission: ClaudePermission,
    mode: str,
) -> None:
    adapter = ClaudeRuntimeAdapter(
        conflua_url="http://server/", config_provider=lambda: replace(config, permission=permission)
    )
    try:
        created = adapter.create_session(str(tmp_path), "group/ds", reasoning_effort="high")
        assert UUID(created.id).version == 4 and created.status == "idle"
        assert not list(tmp_path.rglob("*.jsonl"))
        assert adapter.active_worker_session_ids() == [created.id]
        assert adapter.connected_sessions(frozenset({created.id})) == [created]
        assert adapter.list_sessions(str(tmp_path)) == [created]
        assert adapter.list_sessions(str(tmp_path.parent)) == []
        launch = launches[created.id][0]
        argv = launch.argv
        for flag, value in {
            "--session-id": created.id,
            "--permission-mode": mode,
            "--permission-prompts": "none",
            "--input-format": "stream-json",
            "--output-format": "stream-json",
            "--system-prompt-snapshot": "off",
            "--effort": "high",
        }.items():
            assert argv[argv.index(flag) + 1] == value
        assert "message_publish" in argv[argv.index("--append-system-prompt") + 1]
        assert launch.cwd == str(tmp_path)
        assert launch.env.get("HTTPS_PROXY") == config.https_proxy
        spec = json.loads(argv[argv.index("--mcp-config") + 1])["mcpServers"]["conflua"]
        assert spec["env"] == {"CONFLUA_URL": "http://server", "CONFLUA_SESSION_ID": created.id}
        if permission != "full-access":
            assert argv[argv.index("--allowedTools") + 1] == "mcp__conflua__*"
        else:
            assert "--allowedTools" not in argv
        assert [frame["request"]["subtype"] for frame in launch.frames] == [
            "initialize",
            "mcp_status",
            "mcp_toggle",
        ]
        assert adapter.resume_session(created.id) == created
        with pytest.raises(SessionRenameUnsupportedError):
            adapter.rename_session(created.id, "renamed")
        adapter.close_session(created.id)
        assert adapter.resume_session(created.id, cwd=str(tmp_path)).status == "idle"
        assert "--session-id" in launches[created.id][-1].argv
    finally:
        adapter.close()


def test_delivery_catalogs_control_and_restart(
    tmp_path: Path,
    config: ClaudeRuntimeConfig,
    launches: dict[str, list[FakeClaudeLaunch]],
) -> None:
    adapter = ClaudeRuntimeAdapter(config_provider=lambda: config, conflua_url="http://server")
    initialized = Event()
    adapter.set_terminal_event_callback(
        lambda sid, ev, data: initialized.set() if ev == "system" else None
    )
    try:
        assert adapter.list_live_skills(str(tmp_path)).skills == []
        assert launches == {}
        created = adapter.create_session(str(tmp_path), "group/ds")
        sid = created.id
        assert [option.model for option in adapter.list_models()] == ["group/ds", "group/ds[1m]"]
        assert adapter.list_models()[0].description == "custom"
        assert adapter.list_live_skills(str(tmp_path)).skills[0].name == "conflua:conflua"
        assert adapter.list_skills(str(tmp_path)).skills[0].name == "conflua:conflua"
        assert [server.name for server in adapter.list_mcp_servers(sid).servers] == ["conflua"]
        assert len(launches[sid]) == 1 and sum(len(items) for items in launches.values()) == 1
        image = tmp_path / "image.png"
        image.write_bytes(b"image")
        request = QueueRequest(
            "hello", str(tmp_path), images=(DeliveryImage("image/png", str(image)),)
        )
        receipt = adapter.submit(sid, "message", request)
        assert initialized.wait(1)
        assert adapter.inspect(sid).status == "active"
        with pytest.raises(SubmissionDeferredError):
            adapter.submit(sid, "second", request)
        user = launches[sid][-1].frames[-1]
        assert user["message"]["content"][1] == {
            "type": "image",
            "source": {"type": "base64", "data": "aW1hZ2U=", "media_type": "image/png"},
        }
        stopped = adapter.interrupt(sid)
        assert stopped.status == "interrupted" and stopped.turn_id == receipt.turn_id
        assert adapter.interrupt(sid).status == "not_running"
        catalog = adapter.update_model(
            sid, UpdateSessionModel(session_id=sid, model="group/ds[1m]", reasoning_effort="high")
        )
        assert catalog == adapter.model_catalog(sid) and catalog.current_reasoning_effort == "high"
        assert [frame["request"] for frame in launches[sid][-1].frames[-2:]] == [
            {"subtype": "set_model", "model": "group/ds[1m]"},
            {"subtype": "apply_flag_settings", "settings": {"effortLevel": "high"}},
        ]
        adapter.close()
        adapter = ClaudeRuntimeAdapter(config_provider=lambda: config, conflua_url="http://server")
        assert adapter.inspect(sid).status == "offline" and adapter.inspect(sid).name == "hello"
        assert adapter.resume_session(sid).status == "idle"
        assert "--resume" in launches[sid][-1].argv
    finally:
        adapter.close()


def test_sending_reservation_and_uncertain_write(
    tmp_path: Path, config: ClaudeRuntimeConfig, monkeypatch: pytest.MonkeyPatch
) -> None:
    adapter = ClaudeRuntimeAdapter(config_provider=lambda: config, conflua_url="http://server")
    try:
        sid = adapter.create_session(str(tmp_path), "group/ds").id
        request = QueueRequest("text", str(tmp_path))

        def during_send(client: FakeClaudeStreamClient, frame: dict[str, Any]) -> None:
            with pytest.raises(SubmissionDeferredError):
                adapter.submit(sid, "overlap", request)
            raise BrokenPipeError()

        monkeypatch.setattr(FakeClaudeStreamClient, "send", during_send)
        with pytest.raises(SubmissionUnknownError):
            adapter.submit(sid, "first", request)
        assert adapter.inspect(sid).status == "offline"
    finally:
        adapter.close()


def test_model_probe_cache_key_and_cli_error(
    tmp_path: Path,
    config: ClaudeRuntimeConfig,
    launches: dict[str, list[FakeClaudeLaunch]],
) -> None:
    settings = config
    adapter = ClaudeRuntimeAdapter(config_provider=lambda: settings, conflua_url="http://server")
    try:
        assert adapter.list_models() == adapter.list_models()
        assert sum(len(items) for items in launches.values()) == 1
        adapter.create_session(str(tmp_path), "group/ds")
        settings = replace(config, https_proxy="http://new:4321")
        assert adapter.list_models() and sum(len(items) for items in launches.values()) == 3
        settings = replace(config, command=(str(tmp_path / "missing-executable"),))
        with pytest.raises(SessionUnavailableError) as caught:
            adapter.list_models()
        assert (caught.value.code, caught.value.recovery) == (
            "session_model_unavailable",
            "check_claude_cli",
        )
    finally:
        adapter.close()


@pytest.mark.parametrize(
    ("variable", "value"), [("TEST_CLAUDE_AUTH", "false"), ("TEST_CLAUDE_TOKEN", "none")]
)
def test_logged_out_is_structured(
    config: ClaudeRuntimeConfig, monkeypatch: pytest.MonkeyPatch, variable: str, value: str
) -> None:
    monkeypatch.setenv(variable, value)
    adapter = ClaudeRuntimeAdapter(config_provider=lambda: config, conflua_url="http://server")
    try:
        with pytest.raises(SessionUnavailableError) as caught:
            adapter.list_models()
        assert (caught.value.code, caught.value.recovery) == (
            "session_model_unavailable",
            "check_claude_login",
        )
    finally:
        adapter.close()


def test_projects_scan_filters_workspace_and_sidechains(tmp_path: Path) -> None:
    project = tmp_path / "D--Projects-Repo"
    subagents = project / "subagents"
    subagents.mkdir(parents=True)
    sid = str(uuid4())
    user = {
        "type": "user",
        "cwd": r"D:\Projects\Repo",
        "message": {"content": [{"type": "text", "text": "fallback"}]},
    }
    (project / f"{sid}.jsonl").write_text(
        "bad json\n"
        + "\n".join(
            json.dumps(row)
            for row in [
                user,
                {"type": "agent-name", "agentName": "agent"},
                {"type": "custom-title", "customTitle": "title"},
            ]
        )
    )
    (project / f"{uuid4()}.jsonl").write_text(json.dumps(user | {"isSidechain": True}))
    (subagents / f"{uuid4()}.jsonl").write_text(json.dumps(user))
    store = ClaudeSessionStore(tmp_path)
    (info,) = store.list_sessions("d:/projects/repo")
    assert info.id == sid and info.name == "title"
    assert store.list_sessions("d:/projects/other") == []
    assert store.path_for("../escape") is None


def test_projects_scan_skips_claude_internal_command_tags_for_session_name(tmp_path: Path) -> None:
    project = tmp_path / "D--Projects-Repo"
    project.mkdir(parents=True)
    sid_with_prompt = str(uuid4())
    sid_command_only = str(uuid4())

    rows_with_prompt = [
        {
            "type": "user",
            "isMeta": True,
            "cwd": r"D:\Projects\Repo",
            "message": {"content": "<local-command-caveat>caveat</local-command-caveat>"},
        },
        {
            "type": "user",
            "cwd": r"D:\Projects\Repo",
            "message": {
                "content": (
                    "<command-name>/model</command-name>\n"
                    "<command-message>model</command-message>\n"
                    "<command-args></command-args>"
                )
            },
        },
        {
            "type": "user",
            "cwd": r"D:\Projects\Repo",
            "message": {"content": "<local-command-stdout>Set model</local-command-stdout>"},
        },
        {
            "type": "user",
            "cwd": r"D:\Projects\Repo",
            "message": {
                "content": [
                    {"type": "text", "text": "<system-reminder>internal</system-reminder>"},
                    {"type": "text", "text": "<ide_opened_file>a.py</ide_opened_file>\njust hi"},
                ]
            },
        },
    ]
    rows_command_only = rows_with_prompt[:3]

    (project / f"{sid_with_prompt}.jsonl").write_text(
        "\n".join(json.dumps(row) for row in rows_with_prompt), encoding="utf-8"
    )
    (project / f"{sid_command_only}.jsonl").write_text(
        "\n".join(json.dumps(row) for row in rows_command_only), encoding="utf-8"
    )

    store = ClaudeSessionStore(tmp_path)
    sessions = {info.id: info for info in store.list_sessions("d:/projects/repo")}
    assert sessions[sid_with_prompt].name == "just hi"
    assert sessions[sid_command_only].name == "未命名会话"


def test_claude_close_session_on_removal_skips_disk_scan_when_offline(
    tmp_path: Path,
    config: ClaudeRuntimeConfig,
    launches: dict[str, list[FakeClaudeLaunch]],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    adapter = ClaudeRuntimeAdapter(config_provider=lambda: config, conflua_url="http://server")
    try:
        called = False

        def fail_find(_session_id: str) -> None:
            nonlocal called
            called = True
            raise AssertionError("find_session should not be called for offline removal close")

        monkeypatch.setattr(adapter, "find_session", fail_find)
        closed = adapter.close_session_on_removal("offline-claude-session")
        assert closed.session_id == "offline-claude-session" and closed.status == "closed"
        assert not called

        created = adapter.create_session(str(tmp_path), "group/ds")
        assert created.id in adapter.active_worker_session_ids()
        assert adapter.close_session_on_removal(created.id).status == "closed"
        assert created.id not in adapter.active_worker_session_ids()
    finally:
        adapter.close()


def test_claude_prompt_blocks_render_slash_inline_and_avoid_duplicate_headers(
    tmp_path: Path,
) -> None:
    from conflua.domain.rooms.models import McpServerReference, SkillReference
    from conflua.infrastructure.claude.session import prompt_blocks

    inline_only = QueueRequest(
        text="暂存并提交，/conflua:commit\n\nchannelId:ch1",
        workspace_path=str(tmp_path),
        capabilities=(SkillReference(id="s-inline", name="conflua:commit"),),
        body_template="暂存并提交，[conflua:commit](skill:s-inline)",
        metadata_line="channelId:ch1",
        inline_skill_ids=frozenset({"s-inline"}),
    )
    assert prompt_blocks(inline_only) == [
        {"type": "text", "text": "暂存并提交，/conflua:commit\n\nchannelId:ch1"}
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
    assert prompt_blocks(mixed) == [
        {
            "type": "text",
            "text": "/conflua:lead MCP: github\n\n检查 /conflua:check\n\nchannelId:ch1",
        }
    ]


def test_claude_cache_key_and_auth_probe_ignore_host_orca_env(
    config: ClaudeRuntimeConfig,
    launches: dict[str, list[FakeClaudeLaunch]],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    from conflua.infrastructure.claude.driver import _key

    auth_envs: list[dict[str, str]] = []

    def capture_auth_run(
        command: Sequence[str], **kwargs: Any
    ) -> subprocess.CompletedProcess[bytes]:
        auth_envs.append(dict(kwargs["env"]))
        payload = {"loggedIn": True, "projectsDirectory": str(Path.cwd())}
        return subprocess.CompletedProcess(
            list(command), 0, stdout=json.dumps(payload).encode("utf-8")
        )

    monkeypatch.setattr("conflua.infrastructure.claude.driver.subprocess.run", capture_auth_run)
    monkeypatch.delenv("ORCA_PANE_KEY", raising=False)
    monkeypatch.delenv("ORCA_AGENT_PANE", raising=False)
    monkeypatch.delenv("TERM_PROGRAM", raising=False)
    monkeypatch.delenv("TERM_PROGRAM_VERSION", raising=False)
    baseline_key = _key(config)

    monkeypatch.setenv("ORCA_PANE_KEY", "pane-1")
    monkeypatch.setenv("ORCA_AGENT_PANE", "agent-1")
    monkeypatch.setenv("TERM_PROGRAM", "Orca")
    monkeypatch.setenv("TERM_PROGRAM_VERSION", "1.0.0")
    assert _key(config) == baseline_key

    adapter = ClaudeRuntimeAdapter(config_provider=lambda: config, conflua_url="http://server")
    try:
        first_models = adapter.list_models()
        monkeypatch.setenv("ORCA_PANE_KEY", "pane-2")
        second_models = adapter.list_models()
        assert second_models == first_models
        assert sum(len(items) for items in launches.values()) == 1
        assert len(auth_envs) == 1
        assert not any(key.upper().startswith("ORCA_") for key in auth_envs[0])
        assert not any(
            key.upper() in {"TERM_PROGRAM", "TERM_PROGRAM_VERSION"} for key in auth_envs[0]
        )
    finally:
        adapter.close()
