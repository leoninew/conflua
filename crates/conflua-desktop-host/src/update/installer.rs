use crate::update::release::{is_newer_version, DesktopPlatformTarget, DesktopSystem};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const LAST_UPDATE_ERROR_FILENAME: &str = "last-update-error.json";
const PERSISTED_APPLY_ERROR_CODES: &[&str] = &["install_dir_locked", "install_failed"];
const PYINSTALLER_ENV_KEYS: &[&str] = &[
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
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallCapability {
    pub can_apply_in_place: bool,
    pub install_root: Option<PathBuf>,
    pub reason: Option<String>,
}

impl InstallCapability {
    pub fn allowed(install_root: PathBuf) -> Self {
        Self {
            can_apply_in_place: true,
            install_root: Some(install_root),
            reason: None,
        }
    }

    pub fn denied(install_root: Option<PathBuf>, reason: impl Into<String>) -> Self {
        Self {
            can_apply_in_place: false,
            install_root,
            reason: Some(reason.into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedApplyError {
    pub version: String,
    pub error_code: String,
    pub message: String,
    pub install_dir: Option<String>,
    pub log_path: Option<String>,
    pub failed_at: Option<i64>,
}

pub fn clear_last_update_error(updates_root: &Path) -> bool {
    let marker = updates_root.join(LAST_UPDATE_ERROR_FILENAME);
    let existed = marker.is_file();
    let _ = fs::remove_file(&marker);
    existed
}

pub fn read_last_update_error(
    updates_root: &Path,
    current_version: &str,
) -> Option<PersistedApplyError> {
    let marker = updates_root.join(LAST_UPDATE_ERROR_FILENAME);
    if !marker.is_file() {
        return None;
    }
    let raw = match fs::read_to_string(&marker) {
        Ok(s) => s,
        Err(_) => {
            clear_last_update_error(updates_root);
            return None;
        }
    };
    let trimmed = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) else {
        clear_last_update_error(updates_root);
        return None;
    };
    let version = map
        .get("version")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let error_code = map
        .get("errorCode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| PERSISTED_APPLY_ERROR_CODES.contains(s));
    let raw_message = map.get("message").and_then(Value::as_str);

    let (Some(version), Some(error_code), Some(raw_message)) = (version, error_code, raw_message)
    else {
        clear_last_update_error(updates_root);
        return None;
    };
    if !is_newer_version(version, current_version) {
        clear_last_update_error(updates_root);
        return None;
    }
    let failed_at = map
        .get("failedAt")
        .filter(|v| !v.is_boolean())
        .and_then(Value::as_i64);
    let message = raw_message.trim();
    Some(PersistedApplyError {
        version: version.to_string(),
        error_code: error_code.to_string(),
        message: if message.is_empty() {
            "Failed to apply desktop update.".to_string()
        } else {
            message.to_string()
        },
        install_dir: map
            .get("installDir")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string()),
        log_path: map
            .get("logPath")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string()),
        failed_at,
    })
}

fn is_path_within(candidate: &Path, root: &Path) -> bool {
    let cand = candidate
        .canonicalize()
        .unwrap_or_else(|_| candidate.to_path_buf());
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    #[cfg(windows)]
    {
        let c = cand
            .to_string_lossy()
            .replace('/', "\\")
            .to_ascii_lowercase();
        let r = root
            .to_string_lossy()
            .replace('/', "\\")
            .to_ascii_lowercase();
        let r_trimmed = r.trim_end_matches('\\');
        c == r_trimmed || c.starts_with(&format!("{r_trimmed}\\"))
    }
    #[cfg(not(windows))]
    {
        cand.starts_with(&root)
    }
}

fn resolve_launch_work_dir(
    install_dir: &Path,
    preferred: Option<&Path>,
    fallback: &Path,
) -> PathBuf {
    let parent_fallback = install_dir
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| install_dir.to_path_buf());
    for candidate in [preferred, Some(fallback), install_dir.parent()]
        .into_iter()
        .flatten()
    {
        if !is_path_within(candidate, install_dir) {
            return candidate
                .canonicalize()
                .unwrap_or_else(|_| candidate.to_path_buf());
        }
    }
    parent_fallback.canonicalize().unwrap_or(parent_fallback)
}

pub fn is_directory_writable(directory: &Path) -> bool {
    if !directory.is_dir() {
        return false;
    }
    let mut nonce = [0u8; 6];
    let _ = getrandom::getrandom(&mut nonce);
    let probe = directory.join(format!(
        ".conflua-write-probe-{}-{}",
        std::process::id(),
        hex::encode(nonce)
    ));
    match fs::write(&probe, b"") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn has_nsis_uninstaller(directory: &Path) -> bool {
    directory.join("uninstall.exe").is_file() || directory.join("Uninstall.exe").is_file()
}

/// Detect whether the running pure-Rust executable resides inside a packaged desktop bundle
/// (macOS `.app` bundle or Windows packaged install directory) as opposed to a dev build.
pub fn is_packaged_desktop_executable(
    executable: Option<&Path>,
    platform_name: Option<&str>,
) -> bool {
    let plat = platform_name
        .unwrap_or(std::env::consts::OS)
        .to_ascii_lowercase();
    let exe_path = match executable {
        Some(p) => p.to_path_buf(),
        None => match env::current_exe() {
            Ok(p) => p,
            Err(_) => return false,
        },
    };
    let exe_path = exe_path.canonicalize().unwrap_or(exe_path);

    if matches!(plat.as_str(), "darwin" | "macos") {
        return exe_path.ancestors().any(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("app"))
        });
    }
    if matches!(plat.as_str(), "win32" | "windows") {
        let Some(dir) = exe_path.parent() else {
            return false;
        };
        return dir.join("conflua.exe").is_file()
            && (dir.join("_internal").is_dir()
                || has_nsis_uninstaller(dir)
                || dir.parent().is_some_and(has_nsis_uninstaller));
    }
    false
}

pub fn detect_install_capability(
    frozen: bool,
    executable: Option<&Path>,
    platform_name: Option<&str>,
) -> InstallCapability {
    if !frozen {
        return InstallCapability::denied(None, "not_frozen");
    }
    let plat = platform_name
        .unwrap_or(std::env::consts::OS)
        .to_ascii_lowercase();
    let exe_path = match executable {
        Some(p) => p.to_path_buf(),
        None => match env::current_exe() {
            Ok(p) => p,
            Err(_) => return InstallCapability::denied(None, "unexpected_layout"),
        },
    };
    let exe_path = exe_path.canonicalize().unwrap_or(exe_path);

    if matches!(plat.as_str(), "win32" | "windows") {
        let Some(install_root) = exe_path.parent().map(Path::to_path_buf) else {
            return InstallCapability::denied(None, "unexpected_layout");
        };
        if has_nsis_uninstaller(&install_root)
            || install_root.parent().is_some_and(has_nsis_uninstaller)
        {
            return InstallCapability::denied(Some(install_root), "nsis_managed");
        }
        if !install_root.join("conflua.exe").is_file() || !install_root.join("_internal").is_dir() {
            return InstallCapability::denied(Some(install_root), "unexpected_layout");
        }
        let parent_writable = install_root.parent().is_some_and(is_directory_writable);
        if !is_directory_writable(&install_root) || !parent_writable {
            return InstallCapability::denied(Some(install_root), "install_dir_not_writable");
        }
        return InstallCapability::allowed(install_root);
    }

    if matches!(plat.as_str(), "darwin" | "macos") {
        let app_bundle = exe_path
            .ancestors()
            .find(|p| p.extension().and_then(|e| e.to_str()) == Some("app"))
            .map(Path::to_path_buf);
        let Some(app_bundle) = app_bundle else {
            return InstallCapability::denied(None, "unexpected_layout");
        };
        if app_bundle
            .to_string_lossy()
            .replace('\\', "/")
            .contains("/AppTranslocation/")
        {
            return InstallCapability::denied(Some(app_bundle), "macos_app_translocation");
        }
        if !app_bundle.parent().is_some_and(is_directory_writable) {
            return InstallCapability::denied(Some(app_bundle), "install_dir_not_writable");
        }
        return InstallCapability::allowed(app_bundle);
    }

    InstallCapability::denied(None, "unsupported_platform")
}

pub fn ps_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

pub fn sanitized_updater_env(base_env: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let blocked: HashSet<&str> = PYINSTALLER_ENV_KEYS.iter().copied().collect();
    conflua_domain::host_env::sanitize_host_terminal_env(base_env)
        .into_iter()
        .filter(|(k, _)| !blocked.contains(k.as_str()))
        .collect()
}

fn normalize_wait_pids(old_pid: u32, extra_wait_pids: &[u32]) -> Vec<u32> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for &pid in std::iter::once(&old_pid).chain(extra_wait_pids.iter()) {
        if pid > 0 && seen.insert(pid) {
            out.push(pid);
        }
    }
    out
}

pub struct UpdaterScriptParams<'a> {
    pub old_pid: u32,
    pub install_root: &'a Path,
    pub staged_root: &'a Path,
    pub updates_dir: &'a Path,
    pub log_file: &'a Path,
    pub version: &'a str,
    pub stage_parent_dir: Option<&'a Path>,
    pub launch_work_dir: Option<&'a Path>,
    pub error_file: Option<&'a Path>,
    pub extra_wait_pids: &'a [u32],
}

fn resolve_abs(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// Generate the Windows PowerShell atomic directory-swap updater script.
pub fn build_windows_updater_script(params: &UpdaterScriptParams<'_>) -> String {
    let wait_pids = normalize_wait_pids(params.old_pid, params.extra_wait_pids);
    let wait_pids_expr = wait_pids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let resolved_install = resolve_abs(params.install_root);
    let resolved_updates = resolve_abs(params.updates_dir);
    let fallback_parent = resolved_updates.parent().unwrap_or(&resolved_updates);
    let resolved_launch =
        resolve_launch_work_dir(&resolved_install, params.launch_work_dir, fallback_parent);
    let resolved_error = params
        .error_file
        .map(resolve_abs)
        .unwrap_or_else(|| resolve_abs(&fallback_parent.join(LAST_UPDATE_ERROR_FILENAME)));

    let install_str = ps_quote(&resolved_install.to_string_lossy());
    let staged_str = ps_quote(&resolve_abs(params.staged_root).to_string_lossy());
    let updates_str = ps_quote(&resolved_updates.to_string_lossy());
    let stage_parent_str = params
        .stage_parent_dir
        .map(|p| ps_quote(&resolve_abs(p).to_string_lossy()))
        .unwrap_or_else(|| "''".to_string());
    let launch_work_str = ps_quote(&resolved_launch.to_string_lossy());
    let error_file_str = ps_quote(&resolved_error.to_string_lossy());
    let version_str = ps_quote(params.version.trim());
    let log_str = ps_quote(&resolve_abs(params.log_file).to_string_lossy());

    [
        "$ErrorActionPreference = 'Stop'".to_string(),
        format!("$OldPid = {}", params.old_pid),
        format!("$WaitPids = @({wait_pids_expr})"),
        format!("$TargetVersion = {version_str}"),
        format!("$InstallDir = {install_str}"),
        format!("$StagedDir = {staged_str}"),
        format!("$UpdatesDir = {updates_str}"),
        format!("$StageParentDir = {stage_parent_str}"),
        format!("$LaunchWorkDir = {launch_work_str}"),
        format!("$ErrorFile = {error_file_str}"),
        format!("$LogFile = {log_str}"),
        r#"$BackupDir = "$InstallDir.bak-$(Get-Date -Format 'yyyyMMddHHmmss')""#.to_string(),
        "$TempStageDir = $null".to_string(),
        "function Write-Log([string]$Message) {".to_string(),
        "  try {".to_string(),
        "    $dir = Split-Path -Parent $LogFile".to_string(),
        "    if ($dir -and !(Test-Path -LiteralPath $dir)) {".to_string(),
        "      New-Item -ItemType Directory -Path $dir -Force | Out-Null".to_string(),
        "    }".to_string(),
        "    $ts = Get-Date -Format 'yyyy-MM-dd HH:mm:ss'".to_string(),
        r#"    Add-Content -LiteralPath $LogFile -Value "[$ts] $Message" -Encoding UTF8"#
            .to_string(),
        "  } catch {}".to_string(),
        "}".to_string(),
        "function Write-UpdateError([string]$Code, [string]$Message) {".to_string(),
        "  try {".to_string(),
        "    if (-not $ErrorFile) { return }".to_string(),
        "    $dir = Split-Path -Parent $ErrorFile".to_string(),
        "    if ($dir -and !(Test-Path -LiteralPath $dir)) {".to_string(),
        "      New-Item -ItemType Directory -Path $dir -Force | Out-Null".to_string(),
        "    }".to_string(),
        "    $payload = @{".to_string(),
        "      version = $TargetVersion".to_string(),
        "      errorCode = $Code".to_string(),
        "      message = $Message".to_string(),
        "      installDir = $InstallDir".to_string(),
        "      logPath = $LogFile".to_string(),
        "      failedAt = [int64][DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()".to_string(),
        "    } | ConvertTo-Json -Compress".to_string(),
        "    $utf8 = [System.Text.UTF8Encoding]::new($false)".to_string(),
        "    [System.IO.File]::WriteAllText($ErrorFile, $payload, $utf8)".to_string(),
        "  } catch {}".to_string(),
        "}".to_string(),
        "function Clear-UpdateError {".to_string(),
        "  try {".to_string(),
        "    if ($ErrorFile -and (Test-Path -LiteralPath $ErrorFile)) {".to_string(),
        "      Remove-Item -LiteralPath $ErrorFile -Force -EA SilentlyContinue".to_string(),
        "    }".to_string(),
        "  } catch {}".to_string(),
        "}".to_string(),
        "function Start-ConfluaExe([string]$ExePath, [string]$WorkDir) {".to_string(),
        "  if (Test-Path -LiteralPath $ExePath) {".to_string(),
        "    $effectiveWorkDir = $WorkDir".to_string(),
        "    if (-not $effectiveWorkDir -or -not (Test-Path -LiteralPath $effectiveWorkDir)) {"
            .to_string(),
        "      $effectiveWorkDir = Split-Path -Parent $ExePath".to_string(),
        "    }".to_string(),
        "    Start-Process -FilePath $ExePath -WorkingDirectory $effectiveWorkDir".to_string(),
        "  }".to_string(),
        "}".to_string(),
        "function Remove-SafeTree([string]$TargetPath) {".to_string(),
        "  if ($TargetPath -and (Test-Path -LiteralPath $TargetPath)) {".to_string(),
        "    try {".to_string(),
        "      Remove-Item -LiteralPath $TargetPath -Recurse -Force -EA SilentlyContinue"
            .to_string(),
        "    } catch {}".to_string(),
        "  }".to_string(),
        "}".to_string(),
        "function Move-DirectoryWithRetry(".to_string(),
        "  [string]$FromDir,".to_string(),
        "  [string]$ToDir,".to_string(),
        "  [int]$Attempts = 25,".to_string(),
        "  [int]$DelayMs = 400".to_string(),
        ") {".to_string(),
        "  $lastErr = ''".to_string(),
        "  for ($i = 0; $i -lt $Attempts; $i++) {".to_string(),
        "    try {".to_string(),
        "      [System.IO.Directory]::Move($FromDir, $ToDir)".to_string(),
        "      return ''".to_string(),
        "    } catch {".to_string(),
        "      $lastErr = $_.Exception.Message".to_string(),
        "      if ($i + 1 -lt $Attempts) {".to_string(),
        "        Start-Sleep -Milliseconds $DelayMs".to_string(),
        "      }".to_string(),
        "    }".to_string(),
        "  }".to_string(),
        "  if (-not $lastErr) { return 'Directory move failed' }".to_string(),
        "  return $lastErr".to_string(),
        "}".to_string(),
        "function Restore-Backup([string]$FromDir, [string]$ToDir) {".to_string(),
        "  $restoreErr = Move-DirectoryWithRetry $FromDir $ToDir 25 400".to_string(),
        "  if ($restoreErr) {".to_string(),
        r#"    Write-Log "Failed to restore backup: $restoreErr""#.to_string(),
        "  }".to_string(),
        "}".to_string(),
        "try {".to_string(),
        "  $pidList = $WaitPids -join ','".to_string(),
        r#"  Write-Log "Updater started for PIDs=$pidList install=$InstallDir staged=$StagedDir""#
            .to_string(),
        "  $deadline = (Get-Date).AddSeconds(60)".to_string(),
        "  while ((Get-Date) -lt $deadline) {".to_string(),
        "    $alive = @($WaitPids | Where-Object {".to_string(),
        "      Get-Process -Id $_ -ErrorAction SilentlyContinue".to_string(),
        "    })".to_string(),
        "    if ($alive.Count -eq 0) { break }".to_string(),
        "    Start-Sleep -Milliseconds 250".to_string(),
        "  }".to_string(),
        "  foreach ($waitPid in $WaitPids) {".to_string(),
        "    if (Get-Process -Id $waitPid -ErrorAction SilentlyContinue) {".to_string(),
        r#"      Write-Log "Timed out waiting for PID=$waitPid to exit""#.to_string(),
        "    }".to_string(),
        "  }".to_string(),
        "  $cliPath = Join-Path $InstallDir 'conflua-cli.exe'".to_string(),
        "  try {".to_string(),
        r#"    Get-CimInstance Win32_Process -Filter "Name='conflua-cli.exe'" | Where-Object {"#
            .to_string(),
        "      $procPath = $_.ExecutablePath".to_string(),
        "      $procPath -and $procPath.Equals(".to_string(),
        "        $cliPath, [System.StringComparison]::OrdinalIgnoreCase)".to_string(),
        "    } | ForEach-Object {".to_string(),
        r#"      Write-Log "Stopping lingering helper $($_.Name) PID=$($_.ProcessId)""#.to_string(),
        "      Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue".to_string(),
        "    }".to_string(),
        "  } catch {}".to_string(),
        "  if (-not (Test-Path -LiteralPath $StagedDir)) {".to_string(),
        r#"    Write-Log "Staged update directory missing: $StagedDir; relaunching current""#
            .to_string(),
        r#"    $missingMsg = "Staged update directory missing: $StagedDir""#.to_string(),
        "    Write-UpdateError 'install_failed' $missingMsg".to_string(),
        "    Start-ConfluaExe (Join-Path $InstallDir 'conflua.exe') $LaunchWorkDir".to_string(),
        "    exit 1".to_string(),
        "  }".to_string(),
        "  $preparedDir = $StagedDir".to_string(),
        "  $installRoot = [System.IO.Path]::GetPathRoot($InstallDir)".to_string(),
        "  $stagedRoot = [System.IO.Path]::GetPathRoot($StagedDir)".to_string(),
        "  if ($installRoot -and $stagedRoot -and (-not $installRoot.Equals(".to_string(),
        "    $stagedRoot, [System.StringComparison]::OrdinalIgnoreCase))) {".to_string(),
        r#"    $TempStageDir = "$InstallDir.new-$(Get-Date -Format 'yyyyMMddHHmmss')""#.to_string(),
        r#"    Write-Log "Copying staged package across volumes to $TempStageDir""#.to_string(),
        "    Copy-Item -LiteralPath $StagedDir -Destination $TempStageDir -Recurse -Force"
            .to_string(),
        "    $preparedDir = $TempStageDir".to_string(),
        "  }".to_string(),
        "  $lastMoveError = Move-DirectoryWithRetry $InstallDir $BackupDir 25 400".to_string(),
        "  if ($lastMoveError) {".to_string(),
        "    try {".to_string(),
        r"      $prefix = $InstallDir.TrimEnd('\') + '\'".to_string(),
        "      $lockers = @(Get-CimInstance Win32_Process | Where-Object {".to_string(),
        "        $ep = $_.ExecutablePath".to_string(),
        "        $ep -and $ep.StartsWith(".to_string(),
        "          $prefix, [System.StringComparison]::OrdinalIgnoreCase)".to_string(),
        r#"      } | ForEach-Object { "$($_.Name)(PID=$($_.ProcessId))" })"#.to_string(),
        "      if ($lockers.Count -gt 0) {".to_string(),
        r#"        Write-Log "Processes running from install dir: $($lockers -join ', ')""#
            .to_string(),
        "      }".to_string(),
        "    } catch {}".to_string(),
        r#"    Write-Log "Failed to move install dir ($lastMoveError); relaunching current""#
            .to_string(),
        "    Write-UpdateError 'install_dir_locked' $lastMoveError".to_string(),
        "    Remove-SafeTree $TempStageDir".to_string(),
        "    Remove-SafeTree $StageParentDir".to_string(),
        "    Start-ConfluaExe (Join-Path $InstallDir 'conflua.exe') $LaunchWorkDir".to_string(),
        "    exit 1".to_string(),
        "  }".to_string(),
        "  $placeErr = Move-DirectoryWithRetry $preparedDir $InstallDir 30 500".to_string(),
        "  if ($placeErr) {".to_string(),
        r#"    Write-Log "Failed to place new version: $placeErr; rolling back""#.to_string(),
        "    Write-UpdateError 'install_failed' $placeErr".to_string(),
        "    Remove-SafeTree $TempStageDir".to_string(),
        "    Remove-SafeTree $StageParentDir".to_string(),
        "    Restore-Backup $BackupDir $InstallDir".to_string(),
        "    Start-ConfluaExe (Join-Path $InstallDir 'conflua.exe') $LaunchWorkDir".to_string(),
        "    exit 1".to_string(),
        "  }".to_string(),
        "  Clear-UpdateError".to_string(),
        "  $newExe = Join-Path $InstallDir 'conflua.exe'".to_string(),
        r#"  Write-Log "Launching updated Conflua: $newExe""#.to_string(),
        "  Start-ConfluaExe $newExe $LaunchWorkDir".to_string(),
        "  Start-Sleep -Seconds 2".to_string(),
        "  Remove-SafeTree $BackupDir".to_string(),
        "  Remove-SafeTree $StageParentDir".to_string(),
        "  Remove-SafeTree $UpdatesDir".to_string(),
        r#"  Write-Log "Updater finished successfully""#.to_string(),
        "} catch {".to_string(),
        "  $unexpectedErr = $_.Exception.Message".to_string(),
        r#"  Write-Log "Unexpected updater failure: $unexpectedErr""#.to_string(),
        "  Write-UpdateError 'install_failed' $unexpectedErr".to_string(),
        "  Remove-SafeTree $TempStageDir".to_string(),
        "  $hasInstall = Test-Path -LiteralPath $InstallDir".to_string(),
        "  $hasBackup = Test-Path -LiteralPath $BackupDir".to_string(),
        "  if ((-not $hasInstall) -and $hasBackup) {".to_string(),
        "    Restore-Backup $BackupDir $InstallDir".to_string(),
        "  }".to_string(),
        "  Start-ConfluaExe (Join-Path $InstallDir 'conflua.exe') $LaunchWorkDir".to_string(),
        "  exit 1".to_string(),
        "}".to_string(),
        String::new(),
    ]
    .join("\n")
}

/// Generate the macOS POSIX shell `.app` in-place replacement updater script.
pub fn build_macos_updater_script(params: &UpdaterScriptParams<'_>) -> String {
    let wait_pids = normalize_wait_pids(params.old_pid, params.extra_wait_pids);
    let wait_pids_expr = wait_pids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    let resolved_updates = resolve_abs(params.updates_dir);
    let fallback_parent = resolved_updates.parent().unwrap_or(&resolved_updates);
    let resolved_error = params
        .error_file
        .map(resolve_abs)
        .unwrap_or_else(|| resolve_abs(&fallback_parent.join(LAST_UPDATE_ERROR_FILENAME)));
    let stage_parent_str = params
        .stage_parent_dir
        .map(|p| sh_quote(&resolve_abs(p).to_string_lossy()))
        .unwrap_or_else(|| "''".to_string());

    [
        "#!/bin/sh".to_string(),
        "set -eu".to_string(),
        format!("OLD_PID={}", params.old_pid),
        format!(r#"WAIT_PIDS="{wait_pids_expr}""#),
        format!("TARGET_VERSION={}", sh_quote(params.version.trim())),
        format!(
            "INSTALL_APP={}",
            sh_quote(&resolve_abs(params.install_root).to_string_lossy())
        ),
        format!(
            "STAGED_APP={}",
            sh_quote(&resolve_abs(params.staged_root).to_string_lossy())
        ),
        format!(
            "UPDATES_DIR={}",
            sh_quote(&resolved_updates.to_string_lossy())
        ),
        format!("STAGE_PARENT_DIR={stage_parent_str}"),
        format!("ERROR_FILE={}", sh_quote(&resolved_error.to_string_lossy())),
        format!(
            "LOG_FILE={}",
            sh_quote(&resolve_abs(params.log_file).to_string_lossy())
        ),
        r#"BACKUP_APP="${INSTALL_APP}.bak-$(date +%Y%m%d%H%M%S)""#.to_string(),
        r#"mkdir -p "$(dirname "$LOG_FILE")""#.to_string(),
        r#"log() { printf "[%s] %s\n" "$(date "+%Y-%m-%d %H:%M:%S")" "$1" >> "$LOG_FILE"; }"#
            .to_string(),
        r#"json_escape() { printf "%s" "$1" | sed 's/\\/\\\\/g; s/"/\\"/g'; }"#.to_string(),
        "write_error() {".to_string(),
        r#"  mkdir -p "$(dirname "$ERROR_FILE")" 2>/dev/null || true"#.to_string(),
        r#"  ts_ms="$(($(date +%s) * 1000))""#.to_string(),
        r#"  fmt='{"version":"%s","errorCode":"%s","message":"%s",'"#.to_string(),
        r#"  fmt="${fmt}"'"installDir":"%s","logPath":"%s","failedAt":%s}\n'"#.to_string(),
        r#"  printf "$fmt" \"#.to_string(),
        r#"    "$(json_escape "$TARGET_VERSION")" "$(json_escape "$1")" "$(json_escape "$2")" \"#
            .to_string(),
        r#"    "$(json_escape "$INSTALL_APP")" "$(json_escape "$LOG_FILE")" "$ts_ms" \"#
            .to_string(),
        r#"    > "$ERROR_FILE" 2>/dev/null || true"#.to_string(),
        "}".to_string(),
        r#"log "Updater started for PIDs=$WAIT_PIDS app=$INSTALL_APP""#.to_string(),
        "i=0".to_string(),
        r#"while [ "$i" -lt 240 ]; do"#.to_string(),
        "  alive=0".to_string(),
        "  for pid in $WAIT_PIDS; do".to_string(),
        r#"    if kill -0 "$pid" 2>/dev/null; then alive=1; fi"#.to_string(),
        "  done".to_string(),
        r#"  if [ "$alive" -eq 0 ]; then break; fi"#.to_string(),
        "  sleep 0.25".to_string(),
        "  i=$((i + 1))".to_string(),
        "done".to_string(),
        r#"if ! mv "$INSTALL_APP" "$BACKUP_APP"; then"#.to_string(),
        r#"  log "Failed to backup existing app; relaunching current app""#.to_string(),
        r#"  write_error "install_dir_locked" "Failed to move existing application bundle""#
            .to_string(),
        r#"  /usr/bin/open -n "$INSTALL_APP" || true"#.to_string(),
        "  exit 1".to_string(),
        "fi".to_string(),
        r#"if ! mv "$STAGED_APP" "$INSTALL_APP"; then"#.to_string(),
        r#"  log "Failed to place new app; rolling back""#.to_string(),
        r#"  write_error "install_failed" "Failed to move staged application bundle into place""#
            .to_string(),
        r#"  mv "$BACKUP_APP" "$INSTALL_APP" || true"#.to_string(),
        r#"  /usr/bin/open -n "$INSTALL_APP" || true"#.to_string(),
        "  exit 1".to_string(),
        "fi".to_string(),
        r#"rm -f "$ERROR_FILE" 2>/dev/null || true"#.to_string(),
        r#"/usr/bin/xattr -dr com.apple.quarantine "$INSTALL_APP" 2>/dev/null || true"#.to_string(),
        r#"log "Launching updated app: $INSTALL_APP""#.to_string(),
        r#"/usr/bin/open -n "$INSTALL_APP" || true"#.to_string(),
        "sleep 2".to_string(),
        r#"rm -rf "$BACKUP_APP" "$UPDATES_DIR" 2>/dev/null || true"#.to_string(),
        r#"if [ -n "$STAGE_PARENT_DIR" ]; then"#.to_string(),
        r#"  rm -rf "$STAGE_PARENT_DIR" 2>/dev/null || true"#.to_string(),
        "fi".to_string(),
        r#"log "Updater finished successfully""#.to_string(),
        String::new(),
    ]
    .join("\n")
}

fn resolve_windows_powershell() -> PathBuf {
    if let Some(sysroot) = env::var_os("SYSTEMROOT").filter(|v| !v.is_empty()) {
        let candidate = PathBuf::from(sysroot)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("powershell.exe")
}

#[allow(clippy::too_many_arguments)]
pub fn launch_external_updater(
    updates_root: &Path,
    log_file: &Path,
    version: &str,
    target: DesktopPlatformTarget,
    install_root: &Path,
    staged_root: &Path,
    version_dir: &Path,
    stage_parent_dir: Option<&Path>,
    extra_wait_pids: &[u32],
) -> io::Result<()> {
    fs::create_dir_all(updates_root)?;
    clear_last_update_error(updates_root);
    let error_file = updates_root.join(LAST_UPDATE_ERROR_FILENAME);
    let old_pid = std::process::id();
    let base_env: BTreeMap<String, String> = env::vars().collect();
    let updater_env = sanitized_updater_env(&base_env);

    if target.system == DesktopSystem::Windows {
        let script_path = updates_root.join(format!("apply-update-{version}.ps1"));
        let launch_work_dir =
            resolve_launch_work_dir(install_root, updates_root.parent(), updates_root);
        let script_text = build_windows_updater_script(&UpdaterScriptParams {
            old_pid,
            install_root,
            staged_root,
            updates_dir: version_dir,
            log_file,
            version,
            stage_parent_dir,
            launch_work_dir: Some(&launch_work_dir),
            error_file: Some(&error_file),
            extra_wait_pids,
        });
        let mut bom_bytes = vec![0xEF, 0xBB, 0xBF];
        bom_bytes.extend_from_slice(script_text.as_bytes());
        fs::write(&script_path, bom_bytes)?;

        let mut cmd = Command::new(resolve_windows_powershell());
        cmd.args([
            "-NoLogo",
            "-NonInteractive",
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(&script_path)
        .current_dir(updates_root)
        .env_clear()
        .envs(updater_env)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
        }
        cmd.spawn()?;
        return Ok(());
    }

    let script_path = updates_root.join(format!("apply-update-{version}.sh"));
    let script_text = build_macos_updater_script(&UpdaterScriptParams {
        old_pid,
        install_root,
        staged_root,
        updates_dir: version_dir,
        log_file,
        version,
        stage_parent_dir,
        launch_work_dir: None,
        error_file: Some(&error_file),
        extra_wait_pids,
    });
    fs::write(&script_path, script_text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script_path, fs::Permissions::from_mode(0o700))?;
    }
    let mut cmd = Command::new("/bin/sh");
    cmd.arg(&script_path)
        .current_dir(updates_root)
        .env_clear()
        .envs(updater_env)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        extern "C" {
            fn setsid() -> i32;
        }
        // SAFETY: `setsid` is async-signal-safe and detaches the updater script session.
        unsafe {
            cmd.pre_exec(|| {
                setsid();
                Ok(())
            });
        }
    }
    cmd.spawn()?;
    Ok(())
}

pub fn open_file_location(path: &Path) -> io::Result<()> {
    let target = resolve_abs(path);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if target.is_file() {
            Command::new("explorer.exe")
                .arg(format!("/select,{}", target.display()))
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()?;
        } else {
            Command::new("explorer.exe")
                .arg(&target)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()?;
        }
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("/usr/bin/open");
        if target.is_file() {
            cmd.arg("-R");
        }
        cmd.arg(&target).spawn()?;
        Ok(())
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let folder = if target.is_file() {
            target.parent().unwrap_or(&target)
        } else {
            &target
        };
        Command::new("xdg-open").arg(folder).spawn()?;
        Ok(())
    }
}
