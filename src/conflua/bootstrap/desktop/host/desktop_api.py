from __future__ import annotations

import logging
import sys
import threading
from collections.abc import Callable
from pathlib import Path
from typing import Any, Literal

from fastapi import APIRouter, Body, Depends, FastAPI, HTTPException, Query, Response, status
from pydantic import BaseModel, ConfigDict, Field
from starlette.concurrency import run_in_threadpool
from starlette.responses import StreamingResponse

from conflua import __version__
from conflua.application.dto.preferences import ResolvedLanguage
from conflua.bootstrap.desktop.host.dialog_paths import resolve_initial_directory
from conflua.bootstrap.desktop.host.events import SseDesktopEventBus
from conflua.bootstrap.desktop.host.exit_flow import (
    _active_exit_session_ids,
    _desktop_exit_session_service,
    _serialize_exit_failures,
)
from conflua.bootstrap.desktop.host.messages import shell_messages
from conflua.bootstrap.desktop.host.security import build_desktop_api_guard
from conflua.bootstrap.desktop.host.shell_actions import DesktopWorkspaceActionService
from conflua.bootstrap.desktop.host.tray import DesktopTrayController, render_tray_icon_bytes
from conflua.bootstrap.desktop.host.update import (
    DesktopUpdateManager,
    detect_current_install_dir,
    dismiss_portable_migration_marker,
    read_portable_migration_marker,
)
from conflua.bootstrap.desktop.host.window_state import DesktopWindowState, DesktopWindowStateStore

logger = logging.getLogger("conflua.desktop")
_SHUTDOWN_REPLY_GRACE_SECONDS = 0.05
UpdaterMode = Literal["bridge", "tauri"]


def _shell_managed_update_snapshot() -> dict[str, Any]:
    return {
        "platform": "desktop",
        "status": "idle",
        "currentVersion": __version__,
        "latestVersion": None,
        "releaseTag": None,
        "releaseName": None,
        "releaseUrl": None,
        "releaseNotes": None,
        "publishedAt": None,
        "assetName": None,
        "assetSize": None,
        "downloadedBytes": 0,
        "totalBytes": None,
        "progress": None,
        "downloadedPath": None,
        "canApplyInPlace": False,
        "managedByShell": True,
        "errorCode": None,
        "errorMessage": None,
        "checkedAt": None,
    }


class _CloseBehaviorBody(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)

    behavior: str


class _WindowGeometryBody(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)

    width: int | None = None
    height: int | None = None
    x: int | None = None
    y: int | None = None
    maximized: bool | None = None


class _ShutdownBody(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)

    notify_offline: bool = Field(default=False, alias="notifyOffline")


class _UpdateCheckBody(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)

    manual: bool = True


class _WorkspaceActionBody(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)

    room_id: str = Field(alias="roomId", min_length=1)
    channel_id: str | None = Field(default=None, alias="channelId")


class _WorkspaceEditorBody(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)

    room_id: str = Field(alias="roomId", min_length=1)
    channel_id: str | None = Field(default=None, alias="channelId")
    root_id: str | None = Field(default=None, alias="rootId")
    relative_path: str | None = Field(default=None, alias="relativePath")
    line: int | None = Field(default=None, ge=1)
    column: int | None = Field(default=None, ge=1)


class _InitialDirectoryBody(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)

    initial_path: str = Field(default="", alias="initialPath")
    resolve_command: bool = Field(default=False, alias="resolveCommand")


def _serialize_window_state(state: DesktopWindowState) -> dict[str, Any]:
    return {
        "width": state.width,
        "height": state.height,
        "x": state.x,
        "y": state.y,
        "maximized": state.maximized,
        "closeBehavior": state.close_behavior,
    }


def _map_service_error(exc: Exception) -> HTTPException:
    if isinstance(exc, ValueError):
        return HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail=str(exc))
    if isinstance(exc, RuntimeError):
        return HTTPException(status_code=status.HTTP_503_SERVICE_UNAVAILABLE, detail=str(exc))
    raise exc


class DesktopShellService:
    """Shared in-process service backing ``/local/desktop/*`` routes."""

    def __init__(
        self,
        *,
        app: FastAPI | None = None,
        window_state_store: DesktopWindowStateStore | None = None,
        tray_controller: DesktopTrayController | None = None,
        update_manager: DesktopUpdateManager | None = None,
        workspace_actions: DesktopWorkspaceActionService | None = None,
        language: Callable[[], ResolvedLanguage] | None = None,
        background_color: Callable[[], str] | None = None,
        notify_offline: Callable[[ResolvedLanguage], None] | None = None,
        on_shutdown: Callable[[bool], None] | None = None,
        tray_icon_path: Path | None = None,
        tray_available: bool | None = None,
        updater_mode: UpdaterMode = "bridge",
        user_root: Path | None = None,
        current_install_dir: Path | None = None,
    ) -> None:
        self._app = app
        self._window_state_store = window_state_store
        self._tray_controller = tray_controller
        self._update_manager = update_manager
        self._workspace_actions = workspace_actions
        self._language = language or (lambda: "zh-CN")
        self._background_color = background_color or (lambda: "#f5f7fa")
        self._notify_offline = notify_offline
        self._on_shutdown = on_shutdown
        self._tray_icon_path = tray_icon_path
        self._tray_available_override = tray_available
        self._updater_mode: UpdaterMode = updater_mode
        self._user_root = user_root.resolve() if user_root is not None else None
        self._current_install_dir = (
            current_install_dir.resolve()
            if current_install_dir is not None
            else detect_current_install_dir()
        )
        self._shutdown_lock = threading.Lock()
        self._shutdown_requested = False

    def tray_available(self) -> bool:
        if self._tray_available_override is not None:
            return self._tray_available_override
        return bool(self._tray_controller is not None and self._tray_controller.available)

    def get_shell_state(self) -> dict[str, Any]:
        close_behavior = (
            self._window_state_store.load().close_behavior
            if self._window_state_store is not None
            else "ask"
        )
        return {
            "trayAvailable": self.tray_available(),
            "closeBehavior": close_behavior,
            "platform": sys.platform,
        }

    def get_shell_info(self) -> dict[str, Any]:
        language = self._language()
        state = self.get_shell_state()
        info: dict[str, Any] = {
            **state,
            "language": language,
            "backgroundColor": self._background_color(),
            "messages": shell_messages(language),
        }
        if self._user_root is not None:
            migration = read_portable_migration_marker(
                self._user_root,
                current_install_dir=self._current_install_dir,
            )
            if migration is not None:
                info["portableMigration"] = migration
        return info

    def dismiss_portable_migration(self) -> dict[str, Any]:
        if self._user_root is None:
            return {"dismissed": True, "removed": False}
        removed = dismiss_portable_migration_marker(self._user_root)
        return {"dismissed": True, "removed": removed}

    def set_close_behavior(self, behavior: str) -> dict[str, Any]:
        if self._window_state_store is None:
            raise RuntimeError("Desktop window state store is unavailable")
        updated = self._window_state_store.set_close_behavior(behavior)
        return {
            "trayAvailable": self.tray_available(),
            "closeBehavior": updated.close_behavior,
            "platform": sys.platform,
        }

    def update_window_geometry(
        self,
        *,
        width: int | None = None,
        height: int | None = None,
        x: int | None = None,
        y: int | None = None,
        maximized: bool | None = None,
    ) -> dict[str, Any]:
        if self._window_state_store is None:
            raise RuntimeError("Desktop window state store is unavailable")
        updated = self._window_state_store.update_geometry(
            width=width,
            height=height,
            x=x,
            y=y,
            maximized=maximized,
        )
        return _serialize_window_state(updated)

    def get_active_exit_sessions(self) -> dict[str, Any]:
        session_ids = _active_exit_session_ids(self._app)
        return {"count": len(session_ids), "sessionIds": session_ids}

    def close_exit_sessions(self) -> dict[str, Any]:
        failures = _desktop_exit_session_service(self._app).close_active_sessions()
        if failures:
            return {"status": "partial", "failures": _serialize_exit_failures(failures)}
        return {"status": "closing", "failures": []}

    def notify_offline(self) -> dict[str, str]:
        if self._notify_offline is not None:
            self._notify_offline(self._language())
        return {"status": "ok"}

    def request_shutdown(self, *, notify_offline: bool = False) -> dict[str, str]:
        callback = self._on_shutdown
        if callback is None:
            raise RuntimeError("Desktop shutdown handler is unavailable")
        with self._shutdown_lock:
            if self._shutdown_requested:
                return {"status": "stopping"}
            self._shutdown_requested = True
        timer = threading.Timer(
            _SHUTDOWN_REPLY_GRACE_SECONDS,
            callback,
            args=(bool(notify_offline),),
        )
        timer.daemon = True
        timer.start()
        return {"status": "stopping"}

    def update_state(self) -> dict[str, Any]:
        if self._updater_mode == "tauri":
            return _shell_managed_update_snapshot()
        return self._require_update_manager().get_state()

    def update_check(self, manual: bool = True) -> dict[str, Any]:
        if self._updater_mode == "tauri":
            return _shell_managed_update_snapshot()
        return self._require_update_manager().check_for_update(bool(manual))

    def update_download(self) -> dict[str, Any]:
        if self._updater_mode == "tauri":
            return _shell_managed_update_snapshot()
        return self._require_update_manager().download_update()

    def update_cancel(self) -> dict[str, Any]:
        if self._updater_mode == "tauri":
            return _shell_managed_update_snapshot()
        return self._require_update_manager().cancel_download()

    def update_install(self) -> dict[str, Any]:
        if self._updater_mode == "tauri":
            return _shell_managed_update_snapshot()
        return self._require_update_manager().install_update()

    def update_open_download(self) -> dict[str, Any]:
        if self._updater_mode == "tauri":
            return {**_shell_managed_update_snapshot(), "ok": False}
        return self._require_update_manager().open_download_location()

    def open_workspace_in_explorer(
        self, room_id: str, channel_id: str | None = None
    ) -> dict[str, Any]:
        return self._require_workspace_actions().open_in_explorer(room_id, channel_id)

    def open_workspace_in_terminal(
        self, room_id: str, channel_id: str | None = None
    ) -> dict[str, Any]:
        return self._require_workspace_actions().open_in_terminal(room_id, channel_id)

    def open_workspace_in_editor(
        self,
        room_id: str,
        channel_id: str | None = None,
        root_id: str | None = None,
        relative_path: str | None = None,
        line: int | None = None,
        column: int | None = None,
    ) -> dict[str, Any]:
        return self._require_workspace_actions().open_in_editor(
            room_id,
            channel_id,
            root_id=root_id,
            relative_path=relative_path,
            line=line,
            column=column,
        )

    def resolve_initial_directory(
        self, initial_path: str = "", *, resolve_command: bool = False
    ) -> dict[str, str]:
        return {"path": resolve_initial_directory(initial_path, resolve_command=resolve_command)}

    def render_tray_icon(self, *, unread: bool = False) -> bytes:
        return render_tray_icon_bytes(
            self._tray_icon_path,
            unread=unread,
            image_format="PNG",
        )

    def _require_update_manager(self) -> DesktopUpdateManager:
        if self._update_manager is None:
            raise RuntimeError("Desktop update manager is unavailable")
        return self._update_manager

    def _require_workspace_actions(self) -> DesktopWorkspaceActionService:
        if self._workspace_actions is None:
            raise RuntimeError("Desktop workspace actions are unavailable")
        return self._workspace_actions


def create_local_desktop_router(
    service: DesktopShellService,
    *,
    desktop_token: str,
    event_bus: SseDesktopEventBus,
) -> APIRouter:
    """Create the token-protected ``/local/desktop/*`` router for desktop host mode."""
    guard = build_desktop_api_guard(desktop_token)
    router = APIRouter(
        prefix="/local/desktop",
        tags=["local-desktop"],
        dependencies=[Depends(guard)],
        include_in_schema=False,
    )

    @router.get("/shell")
    async def get_shell() -> dict[str, Any]:
        try:
            return await run_in_threadpool(service.get_shell_info)
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.delete("/shell/portable-migration")
    async def delete_portable_migration() -> dict[str, Any]:
        try:
            return await run_in_threadpool(service.dismiss_portable_migration)
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.put("/shell/close-behavior")
    async def put_close_behavior(body: _CloseBehaviorBody) -> dict[str, Any]:
        try:
            return await run_in_threadpool(service.set_close_behavior, body.behavior)
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.put("/window/geometry")
    async def put_window_geometry(body: _WindowGeometryBody) -> dict[str, Any]:
        try:
            return await run_in_threadpool(
                service.update_window_geometry,
                width=body.width,
                height=body.height,
                x=body.x,
                y=body.y,
                maximized=body.maximized,
            )
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.get("/exit/active-sessions")
    async def get_active_sessions() -> dict[str, Any]:
        try:
            return await run_in_threadpool(service.get_active_exit_sessions)
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.post("/exit/close-sessions")
    async def post_close_sessions() -> dict[str, Any]:
        try:
            return await run_in_threadpool(service.close_exit_sessions)
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.post("/exit/notify-offline")
    async def post_notify_offline() -> dict[str, str]:
        try:
            return await run_in_threadpool(service.notify_offline)
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.post("/shutdown")
    async def post_shutdown(
        body: _ShutdownBody | None = Body(default=None),  # noqa: B008
    ) -> dict[str, str]:
        notify_offline = body.notify_offline if body is not None else False
        try:
            return await run_in_threadpool(service.request_shutdown, notify_offline=notify_offline)
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.get("/update/state")
    async def get_update_state() -> dict[str, Any]:
        try:
            return await run_in_threadpool(service.update_state)
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.post("/update/check")
    async def post_update_check(
        body: _UpdateCheckBody | None = Body(default=None),  # noqa: B008
    ) -> dict[str, Any]:
        manual = body.manual if body is not None else True
        try:
            return await run_in_threadpool(service.update_check, manual)
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.post("/update/download")
    async def post_update_download() -> dict[str, Any]:
        try:
            return await run_in_threadpool(service.update_download)
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.post("/update/cancel")
    async def post_update_cancel() -> dict[str, Any]:
        try:
            return await run_in_threadpool(service.update_cancel)
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.post("/update/install")
    async def post_update_install() -> dict[str, Any]:
        try:
            return await run_in_threadpool(service.update_install)
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.post("/update/open-download")
    async def post_update_open_download() -> dict[str, Any]:
        try:
            return await run_in_threadpool(service.update_open_download)
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.post("/workspace/explorer")
    async def post_workspace_explorer(body: _WorkspaceActionBody) -> dict[str, Any]:
        try:
            return await run_in_threadpool(
                service.open_workspace_in_explorer, body.room_id, body.channel_id
            )
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.post("/workspace/terminal")
    async def post_workspace_terminal(body: _WorkspaceActionBody) -> dict[str, Any]:
        try:
            return await run_in_threadpool(
                service.open_workspace_in_terminal, body.room_id, body.channel_id
            )
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.post("/workspace/editor")
    async def post_workspace_editor(body: _WorkspaceEditorBody) -> dict[str, Any]:
        try:
            return await run_in_threadpool(
                service.open_workspace_in_editor,
                body.room_id,
                body.channel_id,
                root_id=body.root_id,
                relative_path=body.relative_path,
                line=body.line,
                column=body.column,
            )
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.post("/dialog/initial-directory")
    async def post_initial_directory(body: _InitialDirectoryBody) -> dict[str, str]:
        try:
            return await run_in_threadpool(
                service.resolve_initial_directory,
                body.initial_path,
                resolve_command=body.resolve_command,
            )
        except Exception as exc:
            raise _map_service_error(exc) from None

    @router.get("/tray/icon")
    async def get_tray_icon(
        unread: Literal["0", "1"] = Query(default="0"),
    ) -> Response:
        raw = await run_in_threadpool(service.render_tray_icon, unread=unread == "1")
        return Response(
            content=raw,
            media_type="image/png",
            headers={"Cache-Control": "no-store"},
        )

    @router.get("/events")
    async def get_events() -> StreamingResponse:
        return StreamingResponse(
            event_bus.subscribe(),
            media_type="text/event-stream",
            headers={
                "Cache-Control": "no-cache",
                "X-Accel-Buffering": "no",
            },
        )

    return router


def mount_local_desktop_routes(
    app: FastAPI,
    service: DesktopShellService,
    *,
    desktop_token: str,
    event_bus: SseDesktopEventBus,
) -> None:
    """Mount ``/local/desktop/*`` routes on a desktop host FastAPI application."""
    app.include_router(
        create_local_desktop_router(
            service,
            desktop_token=desktop_token,
            event_bus=event_bus,
        )
    )
