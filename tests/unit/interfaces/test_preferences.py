from pathlib import Path
from unittest.mock import Mock

import pytest
from click.testing import CliRunner
from pydantic import ValidationError

from conflua.application.dto.preferences import UpdateAgentPreferences
from conflua.application.preferences.service import PreferencesService
from conflua.infrastructure.preferences.store import FilePreferencesStore
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds.preferences import preferences_commands


def test_cli_and_client_preferences_preserve_explicit_empty_values(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    client = ConfluaClient("http://localhost")
    request = Mock()
    monkeypatch.setattr(client, "request", request)
    result = CliRunner().invoke(
        preferences_commands,
        [
            "update",
            "--claude-path",
            "native",
            "--claude-models",
            "",
            "--claude-permission",
            "accept-edits",
            "--claude-https-proxy",
            "",
        ],
        obj=client,
    )
    assert result.exit_code == 0, result.exception
    request.assert_called_once_with(
        "PATCH",
        "/api/preferences",
        body={
            "agents": {
                "claude": {
                    "path": "native",
                    "models": [],
                    "permission": "accept-edits",
                    "HTTPS_PROXY": "",
                }
            }
        },
    )
    result = CliRunner().invoke(
        preferences_commands, ["update", "--claude-permission", "plan"], obj=client
    )
    assert result.exit_code == 2


def test_claude_partial_persistence_and_legacy_grok(tmp_path: Path) -> None:
    path = tmp_path / "preferences.json"
    path.write_text('{"agents":{"grok":{"permission":"default"}}}')
    service = PreferencesService(
        "en", "dark", FilePreferencesStore(path), "en", claude_command=["native", "arg"]
    )
    service.update(
        agents=UpdateAgentPreferences.model_validate(
            {"claude": {"path": "custom", "permission": "default", "models": ["group/ds"]}}
        )
    )
    service.update(
        agents=UpdateAgentPreferences.model_validate(
            {"claude": {"HTTPS_PROXY": "http://proxy:123"}}
        )
    )
    config = service.claude_config()
    assert config.command == ("custom", "arg") and config.https_proxy == "http://proxy:123"
    assert config.permission == "default" and service.allowed_models("claude") == ("group/ds",)
    assert service.grok_config().permission == "default"
    for invalid in (
        {"permission": "plan"},
        {"path": None},
        {"HTTPS_PROXY": "http://user@host"},
        {},
    ):
        with pytest.raises(ValidationError):
            UpdateAgentPreferences.model_validate({"claude": invalid})


def test_client_user_name_update_and_clear(monkeypatch: pytest.MonkeyPatch) -> None:
    client = ConfluaClient("http://localhost")
    request = Mock()
    monkeypatch.setattr(client, "request", request)
    client.preferences_update(user_name="Alice")
    request.assert_called_with("PATCH", "/api/preferences", body={"userName": "Alice"})
    client.preferences_update(user_name="")
    request.assert_called_with("PATCH", "/api/preferences", body={"userName": ""})
    client.preferences_update(theme="dark")
    request.assert_called_with("PATCH", "/api/preferences", body={"theme": "dark"})


def test_http_preferences_routes_expose_and_update_external_editor(tmp_path: Path) -> None:
    from fastapi import FastAPI
    from fastapi.testclient import TestClient

    from conflua.interfaces.http.preferences.routes import router

    app = FastAPI()
    service = PreferencesService(
        "zh-CN", "system", FilePreferencesStore(tmp_path / "prefs.json"), "zh-CN"
    )
    app.state.preferences = service
    app.include_router(router, prefix="/api")

    with TestClient(app) as client:
        get_res = client.get("/api/preferences")
        assert get_res.status_code == 200
        assert get_res.json()["externalEditor"] == "auto"
        assert get_res.json()["externalEditorCommand"] == ""

        patch_res = client.patch(
            "/api/preferences",
            json={"externalEditor": "vscode", "externalEditorCommand": "  code  "},
        )
        assert patch_res.status_code == 200
        assert patch_res.json()["externalEditor"] == "vscode"
        assert patch_res.json()["externalEditorCommand"] == "code"

        bad_res = client.patch("/api/preferences", json={"externalEditor": "unknown"})
        assert bad_res.status_code == 422
