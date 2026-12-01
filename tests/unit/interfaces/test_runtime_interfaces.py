from __future__ import annotations

import asyncio
import importlib.util
import json
import logging
import subprocess
from collections.abc import Mapping
from pathlib import Path
from typing import Any
from unittest.mock import Mock

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient
from mcp.types import CallToolResult

from conflua.application.capabilities.service import CapabilityService
from conflua.application.dto.capabilities import SkillCatalog
from conflua.application.dto.members import SessionCandidate, SessionInfo, SessionSnapshot
from conflua.application.dto.session_models import SessionModelOption
from conflua.application.members.service import MemberService
from conflua.application.preferences.service import PreferencesService
from conflua.application.runtimes.ports import GrokRuntimeConfig
from conflua.infrastructure.grok.driver import GrokRuntimeAdapter
from conflua.infrastructure.preferences.store import FilePreferencesStore
from conflua.infrastructure.runtimes.router import RuntimeRouter
from conflua.interfaces.cli import _default_session_id, main
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.errors import ConfluaClientError
from conflua.interfaces.http.capabilities.dependencies import get_capability_service
from conflua.interfaces.http.capabilities.routes import router as capabilities_router
from conflua.interfaces.http.exception_handlers import register_exception_handlers
from conflua.interfaces.http.members.dependencies import (
    get_member_service,
    get_session_driver,
    get_session_service,
)
from conflua.interfaces.http.members.routes import router as members_router
from conflua.interfaces.http.persistence import get_independent_room_id
from conflua.interfaces.http.preferences.routes import router as preferences_router
from conflua.interfaces.http.sessions.routes import router as sessions_router
from conflua.interfaces.mcp import create_mcp_server
from conflua.interfaces.transport import HttpResponse


def test_default_session_id_prefers_codex_then_antigravity() -> None:
    assert _default_session_id({}) is None
    assert _default_session_id({"ANTIGRAVITY_CONVERSATION_ID": "agy-conv-1"}) == "agy-conv-1"
    assert (
        _default_session_id(
            {
                "CODEX_THREAD_ID": "codex-thread-1",
                "ANTIGRAVITY_CONVERSATION_ID": "agy-conv-1",
            }
        )
        == "codex-thread-1"
    )


def test_http_session_and_room_routes_forward_runtime_query() -> None:
    room_id = "0000000000123"
    channel_id = "0000000000124"
    session_id = "11111111-1111-1111-1111-111111111111"

    session_driver = Mock()
    session_driver.list_models.return_value = [
        SessionModelOption(
            id="gemini-3-flash",
            model="gemini-3-flash",
            display_name="Gemini 3 Flash",
            description="Antigravity model",
        )
    ]
    session_service = Mock(spec=MemberService)
    session_service.session_status.return_value = SessionSnapshot(
        id=session_id,
        provider="antigravity",
        runtime="antigravity",
        name="Agy",
        status="idle",
        archived=False,
        model="gemini-3-flash",
        reasoning_effort="medium",
        cwd="/project",
        usable=True,
    )
    member_service = Mock(spec=MemberService)
    member_service.candidates.return_value = [
        SessionCandidate(
            id=session_id,
            provider="antigravity",
            runtime="antigravity",
            name="Agy",
            presence="available",
            archived=False,
            usable=True,
            unavailable_reason=None,
        )
    ]
    capability_service = Mock(spec=CapabilityService)
    capability_service.skills.return_value = SkillCatalog(skills=[], errors=[])

    app = FastAPI()
    app.state.logger = logging.getLogger("tests.runtime-http")
    app.state.preferences = Mock()
    app.state.preferences.allowed_models.return_value = ()
    for router in (sessions_router, members_router, capabilities_router):
        app.include_router(router, prefix="/api")
    app.dependency_overrides[get_session_driver] = lambda: session_driver
    app.dependency_overrides[get_session_service] = lambda: session_service
    app.dependency_overrides[get_member_service] = lambda: member_service
    app.dependency_overrides[get_capability_service] = lambda: capability_service
    app.dependency_overrides[get_independent_room_id] = lambda: room_id
    register_exception_handlers(app)

    with TestClient(app) as client:
        models_resp = client.get("/api/session/models", params={"runtime": "antigravity"})
        assert models_resp.status_code == 200
        session_driver.list_models.assert_called_once_with(runtime="antigravity")
        app.state.preferences.allowed_models.assert_called_once_with("antigravity")

        status_resp = client.get(f"/api/session/{session_id}", params={"runtime": "antigravity"})
        assert status_resp.status_code == 200
        assert status_resp.json()["runtime"] == "antigravity"
        assert status_resp.json()["model"] == "gemini-3-flash"
        assert status_resp.json()["reasoningEffort"] == "medium"
        session_service.session_status.assert_called_once_with(session_id, runtime="antigravity")

        sessions_resp = client.get(
            f"/api/channel/{channel_id}/session",
            params={"runtime": "antigravity"},
        )
        assert sessions_resp.status_code == 200
        assert sessions_resp.json()[0]["runtime"] == "antigravity"
        member_service.candidates.assert_called_once_with(room_id, runtime="antigravity")

        skills_resp = client.get(
            f"/api/channel/{channel_id}/skills",
            params={"runtime": "antigravity", "force_reload": "true"},
        )
        assert skills_resp.status_code == 200
        capability_service.skills.assert_called_once_with(
            room_id, force_reload=True, runtime="antigravity"
        )


def test_http_session_models_filter_and_full_catalog(tmp_path: Path) -> None:
    driver = Mock()
    driver.list_models.return_value = [
        SessionModelOption(id=model, model=model, display_name=model, description="")
        for model in ("first", "second", "third")
    ]
    app = FastAPI()
    app.state.preferences = PreferencesService(
        "en", "system", FilePreferencesStore(tmp_path / "preferences.json"), "en"
    )
    app.dependency_overrides[get_session_driver] = lambda: driver
    app.include_router(sessions_router, prefix="/api")
    app.include_router(preferences_router, prefix="/api")
    register_exception_handlers(app)

    with TestClient(app) as client:
        updated = client.patch(
            "/api/preferences",
            json={
                "agents": {
                    "codex": {"models": ["third", "retired", "first"]},
                    "antigravity": {"models": ["retired"]},
                }
            },
        )
        assert updated.status_code == 200
        assert updated.json()["agents"]["codex"]["models"] == ["third", "retired", "first"]

        default = client.get("/api/session/models")
        full = client.get("/api/session/models", params={"all": "true"})
        agy = client.get("/api/session/models", params={"runtime": "antigravity"})
        assert default.status_code == full.status_code == agy.status_code == 200
        assert [option["model"] for option in default.json()] == ["third", "first"]
        assert [option["model"] for option in full.json()] == ["first", "second", "third"]
        assert agy.json() == []

        invalid = client.get("/api/session/models", params={"all": "invalid"})
        assert invalid.status_code == 422
        assert invalid.json()["code"] == "validation_error"

        cleared = client.patch("/api/preferences", json={"agents": {"codex": {"models": []}}})
        assert cleared.status_code == 200
        assert client.get("/api/session/models").json() == full.json()


@pytest.mark.parametrize(
    ("stderr", "recovery", "client_message"),
    [
        (None, "check_grok_cli", "无法启动 Grok Build CLI，请检查配置的可执行文件路径和执行权限"),
        ("401: private token", "check_grok_login", "Grok Build 认证失败，请检查 CLI 登录状态"),
        ("network error: private proxy", None, "Service Unavailable"),
    ],
)
def test_grok_model_http_error(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    stderr: str | None,
    recovery: str | None,
    client_message: str,
) -> None:
    config = GrokRuntimeConfig(command=(str(tmp_path / "private-missing-grok"), "agent"), timeout=5)
    if stderr is not None:
        monkeypatch.setattr(
            subprocess, "run", Mock(return_value=subprocess.CompletedProcess([], 1, "", stderr))
        )
    grok = GrokRuntimeAdapter(conflua_url="http://testserver", config_provider=lambda: config)
    router = RuntimeRouter({"grok": grok}, default_runtime="grok")
    app = FastAPI()
    app.state.logger = logging.getLogger("tests.grok-models")
    app.state.preferences = Mock()
    app.dependency_overrides[get_session_driver] = lambda: router
    app.include_router(sessions_router, prefix="/api")
    register_exception_handlers(app)

    with TestClient(app) as client:
        response = client.get("/api/session/models?runtime=grok")
        assert response.status_code == 503
        assert response.headers["X-Request-Id"]
        assert response.json() == {
            "code": "session_model_unavailable",
            "error": "Service Unavailable",
            "requestId": response.headers["X-Request-Id"],
            **({"recovery": recovery} if recovery else {}),
        }

        def opener(request: Any, *, timeout: float) -> HttpResponse:
            del timeout
            res = client.request(
                request.get_method(),
                request.full_url.removeprefix("http://testserver"),
                headers=dict(request.headers),
                content=request.data,
            )

            class _Response:
                status: int = res.status_code
                headers: Mapping[str, str] = dict(res.headers)

                def read(self) -> bytes:
                    return res.content

                def close(self) -> None:
                    pass

            return _Response()

        api_client = ConfluaClient("http://testserver", opener=opener)
        with pytest.raises(ConfluaClientError) as caught:
            api_client.session_models("grok")
        assert caught.value.error["code"] == "session_model_unavailable"
        assert caught.value.error["message"] == client_message
        if recovery:
            assert caught.value.error["recovery"] == recovery
        else:
            assert "recovery" not in caught.value.error


def test_cli_runtime_flags_forward_to_client(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    calls: list[tuple[str, tuple[Any, ...], dict[str, Any]]] = []

    def make_stub(name: str) -> Any:
        def stub(_self: ConfluaClient, *args: Any, **kwargs: Any) -> ApiResult:
            calls.append((name, args, kwargs))
            return ApiResult({"ok": name}, "req-1")

        return stub

    monkeypatch.setattr(ConfluaClient, "session_models", make_stub("session_models"))
    monkeypatch.setattr(ConfluaClient, "session_create", make_stub("session_create"))
    monkeypatch.setattr(ConfluaClient, "member_sessions", make_stub("member_sessions"))
    monkeypatch.setattr(ConfluaClient, "member_bind", make_stub("member_bind"))

    assert main(["session", "models", "--runtime", "antigravity", "-o", "json"]) == 0
    assert (
        main(
            [
                "session",
                "create",
                "--cwd",
                "d:/proj",
                "-m",
                "gemini-3-flash",
                "--runtime",
                "antigravity",
                "-o",
                "json",
            ]
        )
        == 0
    )
    assert (
        main(
            [
                "--channel-id",
                "ch-1",
                "member",
                "sessions",
                "--runtime",
                "antigravity",
                "-o",
                "json",
            ]
        )
        == 0
    )
    assert (
        main(
            [
                "--channel-id",
                "ch-1",
                "member",
                "bind",
                "m-1",
                "--session-id",
                "11111111-1111-1111-1111-111111111111",
                "--runtime",
                "antigravity",
                "-o",
                "json",
            ]
        )
        == 0
    )
    _ = capsys.readouterr()

    assert calls == [
        ("session_models", (), {"runtime": "antigravity", "include_all": False}),
        ("session_create", ("d:/proj", "gemini-3-flash"), {"runtime": "antigravity"}),
        ("member_sessions", (), {"runtime": "antigravity"}),
        (
            "member_bind",
            ("m-1", "11111111-1111-1111-1111-111111111111"),
            {"runtime": "antigravity"},
        ),
    ]


def test_mcp_accepts_runtime_parameters_for_antigravity() -> None:
    from dataclasses import dataclass
    from urllib.request import Request

    @dataclass
    class FakeResponse:
        status: int
        headers: Mapping[str, str]
        content: bytes

        def read(self) -> bytes:
            return self.content

        def close(self) -> None:
            pass

    recorded: list[tuple[str, str, dict[str, Any] | None]] = []

    def fake_opener(request: Request, *, timeout: float) -> HttpResponse:
        del timeout
        body = json.loads(request.data.decode("utf-8")) if isinstance(request.data, bytes) else None
        recorded.append((request.get_method(), request.full_url, body))
        return FakeResponse(200, {"X-Request-Id": "req-ok"}, b'{"ok":true}')

    client = ConfluaClient(
        "http://127.0.0.1:9081",
        5.0,
        opener=fake_opener,
        session_id="agy-session-1",
    )
    server = create_mcp_server(client)

    async def exercise() -> None:
        r1 = await server.call_tool(
            "session_models", {"runtime": "antigravity", "include_all": True}
        )
        r2 = await server.call_tool(
            "member_sessions", {"channel_id": "ch-1", "runtime": "antigravity"}
        )
        r3 = await server.call_tool(
            "member_add",
            {
                "channel_id": "ch-1",
                "name": "Agy Peer",
                "session": {"kind": "new", "model": "gemini-3-flash", "runtime": "antigravity"},
            },
        )
        for res in (r1, r2, r3):
            assert hasattr(res, "content")
            payload = json.loads(res.content[0].text)  # type: ignore[union-attr]
            assert "error" not in payload

    asyncio.run(exercise())

    assert (
        "GET",
        "http://127.0.0.1:9081/api/session/models?runtime=antigravity&all=true",
        None,
    ) in recorded
    assert (
        "GET",
        "http://127.0.0.1:9081/api/channel/ch-1/session?runtime=antigravity",
        None,
    ) in recorded
    add_bodies = [body for _m, url, body in recorded if url.endswith("/member/add")]
    assert len(add_bodies) == 1
    assert add_bodies[0] is not None
    assert add_bodies[0]["session"]["runtime"] == "antigravity"


def test_install_script_supports_agy_and_skips_missing_clients_with_warning(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    import sys

    script_path = Path(__file__).resolve().parents[3] / "scripts" / "install.py"
    spec = importlib.util.spec_from_file_location("conflua_install", script_path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    monkeypatch.setitem(sys.modules, "conflua_install", module)
    spec.loader.exec_module(module)

    plugin_dir = tmp_path / "plugins" / "conflua"
    (plugin_dir / "skills" / "conflua").mkdir(parents=True)
    (plugin_dir / "skills" / "conflua" / "SKILL.md").write_text("---\nname: conflua\n---\n")
    (plugin_dir / "plugin.json").write_text(json.dumps({"name": "conflua"}), encoding="utf-8")

    monkeypatch.setattr(module, "REPOSITORY_ROOT", tmp_path)
    monkeypatch.setattr(module, "PLUGIN_PACKAGES", {"conflua": plugin_dir})
    monkeypatch.setattr(module, "PLUGIN_MARKETPLACE_ROOT", tmp_path)

    # When both codex and agy are absent (non-strict), skip cleanly with warning logs
    monkeypatch.setattr(module.shutil, "which", lambda _name: None)
    with caplog.at_level("WARNING"):
        assert module.main(["plugin", "check", "--codex", "--agy"]) == 0
        assert module.main(["plugin", "apply", "--codex", "--agy"]) == 0
    assert any(
        "client=codex" in rec.message and "action=skip" in rec.message for rec in caplog.records
    )
    assert any(
        "client=agy" in rec.message and "action=skip" in rec.message for rec in caplog.records
    )

    # With --strict, missing required clients still fail
    assert module.main(["plugin", "check", "--codex", "--agy", "--strict"]) == 1

    # When only agy is present, skip codex and run agy validate/install/list
    executed: list[list[str]] = []

    def fake_run(cmd: list[str], **_kwargs: Any) -> subprocess.CompletedProcess[str]:
        executed.append(list(cmd))
        stdout = json.dumps([{"name": "conflua"}]) if cmd[1:3] == ["plugin", "list"] else ""
        return subprocess.CompletedProcess(cmd, 0, stdout=stdout, stderr="")

    monkeypatch.setattr(
        module.shutil,
        "which",
        lambda name: "C:/bin/agy.exe" if name == "agy" else None,
    )
    monkeypatch.setattr(module.subprocess, "run", fake_run)

    assert module.main(["plugin", "check", "--codex", "--agy"]) == 0
    assert executed == [["C:/bin/agy.exe", "plugin", "validate", str(plugin_dir)]]

    executed.clear()
    assert module.main(["plugin", "apply", "--codex", "--agy"]) == 0
    assert executed == [
        ["C:/bin/agy.exe", "plugin", "validate", str(plugin_dir)],
        ["C:/bin/agy.exe", "plugin", "install", str(plugin_dir)],
        ["C:/bin/agy.exe", "plugin", "list", "--json"],
    ]


def test_mcp_covers_preferences_capabilities_group_preserve_and_antigravity_env(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    from dataclasses import dataclass
    from urllib.request import Request

    @dataclass
    class FakeResponse:
        status: int
        headers: Mapping[str, str]
        content: bytes

        def read(self) -> bytes:
            return self.content

        def close(self) -> None:
            pass

    recorded: list[tuple[str, str, dict[str, Any] | None, str | None, float]] = []

    def fake_opener(request: Request, *, timeout: float) -> HttpResponse:
        body = json.loads(request.data.decode("utf-8")) if isinstance(request.data, bytes) else None
        recorded.append(
            (
                request.get_method(),
                request.full_url,
                body,
                request.headers.get("X-conflua-session-id"),
                timeout,
            )
        )
        if "/session/agy-env-session/member" in request.full_url:
            return FakeResponse(200, {"X-Request-Id": "req-member"}, b'{"id":"member-self"}')
        if request.full_url.endswith("/codex-proxy/apply"):
            return FakeResponse(204, {"X-Request-Id": "req-apply"}, b"")
        return FakeResponse(200, {"X-Request-Id": "req-ok"}, b'{"ok":true}')

    monkeypatch.setenv("ANTIGRAVITY_CONVERSATION_ID", "agy-env-session")
    client = ConfluaClient("http://127.0.0.1:9081", 5.0, opener=fake_opener)
    server = create_mcp_server(client)

    async def exercise() -> None:
        unconfirmed = await server.call_tool("preferences_apply_codex_proxy", {})
        assert isinstance(unconfirmed, CallToolResult) and unconfirmed.is_error
        unconfirmed_payload = json.loads(unconfirmed.content[0].text)  # type: ignore[union-attr]
        assert unconfirmed_payload["error"]["code"] == "confirmation_required"

        results = [
            await server.call_tool("preferences_get", {}),
            await server.call_tool(
                "preferences_update",
                {
                    "antigravity_path": "agy",
                    "antigravity_permission": "sandbox-auto",
                    "codex_permission": "workspace-write",
                    "codex_models": ["codex-model"],
                    "antigravity_models": [],
                    "codex_https_proxy": "http://127.0.0.1:7890",
                    "antigravity_https_proxy": "",
                },
            ),
            await server.call_tool("preferences_apply_codex_proxy", {"confirmed": True}),
            await server.call_tool(
                "channel_skills",
                {"channel_id": "ch-1", "force_reload": True, "runtime": "antigravity"},
            ),
            await server.call_tool("member_mcp", {"channel_id": "ch-1", "member_id": "m-1"}),
            await server.call_tool(
                "member_group_delete",
                {"channel_id": "ch-1", "group_id": "g-1", "close_session": False},
            ),
            await server.call_tool(
                "member_add",
                {
                    "channel_id": "ch-1",
                    "name": "Agy Thinker",
                    "session": {
                        "kind": "new",
                        "model": "gemini-3-flash",
                        "runtime": "antigravity",
                        "reasoningEffort": "high",
                    },
                },
            ),
            await server.call_tool(
                "message_publish",
                {
                    "channel_id": "ch-1",
                    "publication_id": "pub-cap-1",
                    "content": "请使用指定技能检查",
                    "mentioned_member_ids": ["m-1"],
                    "capabilities": [
                        {"type": "skill", "id": "skill-1", "name": "dev-check"},
                        {"type": "mcp_server", "id": "conflua", "name": "Conflua"},
                    ],
                },
            ),
        ]
        for res in results:
            assert hasattr(res, "content")
            payload = json.loads(res.content[0].text)  # type: ignore[union-attr]
            assert "error" not in payload

    asyncio.run(exercise())

    assert all(session_header == "agy-env-session" for *_rest, session_header, _t in recorded)
    assert (
        "GET",
        "http://127.0.0.1:9081/api/preferences",
        None,
        "agy-env-session",
        5.0,
    ) in recorded
    patch_pref = next(
        body for m, url, body, _s, _t in recorded if m == "PATCH" and "/preferences" in url
    )
    assert patch_pref == {
        "agents": {
            "codex": {
                "permission": "workspace-write",
                "models": ["codex-model"],
                "HTTPS_PROXY": "http://127.0.0.1:7890",
            },
            "antigravity": {
                "path": "agy",
                "permission": "sandbox-auto",
                "models": [],
                "HTTPS_PROXY": "",
            },
        }
    }
    assert any(
        m == "POST"
        and url == "http://127.0.0.1:9081/api/preferences/codex-proxy/apply"
        and body == {"confirmed": True}
        and timeout == 5.0
        for m, url, body, _s, timeout in recorded
    )
    assert any(
        m == "GET"
        and url
        == "http://127.0.0.1:9081/api/channel/ch-1/skills?force_reload=true&runtime=antigravity"
        for m, url, _b, _s, _t in recorded
    )
    assert any(
        m == "GET" and url == "http://127.0.0.1:9081/api/channel/ch-1/member/m-1/mcp"
        for m, url, _b, _s, _t in recorded
    )
    assert any(
        m == "DELETE"
        and url
        == "http://127.0.0.1:9081/api/channel/ch-1/member/group/g-1?confirm_contents=true&close_session=false"
        for m, url, _b, _s, _t in recorded
    )
    add_body = next(body for _m, url, body, _s, _t in recorded if url.endswith("/member/add"))
    assert add_body is not None
    assert add_body["session"] == {
        "kind": "new",
        "model": "gemini-3-flash",
        "runtime": "antigravity",
        "reasoningEffort": "high",
    }
    publish_body = next(body for _m, url, body, _s, _t in recorded if url.endswith("/message"))
    assert publish_body is not None
    assert publish_body["capabilities"] == [
        {"type": "skill", "id": "skill-1", "name": "dev-check"},
        {"type": "mcp_server", "id": "conflua", "name": "Conflua"},
    ]


def test_mcp_preferences_apply_codex_proxy_uses_default_runtime_timeout() -> None:
    response = Mock(spec=HttpResponse, status=204, headers={})
    response.read.return_value = b""
    opener = Mock(return_value=response)
    client = ConfluaClient("http://127.0.0.1:9081", opener=opener, session_id="test-session")
    server = create_mcp_server(client)

    result = asyncio.run(server.call_tool("preferences_apply_codex_proxy", {"confirmed": True}))

    assert isinstance(result, CallToolResult) and not result.is_error
    opener.assert_called_once()
    assert opener.call_args.kwargs["timeout"] == 60.0


def test_cli_atomic_session_preferences_capabilities_and_seq_commands(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    calls: list[tuple[str, tuple[Any, ...], dict[str, Any]]] = []

    def make_stub(name: str) -> Any:
        def stub(_self: ConfluaClient, *args: Any, **kwargs: Any) -> ApiResult:
            calls.append((name, args, kwargs))
            return ApiResult({"ok": name}, "req-cli")

        return stub

    for method in (
        "session_models",
        "session_create",
        "session_get",
        "session_close",
        "session_bindings",
        "preferences_get",
        "preferences_update",
        "preferences_apply_codex_proxy",
        "channel_skills",
        "member_mcp",
        "member_group_delete",
        "message_get",
        "message_publish",
        "queue_delete",
        "delivery_list",
        "delivery_get",
    ):
        monkeypatch.setattr(ConfluaClient, method, make_stub(method))

    sid = "11111111-1111-1111-1111-111111111111"
    assert main(["session", "models", "--runtime", "antigravity", "--all", "-o", "json"]) == 0
    assert (
        main(
            [
                "session",
                "create",
                "--cwd",
                "d:/proj",
                "-m",
                "gemini-3-flash",
                "--runtime",
                "antigravity",
                "--reasoning-effort",
                "high",
                "-o",
                "json",
            ]
        )
        == 0
    )
    assert main(["session", "get", sid, "--runtime", "antigravity", "-o", "json"]) == 0
    assert main(["session", "close", sid]) == 0
    assert main(["session", "bindings", sid]) == 0
    assert main(["preferences", "get"]) == 0
    assert (
        main(
            [
                "preferences",
                "update",
                "--antigravity-path",
                "agy",
                "--antigravity-permission",
                "plan",
                "--codex-models",
                "first,second",
                "--antigravity-models=",
                "--codex-https-proxy",
                "http://127.0.0.1:7890",
                "--antigravity-https-proxy=",
                "--grok-path",
                "grok",
                "--grok-permission",
                "default",
                "--grok-models",
                "grok-build,grok-fast",
                "--grok-https-proxy=",
            ]
        )
        == 0
    )
    assert main(["preferences", "apply-codex-proxy", "--confirm"]) == 0
    assert main(["preferences", "apply-codex-proxy"]) == 0
    assert (
        main(
            [
                "--channel-id",
                "ch-1",
                "channel",
                "skills",
                "--force-reload",
                "--runtime",
                "antigravity",
            ]
        )
        == 0
    )
    assert main(["--channel-id", "ch-1", "member", "mcp", "m-1"]) == 0
    assert (
        main(
            [
                "--channel-id",
                "ch-1",
                "member",
                "group",
                "delete",
                "g-1",
                "--confirm-contents",
                "--no-close-session",
            ]
        )
        == 0
    )
    assert main(["--channel-id", "ch-1", "message", "get", "--message-seq", "5"]) == 0
    assert (
        main(
            [
                "--channel-id",
                "ch-1",
                "message",
                "publish",
                "--publication-id",
                "pub-1",
                "--content",
                "hi",
                "--mention",
                "m-1",
                "--skill",
                "skill-1=dev-check",
                "--mcp-server",
                "conflua",
            ]
        )
        == 0
    )
    assert main(["--channel-id", "ch-1", "queue", "delete", "--message-seq", "5"]) == 0
    assert main(["--channel-id", "ch-1", "delivery", "list", "--message-seq", "5"]) == 0
    assert main(["--channel-id", "ch-1", "delivery", "get", "del-1", "--message-seq", "5"]) == 0
    assert main(["--channel-id", "ch-1", "delivery", "get", "msg-1", "del-1"]) == 0
    # CLI keeps atomic boundary: composed member add / member remove are not CLI commands
    assert main(["--channel-id", "ch-1", "member", "add"]) == 2
    assert main(["--channel-id", "ch-1", "member", "remove", "m-1"]) == 2
    _ = capsys.readouterr()

    assert calls[0] == ("session_models", (), {"runtime": "antigravity", "include_all": True})
    assert calls[1] == (
        "session_create",
        ("d:/proj", "gemini-3-flash"),
        {"runtime": "antigravity", "reasoning_effort": "high"},
    )
    assert calls[2] == ("session_get", (sid,), {"runtime": "antigravity"})
    assert calls[3] == ("session_close", (sid,), {})
    assert calls[4] == ("session_bindings", (sid,), {})
    assert calls[5] == ("preferences_get", (), {})
    assert calls[6] == (
        "preferences_update",
        (),
        {
            "language": None,
            "theme": None,
            "codex_path": None,
            "codex_permission": None,
            "antigravity_path": "agy",
            "antigravity_permission": "plan",
            "codex_models": ["first", "second"],
            "antigravity_models": [],
            "codex_https_proxy": "http://127.0.0.1:7890",
            "antigravity_https_proxy": "",
            "grok_path": "grok",
            "grok_permission": "default",
            "grok_models": ["grok-build", "grok-fast"],
            "grok_https_proxy": "",
        },
    )
    assert calls[7] == ("preferences_apply_codex_proxy", (), {"confirmed": True})
    assert calls[8] == ("preferences_apply_codex_proxy", (), {"confirmed": False})
    assert calls[9] == (
        "channel_skills",
        (),
        {"force_reload": True, "runtime": "antigravity"},
    )
    assert calls[10] == ("member_mcp", ("m-1",), {})
    assert calls[11] == (
        "member_group_delete",
        ("g-1",),
        {"confirm_contents": True, "close_session": False},
    )
    assert calls[12] == ("message_get", (None,), {"message_seq": 5})
    pub_call = calls[13]
    assert pub_call[0] == "message_publish"
    caps = pub_call[2]["capabilities"]
    assert [c.model_dump() for c in caps] == [
        {"id": "skill-1", "name": "dev-check", "type": "skill"},
        {"id": "conflua", "name": "conflua", "type": "mcp_server"},
    ]
    assert calls[14] == ("queue_delete", (None,), {"message_seq": 5})
    assert calls[15] == ("delivery_list", (None, None, None), {"message_seq": 5})
    assert calls[16] == ("delivery_get", (None, "del-1"), {"message_seq": 5})
    assert calls[17] == ("delivery_get", ("msg-1", "del-1"), {})
    monkeypatch.undo()
    assert main(["preferences", "apply-codex-proxy", "-o", "json"]) == 2
    apply_err = json.loads(capsys.readouterr().err)
    assert apply_err["error"]["code"] == "confirmation_required"


def test_cli_and_mcp_local_agy_diagnostics_work_without_server(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    from conflua.domain.rooms.rules import normalize_workspace_path
    from conflua.infrastructure.antigravity.driver import AntigravityRuntimeAdapter

    sid = "11111111-1111-4111-8111-111111111111"
    working_path = normalize_workspace_path(str(tmp_path))

    monkeypatch.setattr(
        AntigravityRuntimeAdapter,
        "list_models",
        lambda _self: [
            SessionModelOption(
                id="gemini-3-flash",
                model="gemini-3-flash",
                display_name="Gemini 3 Flash",
                description="",
                default_reasoning_effort="medium",
                supported_reasoning_efforts=["low", "medium", "high"],
            )
        ],
    )
    monkeypatch.setattr(
        AntigravityRuntimeAdapter,
        "list_sessions",
        lambda _self, path: [
            SessionInfo(
                id=sid,
                provider="antigravity",
                name="Local Agy",
                status="idle",
                cwd=path,
                runtime="antigravity",
            )
        ],
    )
    monkeypatch.setattr(
        AntigravityRuntimeAdapter,
        "find_session",
        lambda _self, target_id: (
            SessionInfo(
                id=sid,
                provider="antigravity",
                name="Local Agy",
                status="idle",
                cwd=working_path,
                runtime="antigravity",
            )
            if target_id == sid
            else None
        ),
    )
    monkeypatch.setenv("CONFLUA_URL", "invalid-http-address")

    assert main(["agy", "models", "-o", "json"]) == 0
    models_out = json.loads(capsys.readouterr().out)
    assert models_out["requestId"] is None
    assert models_out["data"][0]["model"] == "gemini-3-flash"
    assert models_out["data"][0]["supportedReasoningEfforts"] == ["low", "medium", "high"]

    assert main(["agy", "models"]) == 0
    assert "gemini-3-flash" in capsys.readouterr().out

    assert main(["agy", "session", "list", "--cwd", str(tmp_path), "-o", "json"]) == 0
    list_out = json.loads(capsys.readouterr().out)
    assert list_out == {
        "requestId": None,
        "data": [{"id": sid, "name": "Local Agy", "cwd": working_path, "status": "idle"}],
    }

    assert main(["agy", "session", "get", sid, "--cwd", str(tmp_path), "-o", "json"]) == 0
    get_out = json.loads(capsys.readouterr().out)
    assert get_out["data"]["runtime"] == "antigravity"
    assert get_out["data"]["status"] == "idle"


def test_cli_local_codex_models_works_without_server(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    from conflua.interfaces import codex_local

    driver = Mock()
    driver.list_models.return_value = [
        SessionModelOption(
            id="gpt-5-codex",
            model="gpt-5-codex",
            display_name="GPT-5 Codex",
            description="Codex model",
            default_reasoning_effort="high",
            supported_reasoning_efforts=["low", "medium", "high"],
        )
    ]
    monkeypatch.setattr(codex_local, "_driver", lambda: driver)
    monkeypatch.setenv("CONFLUA_URL", "invalid-http-address")

    assert main(["codex", "models", "-o", "json"]) == 0
    out = json.loads(capsys.readouterr().out)
    assert out["requestId"] is None
    assert out["data"][0]["model"] == "gpt-5-codex"
    assert out["data"][0]["defaultReasoningEffort"] == "high"

    assert main(["codex", "models"]) == 0
    assert "gpt-5-codex" in capsys.readouterr().out
