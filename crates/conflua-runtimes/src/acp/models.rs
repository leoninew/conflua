use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::traits::ModelInfo;

pub const EFFORT_ORDER: &[&str] = &[
    "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpModelOption {
    pub model_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_reasoning_effort: Option<String>,
    #[serde(default)]
    pub supported_reasoning_efforts: Vec<String>,
}

impl From<AcpModelOption> for ModelInfo {
    fn from(opt: AcpModelOption) -> Self {
        Self {
            model_id: opt.model_id,
            name: opt.name,
            description: String::new(),
            default_reasoning_effort: opt.default_reasoning_effort,
            supported_reasoning_efforts: opt.supported_reasoning_efforts,
            is_default: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpConfigOptionsSnapshot {
    pub current_model_id: Option<String>,
    pub current_thought_level: Option<String>,
    pub models: Vec<AcpModelOption>,
    pub thought_levels: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpSessionSummary {
    pub session_id: String,
    pub cwd: Option<String>,
    pub title: String,
    pub updated_at: Option<String>,
}

pub fn sort_efforts(efforts: Vec<String>) -> Vec<String> {
    let mut unique = Vec::new();
    for e in efforts {
        if !unique.contains(&e) {
            unique.push(e);
        }
    }
    unique.sort_by(|a, b| {
        let rank = |s: &str| {
            EFFORT_ORDER
                .iter()
                .position(|&x| x == s)
                .unwrap_or(EFFORT_ORDER.len())
        };
        (rank(a), a.as_str()).cmp(&(rank(b), b.as_str()))
    });
    unique
}

/// Parse ACP `configOptions` array into model & thought-level snapshots.
/// `thought_config_id` is `"thought_level"` for Antigravity and `"reasoning_effort"` for Grok.
pub fn parse_config_options(
    payload: Option<&Value>,
    thought_config_id: &str,
) -> Option<AcpConfigOptionsSnapshot> {
    let items = payload?.as_array()?;
    let mut current_model: Option<String> = None;
    let mut current_thought: Option<String> = None;
    let mut models: Vec<AcpModelOption> = Vec::new();
    let mut thought_levels: Vec<String> = Vec::new();
    let mut found_any = false;

    for entry in items {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let Some(config_id) = obj.get("id").and_then(Value::as_str) else {
            continue;
        };
        if config_id == "model" {
            found_any = true;
            if let Some(cur) = obj
                .get("currentValue")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                current_model = Some(cur.to_string());
            }
            if let Some(opts) = obj.get("options").and_then(Value::as_array) {
                for item in opts {
                    let Some(value) = item
                        .get("value")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    if models.iter().any(|m| m.model_id == value) {
                        continue;
                    }
                    let name = item
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(value);
                    models.push(AcpModelOption {
                        model_id: value.to_string(),
                        name: name.to_string(),
                        default_reasoning_effort: None,
                        supported_reasoning_efforts: Vec::new(),
                    });
                }
            }
        } else if config_id == thought_config_id {
            found_any = true;
            if let Some(cur) = obj
                .get("currentValue")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                current_thought = Some(cur.to_string());
            }
            if let Some(opts) = obj.get("options").and_then(Value::as_array) {
                for item in opts {
                    if let Some(value) = item
                        .get("value")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        if !thought_levels.iter().any(|t| t == value) {
                            thought_levels.push(value.to_string());
                        }
                    }
                }
            }
        }
    }

    if !found_any {
        return None;
    }
    Some(AcpConfigOptionsSnapshot {
        current_model_id: current_model,
        current_thought_level: current_thought,
        models,
        thought_levels: sort_efforts(thought_levels),
    })
}

pub fn merge_model_options(
    grouped: &[AcpModelOption],
    snapshot: Option<&AcpConfigOptionsSnapshot>,
) -> Vec<AcpModelOption> {
    let Some(snap) = snapshot.filter(|s| !s.models.is_empty()) else {
        return grouped.to_vec();
    };
    snap.models
        .iter()
        .map(|opt| {
            if let Some(matched) = grouped.iter().find(|g| g.model_id == opt.model_id) {
                AcpModelOption {
                    model_id: opt.model_id.clone(),
                    name: opt.name.clone(),
                    default_reasoning_effort: matched.default_reasoning_effort.clone(),
                    supported_reasoning_efforts: matched.supported_reasoning_efforts.clone(),
                }
            } else {
                opt.clone()
            }
        })
        .collect()
}
