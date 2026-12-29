from __future__ import annotations

import json
import os
import subprocess
import sys
import threading
from collections.abc import Mapping, Sequence
from contextlib import suppress
from dataclasses import dataclass
from pathlib import Path

from conflua.bootstrap.desktop.host.update.release import (
    DesktopPlatformTarget,
    is_newer_version,
)
from conflua.infrastructure.runtimes.network import sanitize_host_terminal_env

LAST_UPDATE_ERROR_FILENAME = "last-update-error.json"
_PERSISTED_APPLY_ERROR_CODES = frozenset({"install_dir_locked", "install_failed"})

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


@dataclass(frozen=True)
class PersistedApplyError:
    version: str
    error_code: str
    message: str
    install_dir: str | None = None
    log_path: str | None = None
    failed_at: int | None = None


def clear_last_update_error(updates_root: Path) -> bool:
    marker = updates_root / LAST_UPDATE_ERROR_FILENAME
    existed = marker.is_file()
    with suppress(OSError):
        marker.unlink(missing_ok=True)
    return existed


def read_last_update_error(
    updates_root: Path,
    *,
    current_version: str,
) -> PersistedApplyError | None:
    marker = updates_root / LAST_UPDATE_ERROR_FILENAME
    if not marker.is_file():
        return None
    try:
        payload = json.loads(marker.read_text(encoding="utf-8-sig"))
    except (OSError, ValueError):
        clear_last_update_error(updates_root)
        return None
    if not isinstance(payload, dict):
        clear_last_update_error(updates_root)
        return None
    raw_version = payload.get("version")
    raw_code = payload.get("errorCode")
    raw_message = payload.get("message")
    if (
        not isinstance(raw_version, str)
        or not raw_version.strip()
        or not isinstance(raw_code, str)
        or raw_code.strip() not in _PERSISTED_APPLY_ERROR_CODES
        or not isinstance(raw_message, str)
    ):
        clear_last_update_error(updates_root)
        return None
    version = raw_version.strip()
    if not is_newer_version(version, current_version):
        clear_last_update_error(updates_root)
        return None
    raw_install_dir = payload.get("installDir")
    raw_log_path = payload.get("logPath")
    raw_failed_at = payload.get("failedAt")
    failed_at = (
        raw_failed_at
        if isinstance(raw_failed_at, int) and not isinstance(raw_failed_at, bool)
        else None
    )
    return PersistedApplyError(
        version=version,
        error_code=raw_code.strip(),
        message=raw_message.strip() or "Failed to apply desktop update.",
        install_dir=raw_install_dir.strip() if isinstance(raw_install_dir, str) else None,
        log_path=raw_log_path.strip() if isinstance(raw_log_path, str) else None,
        failed_at=failed_at,
    )


def _is_path_within(candidate: Path, root: Path) -> bool:
    cand_norm = os.path.normcase(str(candidate.resolve()))
    root_norm = os.path.normcase(str(root.resolve()))
    try:
        return os.path.commonpath([cand_norm, root_norm]) == root_norm
    except ValueError:
        return False


def _resolve_launch_work_dir(
    install_dir: Path,
    preferred: Path | None,
    fallback: Path,
) -> Path:
    for candidate in (preferred, fallback, install_dir.parent):
        if candidate is not None and not _is_path_within(candidate, install_dir):
            return candidate.resolve()
    return install_dir.parent.resolve()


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
    return {
        key: value
        for key, value in sanitize_host_terminal_env(base_env).items()
        if key not in _PYINSTALLER_ENV_KEYS
    }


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
    version: str = "",
    stage_parent_dir: Path | None = None,
    launch_work_dir: Path | None = None,
    error_file: Path | None = None,
    extra_wait_pids: Sequence[int] = (),
) -> str:
    wait_pids = _normalize_wait_pids(old_pid, extra_wait_pids)
    wait_pids_expr = ", ".join(str(pid) for pid in wait_pids)
    resolved_install = install_dir.resolve()
    resolved_updates = updates_dir.resolve()
    resolved_launch = _resolve_launch_work_dir(
        resolved_install,
        launch_work_dir,
        resolved_updates.parent,
    )
    resolved_error = (
        error_file.resolve()
        if error_file is not None
        else (resolved_updates.parent / LAST_UPDATE_ERROR_FILENAME).resolve()
    )
    install_str = _ps_quote(str(resolved_install))
    staged_str = _ps_quote(str(staged_dir.resolve()))
    updates_str = _ps_quote(str(resolved_updates))
    stage_parent_str = _ps_quote(str(stage_parent_dir.resolve())) if stage_parent_dir else "''"
    launch_work_str = _ps_quote(str(resolved_launch))
    error_file_str = _ps_quote(str(resolved_error))
    version_str = _ps_quote(version.strip())
    log_str = _ps_quote(str(log_file.resolve()))
    return "\n".join(
        [
            "$ErrorActionPreference = 'Stop'",
            f"$OldPid = {old_pid}",
            f"$WaitPids = @({wait_pids_expr})",
            f"$TargetVersion = {version_str}",
            f"$InstallDir = {install_str}",
            f"$StagedDir = {staged_str}",
            f"$UpdatesDir = {updates_str}",
            f"$StageParentDir = {stage_parent_str}",
            f"$LaunchWorkDir = {launch_work_str}",
            f"$ErrorFile = {error_file_str}",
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
            "function Write-UpdateError([string]$Code, [string]$Message) {",
            "  try {",
            "    if (-not $ErrorFile) { return }",
            "    $dir = Split-Path -Parent $ErrorFile",
            "    if ($dir -and !(Test-Path -LiteralPath $dir)) {",
            "      New-Item -ItemType Directory -Path $dir -Force | Out-Null",
            "    }",
            "    $payload = @{",
            "      version = $TargetVersion",
            "      errorCode = $Code",
            "      message = $Message",
            "      installDir = $InstallDir",
            "      logPath = $LogFile",
            "      failedAt = [int64][DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()",
            "    } | ConvertTo-Json -Compress",
            "    $utf8 = [System.Text.UTF8Encoding]::new($false)",
            "    [System.IO.File]::WriteAllText($ErrorFile, $payload, $utf8)",
            "  } catch {}",
            "}",
            "function Clear-UpdateError {",
            "  try {",
            "    if ($ErrorFile -and (Test-Path -LiteralPath $ErrorFile)) {",
            "      Remove-Item -LiteralPath $ErrorFile -Force -EA SilentlyContinue",
            "    }",
            "  } catch {}",
            "}",
            "function Start-ConfluaExe([string]$ExePath, [string]$WorkDir) {",
            "  if (Test-Path -LiteralPath $ExePath) {",
            "    $effectiveWorkDir = $WorkDir",
            "    if (-not $effectiveWorkDir -or -not (Test-Path -LiteralPath $effectiveWorkDir)) {",
            "      $effectiveWorkDir = Split-Path -Parent $ExePath",
            "    }",
            "    Start-Process -FilePath $ExePath -WorkingDirectory $effectiveWorkDir",
            "  }",
            "}",
            "function Remove-SafeTree([string]$TargetPath) {",
            "  if ($TargetPath -and (Test-Path -LiteralPath $TargetPath)) {",
            "    try {",
            "      Remove-Item -LiteralPath $TargetPath -Recurse -Force -EA SilentlyContinue",
            "    } catch {}",
            "  }",
            "}",
            "function Move-DirectoryWithRetry(",
            "  [string]$FromDir,",
            "  [string]$ToDir,",
            "  [int]$Attempts = 25,",
            "  [int]$DelayMs = 400",
            ") {",
            "  $lastErr = ''",
            "  for ($i = 0; $i -lt $Attempts; $i++) {",
            "    try {",
            "      [System.IO.Directory]::Move($FromDir, $ToDir)",
            "      return ''",
            "    } catch {",
            "      $lastErr = $_.Exception.Message",
            "      if ($i + 1 -lt $Attempts) {",
            "        Start-Sleep -Milliseconds $DelayMs",
            "      }",
            "    }",
            "  }",
            "  if (-not $lastErr) { return 'Directory move failed' }",
            "  return $lastErr",
            "}",
            "function Restore-Backup([string]$FromDir, [string]$ToDir) {",
            "  $restoreErr = Move-DirectoryWithRetry $FromDir $ToDir 25 400",
            "  if ($restoreErr) {",
            '    Write-Log "Failed to restore backup: $restoreErr"',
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
            '    $missingMsg = "Staged update directory missing: $StagedDir"',
            "    Write-UpdateError 'install_failed' $missingMsg",
            "    Start-ConfluaExe (Join-Path $InstallDir 'conflua.exe') $LaunchWorkDir",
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
            "  $lastMoveError = Move-DirectoryWithRetry $InstallDir $BackupDir 25 400",
            "  if ($lastMoveError) {",
            "    try {",
            "      $prefix = $InstallDir.TrimEnd('\\') + '\\'",
            "      $lockers = @(Get-CimInstance Win32_Process | Where-Object {",
            "        $ep = $_.ExecutablePath",
            "        $ep -and $ep.StartsWith(",
            "          $prefix, [System.StringComparison]::OrdinalIgnoreCase)",
            '      } | ForEach-Object { "$($_.Name)(PID=$($_.ProcessId))" })',
            "      if ($lockers.Count -gt 0) {",
            "        Write-Log \"Processes running from install dir: $($lockers -join ', ')\"",
            "      }",
            "    } catch {}",
            '    Write-Log "Failed to move install dir ($lastMoveError); relaunching current"',
            "    Write-UpdateError 'install_dir_locked' $lastMoveError",
            "    Remove-SafeTree $TempStageDir",
            "    Remove-SafeTree $StageParentDir",
            "    Start-ConfluaExe (Join-Path $InstallDir 'conflua.exe') $LaunchWorkDir",
            "    exit 1",
            "  }",
            "  $placeErr = Move-DirectoryWithRetry $preparedDir $InstallDir 30 500",
            "  if ($placeErr) {",
            '    Write-Log "Failed to place new version: $placeErr; rolling back"',
            "    Write-UpdateError 'install_failed' $placeErr",
            "    Remove-SafeTree $TempStageDir",
            "    Remove-SafeTree $StageParentDir",
            "    Restore-Backup $BackupDir $InstallDir",
            "    Start-ConfluaExe (Join-Path $InstallDir 'conflua.exe') $LaunchWorkDir",
            "    exit 1",
            "  }",
            "  Clear-UpdateError",
            "  $newExe = Join-Path $InstallDir 'conflua.exe'",
            '  Write-Log "Launching updated Conflua: $newExe"',
            "  Start-ConfluaExe $newExe $LaunchWorkDir",
            "  Start-Sleep -Seconds 2",
            "  Remove-SafeTree $BackupDir",
            "  Remove-SafeTree $StageParentDir",
            "  Remove-SafeTree $UpdatesDir",
            '  Write-Log "Updater finished successfully"',
            "} catch {",
            "  $unexpectedErr = $_.Exception.Message",
            '  Write-Log "Unexpected updater failure: $unexpectedErr"',
            "  Write-UpdateError 'install_failed' $unexpectedErr",
            "  Remove-SafeTree $TempStageDir",
            "  $hasInstall = Test-Path -LiteralPath $InstallDir",
            "  $hasBackup = Test-Path -LiteralPath $BackupDir",
            "  if ((-not $hasInstall) -and $hasBackup) {",
            "    Restore-Backup $BackupDir $InstallDir",
            "  }",
            "  Start-ConfluaExe (Join-Path $InstallDir 'conflua.exe') $LaunchWorkDir",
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
    version: str = "",
    stage_parent_dir: Path | None = None,
    error_file: Path | None = None,
    extra_wait_pids: Sequence[int] = (),
) -> str:
    wait_pids = _normalize_wait_pids(old_pid, extra_wait_pids)
    wait_pids_expr = " ".join(str(pid) for pid in wait_pids)
    resolved_updates = updates_dir.resolve()
    resolved_error = (
        error_file.resolve()
        if error_file is not None
        else (resolved_updates.parent / LAST_UPDATE_ERROR_FILENAME).resolve()
    )
    stage_parent_str = _sh_quote(str(stage_parent_dir.resolve())) if stage_parent_dir else "''"
    return "\n".join(
        [
            "#!/bin/sh",
            "set -eu",
            f"OLD_PID={old_pid}",
            f'WAIT_PIDS="{wait_pids_expr}"',
            f"TARGET_VERSION={_sh_quote(version.strip())}",
            f"INSTALL_APP={_sh_quote(str(install_app.resolve()))}",
            f"STAGED_APP={_sh_quote(str(staged_app.resolve()))}",
            f"UPDATES_DIR={_sh_quote(str(resolved_updates))}",
            f"STAGE_PARENT_DIR={stage_parent_str}",
            f"ERROR_FILE={_sh_quote(str(resolved_error))}",
            f"LOG_FILE={_sh_quote(str(log_file.resolve()))}",
            'BACKUP_APP="${INSTALL_APP}.bak-$(date +%Y%m%d%H%M%S)"',
            'mkdir -p "$(dirname "$LOG_FILE")"',
            'log() { printf "[%s] %s\\n" "$(date "+%Y-%m-%d %H:%M:%S")" "$1" >> "$LOG_FILE"; }',
            'json_escape() { printf "%s" "$1" | sed \'s/\\\\/\\\\\\\\/g; s/"/\\\\"/g\'; }',
            "write_error() {",
            '  mkdir -p "$(dirname "$ERROR_FILE")" 2>/dev/null || true',
            '  ts_ms="$(($(date +%s) * 1000))"',
            '  fmt=\'{"version":"%s","errorCode":"%s","message":"%s",\'',
            '  fmt="${fmt}"\'"installDir":"%s","logPath":"%s","failedAt":%s}\\n\'',
            '  printf "$fmt" \\',
            '    "$(json_escape "$TARGET_VERSION")" "$(json_escape "$1")" "$(json_escape "$2")" \\',
            '    "$(json_escape "$INSTALL_APP")" "$(json_escape "$LOG_FILE")" "$ts_ms" \\',
            '    > "$ERROR_FILE" 2>/dev/null || true',
            "}",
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
            '  write_error "install_dir_locked" "Failed to move existing application bundle"',
            '  /usr/bin/open -n "$INSTALL_APP" || true',
            "  exit 1",
            "fi",
            'if ! mv "$STAGED_APP" "$INSTALL_APP"; then',
            '  log "Failed to place new app; rolling back"',
            '  write_error "install_failed" "Failed to move staged application bundle into place"',
            '  mv "$BACKUP_APP" "$INSTALL_APP" || true',
            '  /usr/bin/open -n "$INSTALL_APP" || true',
            "  exit 1",
            "fi",
            'rm -f "$ERROR_FILE" 2>/dev/null || true',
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
    clear_last_update_error(updates_root)
    error_file = updates_root / LAST_UPDATE_ERROR_FILENAME
    old_pid = os.getpid()
    updater_env = _sanitized_updater_env()

    if target.system == "windows":
        script_path = updates_root / f"apply-update-{version}.ps1"
        launch_work_dir = _resolve_launch_work_dir(
            install_root,
            updates_root.parent,
            updates_root,
        )
        script_text = build_windows_updater_script(
            old_pid=old_pid,
            install_dir=install_root,
            staged_dir=staged_root,
            updates_dir=version_dir,
            log_file=log_file,
            version=version,
            stage_parent_dir=stage_parent_dir,
            launch_work_dir=launch_work_dir,
            error_file=error_file,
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
        version=version,
        stage_parent_dir=stage_parent_dir,
        error_file=error_file,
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
