from __future__ import annotations

import os
import subprocess
import sys
import threading
from dataclasses import dataclass
from pathlib import Path

from conflua.bootstrap.desktop_update.release import DesktopPlatformTarget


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

    if plat == "win32":
        install_root = exe_path.parent
        if not (install_root / "_internal").is_dir():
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


def build_windows_updater_script(
    *,
    old_pid: int,
    install_dir: Path,
    staged_dir: Path,
    updates_dir: Path,
    log_file: Path,
) -> str:
    install_str = _ps_quote(str(install_dir.resolve()))
    staged_str = _ps_quote(str(staged_dir.resolve()))
    updates_str = _ps_quote(str(updates_dir.resolve()))
    log_str = _ps_quote(str(log_file.resolve()))
    return "\n".join(
        [
            "$ErrorActionPreference = 'Stop'",
            f"$OldPid = {old_pid}",
            f"$InstallDir = {install_str}",
            f"$StagedDir = {staged_str}",
            f"$UpdatesDir = {updates_str}",
            f"$LogFile = {log_str}",
            "$BackupDir = \"$InstallDir.bak-$(Get-Date -Format 'yyyyMMddHHmmss')\"",
            "function Write-Log([string]$Message) {",
            "  try {",
            "    $dir = Split-Path -Parent $LogFile",
            "    if ($dir -and !(Test-Path $dir)) {",
            "      New-Item -ItemType Directory -Path $dir -Force | Out-Null",
            "    }",
            "    $ts = Get-Date -Format 'yyyy-MM-dd HH:mm:ss'",
            '    Add-Content -Path $LogFile -Value "[$ts] $Message" -Encoding UTF8',
            "  } catch {}",
            "}",
            'Write-Log "Updater started for PID=$OldPid install=$InstallDir"',
            "$deadline = (Get-Date).AddSeconds(30)",
            "while ((Get-Date) -lt $deadline) {",
            "  if (-not (Get-Process -Id $OldPid -ErrorAction SilentlyContinue)) { break }",
            "  Start-Sleep -Milliseconds 250",
            "}",
            "$cliPath = Join-Path $InstallDir '_internal\\conflua-cli.exe'",
            "try {",
            "  Get-CimInstance Win32_Process -Filter \"Name='conflua-cli.exe'\" | Where-Object {",
            "    $_.ExecutablePath -and $_.ExecutablePath.Equals(",
            "      $cliPath, [System.StringComparison]::OrdinalIgnoreCase)",
            "  } | ForEach-Object {",
            '    Write-Log "Stopping lingering conflua-cli.exe PID=$($_.ProcessId)"',
            "    Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue",
            "  }",
            "} catch {}",
            "$movedBackup = $false",
            "for ($i = 0; $i -lt 20; $i++) {",
            "  try {",
            "    Move-Item -LiteralPath $InstallDir -Destination $BackupDir -Force",
            "    $movedBackup = $true",
            "    break",
            "  } catch {",
            "    Start-Sleep -Milliseconds 400",
            "  }",
            "}",
            "if (-not $movedBackup) {",
            '  Write-Log "Failed to move existing install directory; relaunching current version"',
            "  $existingExe = Join-Path $InstallDir 'conflua.exe'",
            "  if (Test-Path $existingExe) { Start-Process -FilePath $existingExe }",
            "  exit 1",
            "}",
            "try {",
            "  Move-Item -LiteralPath $StagedDir -Destination $InstallDir -Force",
            "} catch {",
            '  Write-Log "Failed to place new version: $($_.Exception.Message); rolling back"',
            "  try { Move-Item -LiteralPath $BackupDir -Destination $InstallDir -Force } catch {}",
            "  $rollbackExe = Join-Path $InstallDir 'conflua.exe'",
            "  if (Test-Path $rollbackExe) { Start-Process -FilePath $rollbackExe }",
            "  exit 1",
            "}",
            "$newExe = Join-Path $InstallDir 'conflua.exe'",
            'Write-Log "Launching updated Conflua: $newExe"',
            "if (Test-Path $newExe) { Start-Process -FilePath $newExe }",
            "Start-Sleep -Seconds 2",
            "try {",
            "  Remove-Item -LiteralPath $BackupDir -Recurse -Force -ErrorAction SilentlyContinue",
            "} catch {}",
            "try {",
            "  Remove-Item -LiteralPath $UpdatesDir -Recurse -Force -ErrorAction SilentlyContinue",
            "} catch {}",
            'Write-Log "Updater finished successfully"',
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
) -> str:
    return "\n".join(
        [
            "#!/bin/sh",
            "set -eu",
            f"OLD_PID={old_pid}",
            f"INSTALL_APP={_sh_quote(str(install_app.resolve()))}",
            f"STAGED_APP={_sh_quote(str(staged_app.resolve()))}",
            f"UPDATES_DIR={_sh_quote(str(updates_dir.resolve()))}",
            f"LOG_FILE={_sh_quote(str(log_file.resolve()))}",
            'BACKUP_APP="${INSTALL_APP}.bak-$(date +%Y%m%d%H%M%S)"',
            'mkdir -p "$(dirname "$LOG_FILE")"',
            'log() { printf "[%s] %s\\n" "$(date "+%Y-%m-%d %H:%M:%S")" "$1" >> "$LOG_FILE"; }',
            'log "Updater started for PID=$OLD_PID app=$INSTALL_APP"',
            "i=0",
            'while [ "$i" -lt 120 ]; do',
            '  if ! kill -0 "$OLD_PID" 2>/dev/null; then break; fi',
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
) -> None:
    updates_root.mkdir(parents=True, exist_ok=True)
    old_pid = os.getpid()

    if target.system == "windows":
        script_path = updates_root / f"apply-update-{version}.ps1"
        script_text = build_windows_updater_script(
            old_pid=old_pid,
            install_dir=install_root,
            staged_dir=staged_root,
            updates_dir=version_dir,
            log_file=log_file,
        )
        script_path.write_text(script_text, encoding="utf-8-sig")
        flags = getattr(subprocess, "CREATE_NO_WINDOW", 0) | getattr(
            subprocess, "DETACHED_PROCESS", 0
        )
        subprocess.Popen(
            [
                "powershell.exe",
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
                str(script_path),
            ],
            cwd=str(updates_root),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            creationflags=flags,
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
    )
    script_path.write_text(script_text, encoding="utf-8")
    os.chmod(script_path, 0o700)
    subprocess.Popen(
        ["/bin/sh", str(script_path)],
        cwd=str(updates_root),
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
