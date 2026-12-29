import os
import subprocess
import sys
from pathlib import Path
from unittest.mock import Mock

from fastapi import FastAPI
from pytest import MonkeyPatch

from conflua.application.preferences.service import PreferencesService
from conflua.application.workspace_files.models import GitWorktreeInfo, make_git_worktree_root_id
from conflua.application.workspace_files.ports import WorkspaceGitReader
from conflua.bootstrap.desktop.host.shell_actions import DesktopWorkspaceActionService
from conflua.domain.rooms.models import Channel, Room
from conflua.infrastructure.persistence.dependencies import (
    Database,
    create_database,
    create_repository_scope,
)
from conflua.infrastructure.preferences.store import FilePreferencesStore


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


def _attach_preferences(
    app: FastAPI, tmp_path: Path, *, editor: str = "auto", command: str = ""
) -> PreferencesService:
    service = PreferencesService(
        "zh-CN", "system", FilePreferencesStore(tmp_path / "prefs.json"), "zh-CN"
    )
    service.update(
        external_editor=editor,  # type: ignore[arg-type]
        external_editor_command=command,
    )
    app.state.preferences = service
    return service


def test_open_in_editor_multi_root_resolution_and_cross_room_rejection(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    room_dir = tmp_path / "room-main"
    wt_dir = tmp_path / "room-wt"
    other_dir = tmp_path / "other-room"
    for directory in (room_dir, wt_dir, other_dir):
        directory.mkdir()
    (room_dir / "main.py").write_text("print('main')\n", encoding="utf-8")
    (wt_dir / "wt.py").write_text("print('wt')\n", encoding="utf-8")

    app, db = _create_app_with_room(tmp_path, room_dir=room_dir, worktree_dir=wt_dir)
    scope = create_repository_scope(db)
    with scope.write() as repos:
        repos.rooms.insert(
            Room(
                id="room-2",
                name="Other Room",
                workspace_path=str(other_dir),
                raw_workspace_path=str(other_dir),
                description="",
            )
        )
        repos.channels.insert(
            Channel(
                id="ch-other",
                room_id="room-2",
                name="other",
                working_path=str(other_dir),
                is_default=True,
                workspace_kind="existing",
            )
        )
    try:
        service = DesktopWorkspaceActionService(app)
        popen = Mock()
        monkeypatch.setattr(subprocess, "Popen", popen)
        monkeypatch.setattr(sys, "platform", "linux")
        monkeypatch.setattr(
            "conflua.bootstrap.desktop.host.shell_actions.shutil.which",
            lambda name: "/usr/bin/code" if name == "code" else None,
        )

        # Default (both None) -> room main workspace
        assert service.open_in_editor("room-1") == {"status": "ok", "editor": "vscode"}
        assert popen.call_args.args == (["/usr/bin/code", str(room_dir.resolve())],)
        assert popen.call_args.kwargs["shell"] is False

        # root_id="main" takes precedence over channel_id
        popen.reset_mock()
        assert service.open_in_editor(
            "room-1", channel_id="ch-wt", root_id="main", relative_path="main.py", line=12, column=4
        ) == {"status": "ok", "editor": "vscode"}
        assert popen.call_args.args == (
            [
                "/usr/bin/code",
                str(room_dir.resolve()),
                "--goto",
                f"{(room_dir / 'main.py').resolve()}:12:4",
            ],
        )

        # root_id="channel:ch-wt" opens worktree root file with line only
        popen.reset_mock()
        assert service.open_in_editor(
            "room-1", root_id="channel:ch-wt", relative_path="wt.py", line=7
        ) == {"status": "ok", "editor": "vscode"}
        assert popen.call_args.args == (
            [
                "/usr/bin/code",
                str(wt_dir.resolve()),
                "--goto",
                f"{(wt_dir / 'wt.py').resolve()}:7",
            ],
        )

        # channel_id without root_id resolves worktree root
        popen.reset_mock()
        assert service.open_in_editor("room-1", channel_id="ch-wt") == {
            "status": "ok",
            "editor": "vscode",
        }
        assert popen.call_args.args == (["/usr/bin/code", str(wt_dir.resolve())],)

        # Cross-room channel_id or root_id rejected
        assert service.open_in_editor("room-1", channel_id="ch-other") == {
            "status": "not_found",
            "code": "channel_not_found",
        }
        assert service.open_in_editor("room-1", root_id="channel:ch-other") == {
            "status": "not_found",
            "code": "channel_not_found",
        }

        # Invalid root_id formats and positions rejected
        for bad_root in ("channel:", "extra:1", "unknown"):
            assert service.open_in_editor("room-1", root_id=bad_root) == {
                "status": "invalid_request",
                "code": "invalid_root",
            }
        assert service.open_in_editor("room-1", line=0) == {
            "status": "invalid_request",
            "code": "invalid_position",
        }
        assert service.open_in_editor("room-1", column=-1) == {
            "status": "invalid_request",
            "code": "invalid_position",
        }
        assert service.open_in_editor("room-1", line=True) == {
            "status": "invalid_request",
            "code": "invalid_position",
        }
    finally:
        db.close()


def test_open_in_editor_rejects_path_sandbox_violations_and_symlink_escape(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    room_dir = tmp_path / "dir & calc.exe"
    outside_dir = tmp_path / "outside"
    room_dir.mkdir()
    outside_dir.mkdir()
    (outside_dir / "secret.txt").write_text("secret", encoding="utf-8")
    (room_dir / "inside.py").write_text("ok = True\n", encoding="utf-8")

    # Create a real directory link (junction on Windows without requiring admin, symlink elsewhere)
    escape_link = room_dir / "link-out"
    link_created = False
    if sys.platform == "win32":
        completed = subprocess.run(
            ["cmd", "/c", "mklink", "/J", str(escape_link), str(outside_dir)],
            capture_output=True,
            check=False,
        )
        link_created = completed.returncode == 0
    else:
        escape_link.symlink_to(outside_dir, target_is_directory=True)
        link_created = True

    app, db = _create_app_with_room(tmp_path, room_dir=room_dir)
    try:
        service = DesktopWorkspaceActionService(app)
        popen = Mock()
        monkeypatch.setattr(subprocess, "Popen", popen)
        monkeypatch.setattr(
            "conflua.bootstrap.desktop.host.shell_actions.shutil.which",
            lambda name: "/usr/bin/code" if name in {"code", "code.cmd"} else None,
        )

        for bad_path in (
            "inside.py\x00.txt",
            "inside.py\n",
            "/etc/passwd",
            "\\Windows\\System32",
            "\\\\server\\share\\file",
            "C:\\Windows\\win.ini",
            "D:relative.txt",
            "../outside/secret.txt",
            "sub/../../outside/secret.txt",
            "sub\\..\\..\\outside\\secret.txt",
        ):
            assert service.open_in_editor("room-1", relative_path=bad_path) == {
                "status": "invalid_path",
                "code": "invalid_relative_path",
            }, bad_path

        if link_created:
            assert service.open_in_editor("room-1", relative_path="link-out/secret.txt") == {
                "status": "invalid_path",
                "code": "path_escape",
            }

        assert service.open_in_editor("room-1", relative_path="missing.py") == {
            "status": "missing_path",
            "code": "file_not_found",
        }
        popen.assert_not_called()

        # Valid file inside tricky directory with metacharacters executes with shell=False
        assert service.open_in_editor("room-1", relative_path="inside.py") == {
            "status": "ok",
            "editor": "vscode",
        }
        assert popen.call_args.kwargs["shell"] is False
        assert popen.call_args.kwargs["stdin"] is subprocess.DEVNULL
        assert popen.call_args.kwargs["stdout"] is subprocess.DEVNULL
        assert popen.call_args.kwargs["stderr"] is subprocess.DEVNULL
        assert popen.call_args.args == (
            [
                "/usr/bin/code",
                str(room_dir.resolve()),
                "--goto",
                str((room_dir / "inside.py").resolve()),
            ],
        )
    finally:
        db.close()


def test_open_in_editor_auto_detection_custom_command_and_unavailable(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    room_dir = tmp_path / "workspace"
    room_dir.mkdir()
    target_file = room_dir / "app.ts"
    target_file.write_text("export const x = 1;\n", encoding="utf-8")

    # Create fake custom editor binary (path contains spaces)
    custom_dir = tmp_path / "My Custom IDE"
    custom_dir.mkdir()
    custom_exe = custom_dir / "myide.exe"
    custom_exe.write_text("", encoding="utf-8")

    # Create fake Windows VS Code install path fallback
    fake_local = tmp_path / "localappdata"
    fake_code_exe = fake_local / "Programs" / "Microsoft VS Code" / "Code.exe"
    fake_code_exe.parent.mkdir(parents=True)
    fake_code_exe.write_text("", encoding="utf-8")

    app, db = _create_app_with_room(tmp_path, room_dir=room_dir)
    try:
        service = DesktopWorkspaceActionService(app)
        popen = Mock()
        monkeypatch.setattr(subprocess, "Popen", popen)
        monkeypatch.setattr(sys, "platform", "linux")

        # auto falls back from code -> cursor
        monkeypatch.setattr(
            "conflua.bootstrap.desktop.host.shell_actions.shutil.which",
            lambda name: "/usr/bin/cursor" if name == "cursor" else None,
        )
        assert service.open_in_editor("room-1", relative_path="app.ts", line=5) == {
            "status": "ok",
            "editor": "cursor",
        }
        assert popen.call_args.args == (
            ["/usr/bin/cursor", str(room_dir.resolve()), "--goto", f"{target_file.resolve()}:5"],
        )

        # No editor found -> explicit unsupported error with hint message
        monkeypatch.setattr(
            "conflua.bootstrap.desktop.host.shell_actions.shutil.which", lambda _name: None
        )
        missing = service.open_in_editor("room-1")
        assert missing["status"] == "unsupported"
        assert missing["code"] == "editor_unavailable"
        assert missing["editor"] == "auto"
        assert missing["message"]

        # Windows known install path fallback discovers Code.exe
        monkeypatch.setattr(sys, "platform", "win32")
        monkeypatch.setenv("LOCALAPPDATA", str(fake_local))
        monkeypatch.setenv("ProgramFiles", str(tmp_path / "empty-pf"))
        monkeypatch.setenv("ProgramFiles(x86)", str(tmp_path / "empty-pf86"))
        assert service.open_in_editor("room-1") == {"status": "ok", "editor": "vscode"}
        assert popen.call_args.args == ([str(fake_code_exe), str(room_dir.resolve())],)

        # Explicit custom editor with spaces in path (non-VS Code family -> no --goto)
        _attach_preferences(app, tmp_path, editor="custom", command=str(custom_exe))
        assert service.open_in_editor("room-1", relative_path="app.ts", line=5) == {
            "status": "ok",
            "editor": "custom",
        }
        assert popen.call_args.args == ([str(custom_exe), str(target_file.resolve())],)
        assert popen.call_args.kwargs["shell"] is False

        # Empty custom command -> editor_unavailable
        _attach_preferences(app, tmp_path, editor="custom", command="")
        empty_custom = service.open_in_editor("room-1")
        assert empty_custom["status"] == "unsupported"
        assert empty_custom["code"] == "editor_unavailable"
        assert empty_custom["editor"] == "custom"

        # Missing custom executable -> editor_unavailable
        _attach_preferences(app, tmp_path, editor="custom", command="nonexistent-ide-bin")
        missing_custom = service.open_in_editor("room-1")
        assert missing_custom["status"] == "unsupported"
        assert missing_custom["code"] == "editor_unavailable"
        assert "nonexistent-ide-bin" in missing_custom["message"]

        # Explicit windsurf when only cursor exists -> editor_unavailable
        _attach_preferences(app, tmp_path, editor="windsurf")
        monkeypatch.setattr(sys, "platform", "linux")
        monkeypatch.setattr(
            "conflua.bootstrap.desktop.host.shell_actions.shutil.which",
            lambda name: "/usr/bin/cursor" if name == "cursor" else None,
        )
        ws_missing = service.open_in_editor("room-1")
        assert ws_missing["status"] == "unsupported"
        assert ws_missing["code"] == "editor_unavailable"
        assert ws_missing["editor"] == "windsurf"
    finally:
        db.close()


def test_open_in_editor_supports_whitelisted_git_worktree_and_rejects_forged(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    room_dir = tmp_path / "room-main"
    linked_wt_dir = tmp_path / "room-linked-wt"
    other_wt_dir = tmp_path / "other-linked-wt"
    for directory in (room_dir, linked_wt_dir, other_wt_dir):
        directory.mkdir()
    (linked_wt_dir / "linked.py").write_text("x = 1\n", encoding="utf-8")

    app, db = _create_app_with_room(tmp_path, room_dir=room_dir)
    try:
        git_reader = Mock(spec=WorkspaceGitReader)
        git_reader.list_worktrees.side_effect = lambda path: (
            [
                GitWorktreeInfo(path=str(room_dir), branch="develop"),
                GitWorktreeInfo(path=str(linked_wt_dir), branch="feat/linked"),
            ]
            if Path(path).resolve() == room_dir.resolve()
            else []
        )
        service = DesktopWorkspaceActionService(app, git_reader=git_reader)
        popen = Mock()
        monkeypatch.setattr(subprocess, "Popen", popen)
        monkeypatch.setattr(sys, "platform", "linux")
        monkeypatch.setattr(
            "conflua.bootstrap.desktop.host.shell_actions.shutil.which",
            lambda name: "/usr/bin/code" if name == "code" else None,
        )

        linked_root_id = make_git_worktree_root_id(str(linked_wt_dir))
        assert service.open_in_editor(
            "room-1",
            root_id=linked_root_id,
            relative_path="linked.py",
            line=3,
        ) == {"status": "ok", "editor": "vscode"}
        assert popen.call_args.args == (
            [
                "/usr/bin/code",
                str(linked_wt_dir.resolve()),
                "--goto",
                f"{(linked_wt_dir / 'linked.py').resolve()}:3",
            ],
        )
        assert popen.call_args.kwargs["cwd"] == str(linked_wt_dir.resolve())
        assert popen.call_args.kwargs["shell"] is False

        # Forged hash not belonging to room-1's git worktrees is rejected
        popen.reset_mock()
        assert service.open_in_editor("room-1", root_id="worktree:deadbeef0000") == {
            "status": "not_found",
            "code": "workspace_root_not_found",
        }
        # Worktree from another repository / not in room-1's whitelist is rejected
        other_root_id = make_git_worktree_root_id(str(other_wt_dir))
        assert service.open_in_editor("room-1", root_id=other_root_id) == {
            "status": "not_found",
            "code": "workspace_root_not_found",
        }
        # Malformed worktree root_id formats are rejected
        for bad_worktree_id in (
            "worktree:",
            "worktree:short",
            "worktree:DEADBEEF0000",
            "worktree:../outside",
        ):
            assert service.open_in_editor("room-1", root_id=bad_worktree_id) == {
                "status": "invalid_request",
                "code": "invalid_root",
            }
        # Path traversal inside valid worktree root is still blocked
        assert service.open_in_editor(
            "room-1",
            root_id=linked_root_id,
            relative_path="../room-main/secret.py",
        ) == {
            "status": "invalid_path",
            "code": "invalid_relative_path",
        }
        popen.assert_not_called()
    finally:
        db.close()


def test_open_in_terminal_and_editor_strip_host_orca_environment(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    room_dir = tmp_path / "workspace"
    room_dir.mkdir()
    app, db = _create_app_with_room(tmp_path, room_dir=room_dir)
    monkeypatch.setenv("ORCA_PANE_KEY", "pane-leak")
    monkeypatch.setenv("ORCA_AGENT_HOOK_ENDPOINT", "http://127.0.0.1:9999")
    monkeypatch.setenv("TERM_PROGRAM", "Orca")
    monkeypatch.setenv("TERM_PROGRAM_VERSION", "1.0.0")
    monkeypatch.setenv("CONFLUA_SHELL_ACTION_KEEP", "kept")
    try:
        service = DesktopWorkspaceActionService(app)
        popen = Mock()
        monkeypatch.setattr(subprocess, "Popen", popen)

        def assert_sanitized_env() -> None:
            env = popen.call_args.kwargs["env"]
            assert isinstance(env, dict)
            assert not any(key.upper().startswith("ORCA_") for key in env)
            assert not any(key.upper() in {"TERM_PROGRAM", "TERM_PROGRAM_VERSION"} for key in env)
            assert env["CONFLUA_SHELL_ACTION_KEEP"] == "kept"
            assert any(key.upper() == "PATH" for key in env)

        # Windows terminal
        monkeypatch.setattr(sys, "platform", "win32")
        monkeypatch.setattr(
            "conflua.bootstrap.desktop.host.shell_actions.shutil.which",
            lambda name: "C:\\Windows\\wt.exe" if name == "wt.exe" else None,
        )
        assert service.open_in_terminal("room-1") == {"status": "ok"}
        assert_sanitized_env()

        # macOS terminal
        popen.reset_mock()
        monkeypatch.setattr(sys, "platform", "darwin")
        assert service.open_in_terminal("room-1") == {"status": "ok"}
        assert_sanitized_env()

        # Linux terminal
        popen.reset_mock()
        monkeypatch.setattr(sys, "platform", "linux")
        monkeypatch.setattr(
            "conflua.bootstrap.desktop.host.shell_actions.shutil.which",
            lambda name: "/usr/bin/xterm" if name == "xterm" else None,
        )
        assert service.open_in_terminal("room-1") == {"status": "ok"}
        assert_sanitized_env()

        # External editor
        popen.reset_mock()
        monkeypatch.setattr(
            "conflua.bootstrap.desktop.host.shell_actions.shutil.which",
            lambda name: "/usr/bin/code" if name == "code" else None,
        )
        assert service.open_in_editor("room-1") == {"status": "ok", "editor": "vscode"}
        assert_sanitized_env()
    finally:
        db.close()
