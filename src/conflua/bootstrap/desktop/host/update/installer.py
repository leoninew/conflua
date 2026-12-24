from __future__ import annotations

import os
import subprocess
import sys
import threading
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path

from conflua.bootstrap.desktop.host.update.release import DesktopPlatformTarget

_PYINSTALLER_ENV_KEYS = frozenset(
    {
        "_MEIPASS2",
        "_PYI_APPLICATION_HOME_DIR",
        "_PYI_ARCHIVE_FILE",
        "_PYI_CHILD_PROCESS",
        "_PYI_PARENT_PROCESS_LEVEL",
        "_PYI_SPLASH_IPC",
        "PYINSTALLER_RESET_ENVIRONMENT",
        "PYTHONHOME",
        "PYTHONPATH",
        "TCL_LIBRARY",
        "TK_LIBRARY",
    }
)


@dataclass(frozen=True)
class InstallCapability:
    can_apply_in_place: bool
    install_root: Path | None
    reason: str | None = None


def _is_directory_writable(directory: Path) -> bool:
    try:
        if not directory.is_dir():
            return False
        probe = directory / f".conflua-write-probe-{os.getpid()}-{threading.get_ident()}"
        probe.write_bytes(b"")
        probe.unlink(missing_ok=True)
        return True
    except OSError:
        return False


def detect_install_capability(
    *,
    frozen: bool | None = None,
    executable: Path | None = None,
    platform_name: str | None = None,
) -> InstallCapability:
    is_frozen = getattr(sys, "frozen", False) if frozen is None else frozen
    if not is_frozen:
        return InstallCapability(False, None, "not_frozen")

    plat = (platform_name or sys.platform).lower()
    exe_path = (executable or Path(sys.executable)).resolve()

    if plat == "darwin":
        app_bundle: Path | None = None
        for parent in (exe_path, *exe_path.parents):
            if parent.suffix == ".app":
                app_bundle = parent
                break
        if app_bundle is None:
            return InstallCapability(False, None, "unexpected_layout")
        if "/AppTranslocation/" in app_bundle.as_posix():
            return InstallCapability(False, app_bundle, "macos_app_translocation")
        if not _is_directory_writable(app_bundle.parent):
            return InstallCapability(False, app_bundle, "install_dir_not_writable")
        return InstallCapability(True, app_bundle)

    return InstallCapability(False, None, "unsupported_platform")


def _sh_quote(value: str) -> str:
    return "'" + value.replace("'", "'\"'\"'") + "'"


def _sanitized_updater_env(base_env: Mapping[str, str] | None = None) -> dict[str, str]:
    source = os.environ if base_env is None else base_env
    return {key: value for key, value in source.items() if key not in _PYINSTALLER_ENV_KEYS}


def _normalize_wait_pids(old_pid: int, extra_wait_pids: Sequence[int]) -> list[int]:
    return list(
        dict.fromkeys(
            pid
            for pid in (old_pid, *extra_wait_pids)
            if isinstance(pid, int) and not isinstance(pid, bool) and pid > 0
        )
    )


def build_macos_updater_script(
    *,
    old_pid: int,
    install_app: Path,
    staged_app: Path,
    updates_dir: Path,
    log_file: Path,
    stage_parent_dir: Path | None = None,
    extra_wait_pids: Sequence[int] = (),
) -> str:
    wait_pids = _normalize_wait_pids(old_pid, extra_wait_pids)
    wait_pids_expr = " ".join(str(pid) for pid in wait_pids)
    stage_parent_str = _sh_quote(str(stage_parent_dir.resolve())) if stage_parent_dir else "''"
    return "\n".join(
        [
            "#!/bin/sh",
            "set -eu",
            f"OLD_PID={old_pid}",
            f'WAIT_PIDS="{wait_pids_expr}"',
            f"INSTALL_APP={_sh_quote(str(install_app.resolve()))}",
            f"STAGED_APP={_sh_quote(str(staged_app.resolve()))}",
            f"UPDATES_DIR={_sh_quote(str(updates_dir.resolve()))}",
            f"STAGE_PARENT_DIR={stage_parent_str}",
            f"LOG_FILE={_sh_quote(str(log_file.resolve()))}",
            'BACKUP_APP="${INSTALL_APP}.bak-$(date +%Y%m%d%H%M%S)"',
            'mkdir -p "$(dirname "$LOG_FILE")"',
            'log() { printf "[%s] %s\\n" "$(date "+%Y-%m-%d %H:%M:%S")" "$1" >> "$LOG_FILE"; }',
            'log "Updater started for PIDs=$WAIT_PIDS app=$INSTALL_APP"',
            "i=0",
            'while [ "$i" -lt 240 ]; do',
            "  alive=0",
            "  for pid in $WAIT_PIDS; do",
            '    if kill -0 "$pid" 2>/dev/null; then alive=1; fi',
            "  done",
            '  if [ "$alive" -eq 0 ]; then break; fi',
            "  sleep 0.25",
            "  i=$((i + 1))",
            "done",
            'if ! mv "$INSTALL_APP" "$BACKUP_APP"; then',
            '  log "Failed to backup existing app; relaunching current app"',
            '  /usr/bin/open -n "$INSTALL_APP" || true',
            "  exit 1",
            "fi",
            'if ! mv "$STAGED_APP" "$INSTALL_APP"; then',
            '  log "Failed to place new app; rolling back"',
            '  mv "$BACKUP_APP" "$INSTALL_APP" || true',
            '  /usr/bin/open -n "$INSTALL_APP" || true',
            "  exit 1",
            "fi",
            '/usr/bin/xattr -dr com.apple.quarantine "$INSTALL_APP" 2>/dev/null || true',
            'log "Launching updated app: $INSTALL_APP"',
            '/usr/bin/open -n "$INSTALL_APP" || true',
            "sleep 2",
            'rm -rf "$BACKUP_APP" "$UPDATES_DIR" 2>/dev/null || true',
            'if [ -n "$STAGE_PARENT_DIR" ]; then',
            '  rm -rf "$STAGE_PARENT_DIR" 2>/dev/null || true',
            "fi",
            'log "Updater finished successfully"',
            "",
        ]
    )


def launch_external_updater(
    *,
    updates_root: Path,
    log_file: Path,
    version: str,
    target: DesktopPlatformTarget,
    install_root: Path,
    staged_root: Path,
    version_dir: Path,
    stage_parent_dir: Path | None = None,
    extra_wait_pids: Sequence[int] = (),
) -> None:
    del target
    updates_root.mkdir(parents=True, exist_ok=True)
    old_pid = os.getpid()
    updater_env = _sanitized_updater_env()

    script_path = updates_root / f"apply-update-{version}.sh"
    script_text = build_macos_updater_script(
        old_pid=old_pid,
        install_app=install_root,
        staged_app=staged_root,
        updates_dir=version_dir,
        log_file=log_file,
        stage_parent_dir=stage_parent_dir,
        extra_wait_pids=extra_wait_pids,
    )
    script_path.write_text(script_text, encoding="utf-8")
    os.chmod(script_path, 0o700)
    subprocess.Popen(
        ["/bin/sh", str(script_path)],
        cwd=str(updates_root),
        env=updater_env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
        close_fds=True,
    )


def _open_file_location(path: Path) -> None:
    target = path.resolve()
    if sys.platform == "win32":
        if target.is_file():
            subprocess.Popen(
                ["explorer.exe", f"/select,{target}"],
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
        else:
            os.startfile(str(target))
        return
    if sys.platform == "darwin":
        args = (
            ["/usr/bin/open", "-R", str(target)]
            if target.is_file()
            else ["/usr/bin/open", str(target)]
        )
        subprocess.Popen(args)
        return
    folder = target.parent if target.is_file() else target
    subprocess.Popen(["xdg-open", str(folder)])
