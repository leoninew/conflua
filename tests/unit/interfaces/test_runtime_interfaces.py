import asyncio
import json
import logging
from collections.abc import Mapping
from pathlib import Path
from unittest.mock import Mock
from urllib.request import Request as UrlRequest

import pytest
from click.testing import CliRunner
from fastapi import FastAPI, Request
from fastapi.testclient import TestClient

from conflua import __version__
from conflua.application.dto.capabilities import SkillCatalog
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
from conflua.interfaces.http.capabilities.dependencies import get_capability_service
from conflua.interfaces.http.capabilities.routes import router as capabilities_router
from conflua.interfaces.http.exception_handlers import (
    register_exception_handlers,
    session_unavailable_handler,
)
from conflua.interfaces.http.members.dependencies import get_session_driver
from conflua.interfaces.http.persistence import get_independent_management_room_id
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


def test_channel_skills_http_cli_client_and_mcp_support_multi_runtime_and_reject_unknown() -> None:
    service = Mock()
    service.skills.return_value = SkillCatalog(skills=[], errors=[])
    app = FastAPI()
    app.state.logger = logging.getLogger(__name__)
    app.include_router(capabilities_router, prefix="/api")
    app.dependency_overrides[get_independent_management_room_id] = lambda: "room-1"
    app.dependency_overrides[get_capability_service] = lambda: service
    register_exception_handlers(app)

    with TestClient(app) as http:
        res_empty = http.get("/api/channel/ch-1/skills")
        assert res_empty.status_code == 200
        assert res_empty.json() == {"skills": [], "errors": []}

        res_single = http.get("/api/channel/ch-1/skills", params={"runtime": "codex"})
        assert res_single.status_code == 200

        res_multi = http.get(
            "/api/channel/ch-1/skills",
            params=[("runtime", "antigravity"), ("runtime", "codex"), ("force_reload", "true")],
        )
        assert res_multi.status_code == 200

        res_invalid = http.get("/api/channel/ch-1/skills", params={"runtime": "unknown-agent"})
        assert res_invalid.status_code == 422

    assert service.skills.call_args_list == [
        (("room-1",), {"force_reload": False, "runtimes": None}),
        (("room-1",), {"force_reload": False, "runtimes": ["codex"]}),
        (("room-1",), {"force_reload": True, "runtimes": ["antigravity", "codex"]}),
    ]

    # CLI accepts repeated --runtime options
    mock_client = Mock()
    runner = CliRunner()
    multi_cli = runner.invoke(
        channel_commands,
        ["skills", "--runtime", "antigravity", "--runtime", "codex"],
        obj=mock_client,
    )
    assert multi_cli.exit_code == 0, multi_cli.exception
    mock_client.channel_skills.assert_called_once_with(
        force_reload=False, runtimes=["antigravity", "codex"]
    )

    # HTTP client encodes repeated runtime query parameters
    seen_urls: list[str] = []

    class _FakeResp:
        status = 200
        headers: Mapping[str, str] = {}

        def read(self) -> bytes:
            return b'{"skills": [], "errors": []}'

        def close(self) -> None:
            return None

    def fake_opener(request: UrlRequest, *, timeout: float) -> _FakeResp:
        del timeout
        seen_urls.append(request.full_url)
        return _FakeResp()

    real_client = ConfluaClient("http://localhost", opener=fake_opener, channel_id="ch-1")
    real_client.channel_skills(force_reload=True, runtimes=["antigravity", "codex"])
    assert seen_urls == [
        "http://localhost/api/channel/ch-1/skills?force_reload=true&runtime=antigravity&runtime=codex"
    ]

    # MCP schema exposes both runtime and runtimes
    server = create_mcp_server(ConfluaClient("http://localhost"))
    schemas = {tool.name: tool.input_schema for tool in asyncio.run(server.list_tools())}
    skills_props = schemas["channel_skills"]["properties"]
    assert {"channel_id", "force_reload", "runtime", "runtimes"} <= skills_props.keys()


def test_missing_all_clis_channel_skills_returns_200_with_empty_errors(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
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
        },
        local_skill_discovery=lambda _ws, *, runtimes=None: SkillCatalog(skills=[]),
    )

    class _StubService:
        def skills(
            self,
            room_id: str,
            *,
            force_reload: bool = False,
            runtimes: list[AgentRuntime] | None = None,
        ) -> SkillCatalog:
            del room_id
            return driver.list_skills(str(tmp_path), force_reload=force_reload, runtimes=runtimes)

    app = FastAPI()
    app.state.logger = logging.getLogger(__name__)
    app.include_router(capabilities_router, prefix="/api")
    app.dependency_overrides[get_independent_management_room_id] = lambda: "room-1"
    app.dependency_overrides[get_capability_service] = lambda: _StubService()
    register_exception_handlers(app)

    with TestClient(app) as http:
        queries: list[tuple[tuple[str, str], ...] | None] = [
            None,
            (("runtime", "codex"),),
            (("runtime", "antigravity"),),
            (("runtime", "claude"),),
            (("runtime", "grok"),),
            (("runtime", "antigravity"), ("runtime", "codex")),
        ]
        for params in queries:
            response = http.get("/api/channel/ch-1/skills", params=params)
            assert response.status_code == 200
            assert response.json() == {"skills": [], "errors": []}
