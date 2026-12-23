from __future__ import annotations

import logging
import sys
from typing import TYPE_CHECKING, Any, Protocol, runtime_checkable

from conflua.bootstrap.desktop.host.dialog_paths import resolve_initial_directory
from conflua.bootstrap.desktop.host.shell_actions import DesktopWorkspaceActionService
from conflua.bootstrap.desktop.host.tray import DesktopTrayController
from conflua.bootstrap.desktop.host.update import DesktopUpdateManager
from conflua.bootstrap.desktop.host.window_state import DesktopWindowStateStore
from conflua.bootstrap.remote_access import DesktopRemoteAccessBridge

if TYPE_CHECKING:
    from conflua.bootstrap.desktop.pywebview.app import DesktopExitBridge


@runtime_checkable
class _FileDialogEnum(Protocol):
    OPEN: Any
    FOLDER: Any


@runtime_checkable
class _HasFileDialog(Protocol):
    FileDialog: Any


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
        workspace_actions: DesktopWorkspaceActionService | None = None,
        window_state_store: DesktopWindowStateStore | None = None,
        tray_controller: DesktopTrayController | None = None,
    ) -> None:
        self._exit_bridge = exit_bridge
        self._path_bridge = path_bridge
        self._remote_bridge = remote_bridge
        self._update_manager = update_manager
        self._workspace_actions = workspace_actions
        self._window_state_store = window_state_store
        self._tray_controller = tray_controller

    def confirm_exit(self, close_sessions: bool = False) -> dict[str, Any]:
        return self._exit_bridge.confirm_exit(close_sessions)

    def desktop_shell_get_state(self) -> dict[str, Any]:
        close_behavior = (
            self._window_state_store.load().close_behavior
            if self._window_state_store is not None
            else "ask"
        )
        return {
            "trayAvailable": self._tray_available(),
            "closeBehavior": close_behavior,
            "platform": sys.platform,
        }

    def desktop_shell_set_close_behavior(self, behavior: str) -> dict[str, Any]:
        if self._window_state_store is None:
            raise RuntimeError("Desktop window state store is unavailable")
        updated = self._window_state_store.set_close_behavior(behavior)
        return {
            "trayAvailable": self._tray_available(),
            "closeBehavior": updated.close_behavior,
            "platform": sys.platform,
        }

    def desktop_shell_set_unread_state(
        self, has_unread: bool, unread_channel_count: int = 0
    ) -> dict[str, str]:
        if isinstance(unread_channel_count, bool):
            count = 0
        else:
            try:
                count = max(0, int(unread_channel_count))
            except (TypeError, ValueError):
                count = 0
        if self._tray_controller is not None:
            try:
                self._tray_controller.set_unread(bool(has_unread), count)
            except Exception:
                logging.getLogger("conflua.desktop").warning(
                    "Unable to update desktop tray unread state",
                    exc_info=True,
                )
        return {"status": "ok"}

    def _tray_available(self) -> bool:
        return bool(self._tray_controller is not None and self._tray_controller.available)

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

    def open_workspace_in_explorer(
        self, room_id: str, channel_id: str | None = None
    ) -> dict[str, Any]:
        return self._require_workspace_actions().open_in_explorer(room_id, channel_id)

    def open_workspace_in_terminal(
        self, room_id: str, channel_id: str | None = None
    ) -> dict[str, Any]:
        return self._require_workspace_actions().open_in_terminal(room_id, channel_id)

    def _require_workspace_actions(self) -> DesktopWorkspaceActionService:
        if self._workspace_actions is None:
            raise RuntimeError("Desktop workspace actions are unavailable")
        return self._workspace_actions
