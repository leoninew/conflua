pub mod agy;
pub mod channel;
pub mod codex;
pub mod delivery;
pub mod hook;
pub mod image;
pub mod inbox;
pub mod member;
pub mod message;
pub mod preferences;
pub mod queue;
pub mod room;
pub mod session;
pub mod task;
pub mod worktree;

use clap::ValueEnum;
use serde_json::Value;

use crate::client::{ApiResult, ConfluaClientError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    Text,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum AgentRuntimeArg {
    Codex,
    Antigravity,
    Grok,
    Claude,
}

impl AgentRuntimeArg {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
            Self::Grok => "grok",
            Self::Claude => "claude",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum HostingModeArg {
    Managed,
    External,
}

impl HostingModeArg {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Managed => "managed",
            Self::External => "external",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TaskStatusArg {
    Todo,
    #[value(name = "in_progress")]
    InProgress,
    Blocked,
    Done,
    Cancelled,
}

impl TaskStatusArg {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::InProgress => "in_progress",
            Self::Blocked => "blocked",
            Self::Done => "done",
            Self::Cancelled => "cancelled",
        }
    }
}

pub fn validate_keyword(keyword: &str) -> Result<String, String> {
    if keyword.chars().count() > 200 {
        Err("最多 200 字符".to_string())
    } else {
        Ok(keyword.to_string())
    }
}

pub fn validate_positive_i64(raw: &str) -> Result<i64, String> {
    let val = raw
        .parse::<i64>()
        .map_err(|_| format!("'{raw}' is not a valid integer"))?;
    if val < 1 {
        Err(format!("{val} is not in the range x>=1"))
    } else {
        Ok(val)
    }
}

pub fn validate_non_negative_i64(raw: &str) -> Result<i64, String> {
    let val = raw
        .parse::<i64>()
        .map_err(|_| format!("'{raw}' is not a valid integer"))?;
    if val < 0 {
        Err(format!("{val} is not in the range x>=0"))
    } else {
        Ok(val)
    }
}

pub fn validate_limit(raw: &str) -> Result<i64, String> {
    let val = raw
        .parse::<i64>()
        .map_err(|_| format!("'{raw}' is not a valid integer"))?;
    if !(1..=200).contains(&val) {
        Err(format!("{val} is not in the range 1<=x<=200"))
    } else {
        Ok(val)
    }
}

pub fn emit_success(result: &ApiResult, output: OutputFormat) {
    match output {
        OutputFormat::Json => {
            let serialized = serde_json::to_string_pretty(&result.to_json_envelope())
                .expect("ApiResult serializes cleanly");
            println!("{serialized}");
        }
        OutputFormat::Text => {
            let lines = text_lines(&result.data, 0);
            if !lines.is_empty() {
                println!("{}", lines.join("\n"));
            }
        }
    }
}

pub fn emit_failure(failure: &ConfluaClientError, output: OutputFormat) {
    match output {
        OutputFormat::Json => {
            let serialized = serde_json::to_string_pretty(&failure.to_json_envelope()).unwrap_or_else(
                |_| {
                    r#"{"requestId":null,"error":{"code":"internal_error","message":"serialization failed"}}"#
                        .to_string()
                },
            );
            eprintln!("{serialized}");
        }
        OutputFormat::Text => {
            eprintln!("{}", failure.message());
            let mut details = serde_json::Map::new();
            for key in ["outcome", "sessionId", "memberId", "bindings", "recovery"] {
                if let Some(val) = failure.error.get(key) {
                    details.insert(key.to_string(), val.clone());
                }
            }
            if !details.is_empty() {
                let lines = text_lines(&Value::Object(details), 0);
                if !lines.is_empty() {
                    eprintln!("{}", lines.join("\n"));
                }
            }
        }
    }
}

fn text_value(value: &Value) -> String {
    match value {
        Value::Null => "-".to_string(),
        Value::Bool(true) => "是".to_string(),
        Value::Bool(false) => "否".to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn text_lines(value: &Value, indent: usize) -> Vec<String> {
    let prefix = " ".repeat(indent);
    match value {
        Value::Object(map) => {
            if map.is_empty() {
                return vec![format!("{prefix}（无数据）")];
            }
            let mut lines = Vec::new();
            for (key, item) in map {
                if item.is_object() || item.is_array() {
                    lines.push(format!("{prefix}{key}:"));
                    lines.extend(text_lines(item, indent + 2));
                } else {
                    lines.push(format!("{prefix}{key}: {}", text_value(item)));
                }
            }
            lines
        }
        Value::Array(items) => {
            if items.is_empty() {
                return vec![format!("{prefix}（无数据）")];
            }
            let mut lines = Vec::new();
            for item in items {
                if item.is_object() || item.is_array() {
                    lines.push(format!("{prefix}-"));
                    lines.extend(text_lines(item, indent + 2));
                } else {
                    lines.push(format!("{prefix}- {}", text_value(item)));
                }
            }
            lines
        }
        other => vec![format!("{prefix}{}", text_value(other))],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn text_lines_renders_session_close_not_found_clearly() {
        let data = json!({
            "sessionId": "0194f1c1-1111-7000-8000-000000000001",
            "status": "not_found",
        });
        assert_eq!(
            text_lines(&data, 0),
            vec![
                "sessionId: 0194f1c1-1111-7000-8000-000000000001",
                "status: not_found",
            ]
        );
    }
}
