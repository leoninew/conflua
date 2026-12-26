import ctypes
import json
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock

import pytest
from pydantic import ValidationError

from conflua.application.dto.preferences import (
    StoredPreferences,
    StoredRemoteAccessPreferences,
    UpdateClaudeAgentPreferences,
    UpdateGrokAgentPreferences,
    UpdatePreferences,
)
from conflua.application.errors.preferences import PreferenceReadError, PreferenceWriteError
from conflua.application.preferences.service import PreferencesService
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.preferences import resolve_preferences_path
from conflua.infrastructure.preferences.store import FilePreferencesStore
from conflua.infrastructure.preferences.system_language import detect_system_language


@pytest.mark.parametrize("locale", ["zh-CN", "zh-TW", "zh-HK", "zh_Hans_CN", "zh_CN.UTF-8"])
def test_chinese_locales(locale: str) -> None:
    assert detect_system_language(platform="linux", environ={"LANG": locale}) == "zh-CN"


@pytest.mark.parametrize("locale", ["en-US", "ja_JP", "C", "POSIX", "unknown"])
def test_other_locales(locale: str) -> None:
    assert detect_system_language(platform="linux", environ={"LANG": locale}) == "en"


def test_locale_priority() -> None:
    assert (
        detect_system_language(
            platform="linux", environ={"LC_ALL": "en_US.UTF-8", "LANG": "zh_CN.UTF-8"}
        )
        == "en"
    )
    assert detect_system_language(platform="linux", environ={}) == "en"


def test_windows_uses_user_ui_language(monkeypatch: pytest.MonkeyPatch) -> None:
    ui_language = Mock(return_value=0x0404)
    monkeypatch.setattr(
        ctypes,
        "windll",
        SimpleNamespace(kernel32=SimpleNamespace(GetUserDefaultUILanguage=ui_language)),
        raising=False,
    )
    assert detect_system_language(platform="win32", environ={"LANG": "en_US"}) == "zh-CN"
    ui_language.side_effect = OSError("failed")
    assert detect_system_language(platform="win32") == "en"


def test_persistence_and_system_override(tmp_path: Path) -> None:
    path = tmp_path / "preferences.json"
    service = PreferencesService("en", "system", FilePreferencesStore(path), "zh-CN")
    assert service.get().language == "en"
    assert not path.exists()
    assert service.update(language="system").resolved_language == "zh-CN"
    assert json.loads(path.read_text(encoding="utf-8")) == {"language": "system"}
    rebuilt = PreferencesService("en", "system", FilePreferencesStore(path), "zh-CN")
    assert rebuilt.get().language == "system"
    assert rebuilt.get().resolved_language == "zh-CN"


def test_preferences_paths_follow_profile_and_explicit_root(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    settings = load_settings()
    debug = settings.model_copy(update={"profile": "debug"})
    app = settings.model_copy(update={"profile": "app"})
    home_root = tmp_path / "home"
    explicit_root = tmp_path / "explicit"
    monkeypatch.setattr("conflua.bootstrap.preferences.user_data_root", lambda: home_root)

    assert resolve_preferences_path(debug) == settings.data.directory / "preferences.json"
    assert resolve_preferences_path(app) == home_root / "preferences.json"
    assert resolve_preferences_path(debug, user_root=explicit_root) == (
        explicit_root / "preferences.json"
    )
    assert resolve_preferences_path(settings.model_copy(update={"profile": "release"})) == (
        home_root / "preferences.json"
    )


def test_user_name_legacy_update_and_clear(tmp_path: Path) -> None:
    path = tmp_path / "preferences.json"
    path.write_text('{"language":"en","theme":"dark"}', encoding="utf-8")
    service = PreferencesService("system", "system", FilePreferencesStore(path), "en")
    assert service.get().user_name == ""
    assert service.update(user_name="  用户 😀  ").user_name == "用户 😀"
    assert json.loads(path.read_text(encoding="utf-8"))["userName"] == "用户 😀"
    assert service.update(theme="light").user_name == "用户 😀"
    assert service.update(user_name="😀" * 80).user_name == "😀" * 80
    assert service.update(user_name="  ").user_name == ""
    assert json.loads(path.read_text(encoding="utf-8")) == {"language": "en", "theme": "light"}


def test_update_preferences_user_name_alias_and_normalization() -> None:
    assert UpdatePreferences.model_validate({"userName": "  Alice  "}).user_name == "Alice"
    assert UpdatePreferences.model_validate({"user_name": " "}).user_name == ""


@pytest.mark.parametrize("raw", ["{", '{"language":"fr"}', "[]"])
def test_invalid_file_is_not_overwritten(tmp_path: Path, raw: str) -> None:
    path = tmp_path / "preferences.json"
    path.write_text(raw, encoding="utf-8")
    assert FilePreferencesStore(path).load() == StoredPreferences()
    assert path.read_text(encoding="utf-8") == raw


def test_stored_preferences_ignores_unknown_and_legacy_fields(tmp_path: Path) -> None:
    path = tmp_path / "preferences.json"
    path.write_text(
        json.dumps(
            {
                "language": "zh-CN",
                "theme": "dark",
                "deviceId": "legacy-top-level-device-id",
                "futureTopLevelFlag": True,
                "agents": {
                    "codex": {"path": "custom-codex", "legacyOption": "old"},
                    "futureRuntime": {"path": "future-cli"},
                },
                "remoteAccess": {
                    "enabled": True,
                    "gateUrl": "https://gate.example",
                    "deviceId": "legacy-device-id",
                    "instanceId": "legacy-instance-id",
                    "instanceSecret": "legacy-secret",
                    "serverDeviceId": "legacy-server-device-id",
                    "deviceSecret": "legacy-device-secret",
                    "lanEnabled": True,
                    "lanPort": 9082,
                    "lanHost": "192.168.1.10",
                    "gateways": [
                        {
                            "id": "gw-1",
                            "label": "Gate",
                            "url": "https://gate.example",
                            "deprecatedField": 123,
                        }
                    ],
                },
            }
        ),
        encoding="utf-8",
    )

    store = FilePreferencesStore(path)
    loaded = store.load()
    assert loaded.language == "zh-CN"
    assert loaded.theme == "dark"
    assert loaded.agents is not None
    assert loaded.agents.codex is not None
    assert loaded.agents.codex.path == "custom-codex"
    assert loaded.remote_access is not None
    assert loaded.remote_access.enabled is True
    assert loaded.remote_access.gate_url == "https://gate.example"
    assert loaded.remote_access.lan_enabled is True
    assert loaded.remote_access.lan_host == "192.168.1.10"
    assert len(loaded.remote_access.gateways) == 1
    assert loaded.remote_access.gateways[0].url == "https://gate.example"

    # Subsequent writes preserve known fields and drop unknown legacy keys cleanly
    store.update(theme="light")
    persisted = json.loads(path.read_text(encoding="utf-8"))
    assert persisted["language"] == "zh-CN"
    assert persisted["theme"] == "light"
    assert persisted["remoteAccess"]["gateUrl"] == "https://gate.example"
    assert "deviceId" not in persisted
    assert "instanceId" not in persisted["remoteAccess"]
    assert "deviceId" not in persisted["remoteAccess"]

    # HTTP PATCH update DTOs still reject unknown fields strictly
    with pytest.raises(ValidationError):
        UpdatePreferences.model_validate({"language": "en", "extra": 1})
    with pytest.raises(ValidationError):
        UpdateGrokAgentPreferences.model_validate({"path": "grok", "extra": 1})
    with pytest.raises(ValidationError):
        UpdateClaudeAgentPreferences.model_validate({"path": "claude", "extra": 1})


def test_read_failure_is_reported(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    def fail(*args: object, **kwargs: object) -> str:
        raise PermissionError("private path")

    monkeypatch.setattr(Path, "read_text", fail)
    with pytest.raises(PreferenceReadError):
        FilePreferencesStore(tmp_path / "preferences.json").load()


def test_replace_failure_preserves_original(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    path = tmp_path / "preferences.json"
    path.write_text('{"language":"en"}', encoding="utf-8")
    monkeypatch.setattr(
        "conflua.infrastructure.preferences.store.os.replace", Mock(side_effect=OSError)
    )
    with pytest.raises(PreferenceWriteError):
        FilePreferencesStore(path).update(language="zh-CN")
    assert json.loads(path.read_text(encoding="utf-8")) == {"language": "en"}
    assert list(tmp_path.iterdir()) == [path]


def test_theme_defaults_and_independent_updates(tmp_path: Path) -> None:
    path = tmp_path / "preferences.json"
    service = PreferencesService("en", "dark", FilePreferencesStore(path), "zh-CN")
    assert service.get().theme == "dark"
    assert not path.exists()

    assert service.update(theme="light").language == "en"
    assert json.loads(path.read_text(encoding="utf-8")) == {"theme": "light"}

    result = service.update(language="zh-CN")
    assert result.language == "zh-CN"
    assert result.theme == "light"
    assert json.loads(path.read_text(encoding="utf-8")) == {
        "language": "zh-CN",
        "theme": "light",
    }


def test_legacy_language_file_keeps_theme_default(tmp_path: Path) -> None:
    path = tmp_path / "preferences.json"
    path.write_text('{"language":"en"}', encoding="utf-8")
    service = PreferencesService("zh-CN", "system", FilePreferencesStore(path), "en")
    assert service.get().model_dump(by_alias=True) == {
        "language": "en",
        "resolvedLanguage": "en",
        "userName": "",
        "theme": "system",
        "externalEditor": "auto",
        "externalEditorCommand": "",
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
            "grok": {"path": "grok", "permission": "full-access", "models": [], "HTTPS_PROXY": ""},
            "claude": {
                "path": "claude",
                "permission": "full-access",
                "models": [],
                "HTTPS_PROXY": "",
            },
        },
    }
    assert json.loads(path.read_text(encoding="utf-8")) == {"language": "en"}
    service.update(theme="dark")
    assert json.loads(path.read_text(encoding="utf-8")) == {
        "language": "en",
        "theme": "dark",
    }


def test_agent_preferences_partial_updates_and_runtime_configs(tmp_path: Path) -> None:
    from conflua.application.dto.preferences import (
        UpdateAgentPreferences,
        UpdateAntigravityAgentPreferences,
        UpdateCodexAgentPreferences,
    )

    path = tmp_path / "preferences.json"
    service = PreferencesService(
        "zh-CN",
        "system",
        FilePreferencesStore(path),
        "zh-CN",
        codex_command=["codex", "app-server", "proxy"],
        codex_timeout=25.0,
        antigravity_command=["agy", "acp", "--stdio"],
        antigravity_timeout=20.0,
    )

    updated = service.update(
        agents=UpdateAgentPreferences(
            codex=UpdateCodexAgentPreferences(path="D:/tools/codex.exe"),
        )
    )
    assert updated.agents.codex.path == "D:/tools/codex.exe"
    assert updated.agents.codex.permission == "full-access"
    assert updated.agents.antigravity.path == "agy"
    assert updated.agents.antigravity.permission == "full-access"

    updated = service.update(
        agents=UpdateAgentPreferences(
            codex=UpdateCodexAgentPreferences(permission="workspace-write"),
            antigravity=UpdateAntigravityAgentPreferences(
                path="D:/tools/agy.exe", permission="sandbox-auto"
            ),
        )
    )
    assert updated.agents.codex.path == "D:/tools/codex.exe"
    assert updated.agents.codex.permission == "workspace-write"
    assert updated.agents.antigravity.path == "D:/tools/agy.exe"
    assert updated.agents.antigravity.permission == "sandbox-auto"

    codex_cfg = service.codex_config()
    assert codex_cfg.command == ("D:/tools/codex.exe", "app-server", "proxy")
    assert codex_cfg.timeout == 25.0
    assert codex_cfg.permission == "workspace-write"

    agy_cfg = service.antigravity_config()
    assert agy_cfg.command == ("D:/tools/agy.exe", "acp", "--stdio")
    assert agy_cfg.timeout == 20.0
    assert agy_cfg.permission == "sandbox-auto"


def test_theme_update_does_not_persist_config_defaults(tmp_path: Path) -> None:
    path = tmp_path / "preferences.json"
    service = PreferencesService("zh-CN", "dark", FilePreferencesStore(path), "en")
    assert service.update(theme="dark").language == "zh-CN"
    assert json.loads(path.read_text(encoding="utf-8")) == {"theme": "dark"}


def test_runtime_proxies_persist_and_apply_independently(tmp_path: Path) -> None:
    path = tmp_path / "preferences.json"
    restart = Mock()
    service = PreferencesService(
        "en", "system", FilePreferencesStore(path), "en", restart_codex=restart
    )
    codex_proxy = "http://127.0.0.1:7890"
    agy_proxy = "https://proxy.example:8443"
    update = UpdatePreferences.model_validate(
        {
            "agents": {
                "codex": {"HTTPS_PROXY": f" {codex_proxy} "},
                "antigravity": {"HTTPS_PROXY": agy_proxy},
            }
        }
    )
    service.update(agents=update.agents)
    service.update(theme="dark")
    assert json.loads(path.read_text(encoding="utf-8"))["agents"] == {
        "codex": {"HTTPS_PROXY": codex_proxy},
        "antigravity": {"HTTPS_PROXY": agy_proxy},
    }
    assert service.codex_config().https_proxy == codex_proxy
    assert service.antigravity_config().https_proxy == agy_proxy
    restart.assert_not_called()
    service.apply_codex_proxy()
    restart.assert_called_once_with(service.codex_config())

    clear = UpdatePreferences.model_validate({"agents": {"codex": {"HTTPS_PROXY": ""}}})
    service.update(agents=clear.agents)
    assert service.codex_config().https_proxy == ""
    assert service.antigravity_config().https_proxy == agy_proxy


def test_allowed_models_persist_and_clear_per_runtime(tmp_path: Path) -> None:
    path = tmp_path / "preferences.json"
    path.write_text('{"agents":{"codex":{"path":"custom-codex"}}}', encoding="utf-8")
    service = PreferencesService("en", "system", FilePreferencesStore(path), "en")
    assert service.allowed_models("codex") == service.allowed_models("antigravity") == ()

    update = UpdatePreferences.model_validate(
        {
            "agents": {
                "codex": {"models": [" second ", "first", "second"]},
                "antigravity": {"models": ["gemini-flash"]},
            }
        }
    )
    service.update(agents=update.agents)
    unrelated = UpdatePreferences.model_validate(
        {"agents": {"codex": {"permission": "workspace-write"}}}
    )
    service.update(agents=unrelated.agents)

    rebuilt = PreferencesService("en", "system", FilePreferencesStore(path), "en")
    assert rebuilt.allowed_models("codex") == ("second", "first")
    assert rebuilt.allowed_models("antigravity") == ("gemini-flash",)
    assert rebuilt.get().agents.codex.path == "custom-codex"
    clear = UpdatePreferences.model_validate({"agents": {"codex": {"models": []}}})
    rebuilt.update(agents=clear.agents)
    assert service.allowed_models("codex") == ()
    assert service.allowed_models("antigravity") == ("gemini-flash",)
    assert json.loads(path.read_text(encoding="utf-8"))["agents"] == {
        "codex": {"path": "custom-codex", "permission": "workspace-write", "models": []},
        "antigravity": {"models": ["gemini-flash"]},
    }


def test_stored_remote_access_preferences_distinguishes_unset_and_explicit_lan_enabled(
    tmp_path: Path,
) -> None:
    unset_path = tmp_path / "unset.json"
    unset_path.write_text(
        json.dumps(
            {
                "remoteAccess": {
                    "enabled": False,
                    "gateUrl": "https://gate.example",
                }
            }
        ),
        encoding="utf-8",
    )
    unset_store = FilePreferencesStore(unset_path)
    unset_remote = unset_store.get_remote_access()
    assert unset_remote is not None
    assert unset_remote.lan_enabled is None
    # Updating unrelated preferences preserves unset lanEnabled without materializing False
    unset_store.update(theme="dark")
    unset_persisted = json.loads(unset_path.read_text(encoding="utf-8"))
    assert "lanEnabled" not in unset_persisted["remoteAccess"]

    disabled_path = tmp_path / "disabled.json"
    disabled_path.write_text(
        json.dumps(
            {
                "remoteAccess": {
                    "lanEnabled": False,
                    "lanHost": "",
                }
            }
        ),
        encoding="utf-8",
    )
    disabled_store = FilePreferencesStore(disabled_path)
    disabled_remote = disabled_store.get_remote_access()
    assert disabled_remote is not None
    assert disabled_remote.lan_enabled is False
    # exclude_none=True still persists explicit False
    disabled_store.update(theme="light")
    disabled_persisted = json.loads(disabled_path.read_text(encoding="utf-8"))
    assert disabled_persisted["remoteAccess"]["lanEnabled"] is False

    enabled_path = tmp_path / "enabled.json"
    enabled_path.write_text(
        json.dumps({"remoteAccess": {"lanEnabled": True, "lanHost": ""}}),
        encoding="utf-8",
    )
    enabled_remote = FilePreferencesStore(enabled_path).get_remote_access()
    assert enabled_remote is not None
    assert enabled_remote.lan_enabled is True


def test_external_editor_preferences_defaults_persistence_and_validation(tmp_path: Path) -> None:
    path = tmp_path / "preferences.json"
    path.write_text('{"language":"zh-CN","theme":"dark"}', encoding="utf-8")
    store = FilePreferencesStore(path)
    service = PreferencesService("system", "system", store, "zh-CN")

    # Legacy file without external editor keys falls back to defaults
    initial = service.get()
    assert initial.external_editor == "auto"
    assert initial.external_editor_command == ""

    # Update editor and custom command via UpdatePreferences alias validation
    update = UpdatePreferences.model_validate(
        {"externalEditor": "custom", "externalEditorCommand": "  /usr/local/bin/zed  "}
    )
    updated = service.update(
        external_editor=update.external_editor,
        external_editor_command=update.external_editor_command,
    )
    assert updated.external_editor == "custom"
    assert updated.external_editor_command == "/usr/local/bin/zed"
    assert json.loads(path.read_text(encoding="utf-8")) == {
        "language": "zh-CN",
        "theme": "dark",
        "externalEditor": "custom",
        "externalEditorCommand": "/usr/local/bin/zed",
    }

    # Unrelated updates (theme / remoteAccess) preserve external editor fields
    service.update(theme="light")
    store.update_remote_access(StoredRemoteAccessPreferences(enabled=False))
    reloaded = PreferencesService("system", "system", FilePreferencesStore(path), "zh-CN").get()
    assert reloaded.external_editor == "custom"
    assert reloaded.external_editor_command == "/usr/local/bin/zed"

    # Switching editor and clearing command with whitespace removes command key cleanly
    cleared = service.update(external_editor="cursor", external_editor_command="   ")
    assert cleared.external_editor == "cursor"
    assert cleared.external_editor_command == ""
    persisted = json.loads(path.read_text(encoding="utf-8"))
    assert persisted["externalEditor"] == "cursor"
    assert "externalEditorCommand" not in persisted

    # Validation rejects invalid editor enum, nulls, control chars, and overly long commands
    for invalid in (
        {"externalEditor": "vim"},
        {"externalEditor": None},
        {"externalEditorCommand": None},
        {"externalEditorCommand": "code\x00--goto"},
        {"externalEditorCommand": "code\n--goto"},
        {"externalEditorCommand": "code\r--goto"},
        {"externalEditorCommand": "x" * 501},
    ):
        with pytest.raises(ValidationError):
            UpdatePreferences.model_validate(invalid)
