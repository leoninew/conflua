use serde_json::Value;

use crate::inline_skills::{make_codex_skill_id, make_mcp_server_id};
use crate::traits::{
    CatalogIssue, McpServerOption, McpToolOption, ModelInfo, RuntimeError, RuntimeKind,
    RuntimeResult, SessionInfo, SessionStatus, SkillOption,
};

pub const CODEX_SOURCE_KINDS: &[&str] = &[
    "cli",
    "vscode",
    "exec",
    "appServer",
    "subAgent",
    "subAgentReview",
    "subAgentCompact",
    "subAgentThreadSpawn",
    "subAgentOther",
    "unknown",
];

pub const CODEX_SESSION_MISSING_MESSAGE: &str =
    "Codex 会话已不存在（未产生对话的会话不会持久化，重启后会自动清除且无法恢复），请解绑或添加会话";

const LEGACY_DELIVERY_FIELDS: &[&str] = &["channelId: ", "messageSeq: ", "sender: ", "recipient: "];

/// Map Conflua permission mode to Codex `(approvalPolicy, sandbox)`.
pub fn permission_policy(permission: &str) -> (&'static str, &'static str) {
    match permission.trim() {
        "workspace-write" => ("on-request", "workspace-write"),
        "read-only" => ("on-request", "read-only"),
        _ => ("never", "danger-full-access"),
    }
}

/// Detect Codex `-32600` `"thread not loaded: <id>"` error so callers can resume lazily.
pub fn is_thread_not_loaded_error(err: &RuntimeError, thread_id: &str) -> bool {
    matches!(
        err,
        RuntimeError::RpcRejected { code: -32600, message, .. }
        if message == &format!("thread not loaded: {thread_id}")
    )
}

/// Detect Codex JSON-RPC error indicating no rollout file exists on disk for a thread.
pub fn is_no_rollout_error(err: &RuntimeError) -> bool {
    matches!(
        err,
        RuntimeError::RpcRejected { message, .. }
        if message.to_ascii_lowercase().contains("no rollout found")
    )
}

/// Detect Codex JSON-RPC error for an empty thread that has not been materialized yet.
pub fn is_unmaterialized_thread_error(err: &RuntimeError) -> bool {
    matches!(
        err,
        RuntimeError::RpcRejected { message, .. }
        if message.to_ascii_lowercase().contains("not materialized yet")
    )
}

/// Compare two Codex session IDs, normalizing valid UUID representations.
pub fn same_session_id(left: &str, right: &str) -> bool {
    let l = left.trim();
    let r = right.trim();
    match (uuid::Uuid::parse_str(l), uuid::Uuid::parse_str(r)) {
        (Ok(a), Ok(b)) => a == b,
        _ => l == r,
    }
}

/// Normalize a session ID for map keying (canonical lowercase UUID when parseable).
pub fn canonical_session_id_key(id: &str) -> String {
    let trimmed = id.trim();
    uuid::Uuid::parse_str(trimmed)
        .map(|u| u.to_string())
        .unwrap_or_else(|_| trimmed.to_string())
}

/// Normalize a workspace path lexically for cross-platform equality comparison,
/// matching Python `normalize_workspace_identity`.
pub fn normalize_workspace_identity(path: &str) -> String {
    let trimmed = path.trim().replace('\\', "/");
    if trimmed.is_empty() {
        return String::new();
    }
    let bytes = trimmed.as_bytes();
    let is_windows_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let (prefix, rest) = if is_windows_drive {
        let drive = trimmed[..2].to_ascii_lowercase();
        let after = trimmed[2..].trim_start_matches('/');
        (format!("{drive}/"), after)
    } else if trimmed.starts_with('/') {
        ("/".to_string(), trimmed.trim_start_matches('/'))
    } else {
        (String::new(), trimmed.as_str())
    };
    let mut parts: Vec<&str> = Vec::new();
    for seg in rest.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            if !parts.is_empty() && parts.last() != Some(&"..") {
                parts.pop();
            } else if prefix.is_empty() {
                parts.push("..");
            }
        } else {
            parts.push(seg);
        }
    }
    let joined = format!("{prefix}{}", parts.join("/"));
    if is_windows_drive {
        joined.to_ascii_lowercase()
    } else {
        joined
    }
}

/// Compare two workspace paths, tolerating macOS/Unix symlink aliases (e.g. `/var` vs `/private/var`).
pub fn workspace_paths_match(left: &str, right: &str) -> bool {
    if normalize_workspace_identity(left) == normalize_workspace_identity(right) {
        return true;
    }
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Match requested model name against a parsed Codex session (`model` or `provider/model`).
pub fn model_matches(requested: &str, session: &SessionInfo) -> bool {
    let Some(actual) = session.model.as_deref() else {
        return false;
    };
    let req = requested.trim();
    req == actual || req == format!("{}/{actual}", session.provider)
}

/// Fill missing session metadata from top-level `thread/start` or `thread/resume` response fields.
pub fn apply_thread_envelope(envelope: &Value, info: &mut SessionInfo) {
    if info.reasoning_effort.is_none() {
        if let Some(effort) = envelope
            .get("reasoningEffort")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            info.reasoning_effort = Some(effort.to_string());
        }
    }
    if info.model.is_none() {
        if let Some(model) = envelope
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            info.model = Some(model.to_string());
        }
    }
    if info.cwd.is_none() {
        if let Some(cwd) = envelope
            .get("cwd")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            info.cwd = Some(cwd.to_string());
        }
    }
    let thread_has_provider = info
        .extra
        .get("modelProvider")
        .and_then(Value::as_str)
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    if !thread_has_provider {
        if let Some(provider) = envelope
            .get("modelProvider")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            info.provider = provider.to_string();
        }
    }
}

/// Parse a `thread/start`, `thread/resume`, or `thread/read` response envelope into `SessionInfo`.
pub fn parse_thread_response(
    payload: &Value,
    max_name_length: usize,
    archived: bool,
) -> RuntimeResult<SessionInfo> {
    let thread = payload.get("thread").unwrap_or(payload);
    let mut info = parse_session(thread, max_name_length, archived)?;
    apply_thread_envelope(payload, &mut info);
    Ok(info)
}

fn is_delivery_footer(line: &str) -> bool {
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() != 4 && parts.len() != 5 {
        return false;
    }
    let has_prefix =
        |i: usize, prefix: &str| parts[i].strip_prefix(prefix).is_some_and(|v| !v.is_empty());
    let ok4 = has_prefix(0, "channelId:")
        && parts[1]
            .strip_prefix("messageSeq:")
            .is_some_and(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()))
        && has_prefix(2, "sender:")
        && has_prefix(3, "recipient:");
    if !ok4 {
        return false;
    }
    if parts.len() == 5 {
        return parts[4]
            .strip_prefix("referMessageSeq:")
            .is_some_and(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()));
    }
    true
}

/// Derive a clean session title from a thread preview, stripping Conflua delivery footers.
pub fn preview_title(preview: &str, max_chars: usize) -> String {
    let mut lines: Vec<&str> = preview.trim().lines().collect();
    if let Some(last) = lines.last() {
        if is_delivery_footer(last.trim()) {
            lines.pop();
        }
    }
    if lines.len() >= LEGACY_DELIVERY_FIELDS.len()
        && lines
            .iter()
            .zip(LEGACY_DELIVERY_FIELDS.iter())
            .all(|(l, prefix)| l.starts_with(prefix))
    {
        lines = lines[LEGACY_DELIVERY_FIELDS.len()..].to_vec();
        if lines
            .first()
            .is_some_and(|l| l.starts_with("referMessageSeq: "))
        {
            lines.remove(0);
        }
    }
    let first = lines
        .into_iter()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("");
    let collapsed = first.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() && max_chars > 1 {
        let mut s: String = truncated.chars().take(max_chars - 1).collect();
        s.push('…');
        s
    } else {
        truncated
    }
}

/// Parse a Codex thread object into `SessionInfo`, preserving unknown fields in `extra`.
pub fn parse_session(
    thread: &Value,
    max_name_length: usize,
    archived: bool,
) -> RuntimeResult<SessionInfo> {
    let obj = thread
        .as_object()
        .ok_or_else(|| RuntimeError::Disconnected {
            runtime: "codex".into(),
            message: "Missing Codex thread metadata".into(),
        })?;
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| RuntimeError::Disconnected {
            runtime: "codex".into(),
            message: "Incomplete Codex session identity (id)".into(),
        })?;
    let provider = obj
        .get("modelProvider")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("openai");
    let status_raw = obj
        .get("status")
        .and_then(Value::as_object)
        .and_then(|s| s.get("type"))
        .and_then(Value::as_str)
        .ok_or_else(|| RuntimeError::Disconnected {
            runtime: "codex".into(),
            message: "Invalid Codex thread status".into(),
        })?;
    let status = match status_raw {
        "notLoaded" => SessionStatus::Unavailable,
        "idle" => SessionStatus::Idle,
        "active" => SessionStatus::Active,
        "systemError" => SessionStatus::Error,
        other => {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: format!("Unknown Codex thread status: {other}"),
            })
        }
    };
    let explicit_name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let name = if !explicit_name.is_empty() {
        explicit_name.to_string()
    } else if let Some(preview) = obj.get("preview").and_then(Value::as_str) {
        let title = preview_title(preview, max_name_length);
        if title.is_empty() {
            "未命名会话".to_string()
        } else {
            title
        }
    } else {
        "未命名会话".to_string()
    };

    let model = obj
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let reasoning_effort = obj
        .get("reasoningEffort")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let cwd = obj
        .get("cwd")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let updated_at = obj.get("updatedAt").and_then(|v| {
        v.as_str()
            .map(ToOwned::to_owned)
            .or_else(|| v.as_i64().map(|n| n.to_string()))
            .or_else(|| v.as_u64().map(|n| n.to_string()))
    });

    Ok(SessionInfo {
        id: id.to_string(),
        runtime: RuntimeKind::Codex,
        provider: provider.to_string(),
        name,
        status,
        archived,
        model,
        reasoning_effort,
        cwd,
        updated_at,
        extra: thread.clone(),
    })
}

/// Parse Codex `model/list` payload tolerating unknown extra fields.
pub fn parse_model_list(payload: &Value) -> Vec<ModelInfo> {
    let Some(items) = payload.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        if item.get("hidden").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(model_id) = item
            .get("model")
            .or_else(|| item.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let name = item
            .get("displayName")
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(model_id);
        let description = item
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let default_reasoning_effort = item
            .get("defaultReasoningEffort")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let supported_reasoning_efforts = item
            .get("supportedReasoningEfforts")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|e| {
                        e.as_str()
                            .or_else(|| e.get("reasoningEffort").and_then(Value::as_str))
                            .map(ToOwned::to_owned)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let is_default = item
            .get("isDefault")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        out.push(ModelInfo {
            model_id: model_id.to_string(),
            name: name.to_string(),
            description,
            default_reasoning_effort,
            supported_reasoning_efforts,
            is_default,
        });
    }
    out
}

/// Parse Codex `mcpServerStatus/list` payload into normalized options.
pub fn parse_mcp_catalog(payload: &Value) -> (Vec<McpServerOption>, Option<String>) {
    let mut out = Vec::new();
    if let Some(items) = payload.get("data").and_then(Value::as_array) {
        for item in items {
            let Some(name) = item
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let runtime_status = item
                .get("runtimeStatus")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let auth_status = item
                .get("authStatus")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let mut errors = Vec::new();
            let mut status = if auth_status.as_deref() == Some("notLoggedIn")
                || runtime_status.as_deref() == Some("authenticationRequired")
            {
                errors.push(CatalogIssue {
                    code: "mcp_authentication_required".into(),
                    error: "MCP 服务器需要认证".into(),
                });
                "authentication_required"
            } else if matches!(runtime_status.as_deref(), Some("connected" | "running")) {
                "ready"
            } else if matches!(runtime_status.as_deref(), Some("starting" | "notStarted")) {
                "starting"
            } else if runtime_status.is_none() {
                errors.push(CatalogIssue {
                    code: "mcp_status_unknown".into(),
                    error: "未能核验目标会话的 MCP 状态".into(),
                });
                "unknown"
            } else {
                errors.push(CatalogIssue {
                    code: "mcp_server_unavailable".into(),
                    error: "MCP 服务器当前不可用".into(),
                });
                "unavailable"
            };
            if item.get("toolsError").is_some_and(|v| !v.is_null()) {
                status = "unavailable";
                errors.push(CatalogIssue {
                    code: "mcp_tools_unavailable".into(),
                    error: "MCP 工具目录读取失败".into(),
                });
            }
            let tools = match item.get("tools") {
                Some(Value::Object(map)) => map
                    .values()
                    .filter_map(|t| {
                        let t_name = t.get("name").and_then(Value::as_str)?.trim();
                        if t_name.is_empty() {
                            return None;
                        }
                        let desc = t
                            .get("description")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        Some(McpToolOption {
                            name: t_name.to_string(),
                            description: desc,
                        })
                    })
                    .collect(),
                Some(Value::Array(arr)) => arr
                    .iter()
                    .filter_map(|t| {
                        let t_name = t.get("name").and_then(Value::as_str)?.trim();
                        if t_name.is_empty() {
                            return None;
                        }
                        let desc = t
                            .get("description")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        Some(McpToolOption {
                            name: t_name.to_string(),
                            description: desc,
                        })
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let available = status == "ready";
            out.push(McpServerOption {
                kind: "mcp_server".into(),
                id: make_mcp_server_id("codex", name),
                name: name.to_string(),
                available,
                status: status.to_string(),
                tools,
                errors,
                runtime_status,
                auth_status,
            });
        }
    }
    let next_cursor = payload
        .get("nextCursor")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    (out, next_cursor)
}

/// Parse Codex `skills/list` payload tolerating unknown fields.
pub fn parse_skill_list(payload: &Value) -> Vec<SkillOption> {
    let mut out = Vec::new();
    let Some(buckets) = payload.get("data").and_then(Value::as_array) else {
        return out;
    };
    for bucket in buckets {
        let Some(skills) = bucket.get("skills").and_then(Value::as_array) else {
            continue;
        };
        for item in skills {
            let Some(name) = item
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let raw_id = item.get("id").and_then(Value::as_str);
            let description = item
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let enabled = item.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            let scope = item
                .get("scope")
                .and_then(Value::as_str)
                .unwrap_or("global")
                .to_string();
            let path = item
                .get("path")
                .and_then(Value::as_str)
                .map(std::path::PathBuf::from);
            let plugin_id = item
                .get("pluginId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let normalized_scope = if scope == "global" {
                "user".to_string()
            } else {
                scope
            };
            let source = if plugin_id.is_some() {
                "plugin".to_string()
            } else {
                normalized_scope.clone()
            };
            let id = make_codex_skill_id(
                &normalized_scope,
                plugin_id.as_deref(),
                name,
                path.as_deref(),
                raw_id,
            );
            out.push(SkillOption {
                kind: "skill".into(),
                id,
                name: name.to_string(),
                display_name: name.to_string(),
                description,
                enabled,
                scope: normalized_scope,
                source,
                plugin_id,
                path,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_session_tolerates_unknown_fields_and_strips_footer() {
        let raw = json!({
            "id": "th-1",
            "modelProvider": "openai",
            "status": { "type": "idle", "extraFlag": true },
            "preview": "Fix bug\n\nchannelId:ch1 messageSeq:9 sender:u1 recipient:a1",
            "model": "gpt-5.4",
            "updatedAt": 1798550434,
            "unknownFutureField": { "nested": [1, 2, 3] }
        });
        let info = parse_session(&raw, 40, false).unwrap();
        assert_eq!(info.id, "th-1");
        assert_eq!(info.name, "Fix bug");
        assert_eq!(info.status, SessionStatus::Idle);
        assert_eq!(info.updated_at.as_deref(), Some("1798550434"));
        assert!(info.extra.get("unknownFutureField").is_some());
    }

    #[test]
    fn parse_thread_response_applies_envelope_fallbacks_and_matches_models() {
        let payload = json!({
            "model": "free",
            "modelProvider": "group",
            "reasoningEffort": "high",
            "cwd": "D:\\Work\\Project\\",
            "thread": {
                "id": "01A1EC8F-5E4B-7DB1-A81B-AD4DE5DAD3BB",
                "status": { "type": "idle" },
                "preview": ""
            }
        });
        let info = parse_thread_response(&payload, 40, false).unwrap();
        assert_eq!(info.provider, "group");
        assert_eq!(info.model.as_deref(), Some("free"));
        assert_eq!(info.reasoning_effort.as_deref(), Some("high"));
        assert_eq!(info.cwd.as_deref(), Some("D:\\Work\\Project\\"));
        assert!(model_matches("free", &info));
        assert!(model_matches("group/free", &info));
        assert!(!model_matches("other/free", &info));
        assert!(workspace_paths_match(
            "D:\\Work\\Project\\",
            "d:/work/project"
        ));
        assert!(same_session_id(
            &info.id,
            "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bb"
        ));
    }

    #[test]
    fn parse_model_mcp_and_skills_ignore_extra_fields() {
        let models = parse_model_list(&json!({
            "data": [{ "id": "m1", "displayName": "Model 1", "isDefault": true, "extra": 123 }]
        }));
        assert_eq!(models.len(), 1);
        assert!(models[0].is_default);

        let (servers, cursor) = parse_mcp_catalog(&json!({
            "data": [
                { "name": "conflua", "runtimeStatus": "running", "authStatus": "ok" },
                { "name": "broken", "runtimeStatus": "authenticationRequired" }
            ],
            "nextCursor": "c2"
        }));
        assert_eq!(servers.len(), 2);
        assert!(servers[0].available);
        assert!(!servers[1].available);
        for server in &servers {
            assert!(server.id.starts_with("mcp-"));
            assert!(!server.id.contains(':'));
            assert!(crate::inline_skills::is_valid_capability_id(&server.id));
        }
        assert_eq!(cursor.as_deref(), Some("c2"));

        let skills = parse_skill_list(&json!({
            "data": [{
                "skills": [
                    { "name": "dbtalk:dbtalk", "scope": "global", "pluginId": "dbtalk", "path": "/tmp/dbtalk/SKILL.md" },
                    { "id": "codex:skill:legacy", "name": "check", "scope": "repo", "path": "/tmp/check/SKILL.md" }
                ]
            }]
        }));
        assert_eq!(skills.len(), 2);
        for skill in &skills {
            assert!(skill.id.starts_with("skill-"));
            assert!(crate::inline_skills::is_valid_capability_id(&skill.id));
            assert!(!skill.id.contains(':'));
        }
    }
}
