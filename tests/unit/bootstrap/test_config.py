from pathlib import Path
from shutil import copyfile

import pytest
from pytest import MonkeyPatch

from conflua.application.config import DispatchConfig, ImageStorageConfig
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.settings import DatabaseSettings, DispatchSettings, ImagesSettings

CONFIG_FILE = Path(__file__).parents[3] / "config" / "conflua.yaml"


def test_presence_interval_defaults(tmp_path: Path, monkeypatch: MonkeyPatch) -> None:
    monkeypatch.delenv("CONFLUA_DISPATCH__PRESENCE_INTERVAL_SECONDS", raising=False)
    assert (
        DispatchSettings().presence_interval_seconds
        == DispatchConfig().presence_interval_seconds
        == 30.0
    )
    assert (
        load_settings(tmp_path, default_config=CONFIG_FILE).dispatch.presence_interval_seconds
        == 30.0
    )


def test_settings_loads_dotenv_with_environment_override(
    monkeypatch: MonkeyPatch,
    tmp_path: Path,
) -> None:
    env_file = tmp_path / ".env.release"
    config_dir = tmp_path / "config"
    config_dir.mkdir()
    copyfile(CONFIG_FILE, config_dir / CONFIG_FILE.name)
    env_file.write_text(
        "CONFLUA_SERVER__HOST=localhost\nCONFLUA_STATIC__DIRECTORY=./assets\n",
        encoding="utf-8",
    )
    monkeypatch.setenv("CONFLUA_SERVER__HOST", "127.0.0.2")
    monkeypatch.setenv("CONFLUA_PROFILE", "release")

    settings = load_settings(tmp_path)

    assert settings.server.host == "127.0.0.2"
    assert settings.static.directory == Path("assets")


def test_load_settings_caches_one_settings_instance(monkeypatch: MonkeyPatch) -> None:
    monkeypatch.setenv("CONFLUA_SERVER__HOST", "127.0.0.2")
    initial_settings = load_settings()
    monkeypatch.setenv("CONFLUA_SERVER__HOST", "127.0.0.3")

    assert load_settings() is initial_settings
    assert initial_settings.server.host == "127.0.0.2"


def test_default_config_declares_data_directory(tmp_path: Path, monkeypatch: MonkeyPatch) -> None:
    monkeypatch.delenv("CONFLUA_DATA__DIRECTORY")

    assert load_settings(tmp_path, default_config=CONFIG_FILE).data.directory == Path("data")


def test_database_auto_migrate_defaults_and_environment_override(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.delenv("CONFLUA_DATABASE__AUTO_MIGRATE", raising=False)
    assert DatabaseSettings().auto_migrate is True
    assert load_settings(tmp_path, default_config=CONFIG_FILE).database.auto_migrate is True

    monkeypatch.setenv("CONFLUA_DATABASE__AUTO_MIGRATE", "false")
    load_settings.cache_clear()
    assert load_settings(tmp_path, default_config=CONFIG_FILE).database.auto_migrate is False

    monkeypatch.setenv("CONFLUA_DATABASE__AUTO_MIGRATE", "true")
    load_settings.cache_clear()
    assert load_settings(tmp_path, default_config=CONFIG_FILE).database.auto_migrate is True

    monkeypatch.setenv("CONFLUA_DATABASE__AUTO_MIGRATE", "not-a-bool")
    load_settings.cache_clear()
    with pytest.raises(ValueError, match="database.auto_migrate"):
        load_settings(tmp_path, default_config=CONFIG_FILE)


@pytest.mark.parametrize(
    "url",
    [
        "@format private",
        "postgresql+psycopg://role:private@host:bad/db",
    ],
)
def test_storage_configuration_errors_redact_input(url: str, monkeypatch: MonkeyPatch) -> None:
    monkeypatch.setenv("CONFLUA_DATABASE__URL", url)
    with pytest.raises(ValueError, match="database") as failure:
        load_settings()
    assert "private" not in str(failure.value)


@pytest.mark.parametrize(
    ("raw_url", "expected_driver"),
    [
        ("sqlite+pysqlite:///./data/conflua.db", "sqlite+pysqlite"),
        ("postgresql+psycopg://role:private@host:5432/db", "postgresql+psycopg"),
        ("postgresql+asyncpg://role:private@host:5432/db", "postgresql+asyncpg"),
    ],
)
def test_database_url_preserves_configured_driver(
    raw_url: str, expected_driver: str, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.setenv("CONFLUA_DATABASE__URL", raw_url)
    settings = load_settings()
    assert settings.database.sqlalchemy_url().drivername == expected_driver


def test_agent_timeout_overrides(monkeypatch: MonkeyPatch) -> None:
    monkeypatch.setenv("CONFLUA_CODEX__RPC_TIMEOUT", "45")
    monkeypatch.setenv("CONFLUA_CODEX__QUEUE_CONCURRENCY", "8")
    monkeypatch.setenv("CONFLUA_ANTIGRAVITY__RPC_TIMEOUT", "25")
    monkeypatch.setenv("CONFLUA_GROK__RPC_TIMEOUT", "20")
    monkeypatch.setenv("CONFLUA_CLAUDE__RPC_TIMEOUT", "15")

    settings = load_settings()

    assert settings.codex.rpc_timeout == 45.0
    assert settings.codex.queue_concurrency == 8
    assert settings.antigravity.rpc_timeout == 25.0
    assert settings.grok.rpc_timeout == 20.0
    assert settings.claude.rpc_timeout == 15.0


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


def test_settings_maps_to_frozen_app_config_and_claude_config_dir(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    claude_dir = tmp_path / "claude-home"
    monkeypatch.setenv("CLAUDE_CONFIG_DIR", str(claude_dir))
    monkeypatch.setenv("CONFLUA_LIMITS__MESSAGE_MAX_LENGTH", "9000")
    monkeypatch.setenv("CONFLUA_LIMITS__IMAGE_MAX_BYTES", "2097152")
    monkeypatch.setenv("CONFLUA_DISPATCH__PRESENCE_INTERVAL_SECONDS", "12")
    monkeypatch.setenv("CONFLUA_GIT__WORKTREE_TIMEOUT_SECONDS", "45")
    load_settings.cache_clear()

    config = load_settings().to_app_config()

    assert config.limits.message_max_length == 9000
    assert config.limits.image_max_bytes == 2097152
    assert config.dispatch.presence_interval_seconds == 12.0
    assert config.git.worktree_timeout_seconds == 45.0
    assert config.agents.claude_config_dir == claude_dir

    override_dir = tmp_path / "explicit-claude"
    monkeypatch.setenv("CONFLUA_CLAUDE__CONFIG_DIR", str(override_dir))
    load_settings.cache_clear()
    assert load_settings().to_app_config().agents.claude_config_dir == override_dir


def test_fastapi_dependencies_expose_app_config_slices(tmp_path: Path) -> None:
    from starlette.datastructures import State
    from starlette.requests import HTTPConnection

    from conflua.application.config import AppConfig, LimitsConfig, SessionConfig
    from conflua.interfaces.http.dependencies import (
        get_app_config,
        get_limits_config,
        get_logging_config,
        get_session_config,
    )

    config = AppConfig(
        session=SessionConfig(name_max_length=72),
        limits=LimitsConfig(message_max_length=8000, image_max_bytes=1024 * 1024),
    )
    connection = HTTPConnection(
        {
            "type": "http",
            "app": type("App", (), {"state": State({"config": config})})(),
            "headers": [],
            "path": "/api/app",
        }
    )

    resolved = get_app_config(connection)
    assert resolved is config
    assert get_limits_config(resolved) == config.limits
    assert get_session_config(resolved) == config.session
    assert get_logging_config(resolved) == config.logging


def test_load_settings_ignores_android_build_variables_in_profile_dotenv(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    env_file = tmp_path / ".env.debug"
    env_file.write_text(
        "\n".join(
            [
                "ANDROID_JAVA_HOME=/opt/jdk-21",
                "ANDROID_HOME=/opt/android-sdk",
                "CONFLUA_ANDROID_KEYSTORE_PATH=data/conflua-debug.jks",
                "CONFLUA_ANDROID_KEYSTORE_PASSWORD=secret",
                "CONFLUA_ANDROID_KEY_ALIAS=conflua-debug",
                "CONFLUA_ANDROID_KEY_PASSWORD=secret",
                "CONFLUA_ANDROID_DEBUG_KEYSTORE_PATH=data/conflua-debug.jks",
                "CONFLUA_ANDROID_DEBUG_KEYSTORE_PASSWORD=secret",
                "CONFLUA_ANDROID_DEBUG_KEY_ALIAS=conflua-debug",
                "CONFLUA_ANDROID_DEBUG_KEY_PASSWORD=secret",
                "CONFLUA_ANDROID_REQUIRE_SIGNED=1",
                "CONFLUA_ANDROID_VERSION_NAME=0.1.0",
                "CONFLUA_ANDROID_VERSION_CODE=1000",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    monkeypatch.setenv("CONFLUA_ANDROID_KEY_ALIAS", "override-alias")
    load_settings.cache_clear()

    settings = load_settings(tmp_path, default_config=CONFIG_FILE, profile="debug")

    assert settings.profile == "debug"


def test_load_settings_ignores_desktop_signing_variables_in_profile_dotenv(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    env_file = tmp_path / ".env.release"
    env_file.write_text(
        "\n".join(
            [
                "CONFLUA_MACOS_SIGNING_P12_PATH=data/conflua-macos-codesign.p12",
                "CONFLUA_MACOS_SIGNING_P12_PASSWORD=secret",
                "CONFLUA_MACOS_CODESIGN_IDENTITY=Conflua Local Codesign",
                "CONFLUA_MACOS_REQUIRE_SIGNED=1",
                "CONFLUA_MACOS_HARDENED_RUNTIME=0",
                "CONFLUA_MACOS_ENTITLEMENTS_FILE=packaging/macos/entitlements.plist",
                "TAURI_SIGNING_PRIVATE_KEY_PATH=data/conflua-tauri-updater.key",
                "TAURI_SIGNING_PRIVATE_KEY_PASSWORD=tauri-secret",
                "TAURI_UPDATER_PUBKEY=pubkey",
                "CONFLUA_WINDOWS_REQUIRE_SIGNED=1",
                "CONFLUA_WIN_SIGN_COMMAND=signtool sign /fd SHA256 {file}",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    monkeypatch.setenv("CONFLUA_MACOS_CODESIGN_IDENTITY", "override-identity")
    monkeypatch.setenv("CONFLUA_WIN_SIGN_COMMAND", "signtool sign /fd SHA256 %1")
    load_settings.cache_clear()

    settings = load_settings(tmp_path, default_config=CONFIG_FILE, profile="release")

    assert settings.profile == "release"


def test_database_postgresql_schema_defaults_and_normalizes(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.delenv("CONFLUA_DATABASE__POSTGRESQL_SCHEMA", raising=False)
    assert DatabaseSettings().postgresql_schema == "public"
    assert load_settings(tmp_path, default_config=CONFIG_FILE).database.postgresql_schema == (
        "public"
    )

    monkeypatch.setenv("CONFLUA_DATABASE__POSTGRESQL_SCHEMA", "  tenant_1  ")
    load_settings.cache_clear()
    assert load_settings(tmp_path, default_config=CONFIG_FILE).database.postgresql_schema == (
        "tenant_1"
    )

    max_len_schema = "a" * 63
    assert DatabaseSettings(postgresql_schema=max_len_schema).postgresql_schema == max_len_schema


@pytest.mark.parametrize(
    "schema",
    [
        "",
        "   ",
        "Public",
        "tenant-1",
        "1tenant",
        "pg_catalog",
        "pg_toast",
        "pg_temp_1",
        "pg_foo",
        "a" * 64,
        "a; DROP TABLE x",
    ],
)
def test_database_postgresql_schema_rejects_invalid_and_reserved_names(
    tmp_path: Path, monkeypatch: MonkeyPatch, schema: str
) -> None:
    monkeypatch.setenv("CONFLUA_DATABASE__POSTGRESQL_SCHEMA", schema)
    with pytest.raises(ValueError, match="database.postgresql_schema"):
        load_settings(tmp_path, default_config=CONFIG_FILE)


def test_database_tsid_node_defaults_and_environment_override(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.delenv("CONFLUA_DATABASE__TSID_NODE", raising=False)
    assert DatabaseSettings().tsid_node == 0
    assert load_settings(tmp_path, default_config=CONFIG_FILE).database.tsid_node == 0

    for raw, expected in [("0", 0), ("12", 12), ("1023", 1023)]:
        monkeypatch.setenv("CONFLUA_DATABASE__TSID_NODE", raw)
        load_settings.cache_clear()
        assert load_settings(tmp_path, default_config=CONFIG_FILE).database.tsid_node == expected


@pytest.mark.parametrize("raw_node", ["-1", "1024", "invalid"])
def test_database_tsid_node_rejects_out_of_range_values(
    tmp_path: Path, monkeypatch: MonkeyPatch, raw_node: str
) -> None:
    monkeypatch.setenv("CONFLUA_DATABASE__TSID_NODE", raw_node)
    with pytest.raises(ValueError, match="database.tsid_node"):
        load_settings(tmp_path, default_config=CONFIG_FILE)


def test_database_postgresql_timeout_defaults_and_environment_overrides(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.delenv("CONFLUA_DATABASE__POSTGRESQL_STATEMENT_TIMEOUT_SECONDS", raising=False)
    monkeypatch.delenv(
        "CONFLUA_DATABASE__POSTGRESQL_IDLE_IN_TRANSACTION_TIMEOUT_SECONDS", raising=False
    )
    defaults = DatabaseSettings()
    assert defaults.postgresql_statement_timeout_seconds == 60
    assert defaults.postgresql_idle_in_transaction_timeout_seconds == 60
    loaded = load_settings(tmp_path, default_config=CONFIG_FILE).database
    assert loaded.postgresql_statement_timeout_seconds == 60
    assert loaded.postgresql_idle_in_transaction_timeout_seconds == 60

    for raw, expected in [("1", 1), ("600", 600)]:
        monkeypatch.setenv("CONFLUA_DATABASE__POSTGRESQL_STATEMENT_TIMEOUT_SECONDS", raw)
        load_settings.cache_clear()
        assert (
            load_settings(
                tmp_path, default_config=CONFIG_FILE
            ).database.postgresql_statement_timeout_seconds
            == expected
        )

    for raw, expected in [("5", 5), ("600", 600)]:
        monkeypatch.setenv("CONFLUA_DATABASE__POSTGRESQL_IDLE_IN_TRANSACTION_TIMEOUT_SECONDS", raw)
        load_settings.cache_clear()
        assert (
            load_settings(
                tmp_path, default_config=CONFIG_FILE
            ).database.postgresql_idle_in_transaction_timeout_seconds
            == expected
        )


@pytest.mark.parametrize(
    ("env_key", "field_match", "raw_value"),
    [
        ("CONFLUA_DATABASE__POSTGRESQL_STATEMENT_TIMEOUT_SECONDS", "statement_timeout", "0"),
        ("CONFLUA_DATABASE__POSTGRESQL_STATEMENT_TIMEOUT_SECONDS", "statement_timeout", "601"),
        (
            "CONFLUA_DATABASE__POSTGRESQL_STATEMENT_TIMEOUT_SECONDS",
            "statement_timeout",
            "invalid",
        ),
        (
            "CONFLUA_DATABASE__POSTGRESQL_IDLE_IN_TRANSACTION_TIMEOUT_SECONDS",
            "idle_in_transaction_timeout",
            "4",
        ),
        (
            "CONFLUA_DATABASE__POSTGRESQL_IDLE_IN_TRANSACTION_TIMEOUT_SECONDS",
            "idle_in_transaction_timeout",
            "601",
        ),
        (
            "CONFLUA_DATABASE__POSTGRESQL_IDLE_IN_TRANSACTION_TIMEOUT_SECONDS",
            "idle_in_transaction_timeout",
            "invalid",
        ),
    ],
)
def test_database_postgresql_timeout_rejects_out_of_range_values(
    tmp_path: Path, monkeypatch: MonkeyPatch, env_key: str, field_match: str, raw_value: str
) -> None:
    monkeypatch.setenv(env_key, raw_value)
    with pytest.raises(ValueError, match=field_match):
        load_settings(tmp_path, default_config=CONFIG_FILE)


def test_images_settings_defaults_blank_normalization_and_app_config_mapping(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.delenv("CONFLUA_IMAGES__BACKEND", raising=False)
    monkeypatch.delenv("CONFLUA_IMAGES__LOCAL__DIRECTORY", raising=False)
    assert ImagesSettings().backend == "local"
    assert ImagesSettings().local.directory is None
    assert ImageStorageConfig().backend == "local"
    assert ImageStorageConfig().local_directory is None

    default_settings = load_settings(tmp_path, default_config=CONFIG_FILE)
    assert default_settings.images.backend == "local"
    assert default_settings.images.local.directory is None
    assert default_settings.limits.image_max_bytes == 10 * 1024 * 1024
    assert default_settings.to_app_config().images == ImageStorageConfig(
        backend="local", local_directory=None
    )

    for blank in ["", "   "]:
        monkeypatch.setenv("CONFLUA_IMAGES__LOCAL__DIRECTORY", blank)
        load_settings.cache_clear()
        assert load_settings(tmp_path, default_config=CONFIG_FILE).images.local.directory is None

    custom_dir = tmp_path / "custom-images"
    monkeypatch.setenv("CONFLUA_IMAGES__LOCAL__DIRECTORY", str(custom_dir))
    load_settings.cache_clear()
    assert load_settings(tmp_path, default_config=CONFIG_FILE).to_app_config().images == (
        ImageStorageConfig(backend="local", local_directory=custom_dir)
    )

    monkeypatch.setenv("CONFLUA_IMAGES__BACKEND", "s3")
    load_settings.cache_clear()
    with pytest.raises(ValueError, match="images.backend"):
        load_settings(tmp_path, default_config=CONFIG_FILE)
