from __future__ import annotations

import logging
import sys
from collections.abc import Callable
from pathlib import Path
from threading import Event
from typing import Any
from unittest.mock import MagicMock, Mock

import httpx2 as httpx
import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient
from starlette.types import ASGIApp, Receive, Scope, Send

from conflua.application.agent_setup.ports import (
    InstallCancellation,
    InstallExecutionResult,
    ProbeSnapshot,
)
from conflua.application.agent_setup.service import AgentSetupService
from conflua.application.dto.agent_setup import AgentInstallGuide, AgentSetupPlatform
from conflua.application.dto.preferences import (
    AgentPreferences,
    AntigravityAgentPreferences,
    CodexAgentPreferences,
    StoredPreferences,
    UpdateAgentPreferences,
)
from conflua.application.errors.agent_setup import (
    InstallerUnavailableError,
    LoginTerminalUnavailableError,
)
from conflua.application.preferences.service import PreferencesService
from conflua.bootstrap import desktop
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.http import build_app
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.agent_setup.catalog import build_install_guide
from conflua.infrastructure.persistence.dependencies import create_database
from conflua.interfaces.http.exception_handlers import (
    register_exception_handlers,
    unexpected_exception_handler,
)
from conflua.interfaces.http.middleware import (
    RequestLoggingMiddleware,
    RequestTransactionMiddleware,
)
from conflua.interfaces.http.routes import api_router


class InMemoryPreferencesStore:
    def __init__(self, initial: StoredPreferences | None = None) -> None:
        self._stored = initial or StoredPreferences()

    def load(self) -> StoredPreferences:
        return self._stored

    def update(
        self,
        *,
        language: Any = None,
        theme: Any = None,
        user_name: Any = None,
        agents: UpdateAgentPreferences | None = None,
    ) -> StoredPreferences:
        current = self._stored.model_dump(by_alias=True, exclude_none=True)
        if language is not None:
            current["language"] = language
        if theme is not None:
            current["theme"] = theme
        if user_name is not None:
            current["userName"] = user_name
        if agents is not None:
            merged_agents = dict(current.get("agents", {}))
            for key, value in agents.model_dump(by_alias=True, exclude_none=True).items():
                section = dict(merged_agents.get(key, {}))
                section.update(value)
                merged_agents[key] = section
            current["agents"] = merged_agents
        self._stored = StoredPreferences.model_validate(current)
        return self._stored


class FakeInspector:
    def __init__(self, *, platform: AgentSetupPlatform = "windows") -> None:
        self._platform: AgentSetupPlatform = platform
        self.probe_calls: list[tuple[AgentRuntime, str]] = []
        self.snapshots: dict[AgentRuntime, ProbeSnapshot] = {
            "codex": ProbeSnapshot(runtime="codex", status="missing", configured_path="codex"),
            "antigravity": ProbeSnapshot(
                runtime="antigravity",
                status="installed",
                configured_path="agy",
                resolved_path=r"C:\Users\demo\AppData\Local\agy\bin\agy.exe",
                version="1.2.3",
            ),
            "grok": ProbeSnapshot(runtime="grok", status="missing", configured_path="grok"),
            "claude": ProbeSnapshot(runtime="claude", status="missing", configured_path="claude"),
        }

    @property
    def platform(self) -> AgentSetupPlatform:
        return self._platform

    def can_install(self) -> bool:
        return True

    def can_open_login_terminal(self) -> bool:
        return True

    def build_guide(self, runtime: AgentRuntime) -> AgentInstallGuide:
        return build_install_guide(runtime, self._platform)

    def probe(self, runtime: AgentRuntime, configured_path: str) -> ProbeSnapshot:
        self.probe_calls.append((runtime, configured_path))
        template = self.snapshots[runtime]
        return ProbeSnapshot(
            runtime=runtime,
            status=template.status,
            configured_path=configured_path,
            resolved_path=template.resolved_path,
            detected_default_path=template.detected_default_path,
            version=template.version,
            prerequisites=template.prerequisites,
        )


class FakeInstaller:
    def __init__(self) -> None:
        self.available_error: Exception | None = None
        self.login_error: Exception | None = None
        self.run_handler: (
            Callable[
                [AgentRuntime, str, float, Callable[[str], None], InstallCancellation],
                InstallExecutionResult,
            ]
            | None
        ) = None
        self.login_calls: list[tuple[AgentRuntime, str, str]] = []

    def ensure_install_available(self, runtime: AgentRuntime) -> None:
        del runtime
        if self.available_error is not None:
            raise self.available_error

    def run_install(
        self,
        runtime: AgentRuntime,
        *,
        https_proxy: str,
        timeout: float,
        on_log: Callable[[str], None],
        cancellation: InstallCancellation,
    ) -> InstallExecutionResult:
        if self.run_handler is not None:
            return self.run_handler(runtime, https_proxy, timeout, on_log, cancellation)
        on_log("==> Downloading official installer")
        on_log("==> Done")
        return InstallExecutionResult(exit_code=0)

    def open_login_terminal(
        self,
        runtime: AgentRuntime,
        resolved_path: str,
        *,
        https_proxy: str,
    ) -> str:
        self.login_calls.append((runtime, resolved_path, https_proxy))
        if self.login_error is not None:
            raise self.login_error
        return "agy" if runtime == "antigravity" else f"{runtime} login"


def _create_route_app(
    *,
    preferences: PreferencesService | None = None,
    inspector: FakeInspector | None = None,
    installer: FakeInstaller | None = None,
    on_install_succeeded: Callable[[AgentRuntime], bool] | None = None,
) -> tuple[FastAPI, AgentSetupService, FakeInspector, FakeInstaller]:
    prefs = preferences or PreferencesService(
        "zh-CN",
        "system",
        InMemoryPreferencesStore(),
        "zh-CN",
        default_agents=AgentPreferences(
            codex=CodexAgentPreferences(path="codex", HTTPS_PROXY="http://127.0.0.1:7897"),
            antigravity=AntigravityAgentPreferences(
                path="agy", HTTPS_PROXY="http://127.0.0.1:8080"
            ),
        ),
    )
    insp = inspector or FakeInspector()
    inst = installer or FakeInstaller()
    service = AgentSetupService(prefs, insp, inst, on_install_succeeded=on_install_succeeded)

    app = FastAPI()
    app.state.config = load_settings().to_app_config()
    app.state.logger = logging.getLogger(__name__)
    app.state.preferences = prefs
    app.state.agent_setup = service
    register_exception_handlers(app)
    transaction_factory = Mock(side_effect=AssertionError("unexpected database transaction"))
    app.add_middleware(RequestTransactionMiddleware, transaction_factory=transaction_factory)
    app.add_middleware(RequestLoggingMiddleware, exception_handler=unexpected_exception_handler)
    app.include_router(api_router)
    return app, service, insp, inst


def _scope_override_wrapper(
    app: ASGIApp,
    *,
    conflua_remote: bool = False,
    client: tuple[str, int] | None | object = ...,
    extra_headers: list[tuple[bytes, bytes]] | None = None,
) -> ASGIApp:
    async def wrapped(scope: Scope, receive: Receive, send: Send) -> None:
        patched = dict(scope)
        if conflua_remote:
            patched["conflua_remote"] = True
        if client is not ...:
            patched["client"] = client
        if extra_headers is not None:
            patched["headers"] = [*patched.get("headers", []), *extra_headers]
        await app(patched, receive, send)

    return wrapped


def _wait_terminal_http(client: TestClient, runtime: AgentRuntime) -> dict[str, Any]:
    for _ in range(200):
        resp = client.get(f"/api/preferences/agents/{runtime}/install")
        assert resp.status_code == 200
        payload = resp.json()
        if payload["job"] is not None and payload["job"]["status"] != "running":
            return dict(payload)
        Event().wait(0.01)
    raise AssertionError(f"Install job for {runtime} did not reach terminal state")


def test_agent_setup_endpoints_happy_path_and_transaction_exemption() -> None:
    started = Event()
    release = Event()
    synced: list[AgentRuntime] = []

    def record_sync(runtime: AgentRuntime) -> bool:
        synced.append(runtime)
        return True

    app, service, inspector, installer = _create_route_app(on_install_succeeded=record_sync)

    def controlled_install(
        runtime: AgentRuntime,
        https_proxy: str,
        timeout: float,
        on_log: Callable[[str], None],
        cancellation: InstallCancellation,
    ) -> InstallExecutionResult:
        del https_proxy, timeout, cancellation
        on_log("step-0")
        on_log("step-1")
        started.set()
        assert release.wait(timeout=5.0)
        on_log("step-2")
        inspector.snapshots[runtime] = ProbeSnapshot(
            runtime=runtime,
            status="installed",
            configured_path="codex",
            resolved_path=r"C:\Users\demo\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe",
            version="0.118.0",
        )
        return InstallExecutionResult(exit_code=0)

    installer.run_handler = controlled_install

    with TestClient(app) as client:
        all_resp = client.get("/api/preferences/agents/setup")
        assert all_resp.status_code == 200
        all_data = all_resp.json()
        assert all_data["platform"] == "windows"
        assert all_data["canInstall"] is True
        assert all_data["canOpenLoginTerminal"] is True
        assert set(all_data["agents"].keys()) == {"codex", "antigravity", "grok", "claude"}
        assert all_data["agents"]["codex"]["status"] == "missing"
        assert all_data["agents"]["antigravity"]["status"] == "installed"
        assert all_data["agents"]["antigravity"]["version"] == "1.2.3"

        single_resp = client.get("/api/preferences/agents/codex/setup", params={"refresh": "true"})
        assert single_resp.status_code == 200
        single_data = single_resp.json()
        assert set(single_data.keys()) == {
            "platform",
            "canInstall",
            "canOpenLoginTerminal",
            "agent",
        }
        assert single_data["agent"]["runtime"] == "codex"
        assert single_data["agent"]["httpsProxy"] == "http://127.0.0.1:7897"

        # Before any install: GET /install returns job=null, agent=null
        before_resp = client.get("/api/preferences/agents/codex/install")
        assert before_resp.status_code == 200
        assert before_resp.json() == {"job": None, "agent": None}

        # Start install: returns 202 Accepted
        start_resp = client.post(
            "/api/preferences/agents/codex/install",
            json={"confirmed": True},
            headers={"Origin": "http://127.0.0.1:9081"},
        )
        assert start_resp.status_code == 202
        start_job = start_resp.json()["job"]
        assert start_job["runtime"] == "codex"
        assert start_job["status"] == "running"
        assert start_job["usingProxy"] is True
        assert started.wait(timeout=5.0)

        # Concurrent install returns 409 agent_install_in_progress
        conflict = client.post(
            "/api/preferences/agents/codex/install",
            json={"confirmed": True},
        )
        assert conflict.status_code == 409
        assert conflict.json()["code"] == "agent_install_in_progress"
        assert conflict.json()["requestId"]

        # Incremental poll while running
        running_poll = client.get("/api/preferences/agents/codex/install", params={"after": 0})
        assert running_poll.status_code == 200
        running_data = running_poll.json()
        assert running_data["agent"] is None
        assert running_data["job"]["logs"] == ["step-0", "step-1"]
        cursor = running_data["job"]["logCursor"]
        assert cursor == 2

        release.set()
        _wait_terminal_http(client, "codex")

        # Incremental poll from previous cursor gets remaining line + fresh agent snapshot
        after_poll = client.get("/api/preferences/agents/codex/install", params={"after": cursor})
        assert after_poll.status_code == 200
        after_data = after_poll.json()
        assert after_data["job"]["status"] == "succeeded"
        assert after_data["job"]["logs"] == ["step-2"]
        assert after_data["job"]["pluginSyncTriggered"] is True
        assert after_data["agent"]["status"] == "installed"
        assert after_data["agent"]["version"] == "0.118.0"
        assert synced == ["codex"]

        # Login terminal on installed runtime succeeds (empty body allowed)
        login_resp = client.post("/api/preferences/agents/antigravity/login-terminal")
        assert login_resp.status_code == 200
        assert login_resp.json() == {"launched": True, "command": "agy"}
        assert installer.login_calls == [
            (
                "antigravity",
                r"C:\Users\demo\AppData\Local\agy\bin\agy.exe",
                "http://127.0.0.1:8080",
            )
        ]

    service.close()


def test_agent_setup_validation_and_error_status_mappings() -> None:
    app, service, _inspector, installer = _create_route_app()

    with TestClient(app) as client:
        # Invalid runtime -> 422
        assert client.get("/api/preferences/agents/unknown/setup").status_code == 422
        assert (
            client.post(
                "/api/preferences/agents/unknown/install", json={"confirmed": True}
            ).status_code
            == 422
        )

        # Invalid confirmed payloads -> 422 validation_error
        for bad_payload in (
            {},
            {"confirmed": False},
            {"confirmed": 1},
            {"confirmed": "true"},
            {"confirmed": True, "command": "echo evil"},
        ):
            resp = client.post("/api/preferences/agents/codex/install", json=bad_payload)
            assert resp.status_code == 422
            assert resp.json()["code"] == "validation_error"

        # Negative after cursor -> 422
        assert (
            client.get("/api/preferences/agents/codex/install", params={"after": -1}).status_code
            == 422
        )

        # Cancel when no job exists -> 404 agent_install_not_found
        cancel_missing = client.post("/api/preferences/agents/codex/install/cancel")
        assert cancel_missing.status_code == 404
        assert cancel_missing.json()["code"] == "agent_install_not_found"

        # Login terminal on uninstalled runtime -> 409 agent_not_installed
        login_missing = client.post("/api/preferences/agents/codex/login-terminal")
        assert login_missing.status_code == 409
        assert login_missing.json()["code"] == "agent_not_installed"

        # Installer unavailable -> 503 installer_unavailable
        installer.available_error = InstallerUnavailableError("missing powershell")
        unavailable = client.post("/api/preferences/agents/codex/install", json={"confirmed": True})
        assert unavailable.status_code == 503
        assert unavailable.json()["code"] == "installer_unavailable"

        # Login terminal unavailable -> 503 login_terminal_unavailable
        installer.login_error = LoginTerminalUnavailableError("no graphical desktop")
        no_terminal = client.post("/api/preferences/agents/antigravity/login-terminal")
        assert no_terminal.status_code == 503
        assert no_terminal.json()["code"] == "login_terminal_unavailable"

    service.close()


def test_cancel_running_install_via_http() -> None:
    app, service, _inspector, installer = _create_route_app()
    started = Event()
    terminated = Event()

    def blocking_install(
        runtime: AgentRuntime,
        https_proxy: str,
        timeout: float,
        on_log: Callable[[str], None],
        cancellation: InstallCancellation,
    ) -> InstallExecutionResult:
        del runtime, https_proxy, timeout
        on_log("working...")
        cancellation.register(terminated.set)
        started.set()
        terminated.wait(timeout=5.0)
        return InstallExecutionResult(exit_code=1, cancelled=cancellation.is_cancelled)

    installer.run_handler = blocking_install

    with TestClient(app) as client:
        resp = client.post("/api/preferences/agents/grok/install", json={"confirmed": True})
        assert resp.status_code == 202
        assert started.wait(timeout=5.0)

        cancel_resp = client.post("/api/preferences/agents/grok/install/cancel")
        assert cancel_resp.status_code == 200
        job = cancel_resp.json()["job"]
        assert job["status"] == "cancelled"
        assert job["errorCode"] == "install_cancelled"
        assert terminated.is_set()

    service.close()


@pytest.mark.parametrize(
    ("scenario", "wrapper_kwargs", "headers"),
    [
        ("conflua_remote", {"conflua_remote": True}, {}),
        ("non_loopback_ip", {"client": ("192.168.1.42", 54321)}, {}),
        ("missing_client", {"client": None}, {}),
        ("evil_origin", {}, {"Origin": "https://evil.example"}),
        ("subdomain_spoof_origin", {}, {"Origin": "http://127.0.0.1.evil.example"}),
        ("lan_origin", {}, {"Origin": "http://192.168.1.42:9081"}),
        ("zero_port_origin", {}, {"Origin": "http://127.0.0.1:0"}),
        ("overflow_port_origin", {}, {"Origin": "http://127.0.0.1:65536"}),
        (
            "duplicate_origin",
            {
                "extra_headers": [
                    (b"origin", b"http://127.0.0.1:9081"),
                    (b"origin", b"http://localhost:9081"),
                ]
            },
            {},
        ),
    ],
)
def test_local_only_security_guard_blocks_writes_and_downgrades_reads(
    scenario: str,
    wrapper_kwargs: dict[str, Any],
    headers: dict[str, str],
) -> None:
    del scenario
    app, service, _inspector, _installer = _create_route_app()
    # Create an existing local job so we can verify remote GET hides installJob
    with TestClient(app) as local_client:
        local_client.post("/api/preferences/agents/codex/install", json={"confirmed": True})
        _wait_terminal_http(local_client, "codex")

    wrapped_app = _scope_override_wrapper(app, **wrapper_kwargs)
    transport = httpx.ASGITransport(app=wrapped_app)

    async def exercise() -> None:
        async with httpx.AsyncClient(transport=transport, base_url="http://testserver") as client:
            # All 3 write/exec POST endpoints must reject with 403 local_only_operation
            install_resp = await client.post(
                "/api/preferences/agents/codex/install",
                json={"confirmed": True},
                headers=headers,
            )
            assert install_resp.status_code == 403
            assert install_resp.json()["code"] == "local_only_operation"
            assert install_resp.json()["requestId"]

            cancel_resp = await client.post(
                "/api/preferences/agents/codex/install/cancel",
                headers=headers,
            )
            assert cancel_resp.status_code == 403
            assert cancel_resp.json()["code"] == "local_only_operation"

            login_resp = await client.post(
                "/api/preferences/agents/antigravity/login-terminal",
                headers=headers,
            )
            assert login_resp.status_code == 403
            assert login_resp.json()["code"] == "local_only_operation"

            # Read-only GET endpoints succeed with downgraded capabilities and null installJob
            all_resp = await client.get("/api/preferences/agents/setup", headers=headers)
            assert all_resp.status_code == 200
            all_body = all_resp.json()
            assert all_body["canInstall"] is False
            assert all_body["canOpenLoginTerminal"] is False
            assert all_body["agents"]["codex"]["installJob"] is None

            one_resp = await client.get("/api/preferences/agents/codex/setup", headers=headers)
            assert one_resp.status_code == 200
            one_body = one_resp.json()
            assert one_body["canInstall"] is False
            assert one_body["canOpenLoginTerminal"] is False
            assert one_body["agent"]["installJob"] is None

            status_resp = await client.get("/api/preferences/agents/codex/install", headers=headers)
            assert status_resp.status_code == 200
            assert status_resp.json() == {"job": None, "agent": None}

    import asyncio

    asyncio.run(exercise())
    service.close()


@pytest.mark.parametrize(
    "origin",
    [
        "http://127.0.0.1",
        "http://127.0.0.1:9081",
        "https://localhost:5173",
        "http://[::1]:8080",
    ],
)
def test_local_guard_accepts_valid_loopback_origins(origin: str) -> None:
    app, service, _inspector, _installer = _create_route_app()
    with TestClient(app) as client:
        resp = client.post(
            "/api/preferences/agents/antigravity/login-terminal",
            headers={"Origin": origin},
        )
        assert resp.status_code == 200
        assert resp.json() == {"launched": True, "command": "agy"}
    service.close()


def test_patch_preferences_invalidates_agent_setup_cache_when_agents_updated() -> None:
    app, service, inspector, _installer = _create_route_app()
    with TestClient(app) as client:
        assert client.get("/api/preferences/agents/codex/setup").status_code == 200
        assert len(inspector.probe_calls) == 1

        # Cached read does not re-probe
        assert client.get("/api/preferences/agents/codex/setup").status_code == 200
        assert len(inspector.probe_calls) == 1

        # Updating unrelated preference (theme) keeps cache intact
        patch_theme = client.patch("/api/preferences", json={"theme": "dark"})
        assert patch_theme.status_code == 200
        assert client.get("/api/preferences/agents/codex/setup").status_code == 200
        assert len(inspector.probe_calls) == 1

        # Updating agents section invalidates probe cache
        patch_agent = client.patch(
            "/api/preferences",
            json={"agents": {"codex": {"HTTPS_PROXY": "http://127.0.0.1:9999"}}},
        )
        assert patch_agent.status_code == 200
        assert client.get("/api/preferences/agents/codex/setup").status_code == 200
        assert len(inspector.probe_calls) == 2

    service.close()


def test_build_app_wires_agent_setup_service_and_closes_on_lifespan_shutdown(
    tmp_path: Path,
) -> None:
    base = load_settings()
    settings = base.model_copy(
        update={
            "data": base.data.model_copy(update={"directory": tmp_path / "data"}),
            "static": base.static.model_copy(update={"directory": tmp_path / "static"}),
            "remote_access": base.remote_access.model_copy(update={"enabled": False}),
        }
    )
    (tmp_path / "static").mkdir(parents=True, exist_ok=True)
    db = create_database(tmp_path / "test.db")

    started = Event()
    terminated = Event()
    installer = FakeInstaller()

    def blocking_install(
        runtime: AgentRuntime,
        https_proxy: str,
        timeout: float,
        on_log: Callable[[str], None],
        cancellation: InstallCancellation,
    ) -> InstallExecutionResult:
        del runtime, https_proxy, timeout, on_log
        cancellation.register(terminated.set)
        started.set()
        terminated.wait(timeout=5.0)
        return InstallExecutionResult(exit_code=1, cancelled=True)

    installer.run_handler = blocking_install
    prefs = PreferencesService("zh-CN", "system", InMemoryPreferencesStore(), "zh-CN")
    setup_service = AgentSetupService(prefs, FakeInspector(), installer)

    try:
        app = build_app(
            settings=settings,
            database=db,
            session_driver=Mock(),
            queue_driver=Mock(),
            capability_driver=Mock(),
            preferences_service=prefs,
            agent_setup_service=setup_service,
        )
        assert app.state.agent_setup is setup_service
        assert app.state.http_dependencies.agent_setup is setup_service

        with TestClient(app) as client:
            resp = client.post("/api/preferences/agents/codex/install", json={"confirmed": True})
            assert resp.status_code == 202
            assert started.wait(timeout=5.0)

        # Exiting lifespan must invoke agent_setup.close() and cancel active install subprocesses
        assert terminated.is_set()
    finally:
        db.close()


@pytest.mark.parametrize("frozen", [False, True])
def test_desktop_injects_plugin_sync_callback_for_agent_setup_only_when_frozen(
    frozen: bool,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    (tmp_path / "index.html").touch()
    base = load_settings()
    settings = base.model_copy(
        update={
            "static": base.static.model_copy(update={"directory": tmp_path}),
            "remote_access": base.remote_access.model_copy(update={"enabled": False}),
        }
    )
    preferences = PreferencesService("zh-CN", "system", InMemoryPreferencesStore(), "zh-CN")
    captured_app_factories: list[Any] = []
    captured_callbacks: list[Any] = []
    sync_single = Mock(return_value=True)

    def fake_build_app(**kwargs: Any) -> FastAPI:
        captured_callbacks.append(kwargs.get("on_agent_install_succeeded"))
        return FastAPI()

    api_server = MagicMock()
    api_server.return_value.__enter__.return_value.url = "http://127.0.0.1:9081"

    def capture_server(*args: Any, **kwargs: Any) -> Any:
        captured_app_factories.append(kwargs["app_factory"])
        return api_server(*args, **kwargs)

    monkeypatch.setattr(sys, "frozen", frozen, raising=False)
    monkeypatch.setattr(desktop, "configure_logging", Mock())
    monkeypatch.setattr(desktop, "hydrate_macos_shell_environment", Mock())
    monkeypatch.setattr(desktop, "create_preferences_service", Mock(return_value=preferences))
    monkeypatch.setattr(desktop, "LocalApiServer", capture_server)
    monkeypatch.setattr(desktop, "start_plugin_sync", Mock())
    monkeypatch.setattr(desktop, "sync_host_plugin_async", sync_single)
    monkeypatch.setattr(desktop, "build_app", fake_build_app)

    desktop.run_desktop(
        settings=settings,
        resources=tmp_path,
        user_root=tmp_path,
        webview_api=MagicMock(),
        app_factory=fake_build_app,
    )

    assert len(captured_app_factories) == 1
    captured_app_factories[0](settings=settings, static_directory=tmp_path)
    assert len(captured_callbacks) == 1
    callback = captured_callbacks[0]
    if frozen:
        assert callable(callback)
        assert callback("codex") is True
        sync_single.assert_called_once_with(
            "codex",
            preferences,
            tmp_path.resolve(),
            tmp_path.resolve(),
            host_timeout=45.0,
            command_timeout=8.0,
        )
    else:
        assert callback is None
        sync_single.assert_not_called()
