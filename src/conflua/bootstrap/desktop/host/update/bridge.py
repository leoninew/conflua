from __future__ import annotations

import json
import os
import subprocess
import sys
from collections.abc import Sequence
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from conflua.bootstrap.desktop.host.update.archive import ArchiveVerificationError
from conflua.bootstrap.desktop.host.update.installer import (
    _normalize_wait_pids,
    _ps_quote,
    _resolve_windows_powershell,
    _sanitized_updater_env,
    _windows_updater_creation_flags,
)
from conflua.bootstrap.desktop.host.update.release import ReleaseAssetCandidate

PORTABLE_MIGRATION_FILENAME = "portable-migration.json"
MAX_NSIS_INSTALLER_BYTES = 2 * 1024 * 1024 * 1024  # 2 GiB safety cap


def validate_nsis_installer(installer_path: Path, candidate: ReleaseAssetCandidate) -> None:
    """Validate downloaded Windows NSIS installer filename and size without ZIP extraction."""
    if not installer_path.is_file():
        raise ArchiveVerificationError("Downloaded NSIS installer does not exist")
    asset_name = candidate.asset_name
    if (
        not asset_name
        or Path(asset_name).name != asset_name
        or not asset_name.lower().endswith("-tauri-setup.exe")
    ):
        raise ArchiveVerificationError(f"Unexpected NSIS installer filename: {asset_name!r}")
    if installer_path.name not in {asset_name, f"{asset_name}.part"}:
        raise ArchiveVerificationError(
            f"Downloaded NSIS installer path does not match expected asset name: "
            f"{installer_path.name!r}"
        )
    size = installer_path.stat().st_size
    if size <= 0:
        raise ArchiveVerificationError("Downloaded NSIS installer is empty")
    if size > MAX_NSIS_INSTALLER_BYTES:
        raise ArchiveVerificationError("Downloaded NSIS installer exceeds maximum allowed size")
    if candidate.asset_size is not None and size != candidate.asset_size:
        raise ArchiveVerificationError("Downloaded NSIS installer size does not match metadata")


def detect_current_install_dir(
    *,
    frozen: bool | None = None,
    executable: Path | None = None,
) -> Path | None:
    """Return the resolved directory containing the frozen executable, or None in dev mode."""
    is_frozen = getattr(sys, "frozen", False) if frozen is None else frozen
    if not is_frozen:
        return None
    exe_path = (executable or Path(sys.executable)).resolve()
    return exe_path.parent


def _normalized_path_key(path: Path) -> str:
    return os.path.normcase(str(path.resolve()))


def write_portable_migration_marker(
    user_root: Path,
    *,
    portable_install_dir: Path,
    target_version: str,
    created_at: str | None = None,
) -> Path:
    """Write ``~/.conflua/portable-migration.json`` recording the old portable directory."""
    resolved_root = user_root.resolve()
    resolved_root.mkdir(parents=True, exist_ok=True)
    marker_path = resolved_root / PORTABLE_MIGRATION_FILENAME
    timestamp = created_at or datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
    payload = {
        "portableInstallDir": str(portable_install_dir.resolve()),
        "targetVersion": target_version.strip(),
        "createdAt": timestamp,
    }
    tmp_path = marker_path.with_name(f".{PORTABLE_MIGRATION_FILENAME}.{os.getpid()}.tmp")
    tmp_path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    os.replace(tmp_path, marker_path)
    return marker_path


def read_portable_migration_marker(
    user_root: Path,
    *,
    current_install_dir: Path | None = None,
) -> dict[str, Any] | None:
    """Read migration hint if marker exists and current install dir differs from portable dir."""
    marker_path = user_root.resolve() / PORTABLE_MIGRATION_FILENAME
    if not marker_path.is_file():
        return None
    try:
        raw = json.loads(marker_path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    if not isinstance(raw, dict):
        return None
    raw_dir = raw.get("portableInstallDir")
    raw_version = raw.get("targetVersion")
    raw_created = raw.get("createdAt")
    if not isinstance(raw_dir, str) or not raw_dir.strip():
        return None
    portable_dir = Path(raw_dir.strip())
    if current_install_dir is not None and _normalized_path_key(
        current_install_dir
    ) == _normalized_path_key(portable_dir):
        return None
    return {
        "portableInstallDir": str(portable_dir),
        "targetVersion": raw_version.strip() if isinstance(raw_version, str) else None,
        "createdAt": raw_created.strip() if isinstance(raw_created, str) else None,
        "exists": portable_dir.exists(),
    }


def dismiss_portable_migration_marker(user_root: Path) -> bool:
    """Remove the migration hint marker file without touching the old portable directory."""
    marker_path = user_root.resolve() / PORTABLE_MIGRATION_FILENAME
    if not marker_path.exists():
        return False
    marker_path.unlink(missing_ok=True)
    return True


def build_windows_nsis_bridge_script(
    *,
    old_pid: int,
    installer_exe: Path,
    log_file: Path,
    extra_wait_pids: Sequence[int] = (),
    installer_args: Sequence[str] = ("/S",),
) -> str:
    """Build PowerShell bridge script waiting for exact PIDs before running NSIS installer."""
    wait_pids = _normalize_wait_pids(old_pid, extra_wait_pids)
    wait_pids_expr = ", ".join(str(pid) for pid in wait_pids)
    args_expr = ", ".join(_ps_quote(arg) for arg in installer_args)
    installer_str = _ps_quote(str(installer_exe.resolve()))
    log_str = _ps_quote(str(log_file.resolve()))
    return "\n".join(
        [
            "$ErrorActionPreference = 'Stop'",
            f"$OldPid = {old_pid}",
            f"$WaitPids = @({wait_pids_expr})",
            f"$InstallerExe = {installer_str}",
            f"$InstallerArgs = @({args_expr})",
            f"$LogFile = {log_str}",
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
            "try {",
            "  $pidList = $WaitPids -join ','",
            '  Write-Log "NSIS bridge updater started for PIDs=$pidList installer=$InstallerExe"',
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
            "  if (-not (Test-Path -LiteralPath $InstallerExe)) {",
            '    Write-Log "NSIS installer missing: $InstallerExe"',
            "    exit 1",
            "  }",
            "  $workDir = Split-Path -Parent $InstallerExe",
            "  Write-Log \"Launching NSIS installer: $InstallerExe $($InstallerArgs -join ' ')\"",
            "  $proc = Start-Process -FilePath $InstallerExe -ArgumentList $InstallerArgs "
            "-WorkingDirectory $workDir -Wait -PassThru",
            '  Write-Log "NSIS installer exited with code $($proc.ExitCode)"',
            "  if ($proc.ExitCode -ne 0) {",
            "    exit $proc.ExitCode",
            "  }",
            "  if ($env:LOCALAPPDATA) {",
            "    $installedExe = Join-Path $env:LOCALAPPDATA 'Conflua\\conflua.exe'",
            "    if (Test-Path -LiteralPath $installedExe) {",
            "      $installedDir = Split-Path -Parent $installedExe",
            "      $alreadyRunning = $false",
            "      try {",
            "        for ($i = 0; $i -lt 4; $i++) {",
            "          $running = @(",
            "            Get-CimInstance Win32_Process -Filter \"Name='conflua.exe'\" "
            "-ErrorAction SilentlyContinue | Where-Object {",
            "              $_.ExecutablePath -and $_.ExecutablePath.Equals(",
            "                $installedExe, [System.StringComparison]::OrdinalIgnoreCase)",
            "            }",
            "          )",
            "          if ($running.Count -gt 0) {",
            "            $alreadyRunning = $true",
            "            break",
            "          }",
            "          if ($i -lt 3) { Start-Sleep -Milliseconds 500 }",
            "        }",
            "      } catch {",
            '        Write-Log "Unable to inspect running Conflua processes: '
            '$($_.Exception.Message)"',
            "      }",
            "      if ($alreadyRunning) {",
            '        Write-Log "Installed Conflua is already running: $installedExe"',
            "      } else {",
            '        Write-Log "Launching installed Conflua: $installedExe"',
            "        try {",
            "          Start-Process -FilePath $installedExe -WorkingDirectory $installedDir",
            "        } catch {",
            '          Write-Log "Failed to launch installed Conflua: $($_.Exception.Message)"',
            "        }",
            "      }",
            "    } else {",
            '      Write-Log "Installed Conflua executable not found at fallback path: '
            '$installedExe"',
            "    }",
            "  }",
            "} catch {",
            '  Write-Log "Unexpected NSIS bridge failure: $($_.Exception.Message)"',
            "  exit 1",
            "}",
            "",
        ]
    )


def launch_windows_nsis_bridge(
    *,
    updates_root: Path,
    log_file: Path,
    version: str,
    installer_exe: Path,
    extra_wait_pids: Sequence[int] = (),
    installer_args: Sequence[str] = ("/S",),
) -> Path:
    """Write and launch the detached PowerShell NSIS bridge installer script."""
    updates_root.mkdir(parents=True, exist_ok=True)
    script_path = updates_root / f"bridge-install-{version}.ps1"
    script_text = build_windows_nsis_bridge_script(
        old_pid=os.getpid(),
        installer_exe=installer_exe,
        log_file=log_file,
        extra_wait_pids=extra_wait_pids,
        installer_args=installer_args,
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
        env=_sanitized_updater_env(),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        creationflags=_windows_updater_creation_flags(),
        close_fds=True,
    )
    return script_path
