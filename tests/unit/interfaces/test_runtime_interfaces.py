import asyncio
import json
import logging
from pathlib import Path
from unittest.mock import Mock

import pytest
from click.testing import CliRunner
from fastapi import FastAPI, Request
from fastapi.testclient import TestClient

from conflua import __version__
from conflua.application.errors.members import SessionUnavailableError
from conflua.application.runtimes.ports import ClaudeRuntimeConfig, GrokRuntimeConfig
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.antigravity.driver import AntigravityRuntimeAdapter
from conflua.infrastructure.claude.driver import ClaudeRuntimeAdapter
from conflua.infrastructure.codex.driver import CodexDriver
from conflua.infrastructure.grok.driver import GrokRuntimeAdapter
from conflua.infrastructure.runtimes.router import RuntimeRouter
from conflua.interfaces.cli import main as cli_main
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds.channel import channel_commands
from conflua.interfaces.cmds.member import member_commands
from conflua.interfaces.cmds.session import session_commands
from conflua.interfaces.errors import ConfluaClientError
from conflua.interfaces.http.exception_handlers import (
    register_exception_handlers,
    session_unavailable_handler,
)
from conflua.interfaces.http.members.dependencies import get_session_driver
from conflua.interfaces.http.sessions.routes import router as sessions_router
from conflua.interfaces.mcp import create_mcp_server


def test_claude_runtime_cli_and_mcp_schemas() -> None:
    client = Mock()
    runner = CliRunner()
    for command, subcommand in (
        (session_commands, "models"),
        (channel_commands, "skills"),
        (member_commands, "sessions"),
    ):
        result = runner.invoke(command, [subcommand, "--runtime", "claude"], obj=client)
        assert result.exit_code == 0, result.exception
    client.session_models.assert_called_once_with(runtime="claude", include_all=False)
    client.member_sessions.assert_called_once_with(runtime="claude")
    client.channel_skills.assert_called_once_with(runtime="claude", force_reload=False)
    server = create_mcp_server(ConfluaClient("http://localhost"))
    schemas = {tool.name: tool.input_schema for tool in asyncio.run(server.list_tools())}
    runtime_schema = schemas["session_models"]
    runtime_ref = runtime_schema["properties"]["runtime"]["$ref"].split("/")[-1]
    assert "claude" in runtime_schema["$defs"][runtime_ref]["enum"]
    properties = schemas["preferences_update"]["properties"]
    assert {
        "claude_path",
        "claude_permission",
        "claude_models",
        "claude_https_proxy",
    } <= properties.keys()
    permission_ref = properties["claude_permission"]["anyOf"][0]["$ref"].split("/")[-1]
    assert schemas["preferences_update"]["$defs"][permission_ref]["enum"] == [
        "full-access",
        "accept-edits",
        "default",
    ]


@pytest.mark.parametrize(
    ("recovery", "hint"), [("check_claude_login", "登录"), ("check_claude_cli", "可执行文件")]
)
def test_public_http_error_and_client_recovery(recovery: str, hint: str) -> None:
    app = FastAPI()
    app.state.logger = logging.getLogger(__name__)
    request = Request({"type": "http", "app": app, "headers": []})
    response = asyncio.run(
        session_unavailable_handler(
            request,
            SessionUnavailableError(
                "private path", code="session_model_unavailable", recovery=recovery
            ),
        )
    )
    payload = bytes(response.body)
    assert response.status_code == 503 and json.loads(payload)["error"] == "Service Unavailable"
    with pytest.raises(ConfluaClientError, match=hint) as caught:
        ConfluaClient._raise_http_error(503, payload, None, False)
    assert caught.value.error["recovery"] == recovery


@pytest.mark.parametrize(
    ("runtime", "recovery", "hint"),
    [
        ("codex", "check_codex_cli", "Codex CLI"),
        ("antigravity", "check_antigravity_cli", "Antigravity CLI"),
        ("grok", "check_grok_cli", "Grok Build CLI"),
        ("claude", "check_claude_cli", "Claude Code CLI"),
    ],
)
def test_missing_cli_model_query_preserves_recovery(
    runtime: AgentRuntime, recovery: str, hint: str, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("PATH", str(tmp_path))
    driver = RuntimeRouter(
        {
            "codex": CodexDriver(["missing-test-codex", "app-server", "proxy"], 1, persistent=True),
            "antigravity": AntigravityRuntimeAdapter(["missing-test-agy"], 1),
            "grok": GrokRuntimeAdapter(
                conflua_url="http://localhost",
                config_provider=lambda: GrokRuntimeConfig(("missing-test-grok", "agent"), 1),
            ),
            "claude": ClaudeRuntimeAdapter(
                conflua_url="http://localhost",
                config_provider=lambda: ClaudeRuntimeConfig(("missing-test-claude",), 1),
            ),
        }
    )
    app = FastAPI()
    app.state.logger = logging.getLogger(__name__)
    app.state.preferences = Mock()
    app.include_router(sessions_router, prefix="/api")
    app.dependency_overrides[get_session_driver] = lambda: driver
    register_exception_handlers(app)

    with TestClient(app) as client:
        response = client.get("/api/session/models", params={"runtime": runtime})

    assert response.status_code == 503
    request_id = response.headers["X-Request-Id"]
    assert response.json() == {
        "code": "session_model_unavailable",
        "error": "Service Unavailable",
        "requestId": request_id,
        "recovery": recovery,
    }
    with pytest.raises(ConfluaClientError, match=hint) as caught:
        ConfluaClient._raise_http_error(503, response.content, request_id, False)
    assert "PATH" in str(caught.value)


def test_cli_version_option(capsys: pytest.CaptureFixture[str]) -> None:
    assert cli_main(["--version"]) == 0
    captured = capsys.readouterr()
    assert captured.out.strip() == f"conflua, version {__version__}"
    assert captured.err == ""
