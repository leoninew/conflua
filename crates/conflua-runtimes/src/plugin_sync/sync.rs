use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use conflua_domain::models::AgentRuntime;
use serde_json::{Map, Value};

use crate::agent_setup::{detect_platform, resolve_agent_executable, which_in_env};
use crate::process::https_proxy_overrides;

use super::host_cli::HostCli;
use super::staging::{
    canonical_compare_path, has_bundled_plugin, is_link_or_junction, join_posix_rel,
    normalize_native_path, normalize_reported_path, stage_bundled_plugin, sync_directory_in_place,
    tree_digest, validate_conflua_marketplace, AGY_PLUGIN_MANIFEST, CLAUDE_PLUGIN_MANIFEST,
    CLAUDE_PLUGIN_MCP, CODEX_PLUGIN_MANIFEST, CODEX_PLUGIN_MCP, CONFLUA_MARKETPLACE,
    CONFLUA_PLUGIN_DIR,
};

pub const DEFAULT_PLUGIN_SYNC_HOST_TIMEOUT: Duration = Duration::from_secs(45);
pub const DEFAULT_PLUGIN_SYNC_COMMAND_TIMEOUT: Duration = Duration::from_secs(8);

const SELECTOR: &str = "conflua@conflua-local";
const AGY_LOCK_RETRIES: usize = 3;
const AGY_LOCK_TOKENS: &[&str] = &[
    "access is denied",
    "being used by another process",
    "in use by another process",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginSyncHost {
    Codex,
    Agy,
    Claude,
    Grok,
}

impl PluginSyncHost {
    pub const ALL: [Self; 4] = [Self::Codex, Self::Agy, Self::Claude, Self::Grok];

    pub fn from_runtime(runtime: AgentRuntime) -> Self {
        match runtime {
            AgentRuntime::Codex => Self::Codex,
            AgentRuntime::Antigravity => Self::Agy,
            AgentRuntime::Claude => Self::Claude,
            AgentRuntime::Grok => Self::Grok,
        }
    }

    pub fn to_runtime(self) -> AgentRuntime {
        match self {
            Self::Codex => AgentRuntime::Codex,
            Self::Agy => AgentRuntime::Antigravity,
            Self::Claude => AgentRuntime::Claude,
            Self::Grok => AgentRuntime::Grok,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Agy => "agy",
            Self::Claude => "claude",
            Self::Grok => "grok",
        }
    }

    pub fn manifest_rel_path(self) -> &'static str {
        match self {
            Self::Codex => CODEX_PLUGIN_MANIFEST,
            Self::Agy => AGY_PLUGIN_MANIFEST,
            Self::Claude | Self::Grok => CLAUDE_PLUGIN_MANIFEST,
        }
    }
}

/// Callback returning `(configured_command_or_path, https_proxy)` for a given `AgentRuntime`.
pub type HostRuntimeResolver = Arc<dyn Fn(AgentRuntime) -> (String, String) + Send + Sync>;

#[derive(Clone)]
pub struct PluginSyncConfig {
    pub resources_root: PathBuf,
    pub user_root: PathBuf,
    pub mcp_command: String,
    pub mcp_args: Vec<String>,
    pub host_timeout: Duration,
    pub command_timeout: Duration,
    pub resolve_host_prefs: HostRuntimeResolver,
}

impl PluginSyncConfig {
    pub fn resolve_mcp_command_string(cli_executable: &str) -> String {
        let trimmed = cli_executable.trim();
        if trimmed.is_empty() {
            return "conflua".to_string();
        }
        let path = Path::new(trimmed);
        if path.is_absolute() {
            return trimmed.to_string();
        }
        if trimmed.contains('/') || trimmed.contains('\\') {
            if let Ok(cwd) = std::env::current_dir() {
                return cwd.join(path).to_string_lossy().into_owned();
            }
            return trimmed.to_string();
        }
        let env = crate::shell_env::cached_hydrated_env();
        which_in_env(trimmed, env, detect_platform()).unwrap_or_else(|| trimmed.to_string())
    }
}

fn parse_three_part_version(value: Option<&Value>) -> Option<(u64, u64, u64)> {
    let raw = value?.as_str()?.trim();
    let mut parts = raw.split('.');
    let parse_part = |part: &str| -> Option<u64> {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        if part.len() > 1 && part.starts_with('0') {
            return None;
        }
        part.parse().ok()
    };
    let major = parse_part(parts.next()?)?;
    let minor = parse_part(parts.next()?)?;
    let patch = parse_part(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn expect_object(value: &Value) -> Result<&Map<String, Value>, String> {
    value
        .as_object()
        .ok_or_else(|| "Expected a plugin JSON object".to_string())
}

fn expect_records(value: Option<&Value>) -> Result<Vec<Map<String, Value>>, String> {
    let Some(arr) = value.and_then(Value::as_array) else {
        return Err("Expected a list of host plugin records".to_string());
    };
    arr.iter()
        .map(|item| expect_object(item).cloned())
        .collect()
}

fn expect_unique(
    mut records: Vec<Map<String, Value>>,
) -> Result<Option<Map<String, Value>>, String> {
    if records.len() > 1 {
        return Err("Host reported duplicate Conflua records".to_string());
    }
    Ok(records.pop())
}

fn extract_mcp_spec(server: Option<&Value>) -> Option<(String, Option<Vec<String>>)> {
    let obj = server?.as_object()?;
    let command = obj.get("command")?.as_str()?.trim();
    if command.is_empty() {
        return None;
    }
    let args = obj.get("args").and_then(Value::as_array).and_then(|items| {
        items
            .iter()
            .map(|v| v.as_str().map(ToOwned::to_owned))
            .collect::<Option<Vec<_>>>()
    });
    Some((command.to_string(), args))
}

fn read_mcp_spec(config_file: &Path) -> Option<(String, Option<Vec<String>>)> {
    if !config_file.is_file() {
        return None;
    }
    let raw = fs::read(config_file).ok()?;
    let val: Value = serde_json::from_slice(&raw).ok()?;
    let servers = val.as_object()?.get("mcpServers")?.as_object()?;
    extract_mcp_spec(servers.get("conflua"))
}

fn needs_mcp_spec_repair(
    spec: Option<&(String, Option<Vec<String>>)>,
    expected_args: &[String],
) -> bool {
    let Some((command, args)) = spec else {
        return false;
    };
    let candidate = normalize_reported_path(Some(&Value::String(command.clone())));
    let Some(candidate) = candidate else {
        return false;
    };
    if !candidate.is_absolute() {
        return true;
    }
    if !candidate.is_file() {
        return true;
    }
    args.as_deref() != Some(expected_args)
}

pub(crate) fn needs_same_version_mcp_repair(
    host: PluginSyncHost,
    installed: &Map<String, Value>,
    expected_command: &str,
    expected_args: &[String],
) -> bool {
    if host == PluginSyncHost::Agy {
        return false;
    }
    let Some(expected_cli) = normalize_reported_path(Some(&Value::String(expected_command.into())))
    else {
        return false;
    };
    if !expected_cli.is_absolute() || !expected_cli.is_file() {
        return false;
    }

    match host {
        PluginSyncHost::Claude => {
            let inline_spec = installed
                .get("mcpServers")
                .and_then(Value::as_object)
                .and_then(|servers| extract_mcp_spec(servers.get("conflua")));
            if let Some((ref command, ref args)) = inline_spec {
                let Some(candidate) =
                    normalize_reported_path(Some(&Value::String(command.clone())))
                else {
                    return false;
                };
                if !candidate.is_absolute() {
                    return true;
                }
                if !candidate.is_file() {
                    return true;
                }
                if let Some(ref present_args) = args {
                    return present_args.as_slice() != expected_args;
                }
            }
            for key in ["readFromFolder", "installPath"] {
                let Some(folder) = normalize_reported_path(installed.get(key)) else {
                    continue;
                };
                if !folder.is_absolute() {
                    continue;
                }
                if let Some(spec) = read_mcp_spec(&join_posix_rel(&folder, CLAUDE_PLUGIN_MCP)) {
                    return needs_mcp_spec_repair(Some(&spec), expected_args);
                }
            }
            inline_spec.is_some()
        }
        PluginSyncHost::Codex => {
            let Some(source_path) = installed
                .get("source")
                .and_then(Value::as_object)
                .and_then(|s| normalize_reported_path(s.get("path")))
            else {
                return false;
            };
            if !source_path.is_absolute() {
                return false;
            }
            if !source_path.is_dir() {
                return true;
            }
            let spec = read_mcp_spec(&join_posix_rel(&source_path, CODEX_PLUGIN_MCP));
            needs_mcp_spec_repair(spec.as_ref(), expected_args)
        }
        PluginSyncHost::Grok => {
            let Some(install_path) = normalize_reported_path(installed.get("path")) else {
                return false;
            };
            if !install_path.is_absolute() {
                return false;
            }
            if !install_path.is_dir() {
                return true;
            }
            let spec = read_mcp_spec(&join_posix_rel(&install_path, CLAUDE_PLUGIN_MCP));
            needs_mcp_spec_repair(spec.as_ref(), expected_args)
        }
        PluginSyncHost::Agy => false,
    }
}

fn installed_plugin_dir(host: PluginSyncHost, installed: &Map<String, Value>) -> Option<PathBuf> {
    match host {
        PluginSyncHost::Agy | PluginSyncHost::Grok => {
            normalize_reported_path(installed.get("path"))
        }
        PluginSyncHost::Codex => installed
            .get("source")
            .and_then(Value::as_object)
            .and_then(|s| normalize_reported_path(s.get("path"))),
        PluginSyncHost::Claude => {
            for key in ["readFromFolder", "installPath"] {
                if let Some(folder) = normalize_reported_path(installed.get(key)) {
                    if folder.is_absolute() && folder.is_dir() {
                        return Some(folder);
                    }
                }
            }
            None
        }
    }
}

fn needs_same_version_content_repair(
    host: PluginSyncHost,
    installed: &Map<String, Value>,
    resources: &Path,
) -> bool {
    let Some(installed_dir) = installed_plugin_dir(host, installed) else {
        return false;
    };
    if !installed_dir.is_absolute()
        || is_link_or_junction(&installed_dir)
        || !installed_dir.is_dir()
    {
        return false;
    }
    let installed_skills = installed_dir.join("skills");
    let bundled_skills = join_posix_rel(resources, CONFLUA_PLUGIN_DIR).join("skills");
    if is_link_or_junction(&installed_skills)
        || !installed_skills.is_dir()
        || !bundled_skills.is_dir()
    {
        return false;
    }
    match (tree_digest(&installed_skills), tree_digest(&bundled_skills)) {
        (Ok(a), Ok(b)) => a != b,
        _ => false,
    }
}

fn grok_config_path(installed: &Map<String, Value>, host: &HostCli) -> Option<PathBuf> {
    if let Some(install_path) = normalize_reported_path(installed.get("path")) {
        if install_path.is_absolute()
            && install_path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                == Some("installed-plugins")
        {
            if let Some(grok_home) = install_path.parent().and_then(Path::parent) {
                return Some(grok_home.join("config.toml"));
            }
        }
    }
    let merged = host.merged_env();
    if let Some(grok_home) = merged.get("GROK_HOME") {
        let trimmed = grok_home.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join("config.toml"));
        }
    }
    None
}

fn grok_enabled(installed: &Map<String, Value>, host: &HostCli) -> Option<bool> {
    if let Some(enabled) = installed.get("enabled").and_then(Value::as_bool) {
        return Some(enabled);
    }
    if installed
        .get("status")
        .and_then(Value::as_str)
        .is_some_and(|s| s.eq_ignore_ascii_case("disabled"))
    {
        return Some(false);
    }
    let config_path = grok_config_path(installed, host)?;
    let raw = fs::read_to_string(&config_path).ok()?;
    let data: toml::Value = toml::from_str(&raw).ok()?;
    let plugins = data.get("plugins")?.as_table()?;
    let contains_conflua = |key: &str| {
        plugins
            .get(key)
            .and_then(toml::Value::as_array)
            .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some("conflua")))
    };
    let is_enabled = contains_conflua("enabled");
    let is_disabled = contains_conflua("disabled");
    if is_disabled && !is_enabled {
        Some(false)
    } else if is_enabled && !is_disabled {
        Some(true)
    } else {
        None
    }
}

fn installed_enabled(
    host_kind: PluginSyncHost,
    installed: &Map<String, Value>,
    host: &HostCli,
) -> Result<Option<bool>, String> {
    if host_kind == PluginSyncHost::Grok {
        return Ok(grok_enabled(installed, host));
    }
    let enabled = installed
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| "Host did not report the Conflua plugin's enabled state".to_string())?;
    Ok(Some(enabled))
}

fn codex_config_path(host: &HostCli) -> Option<PathBuf> {
    let env = host.merged_env();
    let codex_home = env
        .get("CODEX_HOME")
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(dir) = codex_home {
        return Some(PathBuf::from(dir).join("config.toml"));
    }
    let home = env
        .get("HOME")
        .or_else(|| env.get("USERPROFILE"))
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    Some(PathBuf::from(home).join(".codex").join("config.toml"))
}

fn codex_heal_missing_marketplace(
    host: &HostCli,
    resources: &Path,
    stage_root: &Path,
    mcp_command: &str,
    mcp_args: &[String],
    bundled: &str,
) -> Result<Option<PathBuf>, String> {
    let Some(config_path) = codex_config_path(host) else {
        return Ok(None);
    };
    let Ok(raw) = fs::read_to_string(&config_path) else {
        return Ok(None);
    };
    let Ok(data) = toml::from_str::<toml::Value>(&raw) else {
        return Ok(None);
    };
    let Some(entry) = data
        .get("marketplaces")
        .and_then(toml::Value::as_table)
        .and_then(|m| m.get(CONFLUA_MARKETPLACE))
        .and_then(toml::Value::as_table)
    else {
        return Ok(None);
    };
    if entry.get("source_type").and_then(toml::Value::as_str) != Some("local") {
        return Ok(None);
    }
    let Some(old_stage_str) = entry.get("source").and_then(toml::Value::as_str) else {
        return Ok(None);
    };
    let Some(old_stage) = normalize_reported_path(Some(&Value::String(old_stage_str.to_string())))
    else {
        return Ok(None);
    };
    if !old_stage.is_absolute() || old_stage.exists() {
        return Ok(None);
    }
    let stage = stage_bundled_plugin(resources, stage_root, mcp_command, mcp_args, bundled)?;
    tracing::warn!(
        marketplace = CONFLUA_MARKETPLACE,
        missing_path = %old_stage.display(),
        repointed_to = %stage.display(),
        "codex marketplace points to missing path; repointing to staged marketplace"
    );
    host.write_codex_config(
        &format!("marketplaces.{CONFLUA_MARKETPLACE}.source"),
        Value::String(stage.to_string_lossy().into_owned()),
    )?;
    Ok(Some(stage))
}

fn installed_plugin(host: &HostCli) -> Result<Option<Map<String, Value>>, String> {
    match host.host {
        PluginSyncHost::Codex => {
            let payload = host.query(&["plugin", "list", "--marketplace", CONFLUA_MARKETPLACE])?;
            let obj = expect_object(&payload)?;
            let records = expect_records(obj.get("installed"))?;
            let matching = records
                .into_iter()
                .filter(|r| {
                    r.get("pluginId").and_then(Value::as_str) == Some(SELECTOR)
                        && r.get("name").and_then(Value::as_str) == Some("conflua")
                        && r.get("marketplaceName").and_then(Value::as_str)
                            == Some(CONFLUA_MARKETPLACE)
                })
                .collect();
            expect_unique(matching)
        }
        PluginSyncHost::Claude => {
            let payload = host.query(&["plugin", "list"])?;
            let records = if let Some(obj) = payload.as_object() {
                expect_records(obj.get("plugins"))?
            } else {
                expect_records(Some(&payload))?
            };
            let matching = records
                .into_iter()
                .filter(|r| {
                    r.get("id").and_then(Value::as_str) == Some(SELECTOR)
                        && r.get("scope").and_then(Value::as_str) == Some("user")
                })
                .collect();
            expect_unique(matching)
        }
        PluginSyncHost::Agy | PluginSyncHost::Grok => {
            let payload = host.query(&["plugin", "list"])?;
            let records = if let Some(obj) = payload.as_object() {
                expect_records(obj.get("plugins"))?
            } else {
                expect_records(Some(&payload))?
            };
            let matching = records
                .into_iter()
                .filter(|r| r.get("name").and_then(Value::as_str) == Some("conflua"))
                .collect();
            expect_unique(matching)
        }
    }
}

fn codex_install(host: &HostCli, stage: &Path, enabled: Option<bool>) -> Result<(), String> {
    let payload = host.query(&["plugin", "marketplace", "list"])?;
    let obj = expect_object(&payload)?;
    let marketplaces = expect_records(obj.get("marketplaces"))?;
    let registration = expect_unique(
        marketplaces
            .into_iter()
            .filter(|r| r.get("name").and_then(Value::as_str) == Some(CONFLUA_MARKETPLACE))
            .collect(),
    )?;

    let stage = normalize_native_path(stage);
    let stage_str = stage.to_string_lossy().into_owned();
    let stage_cmp = canonical_compare_path(&stage);

    if let Some(reg) = registration {
        let Some(old_stage) = normalize_reported_path(reg.get("root")) else {
            return Err("Codex reported an invalid local marketplace root".to_string());
        };
        if !old_stage.is_absolute() {
            return Err("Codex reported an invalid local marketplace root".to_string());
        }
        let old_cmp = canonical_compare_path(&old_stage);
        if old_cmp != stage_cmp {
            if old_stage.exists() {
                validate_conflua_marketplace(&old_stage, false)?;
            }
            host.write_codex_config(
                &format!("marketplaces.{CONFLUA_MARKETPLACE}.source"),
                Value::String(stage_str),
            )?;
        }
    } else {
        host.run(&["plugin", "marketplace", "add", &stage_str, "--json"])?;
    }

    if enabled == Some(false) {
        let restore_budget = host.command_timeout.saturating_mul(2);
        host.timeout(restore_budget)?;
        let add_res = host.run_with_reserve(&["plugin", "add", SELECTOR, "--json"], restore_budget);
        let restore_res =
            host.write_codex_config(&format!("plugins.{SELECTOR}.enabled"), Value::Bool(false));
        add_res?;
        restore_res?;
    } else {
        host.run(&["plugin", "add", SELECTOR, "--json"])?;
    }
    Ok(())
}

fn validate_agy_in_place_target(installed: Option<&Map<String, Value>>) -> Option<PathBuf> {
    let target = normalize_reported_path(installed?.get("path"))?;
    if !target.is_absolute() || target.file_name().and_then(|n| n.to_str()) != Some("conflua") {
        return None;
    }
    if is_link_or_junction(&target) || !target.is_dir() {
        return None;
    }
    let manifest_path = join_posix_rel(&target, AGY_PLUGIN_MANIFEST);
    let manifest_parent = manifest_path.parent()?;
    if is_link_or_junction(manifest_parent)
        || is_link_or_junction(&manifest_path)
        || !manifest_path.is_file()
    {
        return None;
    }
    let raw = fs::read(&manifest_path).ok()?;
    let manifest: Value = serde_json::from_slice(&raw).ok()?;
    if manifest.get("name").and_then(Value::as_str) != Some("conflua") {
        return None;
    }
    Some(target)
}

pub(crate) fn is_agy_windows_lock_error(error: &str, is_windows: bool) -> bool {
    if !is_windows {
        return false;
    }
    let lower = error.to_ascii_lowercase();
    AGY_LOCK_TOKENS.iter().any(|token| lower.contains(token))
}

fn has_agy_retry_budget(host: &HostCli, delay: Duration) -> bool {
    let remaining = host.deadline.saturating_duration_since(Instant::now());
    remaining > delay + Duration::from_millis(500)
}

pub(crate) fn agy_install_with_platform(
    host: &HostCli,
    plugin: &Path,
    installed: Option<&Map<String, Value>>,
    enabled: Option<bool>,
    is_windows: bool,
) -> Result<(), String> {
    let plugin = normalize_native_path(plugin);
    let plugin_str = plugin.to_string_lossy().into_owned();
    host.run(&["plugin", "validate", &plugin_str])?;

    let mut last_lock_error: Option<String> = None;
    for attempt in 0..=AGY_LOCK_RETRIES {
        match host.run_detailed(&["plugin", "install", &plugin_str]) {
            Ok(_) => {
                last_lock_error = None;
                break;
            }
            Err(err) => {
                let is_lock = is_agy_windows_lock_error(&err.message, is_windows)
                    || is_agy_windows_lock_error(&err.raw_output, is_windows);
                if !is_lock {
                    return Err(err.message);
                }
                last_lock_error = Some(err.message);
                if attempt < AGY_LOCK_RETRIES {
                    let delay = Duration::from_millis(250 * (attempt as u64 + 1));
                    if has_agy_retry_budget(host, delay) {
                        thread::sleep(delay);
                        continue;
                    }
                }
                break;
            }
        }
    }

    if let Some(lock_err) = last_lock_error {
        let Some(target) = validate_agy_in_place_target(installed) else {
            return Err(lock_err);
        };
        tracing::warn!(
            target = %target.display(),
            "agy plugin install hit a Windows directory lock; syncing in place"
        );
        sync_directory_in_place(&plugin, &target)?;
    }

    if let Some(expected_enabled) = enabled {
        if let Some(refreshed) = installed_plugin(host)? {
            if refreshed.get("enabled").and_then(Value::as_bool) != Some(expected_enabled) {
                let action = if expected_enabled {
                    "enable"
                } else {
                    "disable"
                };
                host.run(&["plugin", action, "conflua"])?;
            }
        }
    }
    Ok(())
}

fn claude_install(
    host: &HostCli,
    stage: &Path,
    installed: Option<&Map<String, Value>>,
    same_version_repair: bool,
    enabled: Option<bool>,
) -> Result<(), String> {
    let payload = host.query(&["plugin", "marketplace", "list"])?;
    let records = expect_records(Some(&payload))?;
    let registration = expect_unique(
        records
            .into_iter()
            .filter(|r| r.get("name").and_then(Value::as_str) == Some(CONFLUA_MARKETPLACE))
            .collect(),
    )?;

    let stage = normalize_native_path(stage);
    let stage_str = stage.to_string_lossy().into_owned();
    let stage_cmp = canonical_compare_path(&stage);
    let mut old_stage_cmp: Option<PathBuf> = None;

    if let Some(reg) = registration {
        let is_dir_source = reg.get("source").and_then(Value::as_str) == Some("directory");
        let Some(old_stage) = normalize_reported_path(reg.get("path")) else {
            return Err("Claude reported an unexpected Conflua marketplace source".to_string());
        };
        if !is_dir_source {
            return Err("Claude reported an unexpected Conflua marketplace source".to_string());
        }
        if !old_stage.is_absolute() {
            return Err("Claude reported a relative Conflua marketplace source".to_string());
        }
        let cmp = canonical_compare_path(&old_stage);
        if cmp != stage_cmp && old_stage.exists() {
            validate_conflua_marketplace(&old_stage, true)?;
        }
        old_stage_cmp = Some(cmp);
    }

    if old_stage_cmp.as_ref() != Some(&stage_cmp) {
        host.run(&[
            "plugin",
            "marketplace",
            "add",
            &stage_str,
            "--scope",
            "user",
        ])?;
    }

    if same_version_repair && installed.is_some() {
        host.run(&["plugin", "uninstall", SELECTOR, "--scope", "user"])?;
        host.run(&["plugin", "install", SELECTOR, "--scope", "user"])?;
        if enabled == Some(false) {
            host.run(&["plugin", "disable", SELECTOR, "--scope", "user"])?;
        }
    } else {
        let action = if installed.is_none() {
            "install"
        } else {
            "update"
        };
        host.run(&["plugin", action, SELECTOR, "--scope", "user"])?;
    }
    Ok(())
}

fn grok_install(
    host: &HostCli,
    plugin: &Path,
    installed: Option<&Map<String, Value>>,
    same_version_repair: bool,
    enabled: Option<bool>,
) -> Result<(), String> {
    let plugin = normalize_native_path(plugin);
    let plugin_str = plugin.to_string_lossy().into_owned();
    let plugin_cmp = canonical_compare_path(&plugin);
    host.run(&["plugin", "validate", &plugin_str])?;

    if let Some(inst) = installed {
        let Some(source) = normalize_reported_path(inst.get("source")) else {
            return Err("Grok reported an unexpected Conflua plugin source".to_string());
        };
        if !source.is_absolute() {
            return Err("Grok reported an unexpected Conflua plugin source".to_string());
        }
        if !same_version_repair && canonical_compare_path(&source) == plugin_cmp {
            host.run(&["plugin", "update", "conflua"])?;
            if enabled == Some(false) {
                host.run(&["plugin", "disable", "conflua"])?;
            }
            return Ok(());
        }
        host.run(&["plugin", "uninstall", "conflua", "--confirm", "--keep-data"])?;
    }

    host.run(&["plugin", "install", &plugin_str, "--trust"])?;
    if enabled == Some(false) {
        host.run(&["plugin", "disable", "conflua"])?;
    }
    Ok(())
}

pub(crate) fn sync_host_with_cli(
    host: &HostCli,
    resources: &Path,
    stage_root: &Path,
    mcp_command: &str,
    mcp_args: &[String],
) -> Result<(), String> {
    let manifest_path = join_posix_rel(
        &join_posix_rel(resources, CONFLUA_PLUGIN_DIR),
        host.host.manifest_rel_path(),
    );
    let manifest_raw = fs::read(&manifest_path)
        .map_err(|err| format!("read bundled manifest {}: {err}", manifest_path.display()))?;
    let manifest_val: Value = serde_json::from_slice(&manifest_raw)
        .map_err(|err| format!("parse bundled manifest {}: {err}", manifest_path.display()))?;
    let bundled = expect_object(&manifest_val)?
        .get("version")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let bundled_version = parse_three_part_version(
        bundled
            .as_deref()
            .map(|s| Value::String(s.to_string()))
            .as_ref(),
    );
    let (Some(bundled), Some(bundled_version)) = (bundled, bundled_version) else {
        return Err("Invalid bundled Conflua plugin version".to_string());
    };

    let mut stage: Option<PathBuf> = None;
    let mut codex_marketplace_healed = false;
    let installed = match installed_plugin(host) {
        Ok(inst) => inst,
        Err(err) if host.host == PluginSyncHost::Codex => {
            let healed = codex_heal_missing_marketplace(
                host,
                resources,
                stage_root,
                mcp_command,
                mcp_args,
                &bundled,
            )?;
            if let Some(healed_stage) = healed {
                stage = Some(healed_stage);
                codex_marketplace_healed = true;
                installed_plugin(host)?
            } else {
                return Err(err);
            }
        }
        Err(err) => return Err(err),
    };

    let mut enabled: Option<bool> = None;
    let mut same_version_repair = false;
    if let Some(ref inst) = installed {
        let reported_ver = inst.get("folderVersion").or_else(|| inst.get("version"));
        let Some(installed_version) = parse_three_part_version(reported_ver) else {
            tracing::warn!(
                host = host.host.as_str(),
                "Conflua plugin has an unreadable version; skipping sync"
            );
            return Ok(());
        };
        if installed_version > bundled_version {
            tracing::info!(
                host = host.host.as_str(),
                version = %bundled,
                "Conflua plugin version already satisfies bundled version"
            );
            return Ok(());
        }
        if installed_version == bundled_version {
            let mcp_repair = codex_marketplace_healed
                || needs_same_version_mcp_repair(host.host, inst, mcp_command, mcp_args);
            let content_repair = needs_same_version_content_repair(host.host, inst, resources);
            if mcp_repair || content_repair {
                same_version_repair = true;
                let reason = if mcp_repair {
                    "a stale MCP path"
                } else {
                    "updated bundled skills"
                };
                tracing::info!(
                    host = host.host.as_str(),
                    version = %bundled,
                    reason,
                    "Conflua plugin needs same-version refresh"
                );
            } else {
                tracing::info!(
                    host = host.host.as_str(),
                    version = %bundled,
                    "Conflua plugin version already satisfies bundled version"
                );
                return Ok(());
            }
        }
        enabled = installed_enabled(host.host, inst, host)?;
    }

    let stage = match stage {
        Some(existing) => existing,
        None => stage_bundled_plugin(resources, stage_root, mcp_command, mcp_args, &bundled)?,
    };

    let staged_plugin_dir = join_posix_rel(&stage, CONFLUA_PLUGIN_DIR);

    match host.host {
        PluginSyncHost::Codex => codex_install(host, &stage, enabled)?,
        PluginSyncHost::Claude => claude_install(
            host,
            &stage,
            installed.as_ref(),
            same_version_repair,
            enabled,
        )?,
        PluginSyncHost::Grok => grok_install(
            host,
            &staged_plugin_dir,
            installed.as_ref(),
            same_version_repair,
            enabled,
        )?,
        PluginSyncHost::Agy => agy_install_with_platform(
            host,
            &staged_plugin_dir,
            installed.as_ref(),
            enabled,
            cfg!(windows),
        )?,
    }

    let refreshed = installed_plugin(host)?;
    if host.host == PluginSyncHost::Grok {
        if let Some(ref inst) = refreshed {
            let expected_plugin = canonical_compare_path(&staged_plugin_dir);
            let confirmed_source = normalize_reported_path(inst.get("source"))
                .map(|p| canonical_compare_path(&p))
                .is_some_and(|p| p == expected_plugin);
            if !confirmed_source {
                return Err("Grok did not confirm the staged Conflua plugin source".to_string());
            }
        }
    }

    let refreshed_version = refreshed.as_ref().and_then(|r| {
        r.get("folderVersion")
            .or_else(|| r.get("version"))
            .and_then(Value::as_str)
    });
    let refreshed_enabled = refreshed.as_ref().and_then(|r| {
        if host.host == PluginSyncHost::Grok {
            grok_enabled(r, host)
        } else {
            r.get("enabled").and_then(Value::as_bool)
        }
    });

    if refreshed.is_none()
        || refreshed_version != Some(bundled.as_str())
        || (enabled.is_some() && refreshed_enabled != enabled)
    {
        return Err(
            "Host did not confirm the Conflua plugin version and enabled state".to_string(),
        );
    }

    tracing::info!(
        host = host.host.as_str(),
        version = %bundled,
        "Conflua plugin synchronized"
    );
    Ok(())
}

/// Synchronize a single host synchronously (isolated error logging; never panics or propagates).
pub fn sync_host_plugin_blocking(host_kind: PluginSyncHost, config: &PluginSyncConfig) -> bool {
    let hydrated_env = crate::shell_env::cached_hydrated_env();
    let home = hydrated_env
        .get("HOME")
        .or_else(|| hydrated_env.get("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| config.user_root.clone());
    sync_host_plugin_blocking_with_env(host_kind, config, &home, hydrated_env)
}

pub(crate) fn sync_host_plugin_blocking_with_env(
    host_kind: PluginSyncHost,
    config: &PluginSyncConfig,
    home: &Path,
    env_for_lookup: &BTreeMap<String, String>,
) -> bool {
    let runtime = host_kind.to_runtime();
    let (configured_path, https_proxy) = (config.resolve_host_prefs)(runtime);
    let default_cmd = host_kind.as_str();
    let effective_path = if configured_path.trim().is_empty() {
        default_cmd
    } else {
        configured_path.trim()
    };

    let platform = detect_platform();
    let mut resolved =
        resolve_agent_executable(runtime, effective_path, platform, home, env_for_lookup)
            .resolved_path;
    if resolved.is_none() && effective_path != default_cmd {
        resolved = resolve_agent_executable(runtime, default_cmd, platform, home, env_for_lookup)
            .resolved_path;
    }
    let Some(executable) = resolved else {
        tracing::info!(
            host = host_kind.as_str(),
            "Skipping Conflua plugin synchronization for unavailable host"
        );
        return false;
    };

    let mut env: BTreeMap<String, String> = https_proxy_overrides(&https_proxy);
    // Preserve custom user_root creation so child CLI `cwd` always exists.
    let _ = fs::create_dir_all(&config.user_root);
    let host_cli = HostCli {
        host: host_kind,
        executable,
        cwd: config.user_root.clone(),
        env: std::mem::take(&mut env),
        deadline: Instant::now() + config.host_timeout,
        command_timeout: config.command_timeout,
    };

    let stage_root = config.user_root.join("plugin-stage");
    match sync_host_with_cli(
        &host_cli,
        &config.resources_root,
        &stage_root,
        &config.mcp_command,
        &config.mcp_args,
    ) {
        Ok(()) => true,
        Err(err) => {
            tracing::warn!(
                host = host_kind.as_str(),
                error = %err,
                "Conflua plugin synchronization failed"
            );
            false
        }
    }
}

/// Spawn a single detached background thread to synchronize the bundled plugin for `runtime`.
pub fn sync_host_plugin_async(runtime: AgentRuntime, config: PluginSyncConfig) -> bool {
    if !has_bundled_plugin(&config.resources_root) {
        tracing::debug!(
            resources = %config.resources_root.display(),
            "Skipping Conflua plugin synchronization; bundled plugin missing"
        );
        return false;
    }
    let host = PluginSyncHost::from_runtime(runtime);
    let name = format!("conflua-plugin-sync-{}", host.as_str());
    match thread::Builder::new().name(name).spawn(move || {
        sync_host_plugin_blocking(host, &config);
    }) {
        Ok(_) => true,
        Err(err) => {
            tracing::warn!(
                host = host.as_str(),
                error = %err,
                "failed to spawn plugin sync worker thread"
            );
            false
        }
    }
}

/// Spawn isolated background threads to synchronize the bundled plugin across all four hosts
/// (`codex`, `agy`, `claude`, `grok`).
pub fn start_plugin_sync(config: PluginSyncConfig) -> bool {
    if !has_bundled_plugin(&config.resources_root) {
        tracing::debug!(
            resources = %config.resources_root.display(),
            "Skipping Conflua plugin synchronization; bundled plugin missing"
        );
        return false;
    }
    for host in PluginSyncHost::ALL {
        let host_cfg = config.clone();
        let name = format!("conflua-plugin-sync-{}", host.as_str());
        if let Err(err) = thread::Builder::new().name(name).spawn(move || {
            sync_host_plugin_blocking(host, &host_cfg);
        }) {
            tracing::warn!(
                host = host.as_str(),
                error = %err,
                "failed to spawn plugin sync worker thread"
            );
        }
    }
    true
}
