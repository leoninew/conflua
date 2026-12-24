from __future__ import annotations

import logging
import sys
from pathlib import Path

from conflua.application.dto.preferences import ResolvedLanguage
from conflua.application.preferences.service import PreferencesService
from conflua.bootstrap.desktop.host.messages import native_message
from conflua.bootstrap.desktop.host.runtime import DesktopInstanceAlreadyRunningError
from conflua.bootstrap.desktop.host.server import PortBindError
from conflua.bootstrap.paths import load_app_settings
from conflua.bootstrap.preferences import create_preferences_service
from conflua.bootstrap.settings import Settings
from conflua.infrastructure.preferences.dependencies import detect_system_language

logger = logging.getLogger("conflua.desktop")
_LIGHT_BACKGROUND = "#f5f7fa"
_DARK_BACKGROUND = "#101216"


def _is_frozen() -> bool:
    return bool(getattr(sys, "frozen", False))


def _resolve_state_root(
    active_user_root: Path, user_root: Path | None, configured: Settings
) -> Path:
    if user_root is not None or configured.profile != "debug":
        return active_user_root
    return configured.data.directory.resolve()


def _initial_background_color(preferences: PreferencesService, settings: Settings) -> str:
    try:
        theme = preferences.get().theme
    except Exception:
        logger.warning("Unable to read the initial desktop theme", exc_info=True)
        theme = settings.preferences.theme
    if theme == "dark":
        return _DARK_BACKGROUND
    return _LIGHT_BACKGROUND


def _desktop_language(preferences: PreferencesService, settings: Settings) -> ResolvedLanguage:
    try:
        return preferences.get().resolved_language
    except Exception:
        logger.warning("Unable to read the current desktop language", exc_info=True)
        return _configured_language(settings)


def _configured_language(settings: Settings) -> ResolvedLanguage:
    configured = settings.preferences.language
    if configured == "system":
        return detect_system_language()
    return configured


def _startup_language(active_user_root: Path) -> ResolvedLanguage:
    try:
        settings = load_app_settings(user_root=active_user_root)
        return (
            create_preferences_service(settings, user_root=active_user_root).get().resolved_language
        )
    except Exception:
        logger.warning("Unable to read preferences for the startup error", exc_info=True)
        return detect_system_language()


def _format_startup_notice(exc: Exception, language: ResolvedLanguage) -> tuple[str, bool]:
    if isinstance(exc, DesktopInstanceAlreadyRunningError):
        if exc.url:
            return native_message(language, "alreadyRunning").format(url=f"{exc.url}/static/"), True
        return native_message(language, "alreadyRunningNoUrl"), True
    if isinstance(exc, PortBindError):
        detail = native_message(language, "portBindFailed").format(port=exc.port, detail=exc.detail)
    else:
        detail = str(exc)
    return f"{native_message(language, 'startupFailed')}\n\n{detail}", False
