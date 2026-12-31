use std::collections::{BTreeMap, HashSet};
use std::net::Ipv6Addr;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::domain_error::DomainError;

pub const ALLOWED_LANGUAGES: &[&str] = &["system", "zh-CN", "en"];
pub const ALLOWED_THEMES: &[&str] = &["system", "light", "dark"];
pub const ALLOWED_EXTERNAL_EDITORS: &[&str] = &["auto", "vscode", "cursor", "windsurf", "custom"];
pub const ALLOWED_CODEX_PERMISSIONS: &[&str] = &["full-access", "workspace-write", "read-only"];
pub const ALLOWED_ANTIGRAVITY_PERMISSIONS: &[&str] =
    &["full-access", "sandbox-auto", "accept-edits", "plan"];
pub const ALLOWED_GROK_PERMISSIONS: &[&str] = &["default", "full-access"];
pub const ALLOWED_CLAUDE_PERMISSIONS: &[&str] = &["full-access", "accept-edits", "default"];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentPreferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<String>>,
    #[serde(rename = "defaultModel", skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    #[serde(
        rename = "modelReasoningEfforts",
        skip_serializing_if = "Option::is_none"
    )]
    pub model_reasoning_efforts: Option<BTreeMap<String, String>>,
    #[serde(rename = "HTTPS_PROXY", skip_serializing_if = "Option::is_none")]
    pub https_proxy: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredAgentsPreferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codex: Option<AgentPreferences>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub antigravity: Option<AgentPreferences>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grok: Option<AgentPreferences>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claude: Option<AgentPreferences>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredRemoteAccessPreferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gate_url: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Persisted `preferences.json` model that tolerates and preserves unknown legacy fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredPreferences {
    #[serde(
        default = "default_system",
        deserialize_with = "deserialize_null_default_system"
    )]
    pub language: String,
    #[serde(
        default = "default_system",
        deserialize_with = "deserialize_null_default_system"
    )]
    pub theme: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agents: Option<StoredAgentsPreferences>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_editor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_editor_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_access: Option<StoredRemoteAccessPreferences>,
    /// Unknown/legacy top-level keys retained across load/update/save round-trips.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn default_system() -> String {
    "system".to_string()
}

fn deserialize_null_default_system<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let opt = Option::<String>::deserialize(deserializer)?;
    Ok(opt.unwrap_or_else(default_system))
}

impl Default for StoredPreferences {
    fn default() -> Self {
        Self {
            language: default_system(),
            theme: default_system(),
            user_name: None,
            agents: None,
            external_editor: None,
            external_editor_command: None,
            remote_access: None,
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PreferencesPatch {
    pub language: Option<String>,
    pub theme: Option<String>,
    pub user_name: Option<String>,
    pub external_editor: Option<String>,
    pub external_editor_command: Option<String>,
    pub agents: Option<StoredAgentsPreferences>,
}

fn validation_err(message: impl Into<String>) -> DomainError {
    DomainError::invalid_input("validation_error", message)
}

pub fn validate_language(value: &str) -> Result<String, DomainError> {
    if ALLOWED_LANGUAGES.contains(&value) {
        Ok(value.to_string())
    } else {
        Err(validation_err(
            "Language must be one of system, zh-CN, or en",
        ))
    }
}

pub fn validate_theme(value: &str) -> Result<String, DomainError> {
    if ALLOWED_THEMES.contains(&value) {
        Ok(value.to_string())
    } else {
        Err(validation_err(
            "Theme must be one of system, light, or dark",
        ))
    }
}

pub fn validate_external_editor(value: &str) -> Result<String, DomainError> {
    if ALLOWED_EXTERNAL_EDITORS.contains(&value) {
        Ok(value.to_string())
    } else {
        Err(validation_err(
            "External editor must be one of auto, vscode, cursor, windsurf, or custom",
        ))
    }
}

pub fn validate_user_name(value: &str) -> Result<String, DomainError> {
    if value.chars().any(|c| (c as u32) < 32) {
        return Err(validation_err("User name contains control characters"));
    }
    let trimmed = value.trim();
    if trimmed.chars().count() > 80 {
        return Err(validation_err("User name cannot exceed 80 characters"));
    }
    Ok(trimmed.to_string())
}

pub fn validate_external_editor_command(value: &str) -> Result<String, DomainError> {
    if value.chars().any(|c| (c as u32) < 32) {
        return Err(validation_err(
            "External editor command contains invalid control characters",
        ));
    }
    let trimmed = value.trim();
    if trimmed.chars().count() > 500 {
        return Err(validation_err("External editor command is too long"));
    }
    Ok(trimmed.to_string())
}

pub fn validate_agent_path(value: &str) -> Result<String, DomainError> {
    if value.contains(['\0', '\r', '\n']) {
        return Err(validation_err(
            "Agent executable path contains invalid control characters",
        ));
    }
    let stripped = value.trim();
    if stripped.is_empty() {
        return Err(validation_err("Agent executable path cannot be blank"));
    }
    if stripped.chars().count() > 500 {
        return Err(validation_err("Agent executable path is too long"));
    }
    Ok(stripped.to_string())
}

pub fn validate_agent_permission(runtime: &str, value: &str) -> Result<String, DomainError> {
    let allowed = match runtime {
        "codex" => ALLOWED_CODEX_PERMISSIONS,
        "antigravity" => ALLOWED_ANTIGRAVITY_PERMISSIONS,
        "grok" => ALLOWED_GROK_PERMISSIONS,
        "claude" => ALLOWED_CLAUDE_PERMISSIONS,
        _ => {
            return Err(validation_err(format!(
                "Unsupported agent runtime: {runtime}"
            )))
        }
    };
    if allowed.contains(&value) {
        Ok(value.to_string())
    } else {
        Err(validation_err(format!(
            "Invalid permission for {runtime} agent"
        )))
    }
}

pub fn validate_agent_models(values: &[String]) -> Result<Vec<String>, DomainError> {
    if values.len() > 200 {
        return Err(validation_err("At most 200 agent models are allowed"));
    }
    let mut seen = HashSet::with_capacity(values.len());
    let mut normalized = Vec::with_capacity(values.len());
    for value in values {
        if value.contains(['\0', '\r', '\n']) {
            return Err(validation_err(
                "Agent model IDs contain invalid control characters",
            ));
        }
        let model = value.trim();
        if model.is_empty() || model.chars().count() > 256 {
            return Err(validation_err(
                "Agent model IDs must contain between 1 and 256 characters",
            ));
        }
        if seen.insert(model.to_string()) {
            normalized.push(model.to_string());
        }
    }
    Ok(normalized)
}

pub fn validate_agent_default_model(value: &str) -> Result<String, DomainError> {
    if value.contains(['\0', '\r', '\n']) {
        return Err(validation_err(
            "Agent default model contains invalid control characters",
        ));
    }
    let model = value.trim();
    if model.is_empty() {
        return Ok(String::new());
    }
    if model.chars().count() > 256 {
        return Err(validation_err(
            "Agent default model must contain between 1 and 256 characters",
        ));
    }
    Ok(model.to_string())
}

pub fn validate_agent_model_reasoning_efforts(
    values: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, DomainError> {
    if values.len() > 200 {
        return Err(validation_err(
            "At most 200 model reasoning effort entries are allowed",
        ));
    }
    let mut normalized = BTreeMap::new();
    for (raw_model, raw_effort) in values {
        if raw_model.chars().any(|c| (c as u32) < 32) {
            return Err(validation_err(
                "Agent model IDs contain invalid control characters",
            ));
        }
        let model = raw_model.trim();
        if model.is_empty() || model.chars().count() > 256 {
            return Err(validation_err(
                "Agent model IDs must contain between 1 and 256 characters",
            ));
        }
        if raw_effort.chars().any(|c| (c as u32) < 32) {
            return Err(validation_err(
                "Model reasoning effort contains invalid control characters",
            ));
        }
        let effort = raw_effort.trim();
        if effort.is_empty() {
            continue;
        }
        if effort.chars().any(char::is_whitespace) || effort.chars().count() > 64 {
            return Err(validation_err(
                "Model reasoning effort must be 1 to 64 non-whitespace characters",
            ));
        }
        normalized.insert(model.to_string(), effort.to_string());
    }
    Ok(normalized)
}

/// Look up persisted agent preferences by runtime name (`codex`/`antigravity`/`grok`/`claude`).
pub fn agent_prefs_for<'a>(
    prefs: &'a StoredPreferences,
    runtime: &str,
) -> Option<&'a AgentPreferences> {
    let agents = prefs.agents.as_ref()?;
    match runtime.trim().to_ascii_lowercase().as_str() {
        "codex" => agents.codex.as_ref(),
        "antigravity" | "agy" => agents.antigravity.as_ref(),
        "grok" => agents.grok.as_ref(),
        "claude" | "claude-code" => agents.claude.as_ref(),
        _ => None,
    }
}

/// Resolve the effective default model for an agent given its selectable models.
/// - Empty selectable list: `None`.
/// - `configured_default` present in `selectable_models`: that model.
/// - Otherwise: the first selectable/enabled model.
pub fn resolve_effective_default_model<'a>(
    selectable_models: &'a [String],
    configured_default: Option<&str>,
) -> Option<&'a str> {
    if selectable_models.is_empty() {
        return None;
    }
    if let Some(configured) = configured_default.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = selectable_models.iter().find(|m| m.as_str() == configured) {
            return Some(found.as_str());
        }
    }
    Some(selectable_models[0].as_str())
}

/// Resolve the effective default reasoning effort for a model:
/// 1. `configured_effort` (if supported)
/// 2. `"high"` (if supported)
/// 3. `upstream_default` (if supported)
/// 4. first supported effort
///
/// Returns `None` when `supported_efforts` is empty.
pub fn resolve_effective_reasoning_effort(
    supported_efforts: &[String],
    upstream_default: Option<&str>,
    configured_effort: Option<&str>,
) -> Option<String> {
    if supported_efforts.is_empty() {
        return None;
    }
    if let Some(cfg) = configured_effort.map(str::trim).filter(|s| !s.is_empty()) {
        if supported_efforts.iter().any(|e| e == cfg) {
            return Some(cfg.to_string());
        }
    }
    if supported_efforts.iter().any(|e| e == "high") {
        return Some("high".to_string());
    }
    if let Some(up) = upstream_default.map(str::trim).filter(|s| !s.is_empty()) {
        if supported_efforts.iter().any(|e| e == up) {
            return Some(up.to_string());
        }
    }
    Some(supported_efforts[0].clone())
}

/// Resolve the reasoning effort to apply when resuming or cold-starting a managed session:
/// priority: `stored_session_effort` > `configured_model_effort` > `"high"` (if supported).
/// When `supported_efforts` is non-empty, candidates must match `supported_efforts`; otherwise
/// returns the first non-empty candidate among `stored_session_effort` / `configured_model_effort`
/// so dynamic runtimes (e.g. Grok ACP) can validate after session open.
pub fn resolve_resume_reasoning_effort(
    stored_session_effort: Option<&str>,
    configured_model_effort: Option<&str>,
    supported_efforts: &[String],
) -> Option<String> {
    let stored = stored_session_effort
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let configured = configured_model_effort
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if supported_efforts.is_empty() {
        return stored.or(configured).map(ToOwned::to_owned);
    }
    for candidate in [stored, configured, Some("high")].into_iter().flatten() {
        if supported_efforts.iter().any(|e| e == candidate) {
            return Some(candidate.to_string());
        }
    }
    None
}

fn validate_port(port_str: &str) -> bool {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    matches!(port_str.parse::<u16>(), Ok(p) if p != 0)
}

fn validate_hostname(host: &str) -> bool {
    if host.is_empty() || host.contains(['[', ']', ':', '/', '@', '?', '#', '\\', '%']) {
        return false;
    }
    if host.chars().any(|c| {
        c.is_whitespace()
            || c.is_control()
            || matches!(
                c,
                ',' | ';' | '"' | '\'' | '<' | '>' | '{' | '}' | '|' | '^' | '`'
            )
    }) {
        return false;
    }
    true
}

pub fn validate_https_proxy(value: &str) -> Result<String, DomainError> {
    const MSG: &str = "HTTPS proxy must be an HTTP(S) URL containing only a host and optional port";
    if value.chars().any(|c| (c as u32) < 32) {
        return Err(validation_err(MSG));
    }
    let proxy = value.trim();
    if proxy.is_empty() {
        return Ok(String::new());
    }
    if proxy.chars().count() > 500 || proxy.chars().any(|c| c.is_whitespace() || (c as u32) < 32) {
        return Err(validation_err(MSG));
    }
    if proxy
        .chars()
        .any(|c| matches!(c, '@' | '?' | '#' | '\\' | '%'))
    {
        return Err(validation_err(MSG));
    }
    let Some((scheme, rest)) = proxy.split_once("://") else {
        return Err(validation_err(MSG));
    };
    let scheme_lower = scheme.to_ascii_lowercase();
    if scheme_lower != "http" && scheme_lower != "https" {
        return Err(validation_err(MSG));
    }
    let (authority, path_after_slash) = match rest.split_once('/') {
        Some((auth, tail)) => (auth, Some(tail)),
        None => (rest, None),
    };
    // Only empty path or single trailing "/" is allowed (no non-root path or "//").
    if let Some(tail) = path_after_slash {
        if !tail.is_empty() {
            return Err(validation_err(MSG));
        }
    }
    if authority.is_empty() {
        return Err(validation_err(MSG));
    }
    if let Some(after_open) = authority.strip_prefix('[') {
        let Some((ipv6_str, after_close)) = after_open.split_once(']') else {
            return Err(validation_err(MSG));
        };
        if ipv6_str.parse::<Ipv6Addr>().is_err() {
            return Err(validation_err(MSG));
        }
        if !after_close.is_empty() {
            let Some(port_str) = after_close.strip_prefix(':') else {
                return Err(validation_err(MSG));
            };
            if !validate_port(port_str) {
                return Err(validation_err(MSG));
            }
        }
    } else if let Some((host, port_str)) = authority.split_once(':') {
        if !validate_hostname(host) || !validate_port(port_str) {
            return Err(validation_err(MSG));
        }
    } else if !validate_hostname(authority) {
        return Err(validation_err(MSG));
    }
    Ok(proxy.to_string())
}

fn validate_agent_section_patch(
    runtime: &str,
    section: AgentPreferences,
) -> Result<AgentPreferences, DomainError> {
    if !section.extra.is_empty() {
        return Err(validation_err(format!(
            "Unknown field in {runtime} agent preferences"
        )));
    }
    if section.path.is_none()
        && section.permission.is_none()
        && section.models.is_none()
        && section.default_model.is_none()
        && section.model_reasoning_efforts.is_none()
        && section.https_proxy.is_none()
    {
        return Err(validation_err(format!(
            "At least one {runtime} preference is required"
        )));
    }
    Ok(AgentPreferences {
        path: section
            .path
            .as_deref()
            .map(validate_agent_path)
            .transpose()?,
        permission: section
            .permission
            .as_deref()
            .map(|p| validate_agent_permission(runtime, p))
            .transpose()?,
        models: section
            .models
            .as_deref()
            .map(validate_agent_models)
            .transpose()?,
        default_model: section
            .default_model
            .as_deref()
            .map(validate_agent_default_model)
            .transpose()?,
        model_reasoning_efforts: section
            .model_reasoning_efforts
            .as_ref()
            .map(validate_agent_model_reasoning_efforts)
            .transpose()?,
        https_proxy: section
            .https_proxy
            .as_deref()
            .map(validate_https_proxy)
            .transpose()?,
        extra: Map::new(),
    })
}

fn validate_agents_patch(
    agents: StoredAgentsPreferences,
) -> Result<StoredAgentsPreferences, DomainError> {
    if !agents.extra.is_empty() {
        return Err(validation_err("Unknown agent preference section"));
    }
    if agents.codex.is_none()
        && agents.antigravity.is_none()
        && agents.grok.is_none()
        && agents.claude.is_none()
    {
        return Err(validation_err(
            "At least one agent preference section is required",
        ));
    }
    Ok(StoredAgentsPreferences {
        codex: agents
            .codex
            .map(|s| validate_agent_section_patch("codex", s))
            .transpose()?,
        antigravity: agents
            .antigravity
            .map(|s| validate_agent_section_patch("antigravity", s))
            .transpose()?,
        grok: agents
            .grok
            .map(|s| validate_agent_section_patch("grok", s))
            .transpose()?,
        claude: agents
            .claude
            .map(|s| validate_agent_section_patch("claude", s))
            .transpose()?,
        extra: Map::new(),
    })
}

impl PreferencesPatch {
    /// Validate and normalize a preferences update patch to match
    /// `src/conflua/application/dto/preferences.py` (`UpdatePreferences`).
    pub fn validate_and_normalize(self) -> Result<Self, DomainError> {
        if self.language.is_none()
            && self.theme.is_none()
            && self.user_name.is_none()
            && self.external_editor.is_none()
            && self.external_editor_command.is_none()
            && self.agents.is_none()
        {
            return Err(validation_err("At least one preference is required"));
        }
        Ok(Self {
            language: self
                .language
                .as_deref()
                .map(validate_language)
                .transpose()?,
            theme: self.theme.as_deref().map(validate_theme).transpose()?,
            user_name: self
                .user_name
                .as_deref()
                .map(validate_user_name)
                .transpose()?,
            external_editor: self
                .external_editor
                .as_deref()
                .map(validate_external_editor)
                .transpose()?,
            external_editor_command: self
                .external_editor_command
                .as_deref()
                .map(validate_external_editor_command)
                .transpose()?,
            agents: self.agents.map(validate_agents_patch).transpose()?,
        })
    }
}

pub fn merge_agent_prefs(
    existing: Option<AgentPreferences>,
    patch: Option<AgentPreferences>,
) -> Option<AgentPreferences> {
    match (existing, patch) {
        (None, None) => None,
        (Some(old), None) => Some(old),
        (None, Some(mut new)) => {
            if new.default_model.as_deref().is_some_and(str::is_empty) {
                new.default_model = None;
            }
            if new
                .model_reasoning_efforts
                .as_ref()
                .is_some_and(BTreeMap::is_empty)
            {
                new.model_reasoning_efforts = None;
            }
            Some(new)
        }
        (Some(mut old), Some(new)) => {
            let patch_set_non_empty_default =
                new.default_model.as_deref().is_some_and(|s| !s.is_empty());
            if new.path.is_some() {
                old.path = new.path;
            }
            if new.permission.is_some() {
                old.permission = new.permission;
            }
            let updated_models = new.models.clone();
            if new.models.is_some() {
                old.models = new.models;
            }
            if let Some(dm) = new.default_model {
                old.default_model = if dm.is_empty() { None } else { Some(dm) };
            }
            if let Some(efforts) = new.model_reasoning_efforts {
                old.model_reasoning_efforts = if efforts.is_empty() {
                    None
                } else {
                    Some(efforts)
                };
            }
            if !patch_set_non_empty_default {
                if let (Some(models), Some(dm)) =
                    (updated_models.as_ref(), old.default_model.as_ref())
                {
                    if !models.is_empty() && !models.iter().any(|m| m == dm) {
                        old.default_model = None;
                    }
                }
            }
            if new.https_proxy.is_some() {
                old.https_proxy = new.https_proxy;
            }
            for (k, v) in new.extra {
                old.extra.insert(k, v);
            }
            Some(old)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn preserves_unknown_legacy_fields_on_roundtrip() {
        let raw = json!({
            "language": "en",
            "theme": "dark",
            "legacyFlag": true,
            "nestedLegacy": { "foo": "bar" },
            "agents": {
                "codex": {
                    "path": "codex",
                    "unknownAgentKey": 123
                },
                "futureRuntime": { "enabled": true }
            }
        });
        let parsed: StoredPreferences = serde_json::from_value(raw).unwrap();
        assert_eq!(parsed.language, "en");
        assert_eq!(parsed.extra.get("legacyFlag"), Some(&json!(true)));
        let serialized = serde_json::to_value(&parsed).unwrap();
        assert_eq!(serialized["legacyFlag"], true);
        assert_eq!(serialized["nestedLegacy"]["foo"], "bar");
        assert_eq!(serialized["agents"]["codex"]["unknownAgentKey"], 123);
        assert_eq!(serialized["agents"]["futureRuntime"]["enabled"], true);
    }

    #[test]
    fn validates_and_normalizes_valid_preferences_patches() {
        let patch = PreferencesPatch {
            language: Some("zh-CN".into()),
            theme: Some("dark".into()),
            user_name: Some("  Alice  ".into()),
            external_editor: Some("vscode".into()),
            external_editor_command: Some("  code --wait  ".into()),
            agents: Some(StoredAgentsPreferences {
                codex: Some(AgentPreferences {
                    path: Some("  /usr/local/bin/codex  ".into()),
                    permission: Some("workspace-write".into()),
                    models: Some(vec!["  gpt-5  ".into(), "gpt-5".into(), "o3".into()]),
                    https_proxy: Some("  http://127.0.0.1:7890  ".into()),
                    ..Default::default()
                }),
                antigravity: Some(AgentPreferences {
                    permission: Some("plan".into()),
                    https_proxy: Some("http://[::1]:8080/".into()),
                    ..Default::default()
                }),
                grok: Some(AgentPreferences {
                    permission: Some("default".into()),
                    https_proxy: Some(String::new()),
                    ..Default::default()
                }),
                claude: Some(AgentPreferences {
                    permission: Some("accept-edits".into()),
                    https_proxy: Some("https://proxy.example.com:8443".into()),
                    ..Default::default()
                }),
                ..Default::default()
            }),
        };
        let normalized = patch.validate_and_normalize().expect("valid patch");
        assert_eq!(normalized.user_name.as_deref(), Some("Alice"));
        assert_eq!(
            normalized.external_editor_command.as_deref(),
            Some("code --wait")
        );
        let codex = normalized.agents.as_ref().unwrap().codex.as_ref().unwrap();
        assert_eq!(codex.path.as_deref(), Some("/usr/local/bin/codex"));
        assert_eq!(
            codex.models.as_ref().unwrap(),
            &vec!["gpt-5".to_string(), "o3".to_string()]
        );
        assert_eq!(codex.https_proxy.as_deref(), Some("http://127.0.0.1:7890"));
    }

    #[test]
    fn rejects_invalid_preferences_and_proxies_with_validation_error() {
        // Empty patch
        let err = PreferencesPatch::default()
            .validate_and_normalize()
            .unwrap_err();
        assert_eq!(err.code, "validation_error");
        assert_eq!(err.http_status(), 422);

        // Bad enums & lengths & control chars
        assert!(validate_language("fr").is_err());
        assert!(validate_theme("neon").is_err());
        assert!(validate_external_editor("vim").is_err());
        assert!(validate_user_name(&"a".repeat(81)).is_err());
        assert!(validate_user_name("hi\x07there").is_err());
        assert!(validate_external_editor_command(&"x".repeat(501)).is_err());
        assert!(validate_external_editor_command("code\n--wait").is_err());
        assert!(validate_agent_path("   ").is_err());
        assert!(validate_agent_path("codex\x00").is_err());
        assert!(validate_agent_permission("codex", "plan").is_err());
        assert!(validate_agent_permission("claude", "read-only").is_err());
        assert!(validate_agent_models(&vec!["m".into(); 201]).is_err());
        assert!(validate_agent_models(&["  ".into()]).is_err());
        assert!(validate_agent_models(&["bad\nmodel".into()]).is_err());

        // Bad HTTPS_PROXY values
        for bad in [
            "ftp://127.0.0.1:21",
            "socks5://127.0.0.1:1080",
            "127.0.0.1:7890",
            "http://user:pass@127.0.0.1:7890",
            "http://127.0.0.1:7890/path",
            "http://127.0.0.1:7890//",
            "http://127.0.0.1:7890?a=1",
            "http://127.0.0.1:7890#frag",
            "http://127.0.0.1:7890\\x",
            "http://127.0.0.1:7890%20",
            "http://127.0.0.1:0",
            "http://127.0.0.1:70000",
            "http://127.0.0.1:abc",
            "http://127.0.0.1:",
            "http://:7890",
            "http://",
            "http://127.0.0.1:7890 extra",
            "http://127.0.0.1:7890\n",
        ] {
            let err = validate_https_proxy(bad).expect_err(&format!("must reject {bad:?}"));
            assert_eq!(err.code, "validation_error");
        }
    }

    #[test]
    fn validates_and_merges_default_model_and_reasoning_efforts() {
        assert_eq!(validate_agent_default_model("  ").unwrap(), "");
        assert_eq!(
            validate_agent_default_model("  gemini-helium  ").unwrap(),
            "gemini-helium"
        );
        assert!(validate_agent_default_model("bad\nmodel").is_err());
        assert!(validate_agent_default_model(&"a".repeat(257)).is_err());

        let mut efforts = BTreeMap::new();
        efforts.insert("  gpt-5  ".into(), "  xhigh  ".into());
        efforts.insert("drop-me".into(), "   ".into());
        let norm = validate_agent_model_reasoning_efforts(&efforts).unwrap();
        assert_eq!(norm.len(), 1);
        assert_eq!(norm.get("gpt-5").map(String::as_str), Some("xhigh"));

        let mut bad_efforts = BTreeMap::new();
        bad_efforts.insert("gpt-5".into(), "super high".into());
        assert!(validate_agent_model_reasoning_efforts(&bad_efforts).is_err());

        let existing = AgentPreferences {
            models: Some(vec!["a".into(), "b".into()]),
            default_model: Some("b".into()),
            model_reasoning_efforts: Some(BTreeMap::from([("b".into(), "xhigh".into())])),
            ..Default::default()
        };
        // Updating models to non-empty list excluding current default clears defaultModel.
        let cleared = merge_agent_prefs(
            Some(existing.clone()),
            Some(AgentPreferences {
                models: Some(vec!["a".into(), "c".into()]),
                ..Default::default()
            }),
        )
        .unwrap();
        assert_eq!(cleared.default_model, None);
        assert_eq!(
            cleared
                .model_reasoning_efforts
                .as_ref()
                .and_then(|m| m.get("b"))
                .map(String::as_str),
            Some("xhigh")
        );

        // Passing empty map clears all reasoning effort overrides.
        let cleared_efforts = merge_agent_prefs(
            Some(existing),
            Some(AgentPreferences {
                default_model: Some(String::new()),
                model_reasoning_efforts: Some(BTreeMap::new()),
                ..Default::default()
            }),
        )
        .unwrap();
        assert_eq!(cleared_efforts.default_model, None);
        assert_eq!(cleared_efforts.model_reasoning_efforts, None);
    }

    #[test]
    fn resolves_effective_default_model_and_reasoning_efforts() {
        let empty: Vec<String> = Vec::new();
        assert_eq!(resolve_effective_default_model(&empty, Some("m1")), None);

        let single = vec!["only-model".to_string()];
        assert_eq!(
            resolve_effective_default_model(&single, None),
            Some("only-model")
        );
        assert_eq!(
            resolve_effective_default_model(&single, Some("other")),
            Some("only-model")
        );

        let multi = vec!["m1".to_string(), "m2".to_string()];
        assert_eq!(resolve_effective_default_model(&multi, None), Some("m1"));
        assert_eq!(
            resolve_effective_default_model(&multi, Some("m2")),
            Some("m2")
        );
        assert_eq!(
            resolve_effective_default_model(&multi, Some("m3")),
            Some("m1")
        );

        let levels = vec!["low".into(), "medium".into(), "high".into(), "xhigh".into()];
        assert_eq!(
            resolve_effective_reasoning_effort(&levels, Some("medium"), None).as_deref(),
            Some("high")
        );
        assert_eq!(
            resolve_effective_reasoning_effort(&levels, Some("medium"), Some("xhigh")).as_deref(),
            Some("xhigh")
        );
        assert_eq!(
            resolve_effective_reasoning_effort(&levels, Some("medium"), Some("bogus")).as_deref(),
            Some("high")
        );

        let no_high = vec!["low".into(), "medium".into()];
        assert_eq!(
            resolve_effective_reasoning_effort(&no_high, Some("medium"), None).as_deref(),
            Some("medium")
        );
        assert_eq!(
            resolve_effective_reasoning_effort(&no_high, None, None).as_deref(),
            Some("low")
        );
        assert_eq!(
            resolve_effective_reasoning_effort(&[], Some("medium"), Some("high")),
            None
        );

        // Resume precedence: stored > configured > "high" > None
        assert_eq!(
            resolve_resume_reasoning_effort(Some("low"), Some("xhigh"), &levels).as_deref(),
            Some("low")
        );
        assert_eq!(
            resolve_resume_reasoning_effort(Some("invalid"), Some("xhigh"), &levels).as_deref(),
            Some("xhigh")
        );
        assert_eq!(
            resolve_resume_reasoning_effort(None, Some("invalid"), &levels).as_deref(),
            Some("high")
        );
        assert_eq!(resolve_resume_reasoning_effort(None, None, &no_high), None);
        // Empty supported list passes through stored/configured for dynamic ACP validation
        assert_eq!(
            resolve_resume_reasoning_effort(Some("low"), Some("high"), &[]).as_deref(),
            Some("low")
        );
        assert_eq!(
            resolve_resume_reasoning_effort(None, Some("high"), &[]).as_deref(),
            Some("high")
        );
        assert_eq!(resolve_resume_reasoning_effort(None, None, &[]), None);
    }
}
