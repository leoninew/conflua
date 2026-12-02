import json
import sys
from dataclasses import replace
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
from conflua.infrastructure.claude.protocol import ClaudeStreamClient
from conflua.infrastructure.claude.sessions_store import ClaudeSessionStore


@pytest.fixture
def config(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> ClaudeRuntimeConfig:
    monkeypatch.setenv("TEST_CLAUDE_PROJECTS", str(tmp_path))
    return ClaudeRuntimeConfig(
        (sys.executable, "-u", str(Path(__file__).with_name("fake_cli.py"))),
        5,
        https_proxy="http://proxy:1234",
    )


def log_frames(directory: Path, session_id: str) -> list[dict[str, Any]]:
    return [
        json.loads(line)
        for line in (directory / (session_id + ".log")).read_text(encoding="utf-8").splitlines()
    ]


@pytest.mark.parametrize(
    ("permission", "mode"),
    [("default", "dontAsk"), ("accept-edits", "acceptEdits"), ("full-access", "bypassPermissions")],
)
def test_empty_worker_and_launch_contract(
    tmp_path: Path, config: ClaudeRuntimeConfig, permission: ClaudePermission, mode: str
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
        start, *frames = log_frames(tmp_path, created.id)
        argv = start["argv"]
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
        assert start["cwd"] == str(tmp_path) and start["proxy"] == config.https_proxy
        spec = json.loads(argv[argv.index("--mcp-config") + 1])["mcpServers"]["conflua"]
        assert spec["env"] == {"CONFLUA_URL": start["url"], "CONFLUA_SESSION_ID": created.id}
        if permission != "full-access":
            assert argv[argv.index("--allowedTools") + 1] == "mcp__conflua__*"
        else:
            assert "--allowedTools" not in argv
        assert [frame["request"]["subtype"] for frame in frames] == [
            "initialize",
            "mcp_status",
            "mcp_toggle",
        ]
        assert adapter.resume_session(created.id) == created
        with pytest.raises(SessionRenameUnsupportedError):
            adapter.rename_session(created.id, "renamed")
        adapter.close_session(created.id)
        assert adapter.resume_session(created.id, cwd=str(tmp_path)).status == "idle"
        assert "--session-id" in log_frames(tmp_path, created.id)[-4]["argv"]
    finally:
        adapter.close()


def test_delivery_catalogs_control_and_restart(tmp_path: Path, config: ClaudeRuntimeConfig) -> None:
    adapter = ClaudeRuntimeAdapter(config_provider=lambda: config, conflua_url="http://server")
    initialized = Event()
    adapter.set_terminal_event_callback(
        lambda sid, ev, data: initialized.set() if ev == "system" else None
    )
    try:
        created = adapter.create_session(str(tmp_path), "group/ds")
        sid = created.id
        assert [option.model for option in adapter.list_models()] == ["group/ds", "group/ds[1m]"]
        assert adapter.list_models()[0].description == "custom"
        assert adapter.list_skills(str(tmp_path)).skills[0].name == "conflua:conflua"
        assert [server.name for server in adapter.list_mcp_servers(sid).servers] == ["conflua"]
        assert len(list(tmp_path.glob("*.log"))) == 1
        image = tmp_path / "image.png"
        image.write_bytes(b"image")
        request = QueueRequest(
            "hello", str(tmp_path), images=(DeliveryImage("image/png", str(image)),)
        )
        receipt = adapter.submit(sid, "message", request)
        assert initialized.wait(3)
        assert adapter.inspect(sid).status == "active"
        with pytest.raises(SubmissionDeferredError):
            adapter.submit(sid, "second", request)
        user = log_frames(tmp_path, sid)[-1]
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
        assert [frame["request"] for frame in log_frames(tmp_path, sid)[-2:]] == [
            {"subtype": "set_model", "model": "group/ds[1m]"},
            {"subtype": "apply_flag_settings", "settings": {"effortLevel": "high"}},
        ]
        adapter.close()
        adapter = ClaudeRuntimeAdapter(config_provider=lambda: config, conflua_url="http://server")
        assert adapter.inspect(sid).status == "offline" and adapter.inspect(sid).name == "hello"
        assert adapter.resume_session(sid).status == "idle"
        assert "--resume" in log_frames(tmp_path, sid)[-4]["argv"]
    finally:
        adapter.close()


def test_sending_reservation_and_uncertain_write(
    tmp_path: Path, config: ClaudeRuntimeConfig, monkeypatch: pytest.MonkeyPatch
) -> None:
    adapter = ClaudeRuntimeAdapter(config_provider=lambda: config, conflua_url="http://server")
    try:
        sid = adapter.create_session(str(tmp_path), "group/ds").id
        request = QueueRequest("text", str(tmp_path))

        def during_send(client: ClaudeStreamClient, frame: dict[str, Any]) -> None:
            with pytest.raises(SubmissionDeferredError):
                adapter.submit(sid, "overlap", request)
            raise BrokenPipeError()

        monkeypatch.setattr(ClaudeStreamClient, "send", during_send)
        with pytest.raises(SubmissionUnknownError):
            adapter.submit(sid, "first", request)
        assert adapter.inspect(sid).status == "offline"
    finally:
        adapter.close()


def test_model_probe_cache_key_and_cli_error(tmp_path: Path, config: ClaudeRuntimeConfig) -> None:
    settings = config
    adapter = ClaudeRuntimeAdapter(config_provider=lambda: settings, conflua_url="http://server")
    try:
        assert adapter.list_models() == adapter.list_models()
        assert len(list(tmp_path.glob("*.log"))) == 1
        adapter.create_session(str(tmp_path), "group/ds")
        settings = replace(config, https_proxy="http://new:4321")
        assert adapter.list_models() and len(list(tmp_path.glob("*.log"))) == 3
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
