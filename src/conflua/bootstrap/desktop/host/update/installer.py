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


def _has_nsis_uninstaller(directory: Path) -> bool:
    return (directory / "uninstall.exe").is_file() or (directory / "Uninstall.exe").is_file()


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

    if plat == "win32":
        install_root = exe_path.parent
        if _has_nsis_uninstaller(install_root) or _has_nsis_uninstaller(install_root.parent):
            return InstallCapability(False, install_root, "nsis_managed")
        if (
            not (install_root / "conflua.exe").is_file()
            or not (install_root / "_internal").is_dir()
        ):
            return InstallCapability(False, install_root, "unexpected_layout")
        if not _is_directory_writable(install_root) or not _is_directory_writable(
            install_root.parent
        ):
            return InstallCapability(False, install_root, "install_dir_not_writable")
        return InstallCapability(True, install_root)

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


def _ps_quote(value: str) -> str:
    return "'" + value.replace("'", "''") + "'"


def _sh_quote(value: str) -> str:
    return "'" + value.replace("'", "'\"'\"'") + "'"


def _sanitized_updater_env(base_env: Mapping[str, str] | None = None) -> dict[str, str]:
    source = os.environ if base_env is None else base_env
    return {key: value for key, value in source.items() if key not in _PYINSTALLER_ENV_KEYS}


def _resolve_windows_powershell() -> str:
    system_root = os.environ.get("SYSTEMROOT")
    if system_root:
        candidate = Path(system_root) / "System32" / "WindowsPowerShell" / "v1.0" / "powershell.exe"
        if candidate.is_file():
            return str(candidate)
    return "powershell.exe"


def _windows_updater_creation_flags() -> int:
    return int(
        getattr(subprocess, "CREATE_NO_WINDOW", 0)
        | getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    )


def _normalize_wait_pids(old_pid: int, extra_wait_pids: Sequence[int]) -> list[int]:
    return list(
        dict.fromkeys(
            pid
            for pid in (old_pid, *extra_wait_pids)
            if isinstance(pid, int) and not isinstance(pid, bool) and pid > 0
        )
    )


def build_windows_updater_script(
    *,
    old_pid: int,
    install_dir: Path,
    staged_dir: Path,
    updates_dir: Path,
    log_file: Path,
    stage_parent_dir: Path | None = None,
    extra_wait_pids: Sequence[int] = (),
) -> str:
    wait_pids = _normalize_wait_pids(old_pid, extra_wait_pids)
    wait_pids_expr = ", ".join(str(pid) for pid in wait_pids)
    install_str = _ps_quote(str(install_dir.resolve()))
    staged_str = _ps_quote(str(staged_dir.resolve()))
    updates_str = _ps_quote(str(updates_dir.resolve()))
    stage_parent_str = _ps_quote(str(stage_parent_dir.resolve())) if stage_parent_dir else "''"
    log_str = _ps_quote(str(log_file.resolve()))
    return "\n".join(
        [
            "$ErrorActionPreference = 'Stop'",
            f"$OldPid = {old_pid}",
            f"$WaitPids = @({wait_pids_expr})",
            f"$InstallDir = {install_str}",
            f"$StagedDir = {staged_str}",
            f"$UpdatesDir = {updates_str}",
            f"$StageParentDir = {stage_parent_str}",
            f"$LogFile = {log_str}",
            "$BackupDir = \"$InstallDir.bak-$(Get-Date -Format 'yyyyMMddHHmmss')\"",
            "$TempStageDir = $null",
            "function Write-Log([string]$Message) {",
            "  try {",
            "    $dir = Split-Path -Parent $LogFile",
            "    if ($dir -and !(Test-Path -LiteralPath $dir)) {",
            "      New-Item -ItemType Directory -Path $dir -Force | Out-Null",
            "    }",
            "    $ts = Get-Date -Format 'yyyy-MM-dd HH:mm:ss'",
            '    Add-Content -LiteralPath $LogFile -Value "[$ts] $Message" -Encoding UTF8',
            "  } catch {}",
            "}",
            "function Start-ConfluaExe([string]$ExePath, [string]$WorkDir) {",
            "  if (Test-Path -LiteralPath $ExePath) {",
            "    Start-Process -FilePath $ExePath -WorkingDirectory $WorkDir",
            "  }",
            "}",
            "function Remove-SafeTree([string]$TargetPath) {",
            "  if ($TargetPath -and (Test-Path -LiteralPath $TargetPath)) {",
            "    try {",
            "      Remove-Item -LiteralPath $TargetPath -Recurse -Force -EA SilentlyContinue",
            "    } catch {}",
            "  }",
            "}",
            "function Restore-Backup([string]$FromDir, [string]$ToDir) {",
            "  try {",
            "    [System.IO.Directory]::Move($FromDir, $ToDir)",
            "  } catch {",
            '    Write-Log "Failed to restore backup: $($_.Exception.Message)"',
            "  }",
            "}",
            "try {",
            "  $pidList = $WaitPids -join ','",
            '  Write-Log "Updater started for PIDs=$pidList install=$InstallDir staged=$StagedDir"',
            "  $deadline = (Get-Date).AddSeconds(60)",
            "  while ((Get-Date) -lt $deadline) {",
            "    $alive = @($WaitPids | Where-Object {",
            "      Get-Process -Id $_ -ErrorAction SilentlyContinue",
            "    })",
            "    if ($alive.Count -eq 0) { break }",
            "    Start-Sleep -Milliseconds 250",
            "  }",
            "  foreach ($waitPid in $WaitPids) {",
            "    if (Get-Process -Id $waitPid -ErrorAction SilentlyContinue) {",
            '      Write-Log "Timed out waiting for PID=$waitPid to exit"',
            "    }",
            "  }",
            "  $cliPath = Join-Path $InstallDir 'conflua-cli.exe'",
            "  try {",
            "    Get-CimInstance Win32_Process -Filter \"Name='conflua-cli.exe'\" | Where-Object {",
            "      $procPath = $_.ExecutablePath",
            "      $procPath -and $procPath.Equals(",
            "        $cliPath, [System.StringComparison]::OrdinalIgnoreCase)",
            "    } | ForEach-Object {",
            '      Write-Log "Stopping lingering helper $($_.Name) PID=$($_.ProcessId)"',
            "      Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue",
            "    }",
            "  } catch {}",
            "  if (-not (Test-Path -LiteralPath $StagedDir)) {",
            '    Write-Log "Staged update directory missing: $StagedDir; relaunching current"',
            "    Start-ConfluaExe (Join-Path $InstallDir 'conflua.exe') $InstallDir",
            "    exit 1",
            "  }",
            "  $preparedDir = $StagedDir",
            "  $installRoot = [System.IO.Path]::GetPathRoot($InstallDir)",
            "  $stagedRoot = [System.IO.Path]::GetPathRoot($StagedDir)",
            "  if ($installRoot -and $stagedRoot -and (-not $installRoot.Equals(",
            "    $stagedRoot, [System.StringComparison]::OrdinalIgnoreCase))) {",
            "    $TempStageDir = \"$InstallDir.new-$(Get-Date -Format 'yyyyMMddHHmmss')\"",
            '    Write-Log "Copying staged package across volumes to $TempStageDir"',
            "    Copy-Item -LiteralPath $StagedDir -Destination $TempStageDir -Recurse -Force",
            "    $preparedDir = $TempStageDir",
            "  }",
            "  $movedBackup = $false",
            "  $lastMoveError = ''",
            "  for ($i = 0; $i -lt 25; $i++) {",
            "    try {",
            "      [System.IO.Directory]::Move($InstallDir, $BackupDir)",
            "      $movedBackup = $true",
            "      break",
            "    } catch {",
            "      $lastMoveError = $_.Exception.Message",
            "      Start-Sleep -Milliseconds 400",
            "    }",
            "  }",
            "  if (-not $movedBackup) {",
            '    Write-Log "Failed to move install dir ($lastMoveError); relaunching current"',
            "    Remove-SafeTree $TempStageDir",
            "    Remove-SafeTree $StageParentDir",
            "    Start-ConfluaExe (Join-Path $InstallDir 'conflua.exe') $InstallDir",
            "    exit 1",
            "  }",
            "  try {",
            "    [System.IO.Directory]::Move($preparedDir, $InstallDir)",
            "  } catch {",
            '    Write-Log "Failed to place new version: $($_.Exception.Message); rolling back"',
            "    Remove-SafeTree $TempStageDir",
            "    Remove-SafeTree $StageParentDir",
            "    Restore-Backup $BackupDir $InstallDir",
            "    Start-ConfluaExe (Join-Path $InstallDir 'conflua.exe') $InstallDir",
            "    exit 1",
            "  }",
            "  $newExe = Join-Path $InstallDir 'conflua.exe'",
            '  Write-Log "Launching updated Conflua: $newExe"',
            "  Start-ConfluaExe $newExe $InstallDir",
            "  Start-Sleep -Seconds 2",
            "  Remove-SafeTree $BackupDir",
            "  Remove-SafeTree $StageParentDir",
            "  Remove-SafeTree $UpdatesDir",
            '  Write-Log "Updater finished successfully"',
            "} catch {",
            '  Write-Log "Unexpected updater failure: $($_.Exception.Message)"',
            "  Remove-SafeTree $TempStageDir",
            "  $hasInstall = Test-Path -LiteralPath $InstallDir",
            "  $hasBackup = Test-Path -LiteralPath $BackupDir",
            "  if ((-not $hasInstall) -and $hasBackup) {",
            "    Restore-Backup $BackupDir $InstallDir",
            "  }",
            "  Start-ConfluaExe (Join-Path $InstallDir 'conflua.exe') $InstallDir",
            "  exit 1",
            "}",
            "",
        ]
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
    updates_root.mkdir(parents=True, exist_ok=True)
    old_pid = os.getpid()
    updater_env = _sanitized_updater_env()

    if target.system == "windows":
        script_path = updates_root / f"apply-update-{version}.ps1"
        script_text = build_windows_updater_script(
            old_pid=old_pid,
            install_dir=install_root,
            staged_dir=staged_root,
            updates_dir=version_dir,
            log_file=log_file,
            stage_parent_dir=stage_parent_dir,
            extra_wait_pids=extra_wait_pids,
        )
        script_path.write_text(script_text, encoding="utf-8-sig")
        subprocess.Popen(
            [
                _resolve_windows_powershell(),
                "-NoLogo",
                "-NonInteractive",
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
                str(script_path),
            ],
            cwd=str(updates_root),
            env=updater_env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            creationflags=_windows_updater_creation_flags(),
            close_fds=True,
        )
        return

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
