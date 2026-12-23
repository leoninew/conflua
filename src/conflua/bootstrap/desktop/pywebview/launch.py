from __future__ import annotations

import importlib
import logging
import sys
from pathlib import Path
from typing import Any

from conflua.application.dto.preferences import ResolvedLanguage
from conflua.bootstrap.desktop.host.messages import native_message
from conflua.bootstrap.desktop.host.startup import _is_frozen, _resolve_state_root
from conflua.bootstrap.paths import load_app_settings, user_data_root
from conflua.bootstrap.settings import Settings

logger = logging.getLogger("conflua.desktop")


def _load_webview_api(webview_api: Any | None) -> Any:
    if webview_api is not None:
        return webview_api
    try:
        return importlib.import_module("webview")
    except ImportError as exc:
        raise RuntimeError("Install the desktop extra to run the WebView application") from exc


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
