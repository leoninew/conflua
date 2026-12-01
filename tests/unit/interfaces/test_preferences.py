import asyncio
import json
import logging
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient
from pydantic import ValidationError
from starlette.requests import Request
from starlette.types import Message, Receive, Scope, Send

from conflua.application.dto.preferences import Preferences, UpdatePreferences
from conflua.application.errors.preferences import PreferenceReadError, PreferenceWriteError
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.http import create_app
from conflua.interfaces.http.exception_handlers import preferences_exception_handler
from conflua.interfaces.http.middleware import RequestTransactionMiddleware
from conflua.interfaces.http.preferences.dependencies import get_preferences
from conflua.interfaces.http.preferences.routes import get_preferences as get_route
from conflua.interfaces.http.preferences.routes import router, update_preferences


def test_routes_use_injected_service() -> None:
    expected = Preferences(language="system", resolvedLanguage="zh-CN", theme="system")
    service = Mock()
    service.get.return_value = expected
    service.update.return_value = expected
    request = Request(
        {"type": "http", "app": SimpleNamespace(state=SimpleNamespace(preferences=service))}
    )
    assert get_preferences(request) is service
    assert get_route(service) == expected
    assert update_preferences(UpdatePreferences(language="system"), service) == expected
    service.update.assert_called_once_with(language="system", theme=None, agents=None)
    assert expected.model_dump(by_alias=True) == {
        "language": "system",
        "resolvedLanguage": "zh-CN",
        "theme": "system",
        "agents": {
            "codex": {
                "path": "codex",
                "permission": "full-access",
                "models": [],
                "HTTPS_PROXY": "",
            },
            "antigravity": {
                "path": "agy",
                "permission": "full-access",
                "models": [],
                "HTTPS_PROXY": "",
            },
            "grok": {"path": "grok", "permission": "default", "models": [], "HTTPS_PROXY": ""},
        },
    }


def test_app_preserves_injected_service(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    service = Mock()
    monkeypatch.setattr("conflua.bootstrap.http.create_delivery_runner", Mock())
    monkeypatch.setattr("conflua.bootstrap.http.create_presence_runner", Mock())
    monkeypatch.setattr("conflua.bootstrap.http.create_http_dependencies", Mock())
    app = create_app(
        logging.getLogger(__name__),
        settings=load_settings(),
        static_directory=tmp_path,
        database=Mock(path=tmp_path / "test.db"),
        session_driver=Mock(),
        queue_driver=Mock(),
        capability_driver=Mock(),
        preferences_service=service,
    )
    assert app.state.preferences is service


def test_apply_saved_codex_proxy() -> None:
    app = FastAPI()
    app.include_router(router, prefix="/api")
    service = Mock()
    app.state.preferences = service
    with TestClient(app) as client:
        response = client.post("/api/preferences/codex-proxy/apply", json={"confirmed": True})
    assert response.status_code == 204
    service.apply_codex_proxy.assert_called_once_with()


@pytest.mark.parametrize(
    "value",
    [
        {},
        {"language": None},
        {"theme": None},
        {"language": None, "theme": "dark"},
        {"language": "en", "theme": None},
        {"language": "fr"},
        {"theme": "auto"},
        {"language": "en", "extra": True},
        {"agents": {}},
        {"agents": None},
        {"agents": {"codex": {}}},
        {"agents": {"codex": {"path": "   "}}},
        {"agents": {"codex": {"permission": "unknown"}}},
        {"agents": {"antigravity": {"permission": "invalid"}}},
    ],
)
def test_update_rejects_invalid_request(value: dict[str, object]) -> None:
    with pytest.raises(ValidationError):
        UpdatePreferences.model_validate(value)


@pytest.mark.parametrize(
    "value",
    [
        {"language": "en"},
        {"theme": "dark"},
        {"language": "system", "theme": "light"},
        {"agents": {"codex": {"path": "codex", "permission": "workspace-write"}}},
        {"agents": {"antigravity": {"path": "agy", "permission": "sandbox-auto"}}},
        {"agents": {"codex": {"models": []}, "antigravity": {"models": ["gemini-flash"]}}},
        {"agents": {"codex": {"HTTPS_PROXY": "http://127.0.0.1:7890"}}},
    ],
)
def test_update_accepts_partial_preferences(value: dict[str, object]) -> None:
    request = UpdatePreferences.model_validate(value)
    assert request.model_dump(by_alias=True, exclude_none=True) == value


@pytest.mark.parametrize("runtime", ["codex", "antigravity"])
@pytest.mark.parametrize(
    "models", [None, "model", [123], [" "], ["x" * 257], ["x"] * 201, ["a\x00b"], ["a\r"], ["\na"]]
)
def test_update_rejects_invalid_model_lists(runtime: str, models: object) -> None:
    with pytest.raises(ValidationError):
        UpdatePreferences.model_validate({"agents": {runtime: {"models": models}}})


@pytest.mark.parametrize(
    ("error", "code"),
    [
        (PreferenceReadError("secret path"), "preferences_read_failed"),
        (PreferenceWriteError("secret path"), "preferences_save_failed"),
    ],
)
def test_failure_contract(error: Exception, code: str) -> None:
    request = Request(
        {
            "type": "http",
            "headers": [(b"x-request-id", b"req_preferences")],
            "app": SimpleNamespace(state=SimpleNamespace(logger=Mock())),
        }
    )
    assert isinstance(error, (PreferenceReadError, PreferenceWriteError))
    response = asyncio.run(preferences_exception_handler(request, error))
    body = json.loads(bytes(response.body))
    assert response.status_code == 503
    assert body == {"code": code, "error": "Service Unavailable", "requestId": "req_preferences"}
    assert response.headers["X-Request-Id"] == "req_preferences"
    assert "secret path" not in str(body)


@pytest.mark.parametrize(
    "path", ["/api/preferences", "/api/preferences/codex-proxy/apply", "/api/app"]
)
def test_preferences_skip_database_transaction(path: str) -> None:
    factory = Mock(side_effect=AssertionError("transaction created"))

    async def application(scope: Scope, receive: Receive, send: Send) -> None:
        await send({"type": "http.response.start", "status": 200, "headers": []})

    async def receive() -> Message:
        return {"type": "http.request"}

    async def send(message: Message) -> None:
        assert message["status"] == 200

    middleware = RequestTransactionMiddleware(application, transaction_factory=factory)
    asyncio.run(middleware({"type": "http", "path": path}, receive, send))
    factory.assert_not_called()
