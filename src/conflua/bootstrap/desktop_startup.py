from __future__ import annotations

import importlib
import logging
import sys
from pathlib import Path
from typing import Any

from conflua.application.dto.preferences import ResolvedLanguage
from conflua.application.preferences.service import PreferencesService
from conflua.bootstrap.desktop_messages import native_message
from conflua.bootstrap.desktop_runtime import DesktopInstanceAlreadyRunningError
from conflua.bootstrap.desktop_server import PortBindError
from conflua.bootstrap.paths import load_app_settings, user_data_root
from conflua.bootstrap.preferences import create_preferences_service
from conflua.bootstrap.settings import Settings
from conflua.infrastructure.preferences.dependencies import detect_system_language

logger = logging.getLogger("conflua.desktop")
_LIGHT_BACKGROUND = "#f5f7fa"
_DARK_BACKGROUND = "#101216"


def _is_frozen() -> bool:
    return bool(getattr(sys, "frozen", False))


def _load_webview_api(webview_api: Any | None) -> Any:
    if webview_api is not None:
        return webview_api
    try:
        return importlib.import_module("webview")
    except ImportError as exc:
        raise RuntimeError("Install the desktop extra to run the WebView application") from exc


def _resolve_state_root(
    active_user_root: Path, user_root: Path | None, configured: Settings
) -> Path:
    if user_root is not None or configured.profile != "dev":
        return active_user_root
    return configured.data.directory.resolve()


def _prepare_desktop_launch(
    *,
    active_user_root: Path,
    active_resources: Path,
    user_root: Path | None,
    settings: Settings | None,
    webview_api: Any | None,
) -> tuple[Settings, Path, Path, Path, Any]:
    configured = settings or load_app_settings(
        user_root=active_user_root, resources=active_resources
    )
    static_directory = configured.static.directory
    if not (static_directory / "index.html").is_file():
        raise FileNotFoundError(f"Built web app not found: {static_directory / 'index.html'}")
    loaded_webview = _load_webview_api(webview_api)
    storage_path = active_user_root / "webview"
    storage_path.mkdir(parents=True, exist_ok=True)
    state_root = _resolve_state_root(active_user_root, user_root, configured)
    return configured, static_directory, storage_path, state_root, loaded_webview


def _start_webview(webview_api: Any, *, storage_path: Path, resources: Path) -> None:
    is_macos = sys.platform == "darwin"
    webview_api.start(
        gui="cocoa" if is_macos else "edgechromium",
        debug=False,
        private_mode=False,
        storage_path=str(storage_path),
        icon=str(resources / "assets" / ("conflua-macos.png" if is_macos else "conflua.ico")),
    )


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


def _show_startup_error(
    message: str,
    language: ResolvedLanguage,
    *,
    active_user_root: Path | None = None,
    include_header: bool = True,
    is_info: bool = False,
) -> None:
    log_path = (active_user_root or user_data_root()) / "logs" / "conflua.log"
    body = (
        f"{native_message(language, 'startupFailed')}\n\n{message}" if include_header else message
    )
    text = f"{body}\n\n{native_message(language, 'logFile')}: {log_path}"
    if sys.stderr is not None:
        print(text, file=sys.stderr)
        if not _is_frozen():
            return
    if sys.platform == "win32":
        import ctypes

        windll = getattr(ctypes, "windll", None)
        if windll is not None:
            windll.user32.MessageBoxW(None, text, "Conflua", 0x40 if is_info else 0x10)
    elif sys.platform == "darwin":
        try:
            appkit = importlib.import_module("AppKit")
            app = appkit.NSApplication.sharedApplication()
            app.setActivationPolicy_(0)
            app.activateIgnoringOtherApps_(True)
            alert = appkit.NSAlert.alloc().init()
            alert.setMessageText_("Conflua")
            alert.setInformativeText_(text)
            alert.runModal()
        except Exception:
            logger.exception("Unable to display the desktop startup error")
