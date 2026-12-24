import os
from functools import lru_cache
from pathlib import Path

from dotenv import dotenv_values
from dynaconf import Dynaconf
from pydantic import SecretStr, ValidationError

from conflua.bootstrap.settings import Settings

_CLIENT_ENVIRONMENT_VARIABLES = {
    "CONFLUA_PROFILE",
    "CONFLUA_SESSION_ID",
    "CONFLUA_CHANNEL_ID",
    "CONFLUA_URL",
    "CONFLUA_HTTP_TIMEOUT",
    "CONFLUA_ANDROID_KEYSTORE_PATH",
    "CONFLUA_ANDROID_KEYSTORE_PASSWORD",
    "CONFLUA_ANDROID_KEY_ALIAS",
    "CONFLUA_ANDROID_KEY_PASSWORD",
    "CONFLUA_ANDROID_DEBUG_KEYSTORE_PATH",
    "CONFLUA_ANDROID_DEBUG_KEYSTORE_PASSWORD",
    "CONFLUA_ANDROID_DEBUG_KEY_ALIAS",
    "CONFLUA_ANDROID_DEBUG_KEY_PASSWORD",
    "CONFLUA_ANDROID_VERSION_NAME",
    "CONFLUA_ANDROID_VERSION_CODE",
    "CONFLUA_ANDROID_REQUIRE_SIGNED",
    "CONFLUA_MACOS_SIGNING_P12_PATH",
    "CONFLUA_MACOS_SIGNING_P12_PASSWORD",
    "CONFLUA_MACOS_CODESIGN_IDENTITY",
    "CONFLUA_MACOS_REQUIRE_SIGNED",
    "CONFLUA_MACOS_HARDENED_RUNTIME",
    "CONFLUA_MACOS_ENTITLEMENTS_FILE",
    "CONFLUA_WINDOWS_REQUIRE_SIGNED",
    "CONFLUA_WIN_SIGN_COMMAND",
}


@lru_cache
def load_settings(
    project_root: Path | None = None,
    *,
    default_config: Path | None = None,
    profile: str | None = None,
    override_file: Path | None = None,
) -> Settings:
    root = (project_root or Path.cwd()).resolve()
    selected_profile = profile or os.environ.get("CONFLUA_PROFILE", "release")
    config_file = (
        default_config.resolve() if default_config is not None else root / "config" / "conflua.yaml"
    )
    if not config_file.is_file():
        raise FileNotFoundError(f"Required config file not found: {config_file}")

    config = Dynaconf(
        settings_files=[str(config_file)],
        loaders=[],
        load_dotenv=False,
        environments=False,
        merge_enabled=False,
        encoding="utf-8",
    )
    overrides = {
        **dotenv_values(
            override_file or root / f".env.{selected_profile}",
            encoding="utf-8",
            interpolate=False,
        ),
        **os.environ,
    }
    for name, value in overrides.items():
        if (
            name.startswith("CONFLUA_")
            and name not in _CLIENT_ENVIRONMENT_VARIABLES
            and value is not None
        ):
            key = name.removeprefix("CONFLUA_").lower()
            override = SecretStr(value) if key == "database__url" else value
            config.set(key, override, tomlfy=True, merge=False)
    if (
        "CONFLUA_CLAUDE__CONFIG_DIR" not in overrides
        and (claude_config_dir := overrides.get("CLAUDE_CONFIG_DIR")) is not None
        and claude_config_dir.strip()
    ):
        config.set("claude__config_dir", claude_config_dir.strip(), tomlfy=False, merge=False)

    values = {
        name.lower(): value for name, value in config.as_dict().items() if name != "LOAD_DOTENV"
    }
    try:
        return Settings.model_validate({**values, "profile": selected_profile})
    except ValidationError as exc:
        raise ValueError(str(exc)) from None
