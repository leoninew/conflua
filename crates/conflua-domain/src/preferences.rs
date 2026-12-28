use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentPreferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<String>>,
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
    #[serde(default = "default_system")]
    pub language: String,
    #[serde(default = "default_system")]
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

pub fn merge_agent_prefs(
    existing: Option<AgentPreferences>,
    patch: Option<AgentPreferences>,
) -> Option<AgentPreferences> {
    match (existing, patch) {
        (None, None) => None,
        (Some(old), None) => Some(old),
        (None, Some(new)) => Some(new),
        (Some(mut old), Some(new)) => {
            if new.path.is_some() {
                old.path = new.path;
            }
            if new.permission.is_some() {
                old.permission = new.permission;
            }
            if new.models.is_some() {
                old.models = new.models;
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
}
