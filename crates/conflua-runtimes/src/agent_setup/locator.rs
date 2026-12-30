use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use conflua_domain::models::AgentRuntime;
use regex::Regex;

use super::catalog::{detect_platform, get_catalog_entry};
use super::types::{AgentInstallStatus, AgentSetupPlatform};

pub const VERSION_PROBE_TIMEOUT_SECONDS: f64 = 3.0;
pub const VERSION_TEXT_MAX_LENGTH: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutableProbe {
    pub runtime: AgentRuntime,
    pub configured_path: String,
    pub status: AgentInstallStatus,
    pub resolved_path: Option<String>,
    pub detected_default_path: Option<String>,
}

fn semver_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\bv?(\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?)\b").expect("valid semver regex")
    })
}

fn win_env_var_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"%([^%]+)%").expect("valid windows env var regex"))
}

pub(crate) fn expand_windows_vars(raw: &str, env: &BTreeMap<String, String>) -> String {
    let lookup: BTreeMap<String, &str> = env
        .iter()
        .map(|(k, v)| (k.to_ascii_uppercase(), v.as_str()))
        .collect();
    win_env_var_re()
        .replace_all(raw, |caps: &regex::Captures<'_>| {
            let key = caps[1].to_ascii_uppercase();
            lookup
                .get(&key)
                .copied()
                .unwrap_or_else(|| caps.get(0).map(|m| m.as_str()).unwrap_or(""))
                .to_string()
        })
        .into_owned()
}

#[cfg(any(windows, test))]
pub(crate) fn parse_reg_query_path_output(output: &str) -> Vec<String> {
    let mut entries = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        let value = if let Some(pos) = lower.find("reg_expand_sz") {
            trimmed[pos + "reg_expand_sz".len()..].trim()
        } else if let Some(pos) = lower.find("reg_sz") {
            trimmed[pos + "reg_sz".len()..].trim()
        } else {
            continue;
        };
        for part in value.split(';') {
            let cleaned = part.trim().trim_matches('"').trim();
            if !cleaned.is_empty() {
                entries.push(cleaned.to_string());
            }
        }
    }
    entries
}

#[cfg(windows)]
fn read_windows_registry_path() -> Vec<String> {
    use std::os::windows::process::CommandExt;

    const LOCATIONS: &[&str] = &[
        r"HKCU\Environment",
        r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
    ];
    let mut entries = Vec::new();
    for subkey in LOCATIONS {
        let output = Command::new("reg")
            .args(["query", subkey, "/v", "Path"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .output();
        if let Ok(out) = output {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                entries.extend(parse_reg_query_path_output(&text));
            }
        }
    }
    entries
}

#[cfg(not(windows))]
fn read_windows_registry_path() -> Vec<String> {
    Vec::new()
}

pub fn is_explicit_path(configured_path: &str) -> bool {
    let trimmed = configured_path.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.contains('/') || trimmed.contains('\\') {
        return true;
    }
    let bytes = trimmed.as_bytes();
    bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic()
}

fn is_default_command_name(runtime: AgentRuntime, command_name: &str) -> bool {
    let default_cmd = get_catalog_entry(runtime).default_command;
    let normalized = command_name.trim().to_lowercase();
    normalized == default_cmd || normalized == format!("{default_cmd}.exe")
}

fn current_env_map() -> BTreeMap<String, String> {
    crate::shell_env::cached_hydrated_env().clone()
}

fn home_from_env(env: &BTreeMap<String, String>) -> PathBuf {
    for key in ["HOME", "USERPROFILE"] {
        if let Some(val) = env
            .get(key)
            .map(String::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return PathBuf::from(val);
        }
    }
    PathBuf::from(".")
}

pub fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| (m.permissions().mode() & 0o111) != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub fn which_in_env(
    command: &str,
    env: &BTreeMap<String, String>,
    platform: AgentSetupPlatform,
) -> Option<String> {
    let path_obj = Path::new(command);
    if is_explicit_path(command) {
        return if is_executable_file(path_obj) {
            Some(path_obj.to_string_lossy().to_string())
        } else {
            None
        };
    }
    let path_var = env
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
        .map(|(_, v)| v.as_str())?;
    let sep = if platform == AgentSetupPlatform::Windows {
        ';'
    } else {
        ':'
    };
    let has_ext = path_obj.extension().is_some();
    for dir in path_var.split(sep).filter(|s| !s.is_empty()) {
        let dir_path = Path::new(dir);
        if platform == AgentSetupPlatform::Windows && !has_ext {
            for ext in ["exe", "cmd", "bat"] {
                let candidate = dir_path.join(format!("{command}.{ext}"));
                if is_executable_file(&candidate) {
                    return Some(candidate.to_string_lossy().to_string());
                }
            }
        }
        let candidate = dir_path.join(command);
        if is_executable_file(&candidate) {
            return Some(candidate.to_string_lossy().to_string());
        }
    }
    None
}

fn refreshed_user_path_dirs_with_registry(
    platform: AgentSetupPlatform,
    home: &Path,
    env: &BTreeMap<String, String>,
    include_registry: bool,
) -> Vec<PathBuf> {
    let raw_dirs: Vec<PathBuf> = match platform {
        AgentSetupPlatform::Windows => {
            if include_registry {
                read_windows_registry_path()
                    .into_iter()
                    .map(|item| expand_windows_vars(&item, env))
                    .filter(|expanded| !expanded.trim().is_empty())
                    .map(PathBuf::from)
                    .collect()
            } else {
                Vec::new()
            }
        }
        AgentSetupPlatform::Macos => vec![
            home.join(".local").join("bin"),
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ],
        AgentSetupPlatform::Linux => vec![
            home.join(".local").join("bin"),
            PathBuf::from("/usr/local/bin"),
        ],
    };

    let mut deduped = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for dir in raw_dirs {
        let key = if platform == AgentSetupPlatform::Windows {
            dir.to_string_lossy().to_ascii_lowercase()
        } else {
            dir.to_string_lossy().into_owned()
        };
        if seen.insert(key) {
            deduped.push(dir);
        }
    }
    deduped
}

pub fn refreshed_user_path_dirs(platform: AgentSetupPlatform, home: &Path) -> Vec<PathBuf> {
    let env = current_env_map();
    refreshed_user_path_dirs_with_registry(platform, home, &env, true)
}

pub fn default_executable_candidates(
    runtime: AgentRuntime,
    platform: AgentSetupPlatform,
    home: &Path,
    env: &BTreeMap<String, String>,
) -> Vec<PathBuf> {
    if platform == AgentSetupPlatform::Windows {
        let local_app_data = env
            .get("LOCALAPPDATA")
            .map(String::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Local"));
        return match runtime {
            AgentRuntime::Codex => vec![
                local_app_data
                    .join("Programs")
                    .join("OpenAI")
                    .join("Codex")
                    .join("bin")
                    .join("codex.exe"),
                home.join(".codex").join("bin").join("codex.exe"),
                home.join(".local").join("bin").join("codex.exe"),
                local_app_data
                    .join("Programs")
                    .join("OpenAI")
                    .join("Codex")
                    .join("bin")
                    .join("codex"),
                home.join(".codex").join("bin").join("codex"),
                home.join(".local").join("bin").join("codex"),
            ],
            AgentRuntime::Antigravity => vec![
                local_app_data.join("agy").join("bin").join("agy.exe"),
                home.join(".gemini")
                    .join("antigravity")
                    .join("bin")
                    .join("agy.exe"),
                home.join(".local").join("bin").join("agy.exe"),
                local_app_data.join("agy").join("bin").join("agy"),
                home.join(".gemini")
                    .join("antigravity")
                    .join("bin")
                    .join("agy"),
                home.join(".local").join("bin").join("agy"),
            ],
            AgentRuntime::Grok => vec![
                home.join(".grok").join("bin").join("grok.exe"),
                home.join(".local").join("bin").join("grok.exe"),
                home.join(".grok").join("bin").join("grok"),
                home.join(".local").join("bin").join("grok"),
            ],
            AgentRuntime::Claude => vec![
                home.join(".local").join("bin").join("claude.exe"),
                home.join(".local").join("bin").join("claude"),
            ],
        };
    }

    match runtime {
        AgentRuntime::Codex => vec![
            home.join(".local").join("bin").join("codex"),
            home.join(".codex").join("bin").join("codex"),
        ],
        AgentRuntime::Antigravity => {
            let mut list = vec![
                home.join(".local").join("bin").join("agy"),
                home.join(".gemini")
                    .join("antigravity")
                    .join("bin")
                    .join("agy"),
            ];
            if platform == AgentSetupPlatform::Macos {
                list.push(
                    home.join("Library")
                        .join("Application Support")
                        .join("Antigravity")
                        .join("bin")
                        .join("agy"),
                );
            }
            list
        }
        AgentRuntime::Grok => vec![
            home.join(".grok").join("bin").join("grok"),
            home.join(".local").join("bin").join("grok"),
        ],
        AgentRuntime::Claude => vec![home.join(".local").join("bin").join("claude")],
    }
}

fn find_in_directories(
    command_name: &str,
    directories: &[PathBuf],
    platform: AgentSetupPlatform,
) -> Option<String> {
    let has_suffix = Path::new(command_name).extension().is_some();
    for dir in directories {
        if platform == AgentSetupPlatform::Windows && !has_suffix {
            let exe = dir.join(format!("{command_name}.exe"));
            if is_executable_file(&exe) {
                return Some(exe.to_string_lossy().to_string());
            }
        }
        let candidate = dir.join(command_name);
        if is_executable_file(&candidate) {
            return Some(candidate.to_string_lossy().to_string());
        }
    }
    None
}

pub fn fallback_agent_executable(
    runtime: AgentRuntime,
    command_name: Option<&str>,
    platform: Option<AgentSetupPlatform>,
    home: Option<&Path>,
    env: Option<&BTreeMap<String, String>>,
) -> Option<String> {
    let resolved_platform = platform.unwrap_or_else(detect_platform);
    let owned_env;
    let env_map = match env {
        Some(m) => m,
        None => {
            owned_env = current_env_map();
            &owned_env
        }
    };
    let owned_home;
    let home_dir = match home {
        Some(h) => h,
        None => {
            owned_home = home_from_env(env_map);
            &owned_home
        }
    };
    let name = command_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| get_catalog_entry(runtime).default_command);
    if name.is_empty() || is_explicit_path(name) {
        return None;
    }

    let include_registry = env.is_none();
    let dirs = refreshed_user_path_dirs_with_registry(
        resolved_platform,
        home_dir,
        env_map,
        include_registry,
    );
    if let Some(found) = find_in_directories(name, &dirs, resolved_platform) {
        return Some(found);
    }
    if is_default_command_name(runtime, name) {
        for candidate in
            default_executable_candidates(runtime, resolved_platform, home_dir, env_map)
        {
            if is_executable_file(&candidate) {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
    }
    None
}

fn find_default_executable(
    runtime: AgentRuntime,
    platform: AgentSetupPlatform,
    home: &Path,
    env: &BTreeMap<String, String>,
) -> Option<String> {
    let default_cmd = get_catalog_entry(runtime).default_command;
    which_in_env(default_cmd, env, platform).or_else(|| {
        fallback_agent_executable(
            runtime,
            Some(default_cmd),
            Some(platform),
            Some(home),
            Some(env),
        )
    })
}

fn expand_tilde(path: &str, home: &Path) -> String {
    if path == "~" {
        return home.to_string_lossy().to_string();
    }
    if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        return home.join(rest).to_string_lossy().to_string();
    }
    path.to_string()
}

pub fn resolve_agent_executable(
    runtime: AgentRuntime,
    configured_path: &str,
    platform: AgentSetupPlatform,
    home: &Path,
    env: &BTreeMap<String, String>,
) -> ExecutableProbe {
    let trimmed = configured_path.trim().to_string();
    if trimmed.is_empty() {
        let detected = find_default_executable(runtime, platform, home, env);
        return ExecutableProbe {
            runtime,
            configured_path: trimmed,
            status: AgentInstallStatus::Missing,
            resolved_path: None,
            detected_default_path: detected,
        };
    }

    if is_explicit_path(&trimmed) {
        let expanded = expand_tilde(&trimmed, home);
        if let Some(resolved) = which_in_env(&expanded, env, platform) {
            return ExecutableProbe {
                runtime,
                configured_path: trimmed,
                status: AgentInstallStatus::Installed,
                resolved_path: Some(resolved),
                detected_default_path: None,
            };
        }
        let detected = find_default_executable(runtime, platform, home, env);
        return ExecutableProbe {
            runtime,
            configured_path: trimmed,
            status: AgentInstallStatus::InvalidPath,
            resolved_path: None,
            detected_default_path: detected,
        };
    }

    if let Some(resolved) = which_in_env(&trimmed, env, platform).or_else(|| {
        fallback_agent_executable(
            runtime,
            Some(&trimmed),
            Some(platform),
            Some(home),
            Some(env),
        )
    }) {
        return ExecutableProbe {
            runtime,
            configured_path: trimmed,
            status: AgentInstallStatus::Installed,
            resolved_path: Some(resolved),
            detected_default_path: None,
        };
    }

    let detected = if is_default_command_name(runtime, &trimmed) {
        None
    } else {
        find_default_executable(runtime, platform, home, env)
    };
    ExecutableProbe {
        runtime,
        configured_path: trimmed,
        status: AgentInstallStatus::Missing,
        resolved_path: None,
        detected_default_path: detected,
    }
}

pub fn parse_version_output(stdout: &str, stderr: &str) -> Option<String> {
    let text = if !stdout.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    if text.is_empty() {
        return None;
    }
    if let Some(caps) = semver_re().captures(text) {
        let ver = caps.get(1)?.as_str();
        return Some(ver.chars().take(VERSION_TEXT_MAX_LENGTH).collect());
    }
    for line in text.lines() {
        let compact = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !compact.is_empty() {
            return Some(compact.chars().take(VERSION_TEXT_MAX_LENGTH).collect());
        }
    }
    None
}

pub fn probe_agent_version(resolved_path: &str, timeout_secs: f64) -> Option<String> {
    let env = current_env_map();
    probe_agent_version_with_env(resolved_path, timeout_secs, &env)
}

fn unwrap_npm_probe_command(resolved_path: &str, env: &BTreeMap<String, String>) -> Vec<String> {
    let path = Path::new(resolved_path);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if matches!(ext.as_deref(), Some("cmd" | "ps1")) {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase);
        if stem.as_deref() == Some("codex") {
            if let Ok(argv) = crate::codex::resolve_codex_command(&[resolved_path.to_string()], env)
            {
                return argv;
            }
        } else if stem.as_deref() == Some("claude") {
            if let Some(parent) = path.parent() {
                let native = parent
                    .join("node_modules")
                    .join("@anthropic-ai")
                    .join("claude-code")
                    .join("bin")
                    .join("claude.exe");
                if native.is_file() {
                    return vec![native.to_string_lossy().into_owned()];
                }
            }
        }
    }
    vec![resolved_path.to_string()]
}

pub fn probe_agent_version_with_env(
    resolved_path: &str,
    timeout_secs: f64,
    env: &BTreeMap<String, String>,
) -> Option<String> {
    let inferred_runtime = Path::new(resolved_path)
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(super::catalog::runtime_for_command_name);
    probe_agent_version_inner(inferred_runtime, resolved_path, timeout_secs, env)
}

pub fn probe_agent_version_for_runtime_with_env(
    runtime: AgentRuntime,
    resolved_path: &str,
    timeout_secs: f64,
    env: &BTreeMap<String, String>,
) -> Option<String> {
    probe_agent_version_inner(Some(runtime), resolved_path, timeout_secs, env)
}

fn probe_agent_version_inner(
    runtime: Option<AgentRuntime>,
    resolved_path: &str,
    timeout_secs: f64,
    env: &BTreeMap<String, String>,
) -> Option<String> {
    let clean_env = crate::process::sanitize_host_terminal_env(env);
    let argv = unwrap_npm_probe_command(resolved_path, &clean_env);
    let (program, prefix_args) = argv.split_first()?;
    let mut cmd = Command::new(program);
    cmd.args(prefix_args)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::process::apply_clean_std_env(&mut cmd, &clean_env);
    if runtime == Some(AgentRuntime::Antigravity) {
        cmd.env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().ok()?;
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let out_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = out_pipe.take() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let err_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = err_pipe.take() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let deadline = Instant::now() + Duration::from_secs_f64(timeout_secs.max(0.2));
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = out_handle.join();
                let _ = err_handle.join();
                return None;
            }
        }
    };
    let stdout = String::from_utf8_lossy(&out_handle.join().unwrap_or_default()).to_string();
    let stderr = String::from_utf8_lossy(&err_handle.join().unwrap_or_default()).to_string();
    if !status.success() {
        return None;
    }
    parse_version_output(&stdout, &stderr)
}

#[cfg(test)]
mod npm_probe_tests {
    use super::*;

    #[test]
    fn unwrap_npm_probe_command_handles_codex_and_claude_shims() {
        let dir = tempfile::tempdir().unwrap();
        let codex_ps1 = dir.path().join("codex.ps1");
        let node_exe = dir.path().join("node.exe");
        let codex_entry = dir
            .path()
            .join("node_modules")
            .join("@openai")
            .join("codex")
            .join("bin")
            .join("codex.js");
        std::fs::create_dir_all(codex_entry.parent().unwrap()).unwrap();
        std::fs::write(&codex_ps1, "# ps1").unwrap();
        std::fs::write(&node_exe, "node").unwrap();
        std::fs::write(&codex_entry, "// entry").unwrap();

        let claude_ps1 = dir.path().join("claude.ps1");
        let claude_exe = dir
            .path()
            .join("node_modules")
            .join("@anthropic-ai")
            .join("claude-code")
            .join("bin")
            .join("claude.exe");
        std::fs::create_dir_all(claude_exe.parent().unwrap()).unwrap();
        std::fs::write(&claude_ps1, "# ps1").unwrap();
        std::fs::write(&claude_exe, "exe").unwrap();

        let env = BTreeMap::new();
        assert_eq!(
            unwrap_npm_probe_command(&codex_ps1.to_string_lossy(), &env),
            vec![
                node_exe.to_string_lossy().into_owned(),
                codex_entry.to_string_lossy().into_owned(),
            ]
        );
        assert_eq!(
            unwrap_npm_probe_command(&claude_ps1.to_string_lossy(), &env),
            vec![claude_exe.to_string_lossy().into_owned()]
        );
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn probe_agent_version_with_env_strips_host_orca_terminal_vars() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let script = dir.path().join("fake-agent.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\n\
             if [ -n \"$ORCA_PANE_KEY\" ] || [ -n \"$TERM_PROGRAM\" ]; then\n\
               echo \"leaked-orca-env\" >&2\n\
               exit 1\n\
             fi\n\
             echo \"fake-agent 2.3.4\"\n",
        )
        .expect("write script");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("chmod script");

        let mut env = BTreeMap::new();
        env.insert("PATH".into(), "/usr/bin:/bin".into());
        env.insert("ORCA_PANE_KEY".into(), "pane-leak".into());
        env.insert("TERM_PROGRAM".into(), "Orca".into());
        env.insert("TERM_PROGRAM_VERSION".into(), "1.0.0".into());

        let version = probe_agent_version_with_env(&script.to_string_lossy(), 3.0, &env);
        assert_eq!(version.as_deref(), Some("2.3.4"));
    }

    #[test]
    fn probe_agent_version_sets_agy_disable_auto_update_only_for_antigravity() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let script = dir.path().join("env-check-agent.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\n\
             if [ \"$AGY_CLI_DISABLE_AUTO_UPDATE\" = \"true\" ]; then\n\
               echo \"agent 9.9.9\"\n\
             else\n\
               echo \"agent 1.0.0\"\n\
             fi\n",
        )
        .expect("write script");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("chmod script");

        let mut env = BTreeMap::new();
        env.insert("PATH".into(), "/usr/bin:/bin".into());

        assert_eq!(
            probe_agent_version_for_runtime_with_env(
                AgentRuntime::Antigravity,
                &script.to_string_lossy(),
                3.0,
                &env
            )
            .as_deref(),
            Some("9.9.9")
        );
        assert_eq!(
            probe_agent_version_for_runtime_with_env(
                AgentRuntime::Codex,
                &script.to_string_lossy(),
                3.0,
                &env
            )
            .as_deref(),
            Some("1.0.0")
        );
    }
}
