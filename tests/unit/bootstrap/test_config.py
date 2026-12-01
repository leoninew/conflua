from pathlib import Path
from shutil import copyfile

import pytest
from pytest import MonkeyPatch

from conflua.bootstrap.config import load_settings

CONFIG_FILE = Path(__file__).parents[3] / "config" / "conflua.yaml"


def test_settings_loads_dotenv_with_environment_override(
    monkeypatch: MonkeyPatch,
    tmp_path: Path,
) -> None:
    env_file = tmp_path / ".env.prod"
    config_dir = tmp_path / "config"
    config_dir.mkdir()
    copyfile(CONFIG_FILE, config_dir / CONFIG_FILE.name)
    env_file.write_text(
        "CONFLUA_SERVER__HOST=localhost\nCONFLUA_STATIC__DIRECTORY=./assets\n",
        encoding="utf-8",
    )
    monkeypatch.setenv("CONFLUA_SERVER__HOST", "127.0.0.2")
    monkeypatch.setenv("CONFLUA_PROFILE", "prod")

    settings = load_settings(tmp_path)

    assert settings.server.host == "127.0.0.2"
    assert settings.static.directory == Path("assets")


def test_load_settings_caches_one_settings_instance(monkeypatch: MonkeyPatch) -> None:
    monkeypatch.setenv("CONFLUA_SERVER__HOST", "127.0.0.2")
    initial_settings = load_settings()
    monkeypatch.setenv("CONFLUA_SERVER__HOST", "127.0.0.3")

    assert load_settings() is initial_settings
    assert initial_settings.server.host == "127.0.0.2"


def test_postgresql_environment_overrides_default_config(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.setenv("CONFLUA_DATABASE__BACKEND", "postgresql")
    monkeypatch.setenv("CONFLUA_DATABASE__DSN", "postgresql://role:private%40value@host/db")
    monkeypatch.setenv("CONFLUA_DATA__DIRECTORY", "./local")
    settings = load_settings(tmp_path, default_config=CONFIG_FILE)
    url = settings.database.postgresql_url()

    assert (url.drivername, url.database) == ("postgresql+psycopg", "db")
    assert url.password == "private@value"
    assert settings.data.directory == Path("local")
    assert "private" not in repr(settings) + settings.model_dump_json()


def test_default_config_declares_data_directory(tmp_path: Path, monkeypatch: MonkeyPatch) -> None:
    monkeypatch.delenv("CONFLUA_DATA__DIRECTORY")

    assert load_settings(tmp_path, default_config=CONFIG_FILE).data.directory == Path("data")


@pytest.mark.parametrize(
    ("backend", "dsn"),
    [
        ("unknown", "postgresql://role:private@host/db"),
        ("postgresql", None),
        ("postgresql", "@format private"),
        ("sqlite", "postgresql://role:private@host/db"),
        ("postgresql", "postgresql://role:private@host:bad/db"),
        ("postgresql", "postgresql://role:private@host/"),
        ("postgresql", "postgresql+asyncpg://role:private@host/db"),
    ],
)
def test_storage_configuration_errors_redact_input(
    backend: str, dsn: str | None, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.setenv("CONFLUA_DATABASE__BACKEND", backend)
    if dsn is not None:
        monkeypatch.setenv("CONFLUA_DATABASE__DSN", dsn)
    with pytest.raises(ValueError, match="database") as failure:
        load_settings()
    assert "private" not in str(failure.value)


@pytest.mark.parametrize("value", ["[]", '[""]', '["codex", ""]'])
def test_empty_codex_commands_are_rejected(monkeypatch: MonkeyPatch, value: str) -> None:
    monkeypatch.setenv("CONFLUA_CODEX__COMMAND", value)
    with pytest.raises(ValueError, match="codex.command"):
        load_settings()


def test_command_override_replaces_default_arguments(monkeypatch: MonkeyPatch) -> None:
    monkeypatch.setenv("CONFLUA_CODEX__COMMAND", '["C:/tools/codex.exe", "app-server", "proxy"]')
    assert load_settings().codex.command == ["C:/tools/codex.exe", "app-server", "proxy"]


@pytest.mark.parametrize("body_log_limit", ["-1", "invalid"])
def test_load_settings_rejects_invalid_body_log_limit(
    monkeypatch: MonkeyPatch, body_log_limit: str
) -> None:
    monkeypatch.setenv("CONFLUA_LOGGING__BODY__LIMIT", body_log_limit)

    with pytest.raises(ValueError, match="logging.body.limit"):
        load_settings()


def test_load_settings_allows_zero_body_log_limit(monkeypatch: MonkeyPatch) -> None:
    monkeypatch.setenv("CONFLUA_LOGGING__BODY__LIMIT", "0")

    assert load_settings().logging.body.limit == 0


@pytest.mark.parametrize("field", ["SERVER__PORRT", "SERVERR__HOST"])
def test_unknown_configuration_fields_fail_at_startup(
    tmp_path: Path, monkeypatch: MonkeyPatch, field: str
) -> None:
    config_dir = tmp_path / "config"
    config_dir.mkdir()
    copyfile(CONFIG_FILE, config_dir / CONFIG_FILE.name)
    monkeypatch.setenv(f"CONFLUA_{field}", "9000")

    with pytest.raises(ValueError, match="Extra inputs are not permitted"):
        load_settings(tmp_path)


@pytest.mark.parametrize("language", ["system", "zh-CN", "en"])
def test_language_configuration(monkeypatch: MonkeyPatch, language: str) -> None:
    monkeypatch.setenv("CONFLUA_PREFERENCES__LANGUAGE", language)
    assert load_settings().preferences.language == language


def test_invalid_language_configuration(monkeypatch: MonkeyPatch) -> None:
    monkeypatch.setenv("CONFLUA_PREFERENCES__LANGUAGE", "fr")
    with pytest.raises(ValueError, match="preferences.language"):
        load_settings()


@pytest.mark.parametrize("theme", ["system", "light", "dark"])
def test_theme_configuration(monkeypatch: MonkeyPatch, theme: str) -> None:
    monkeypatch.setenv("CONFLUA_PREFERENCES__THEME", theme)
    assert load_settings().preferences.theme == theme


def test_invalid_theme_configuration(monkeypatch: MonkeyPatch) -> None:
    monkeypatch.setenv("CONFLUA_PREFERENCES__THEME", "auto")
    with pytest.raises(ValueError, match="preferences.theme"):
        load_settings()


def test_session_name_limit_defaults_and_environment_override(monkeypatch: MonkeyPatch) -> None:
    assert load_settings().session.name_max_length == 40
    monkeypatch.setenv("CONFLUA_SESSION__NAME_MAX_LENGTH", "100")
    load_settings.cache_clear()
    assert load_settings().session.name_max_length == 100


@pytest.mark.parametrize("value", ["0", "501", "invalid"])
def test_invalid_session_name_limit(monkeypatch: MonkeyPatch, value: str) -> None:
    monkeypatch.setenv("CONFLUA_SESSION__NAME_MAX_LENGTH", value)
    with pytest.raises(ValueError, match="session.name_max_length"):
        load_settings()
