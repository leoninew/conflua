use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{Map, Value};

use super::ansi::sanitize_text;
use super::types::{ConfluaMcpCategory, ConfluaMcpFieldValue, ConfluaMcpSummary};

const PREVIEW_MAX_CHARS: usize = 80;
const ERROR_MAX_CHARS: usize = 160;

pub const KNOWN_CONFLUA_MCP_TOOLS: &[&str] = &[
    "preferences_get",
    "preferences_update",
    "preferences_apply_codex_proxy",
    "room_list",
    "room_worktree_context",
    "room_create",
    "room_update",
    "room_delete",
    "channel_list",
    "channel_get",
    "channel_worktree_removal_preview",
    "channel_create",
    "channel_archive",
    "channel_unarchive",
    "channel_update",
    "channel_delete",
    "channel_clear",
    "channel_skills",
    "member_tree",
    "member_catalog",
    "member_model",
    "member_model_update",
    "member_mcp",
    "member_sessions",
    "member_add",
    "member_update",
    "member_group_create",
    "member_group_update",
    "member_group_delete",
    "member_interrupt",
    "member_resume",
    "member_close_session",
    "member_remove",
    "member_bind",
    "member_unbind",
    "member_context",
    "session_create",
    "session_get",
    "session_models",
    "session_close",
    "session_bindings",
    "message_list",
    "message_get",
    "message_publication_get",
    "message_publish",
    "image_upload",
    "task_list",
    "task_get",
    "task_create",
    "task_update",
    "task_delete",
    "queue_list",
    "queue_clear",
    "queue_delete",
    "codex_queue_list",
];

const SPECIALIZED_ACTIONS: &[&str] = &[
    "message_publish",
    "message_get",
    "message_publication_get",
    "member_context",
    "message_list",
    "member_catalog",
    "member_tree",
    "task_create",
    "task_update",
    "task_delete",
    "task_get",
    "task_list",
    "member_add",
    "member_update",
    "member_remove",
    "member_interrupt",
    "member_resume",
    "member_close_session",
    "member_bind",
    "member_unbind",
    "channel_create",
    "channel_update",
    "channel_archive",
    "channel_unarchive",
    "channel_list",
    "channel_skills",
    "queue_list",
    "queue_clear",
    "queue_delete",
    "image_upload",
];

fn conflua_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^(?:mcp__conflua__|mcp_conflua_|conflua[.:/\s]+)([A-Za-z][A-Za-z0-9_]*)$")
            .expect("valid prefix regex")
    })
}

fn acp_mcp_tool_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^(?:mcp\s+tool\s+)([A-Za-z][A-Za-z0-9_]*)$").expect("valid acp regex")
    })
}

fn identifier_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[A-Za-z][A-Za-z0-9_]*").expect("valid identifier regex"))
}

fn clean_single_line(text: &str, max_chars: usize) -> String {
    let cleaned = sanitize_text(text);
    for line in cleaned.lines() {
        let stripped = line.trim();
        if !stripped.is_empty() {
            if stripped.chars().count() > max_chars {
                let mut out: String = stripped.chars().take(max_chars.saturating_sub(1)).collect();
                out.push('…');
                return out;
            }
            return stripped.to_string();
        }
    }
    String::new()
}

fn parse_json_maybe(value: &Value) -> Option<Value> {
    if let Value::String(raw) = value {
        let stripped = raw.trim();
        if stripped.is_empty() || !matches!(stripped.as_bytes()[0], b'{' | b'[') {
            return None;
        }
        return serde_json::from_str(stripped).ok();
    }
    Some(value.clone())
}

fn as_object(value: Option<&Value>) -> Map<String, Value> {
    value
        .and_then(parse_json_maybe)
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn unwrap_content_blocks(blocks: &[Value]) -> Map<String, Value> {
    for block in blocks {
        let Some(obj) = block.as_object() else {
            continue;
        };
        if obj.get("type").and_then(Value::as_str) == Some("text") {
            if let Some(text) = obj.get("text").and_then(Value::as_str) {
                if let Some(Value::Object(nested)) = parse_json_maybe(&Value::String(text.into())) {
                    return nested;
                }
            }
        }
        if let Some(inner) = obj.get("content").and_then(Value::as_object) {
            if inner.get("type").and_then(Value::as_str) == Some("text") {
                if let Some(text) = inner.get("text").and_then(Value::as_str) {
                    if let Some(Value::Object(nested)) =
                        parse_json_maybe(&Value::String(text.into()))
                    {
                        return nested;
                    }
                }
            }
        }
    }
    Map::new()
}

fn unwrap_output_payload(output: Option<&Value>) -> Map<String, Value> {
    let Some(parsed) = output.and_then(parse_json_maybe) else {
        return Map::new();
    };
    match parsed {
        Value::Object(map) => {
            if let Some(Value::Object(structured)) = map
                .get("structuredContent")
                .or_else(|| map.get("structured_content"))
            {
                return structured.clone();
            }
            if map.contains_key("data")
                || map.contains_key("error")
                || map.contains_key("requestId")
            {
                return map;
            }
            if let Some(Value::Array(blocks)) = map.get("content") {
                let unwrapped = unwrap_content_blocks(blocks);
                if !unwrapped.is_empty() {
                    return unwrapped;
                }
            }
            map
        }
        Value::Array(blocks) => unwrap_content_blocks(&blocks),
        _ => Map::new(),
    }
}

fn has_conflua_response_envelope(payload: &Map<String, Value>) -> bool {
    payload
        .get("requestId")
        .and_then(Value::as_str)
        .is_some_and(|rid| rid.starts_with("req_"))
        && (payload.contains_key("data") || payload.contains_key("error"))
}

fn extract_prefixed_tool(raw: Option<&str>) -> Option<String> {
    let stripped = raw?.trim();
    if stripped.is_empty() {
        return None;
    }
    conflua_prefix_re()
        .captures(stripped)
        .and_then(|caps| caps.get(1).map(|m| m.as_str().to_string()))
}

fn extract_acp_known_tool(raw: Option<&str>) -> Option<String> {
    let stripped = raw?.trim();
    if stripped.is_empty() {
        return None;
    }
    let candidate = acp_mcp_tool_re()
        .captures(stripped)
        .and_then(|caps| caps.get(1).map(|m| m.as_str()))?;
    if KNOWN_CONFLUA_MCP_TOOLS.contains(&candidate) {
        Some(candidate.to_string())
    } else {
        None
    }
}

fn extract_known_tool_token(raw: Option<&str>) -> Option<String> {
    let stripped = raw?.trim();
    if KNOWN_CONFLUA_MCP_TOOLS.contains(&stripped) {
        return Some(stripped.to_string());
    }
    for matched in identifier_re().find_iter(stripped) {
        let token = matched.as_str();
        if KNOWN_CONFLUA_MCP_TOOLS.contains(&token) {
            return Some(token.to_string());
        }
    }
    None
}

fn resolve_conflua_tool(
    tool_name: Option<&str>,
    server: Option<&str>,
    title: Option<&str>,
    payload: &Map<String, Value>,
) -> Option<String> {
    let server_norm = server.map(|s| s.trim().to_lowercase()).unwrap_or_default();
    if server_norm == "conflua" {
        for candidate in [tool_name, title] {
            if let Some(prefixed) = extract_prefixed_tool(candidate) {
                return Some(prefixed);
            }
            if let Some(raw) = candidate.map(str::trim).filter(|s| !s.is_empty()) {
                return Some(raw.to_string());
            }
        }
        return None;
    }

    for candidate in [tool_name, title] {
        if let Some(prefixed) = extract_prefixed_tool(candidate) {
            return Some(prefixed);
        }
    }
    for candidate in [title, tool_name] {
        if let Some(acp) = extract_acp_known_tool(candidate) {
            return Some(acp);
        }
    }
    if has_conflua_response_envelope(payload) {
        for candidate in [tool_name, title] {
            if let Some(known) = extract_known_tool_token(candidate) {
                return Some(known);
            }
        }
    }
    None
}

fn resolve_category(tool: &str) -> ConfluaMcpCategory {
    if tool == "member_context" {
        return ConfluaMcpCategory::Context;
    }
    if matches!(tool, "channel_skills" | "member_mcp") {
        return ConfluaMcpCategory::Capability;
    }
    if tool == "image_upload" || tool.starts_with("message_") {
        return ConfluaMcpCategory::Message;
    }
    if tool.starts_with("task_") {
        return ConfluaMcpCategory::Task;
    }
    if tool.starts_with("member_") || tool.starts_with("session_") {
        return ConfluaMcpCategory::Member;
    }
    if tool.starts_with("channel_") {
        return ConfluaMcpCategory::Channel;
    }
    if tool.starts_with("room_") {
        return ConfluaMcpCategory::Room;
    }
    if tool.starts_with("queue_") || tool == "codex_queue_list" {
        return ConfluaMcpCategory::Queue;
    }
    if tool.starts_with("preferences_") {
        return ConfluaMcpCategory::Preferences;
    }
    ConfluaMcpCategory::Other
}

fn first_int(candidates: &[Option<&Value>]) -> Option<i64> {
    for val in candidates.iter().flatten() {
        if let Some(n) = val.as_i64() {
            return Some(n);
        }
    }
    None
}

fn first_str(candidates: &[Option<&Value>]) -> Option<String> {
    for val in candidates.iter().flatten() {
        if let Some(s) = val.as_str() {
            let cleaned = clean_single_line(s, PREVIEW_MAX_CHARS);
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
    }
    None
}

fn list_count(value: Option<&Value>, keys: &[&str]) -> Option<i64> {
    let v = value?;
    if let Some(arr) = v.as_array() {
        return Some(arr.len() as i64);
    }
    if let Some(obj) = v.as_object() {
        for key in keys {
            if let Some(arr) = obj.get(*key).and_then(Value::as_array) {
                return Some(arr.len() as i64);
            }
        }
    }
    None
}

fn count_tree_members(value: &Value) -> i64 {
    match value {
        Value::Array(items) => items.iter().map(count_tree_members).sum(),
        Value::Object(map) => {
            let mut total = map
                .get("members")
                .and_then(Value::as_array)
                .map(|a| a.len() as i64)
                .unwrap_or(0);
            for child_key in ["children", "groups", "subgroups", "nodes"] {
                if let Some(children) = map.get(child_key) {
                    if children.is_array() {
                        total += count_tree_members(children);
                    }
                }
            }
            total
        }
        _ => 0,
    }
}

fn extract_error_message(error: Option<&Value>, payload: &Map<String, Value>) -> Option<String> {
    for candidate in [error, payload.get("error")].into_iter().flatten() {
        match candidate {
            Value::String(s) => {
                let cleaned = clean_single_line(s, ERROR_MAX_CHARS);
                if !cleaned.is_empty() {
                    return Some(cleaned);
                }
            }
            Value::Object(obj) => {
                let msg = obj
                    .get("message")
                    .or_else(|| obj.get("detail"))
                    .or_else(|| obj.get("code"))
                    .and_then(Value::as_str);
                if let Some(m) = msg {
                    let cleaned = clean_single_line(m, ERROR_MAX_CHARS);
                    if !cleaned.is_empty() {
                        return Some(cleaned);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn extract_fields(
    tool: &str,
    args: &Map<String, Value>,
    data: Option<&Value>,
    error_message: Option<String>,
) -> BTreeMap<String, ConfluaMcpFieldValue> {
    let mut fields = BTreeMap::new();
    let empty = Map::new();
    let data_map = data.and_then(Value::as_object).unwrap_or(&empty);

    match tool {
        "message_publish" => {
            let msg_map = data_map
                .get("message")
                .and_then(Value::as_object)
                .unwrap_or(&empty);
            if let Some(seq) = first_int(&[data_map.get("seq"), msg_map.get("seq")]) {
                fields.insert("seq".into(), ConfluaMcpFieldValue::Int(seq));
            }
            let mut recipient_count = list_count(
                data,
                &[
                    "recipientIds",
                    "recipients",
                    "recipientMemberIds",
                    "mentionedMemberIds",
                    "deliveries",
                ],
            );
            if recipient_count == Some(0) && !data_map.contains_key("recipientIds") {
                if let Some(fb) = list_count(data, &["mentionedMemberIds"]) {
                    if fb > 0 {
                        recipient_count = Some(fb);
                    }
                }
            }
            if recipient_count.is_none() {
                let m_count = args
                    .get("mentioned_member_ids")
                    .or_else(|| args.get("mentionedMemberIds"))
                    .and_then(Value::as_array)
                    .map(|a| a.len() as i64)
                    .unwrap_or(0);
                let g_count = args
                    .get("mentioned_group_ids")
                    .or_else(|| args.get("mentionedGroupIds"))
                    .and_then(Value::as_array)
                    .map(|a| a.len() as i64)
                    .unwrap_or(0);
                if m_count + g_count > 0 {
                    recipient_count = Some(m_count + g_count);
                }
            }
            if let Some(count) = recipient_count {
                fields.insert("recipientCount".into(), ConfluaMcpFieldValue::Int(count));
            }
            if let Some(preview) = first_str(&[
                args.get("content"),
                data_map.get("content"),
                msg_map.get("content"),
            ]) {
                fields.insert("preview".into(), ConfluaMcpFieldValue::String(preview));
            }
            if let Some(reply_to) = first_int(&[
                args.get("reply_to_message_seq"),
                args.get("replyToMessageSeq"),
                data_map.get("replyToMessageSeq"),
                data_map.get("referMessageSeq"),
                msg_map.get("replyToMessageSeq"),
                msg_map.get("referMessageSeq"),
            ]) {
                fields.insert("replyToSeq".into(), ConfluaMcpFieldValue::Int(reply_to));
            }
        }
        "message_get" | "message_publication_get" => {
            let msg_map = data_map
                .get("message")
                .and_then(Value::as_object)
                .unwrap_or(&empty);
            if let Some(seq) = first_int(&[
                data_map.get("seq"),
                msg_map.get("seq"),
                args.get("message_seq"),
                args.get("seq"),
            ]) {
                fields.insert("seq".into(), ConfluaMcpFieldValue::Int(seq));
            }
            if let Some(status) = first_str(&[data_map.get("status"), msg_map.get("status")]) {
                fields.insert("status".into(), ConfluaMcpFieldValue::String(status));
            }
        }
        "member_context" | "message_list" => {
            let count = list_count(data, &["messages", "items"])
                .or_else(|| data_map.get("message").filter(|v| v.is_object()).map(|_| 1));
            if let Some(c) = count {
                fields.insert("count".into(), ConfluaMcpFieldValue::Int(c));
            }
            if let Some(kw) = first_str(&[args.get("keyword")]) {
                fields.insert("keyword".into(), ConfluaMcpFieldValue::String(kw));
            }
        }
        "member_catalog" | "member_tree" => {
            let member_count = if data_map.get("groups").is_some_and(Value::is_array)
                || data_map.get("tree").is_some_and(Value::is_array)
                || data_map
                    .get("ungroupedMembers")
                    .is_some_and(Value::is_array)
            {
                let mut total = data.map(count_tree_members).unwrap_or(0);
                total += data_map
                    .get("ungroupedMembers")
                    .and_then(Value::as_array)
                    .map(|a| a.len() as i64)
                    .unwrap_or(0);
                if let Some(tree) = data_map.get("tree").filter(|v| v.is_array()) {
                    total += count_tree_members(tree);
                }
                Some(total)
            } else if let Some(arr) = data_map.get("members").and_then(Value::as_array) {
                Some(arr.len() as i64)
            } else if let Some(peers) = data_map.get("peers").and_then(Value::as_array) {
                Some(
                    peers.len() as i64
                        + i64::from(data_map.get("self").is_some_and(Value::is_object)),
                )
            } else {
                data.and_then(Value::as_array).map(|a| a.len() as i64)
            };
            if let Some(c) = member_count {
                fields.insert("memberCount".into(), ConfluaMcpFieldValue::Int(c));
            }
            let ch_name = first_str(&[
                data_map
                    .get("channel")
                    .and_then(Value::as_object)
                    .and_then(|c| c.get("name")),
                data_map.get("channelName"),
            ]);
            if let Some(name) = ch_name {
                fields.insert("channelName".into(), ConfluaMcpFieldValue::String(name));
            }
        }
        "task_create" | "task_update" | "task_delete" | "task_get" | "task_list" => {
            let task_map = data_map
                .get("task")
                .and_then(Value::as_object)
                .unwrap_or(&empty);
            if let Some(seq) = first_int(&[
                data_map.get("seq"),
                task_map.get("seq"),
                args.get("task_seq"),
                args.get("seq"),
            ]) {
                fields.insert("taskSeq".into(), ConfluaMcpFieldValue::Int(seq));
            }
            if let Some(title) = first_str(&[
                data_map.get("title"),
                task_map.get("title"),
                args.get("title"),
            ]) {
                fields.insert("title".into(), ConfluaMcpFieldValue::String(title));
            }
            if let Some(status) = first_str(&[
                data_map.get("status"),
                task_map.get("status"),
                args.get("status"),
            ]) {
                fields.insert("status".into(), ConfluaMcpFieldValue::String(status));
            }
            if tool == "task_list" {
                if let Some(c) = list_count(data, &["tasks", "items"]) {
                    fields.insert("count".into(), ConfluaMcpFieldValue::Int(c));
                }
            }
        }
        "member_add"
        | "member_update"
        | "member_remove"
        | "member_interrupt"
        | "member_resume"
        | "member_close_session"
        | "member_bind"
        | "member_unbind" => {
            let member_map = data_map
                .get("member")
                .and_then(Value::as_object)
                .unwrap_or(&empty);
            let session_arg = args
                .get("session")
                .and_then(Value::as_object)
                .unwrap_or(&empty);
            if let Some(name) = first_str(&[
                data_map.get("name"),
                member_map.get("name"),
                args.get("name"),
                args.get("member_name"),
                args.get("member_id"),
            ]) {
                fields.insert("memberName".into(), ConfluaMcpFieldValue::String(name));
            }
            if let Some(rt) = first_str(&[
                data_map.get("runtime"),
                member_map.get("runtime"),
                args.get("runtime"),
                session_arg.get("runtime"),
            ]) {
                fields.insert("runtime".into(), ConfluaMcpFieldValue::String(rt));
            }
        }
        "channel_create" | "channel_update" | "channel_archive" | "channel_unarchive"
        | "channel_list" | "channel_skills" => {
            let ch_map = data_map
                .get("channel")
                .and_then(Value::as_object)
                .unwrap_or(&empty);
            if let Some(name) = first_str(&[
                data_map.get("name"),
                ch_map.get("name"),
                data_map.get("channelName"),
                args.get("name"),
            ]) {
                fields.insert("channelName".into(), ConfluaMcpFieldValue::String(name));
            }
            if tool == "channel_list" {
                if let Some(c) = list_count(data, &["channels", "items"]) {
                    fields.insert("count".into(), ConfluaMcpFieldValue::Int(c));
                }
            } else if tool == "channel_skills" {
                if let Some(c) = list_count(data, &["skills", "items"]) {
                    fields.insert("count".into(), ConfluaMcpFieldValue::Int(c));
                }
            }
        }
        "queue_list" | "queue_clear" | "queue_delete" => {
            let count = list_count(data, &["items", "deliveries", "queue"]).or_else(|| {
                first_int(&[
                    data_map.get("deletedCount"),
                    data_map.get("clearedCount"),
                    data_map.get("count"),
                    data_map.get("removedCount"),
                ])
            });
            if let Some(c) = count {
                fields.insert("count".into(), ConfluaMcpFieldValue::Int(c));
            }
        }
        "image_upload" => {
            let mut filename = first_str(&[
                data_map.get("filename"),
                data_map.get("name"),
                args.get("filename"),
            ]);
            if filename.is_none() {
                let raw_path = args
                    .get("path")
                    .or_else(|| args.get("file_path"))
                    .or_else(|| args.get("filePath"))
                    .and_then(Value::as_str);
                if let Some(p) = raw_path.map(str::trim).filter(|s| !s.is_empty()) {
                    let norm = p.replace('\\', "/");
                    let base = norm.rsplit('/').next().unwrap_or(&norm);
                    let cleaned = clean_single_line(base, PREVIEW_MAX_CHARS);
                    if !cleaned.is_empty() {
                        filename = Some(cleaned);
                    }
                }
            }
            if let Some(name) = filename {
                fields.insert("filename".into(), ConfluaMcpFieldValue::String(name));
            }
        }
        _ => {
            fields.insert(
                "tool".into(),
                ConfluaMcpFieldValue::String(tool.to_string()),
            );
        }
    }

    if let Some(err) = error_message {
        fields.insert("errorMessage".into(), ConfluaMcpFieldValue::String(err));
    }
    fields
}

/// Identify and summarize a Conflua MCP tool invocation across all runtimes.
pub fn summarize_conflua_mcp(
    tool_name: Option<&str>,
    server: Option<&str>,
    title: Option<&str>,
    arguments: Option<&Value>,
    output: Option<&Value>,
    error: Option<&Value>,
) -> Option<ConfluaMcpSummary> {
    let payload = unwrap_output_payload(output);
    let canonical = resolve_conflua_tool(tool_name, server, title, &payload)?;
    let args = as_object(arguments);
    let data_owned = payload.get("data").cloned();
    let fallback_data = Value::Object(payload.clone());
    let data = data_owned.as_ref().or(Some(&fallback_data));
    let error_message = extract_error_message(error, &payload);
    let category = resolve_category(&canonical);
    let action_key = if SPECIALIZED_ACTIONS.contains(&canonical.as_str()) {
        canonical.clone()
    } else {
        "generic".to_string()
    };
    let fields = extract_fields(&canonical, &args, data, error_message);
    Some(ConfluaMcpSummary {
        tool: canonical,
        category,
        action_key,
        fields,
    })
}
