import os
import subprocess
import sys
from pathlib import Path
from unittest.mock import Mock

from fastapi import FastAPI
from pytest import MonkeyPatch

from conflua.bootstrap.desktop.host.shell_actions import DesktopWorkspaceActionService
from conflua.domain.rooms.models import Channel, Room
from conflua.infrastructure.persistence.dependencies import (
    Database,
    create_database,
    create_repository_scope,
)


def _create_app_with_room(
    tmp_path: Path,
    *,
    room_dir: Path | None = None,
    worktree_dir: Path | None = None,
) -> tuple[FastAPI, Database]:
    db = create_database(tmp_path / "desktop-actions.db")
    workspace = room_dir if room_dir is not None else tmp_path / "room-workspace"
    scope = create_repository_scope(db)
    with scope.write() as repos:
        repos.rooms.insert(
            Room(
                id="room-1",
                name="Test Room",
                workspace_path=str(workspace),
                raw_workspace_path=str(workspace),
                description="",
            )
        )
        repos.channels.insert(
            Channel(
                id="ch-default",
                room_id="room-1",
                name="general",
                working_path=str(workspace),
                is_default=True,
                workspace_kind="existing",
            )
        )
        if worktree_dir is not None:
            repos.channels.insert(
                Channel(
                    id="ch-wt",
                    room_id="room-1",
                    name="feature",
                    working_path=str(worktree_dir),
                    is_default=False,
                    workspace_kind="worktree",
                    branch="conflua/feature",
                )
            )
    app = FastAPI()
    app.state.database = db
    return app, db


def test_workspace_actions_reject_missing_room_channel_or_directory(tmp_path: Path) -> None:
    missing_dir = tmp_path / "does-not-exist"
    app, db = _create_app_with_room(tmp_path, room_dir=missing_dir)
    try:
        service = DesktopWorkspaceActionService(app)
        assert service.open_in_explorer("") == {"status": "not_found", "code": "room_not_found"}
        assert service.open_in_explorer("unknown-room") == {
            "status": "not_found",
            "code": "room_not_found",
        }
        assert service.open_in_explorer("room-1", "unknown-ch") == {
            "status": "not_found",
            "code": "channel_not_found",
        }
        assert service.open_in_explorer("room-1") == {
            "status": "missing_path",
            "code": "workspace_path_not_found",
        }
        assert service.open_in_terminal("room-1", "ch-default") == {
            "status": "missing_path",
            "code": "workspace_path_not_found",
        }
        # Never accepts arbitrary directory strings as room_id (D01).
        assert service.open_in_explorer(str(tmp_path)) == {
            "status": "not_found",
            "code": "room_not_found",
        }
    finally:
        db.close()


def test_workspace_actions_return_database_unavailable_without_db() -> None:
    service = DesktopWorkspaceActionService(None)
    assert service.open_in_explorer("room-1") == {
        "status": "error",
        "code": "database_unavailable",
    }


def test_open_in_explorer_dispatches_per_platform_with_shell_false(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    room_dir = tmp_path / "workspace"
    room_dir.mkdir()
    worktree_dir = tmp_path / "worktree"
    worktree_dir.mkdir()
    app, db = _create_app_with_room(tmp_path, room_dir=room_dir, worktree_dir=worktree_dir)
    try:
        service = DesktopWorkspaceActionService(app)

        monkeypatch.setattr(sys, "platform", "win32")
        startfile = Mock()
        monkeypatch.setattr(os, "startfile", startfile, raising=False)
        assert service.open_in_explorer("room-1") == {"status": "ok"}
        startfile.assert_called_once_with(str(room_dir.resolve()))

        popen = Mock()
        monkeypatch.setattr(subprocess, "Popen", popen)
        monkeypatch.setattr(sys, "platform", "darwin")
        assert service.open_in_explorer("room-1", "ch-wt") == {"status": "ok"}
        popen.assert_called_once_with(
            ["open", str(worktree_dir.resolve())], close_fds=True, shell=False
        )

        popen.reset_mock()
        monkeypatch.setattr(sys, "platform", "linux")
        assert service.open_in_explorer("room-1") == {"status": "ok"}
        popen.assert_called_once_with(
            ["xdg-open", str(room_dir.resolve())], close_fds=True, shell=False
        )
    finally:
        db.close()


def test_open_in_terminal_uses_cwd_and_shell_false_without_command_injection(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    tricky_dir = tmp_path / "dir & calc.exe"
    tricky_dir.mkdir()
    app, db = _create_app_with_room(tmp_path, room_dir=tricky_dir)
    try:
        service = DesktopWorkspaceActionService(app)
        popen = Mock()
        monkeypatch.setattr(subprocess, "Popen", popen)
        monkeypatch.setattr(sys, "platform", "win32")
        monkeypatch.setattr(
            "conflua.bootstrap.desktop.host.shell_actions.shutil.which",
            lambda name: "C:\\Windows\\wt.exe" if name == "wt.exe" else None,
        )

        result = service.open_in_terminal("room-1")
        assert result == {"status": "ok"}
        assert popen.call_args.args == (["C:\\Windows\\wt.exe", "-d", str(tricky_dir.resolve())],)
        assert popen.call_args.kwargs["cwd"] == str(tricky_dir.resolve())
        assert popen.call_args.kwargs["shell"] is False

        popen.reset_mock()
        monkeypatch.setattr(
            "conflua.bootstrap.desktop.host.shell_actions.shutil.which",
            lambda name: "C:\\Windows\\powershell.exe" if name == "powershell.exe" else None,
        )
        service.open_in_terminal("room-1")
        assert popen.call_args.args == (["C:\\Windows\\powershell.exe", "-NoExit"],)
        assert popen.call_args.kwargs["cwd"] == str(tricky_dir.resolve())
        assert popen.call_args.kwargs["shell"] is False

        popen.reset_mock()
        monkeypatch.setattr(sys, "platform", "linux")
        monkeypatch.setattr(
            "conflua.bootstrap.desktop.host.shell_actions.shutil.which",
            lambda name: "/usr/bin/xterm" if name == "xterm" else None,
        )
        assert service.open_in_terminal("room-1") == {"status": "ok"}
        assert popen.call_args.args == (["/usr/bin/xterm"],)
        assert popen.call_args.kwargs["cwd"] == str(tricky_dir.resolve())
        assert popen.call_args.kwargs["shell"] is False

        monkeypatch.setattr(
            "conflua.bootstrap.desktop.host.shell_actions.shutil.which", lambda _name: None
        )
        assert service.open_in_terminal("room-1") == {
            "status": "unsupported",
            "code": "terminal_unavailable",
        }
    finally:
        db.close()
