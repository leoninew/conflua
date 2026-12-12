from __future__ import annotations

import logging
import shutil
import sys
from collections.abc import Sequence
from contextlib import suppress
from pathlib import Path
from typing import TYPE_CHECKING, Any, Protocol, runtime_checkable

from conflua.application.dto.desktop import DesktopExitSessionFailure
from conflua.bootstrap.desktop_update import DesktopUpdateManager
from conflua.bootstrap.remote_access import DesktopRemoteAccessBridge, DesktopRemoteAccessRuntime

if TYPE_CHECKING:
    from conflua.bootstrap.desktop import DesktopExitBridge


@runtime_checkable
class _FileDialogEnum(Protocol):
    OPEN: Any
    FOLDER: Any


@runtime_checkable
class _HasFileDialog(Protocol):
    FileDialog: Any


def resolve_initial_directory(raw_path: str, *, resolve_command: bool = False) -> str:
    text = raw_path.strip()
    if len(text) >= 2 and text[0] in ('"', "'") and text[-1] == text[0]:
        text = text[1:-1].strip()
    if not text or "\x00" in text:
        return str(Path.home())
    try:
        if (
            resolve_command
            and "/" not in text
            and "\\" not in text
            and not Path(text).is_absolute()
        ):
            command_path = shutil.which(text)
            if command_path:
                text = str(Path(command_path).parent)
        candidate = Path(text).expanduser()
    except (OSError, ValueError, RuntimeError):
        return str(Path.home())
    for directory in (candidate, *candidate.parents):
        try:
            if directory.is_dir():
                return str(directory)
        except OSError:
            continue
    return str(Path.home())


class DesktopPathBridge:
    def __init__(self, webview_api: Any) -> None:
        self._webview_api = webview_api
        self._window: Any = None

    def pick_directory(self, initial_path: str = "") -> dict[str, str | None]:
        return self._pick(initial_path, resolve_command=False)

    def pick_file(self, initial_path: str = "") -> dict[str, str | None]:
        return self._pick(initial_path, resolve_command=True)

    def _pick(self, initial_path: str, *, resolve_command: bool) -> dict[str, str | None]:
        if self._window is None:
            raise RuntimeError("Desktop window is not ready")
        dialog_type: Any = 10 if resolve_command else 20
        if isinstance(self._webview_api, _HasFileDialog) and isinstance(
            self._webview_api.FileDialog, _FileDialogEnum
        ):
            dialog_type = (
                self._webview_api.FileDialog.OPEN
                if resolve_command
                else self._webview_api.FileDialog.FOLDER
            )
        options: dict[str, Any] = {
            "directory": resolve_initial_directory(initial_path, resolve_command=resolve_command),
            "allow_multiple": False,
        }
        if resolve_command and sys.platform == "win32":
            options["file_types"] = (
                "Executable files (*.exe;*.cmd;*.bat;*.com)",
                "All files (*.*)",
            )
        result = self._window.create_file_dialog(dialog_type, **options)
        if not result:
            return {"status": "cancelled", "path": None}
        return {"status": "selected", "path": str(result[0])}


class DesktopWindowBridge:
    def __init__(
        self,
        exit_bridge: DesktopExitBridge,
        path_bridge: DesktopPathBridge,
        remote_bridge: DesktopRemoteAccessBridge | None = None,
        update_manager: DesktopUpdateManager | None = None,
    ) -> None:
        self._exit_bridge = exit_bridge
        self._path_bridge = path_bridge
        self._remote_bridge = remote_bridge
        self._update_manager = update_manager

    def confirm_exit(self, close_sessions: bool = False) -> dict[str, Any]:
        return self._exit_bridge.confirm_exit(close_sessions)

    def force_exit(self) -> dict[str, Any]:
        return self._exit_bridge.force_exit()

    def cancel_exit(self) -> dict[str, str]:
        return self._exit_bridge.cancel_exit()

    def pick_directory(self, initial_path: str = "") -> dict[str, str | None]:
        return self._path_bridge.pick_directory(initial_path)

    def pick_file(self, initial_path: str = "") -> dict[str, str | None]:
        return self._path_bridge.pick_file(initial_path)

    def remote_access_get_state(self) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_get_state()

    def remote_access_refresh_state(self) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_refresh_state()

    def remote_access_save_config(self, payload: dict[str, Any]) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_save_config(payload)

    def remote_access_set_enabled(self, enabled: bool) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_set_enabled(enabled)

    def remote_access_save_lan_config(self, payload: dict[str, Any]) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_save_lan_config(payload)

    def remote_access_set_lan_enabled(self, enabled: bool) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_set_lan_enabled(enabled)

    def remote_access_approve_pairing(self, request_id: str) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_approve_pairing(request_id)

    def remote_access_reject_pairing(self, request_id: str) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_reject_pairing(request_id)

    def remote_access_revoke_grant(self, grant_id: str) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_revoke_grant(grant_id)

    def remote_access_add_gateway(self, payload: dict[str, Any]) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_add_gateway(payload)

    def remote_access_update_gateway(self, payload: dict[str, Any]) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_update_gateway(payload)

    def remote_access_select_gateway(self, gateway_id: str) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_select_gateway(gateway_id)

    def remote_access_delete_gateway(self, gateway_id: str) -> dict[str, Any]:
        return self._require_remote_bridge().remote_access_delete_gateway(gateway_id)

    def _require_remote_bridge(self) -> DesktopRemoteAccessBridge:
        if self._remote_bridge is None:
            raise RuntimeError("Remote access bridge is unavailable")
        return self._remote_bridge

    def app_update_get_state(self) -> dict[str, Any]:
        return self._require_update_manager().get_state()

    def app_update_check(self, manual: bool = True) -> dict[str, Any]:
        return self._require_update_manager().check_for_update(bool(manual))

    def app_update_download(self) -> dict[str, Any]:
        return self._require_update_manager().download_update()

    def app_update_cancel(self) -> dict[str, Any]:
        return self._require_update_manager().cancel_download()

    def app_update_install(self) -> dict[str, Any]:
        return self._require_update_manager().install_update()

    def app_update_open_download(self) -> dict[str, Any]:
        return self._require_update_manager().open_download_location()

    def _require_update_manager(self) -> DesktopUpdateManager:
        if self._update_manager is None:
            raise RuntimeError("Desktop update manager is unavailable")
        return self._update_manager


def _enable_windows_context_menu(window: Any) -> None:
    if window.gui.renderer != "edgechromium":
        return
    webview_control = window.native.webview
    core = webview_control.CoreWebView2
    if core is not None:
        core.Settings.AreDefaultContextMenusEnabled = True
        return

    def on_initialized(sender: Any, args: Any) -> None:
        if args.IsSuccess:
            sender.CoreWebView2.Settings.AreDefaultContextMenusEnabled = True

    webview_control.CoreWebView2InitializationCompleted += on_initialized


def _serialize_exit_failures(failures: Sequence[DesktopExitSessionFailure]) -> list[dict[str, Any]]:
    return [
        {
            "sessionId": failure.session_id,
            "code": failure.code,
            "status": failure.status,
            "bindings": [],
        }
        for failure in failures
    ]


def _exit_confirmation_script(active_count: int) -> str:
    return (
        "window.__confluaRequestDesktopExit ? "
        f"window.__confluaRequestDesktopExit({{activeSessionCount: {active_count}}}) : false"
    )


def _show_window_and_blur_brand(window: Any, log: logging.Logger) -> None:
    try:
        window.show()
        with suppress(Exception):
            window.evaluate_js(
                "if (document.activeElement instanceof HTMLElement && "
                "document.activeElement.classList.contains('app-brand')) "
                "document.activeElement.blur();"
            )
    except Exception:
        log.exception("Unable to show the desktop window")


def _mount_desktop_window(
    webview_api: Any,
    *,
    url: str,
    background_color: str,
    exit_bridge: DesktopExitBridge,
    update_manager: DesktopUpdateManager,
    remote_runtime: DesktopRemoteAccessRuntime,
    reveal_timeout: float,
    threading_module: Any,
    log: logging.Logger,
) -> Any:
    update_manager.set_exit_trigger(lambda: exit_bridge.confirm_exit(close_sessions=False))
    path_bridge = DesktopPathBridge(webview_api)
    window_bridge = DesktopWindowBridge(
        exit_bridge, path_bridge, remote_runtime.bridge, update_manager
    )
    window = webview_api.create_window(
        title="Conflua",
        url=f"{url}/static/",
        width=1200,
        height=800,
        min_size=(900, 600),
        resizable=True,
        hidden=True,
        background_color=background_color,
        text_select=True,
        js_api=window_bridge,
    )
    if window is None:
        raise RuntimeError("PyWebView did not create the desktop window")
    return _attach_window_lifecycle(
        window,
        exit_bridge,
        path_bridge=path_bridge,
        update_manager=update_manager,
        remote_runtime=remote_runtime,
        reveal_timeout=reveal_timeout,
        threading_module=threading_module,
        log=log,
    )


def _attach_window_lifecycle(
    window: Any,
    exit_bridge: DesktopExitBridge,
    *,
    path_bridge: DesktopPathBridge,
    update_manager: DesktopUpdateManager,
    remote_runtime: DesktopRemoteAccessRuntime,
    reveal_timeout: float,
    threading_module: Any,
    log: logging.Logger,
) -> Any:
    exit_bridge._window = window
    path_bridge._window = window
    update_manager.attach_window(window)
    remote_runtime.attach_window(window)
    remote_runtime.start()
    window_revealed = False
    reveal_lock = threading_module.Lock()
    reveal_timer: Any = None

    def reveal_window() -> None:
        nonlocal window_revealed
        with reveal_lock:
            if window_revealed:
                return
            window_revealed = True
        if reveal_timer is not None:
            reveal_timer.cancel()
        _show_window_and_blur_brand(window, log)

    def on_loaded() -> None:
        exit_bridge._on_loaded()
        reveal_window()

    reveal_timer = threading_module.Timer(reveal_timeout, reveal_window)
    reveal_timer.daemon = True
    window.events.loaded += on_loaded
    if sys.platform == "win32":
        window.events.before_show += _enable_windows_context_menu
    reveal_timer.start()
    window.events.closing += exit_bridge._on_closing
    return reveal_timer
