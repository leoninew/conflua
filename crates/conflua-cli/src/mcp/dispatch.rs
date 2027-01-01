use std::collections::BTreeMap;

use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::client::messages::{TaskClearFlags, TaskFields};
use crate::client::rooms::PreferencesUpdate;
use crate::client::{ApiResult, ClientResult, ConfluaClient, ConfluaClientError};
use crate::local::codex;

pub enum DispatchError {
    Client(ConfluaClientError),
    InvalidParams(String),
}

impl From<ConfluaClientError> for DispatchError {
    fn from(value: ConfluaClientError) -> Self {
        Self::Client(value)
    }
}

type DispatchResult = Result<ApiResult, DispatchError>;

const STRICT_AND_LOCAL_AND_TASK_TOOLS: &[&str] = &[
    // _STRICT_TOOLS
    "preferences_update",
    "preferences_apply_codex_proxy",
    "queue_clear",
    "room_worktree_context",
    "channel_worktree_removal_preview",
    "channel_archive",
    "channel_unarchive",
    "channel_delete",
    "room_delete",
    "channel_skills",
    "member_mcp",
    "member_add",
    "member_update",
    "member_group_create",
    "member_group_update",
    "member_group_delete",
    "member_bind",
    "member_unbind",
    "member_resume",
    "member_close_session",
    "member_model_update",
    "member_remove",
    "session_create",
    "session_get",
    "session_models",
    "session_close",
    "session_bindings",
    // _LOCAL_TOOLS
    "codex_queue_list",
    // TASK_ACTIONS
    "task_list",
    "task_get",
    "task_create",
    "task_update",
    "task_delete",
    // INBOX_TOOLS
    "inbox_pull",
    "inbox_ack",
];

#[cfg(test)]
const ALL_TOOLS: &[&str] = &[
    "channel_archive",
    "channel_clear",
    "channel_create",
    "channel_delete",
    "channel_get",
    "channel_list",
    "channel_skills",
    "channel_unarchive",
    "channel_update",
    "channel_worktree_removal_preview",
    "codex_queue_list",
    "image_upload",
    "inbox_ack",
    "inbox_pull",
    "member_add",
    "member_bind",
    "member_catalog",
    "member_close_session",
    "member_context",
    "member_group_create",
    "member_group_delete",
    "member_group_update",
    "member_interrupt",
    "member_mcp",
    "member_model",
    "member_model_update",
    "member_remove",
    "member_resume",
    "member_sessions",
    "member_tree",
    "member_unbind",
    "member_update",
    "message_get",
    "message_list",
    "message_publication_get",
    "message_publish",
    "preferences_apply_codex_proxy",
    "preferences_get",
    "preferences_update",
    "queue_clear",
    "queue_delete",
    "queue_list",
    "room_create",
    "room_delete",
    "room_list",
    "room_update",
    "room_worktree_context",
    "session_bindings",
    "session_close",
    "session_create",
    "session_get",
    "session_models",
    "task_create",
    "task_delete",
    "task_get",
    "task_list",
    "task_update",
];

pub fn is_strict_tool(name: &str) -> bool {
    STRICT_AND_LOCAL_AND_TASK_TOOLS.contains(&name)
}

#[cfg(test)]
pub fn is_known_tool(name: &str) -> bool {
    ALL_TOOLS.contains(&name)
}

fn req_str<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, DispatchError> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| DispatchError::InvalidParams(format!("Missing or invalid string '{key}'")))
}

fn opt_str<'a>(args: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>, DispatchError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(DispatchError::InvalidParams(format!(
            "Parameter '{key}' must be a string or null"
        ))),
    }
}

fn opt_owned_str(args: &Map<String, Value>, key: &str) -> Result<Option<String>, DispatchError> {
    opt_str(args, key).map(|s| s.map(ToOwned::to_owned))
}

fn opt_bool(args: &Map<String, Value>, key: &str, default: bool) -> Result<bool, DispatchError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(v)) => Ok(*v),
        Some(_) => Err(DispatchError::InvalidParams(format!(
            "Parameter '{key}' must be a boolean"
        ))),
    }
}

fn opt_i64(args: &Map<String, Value>, key: &str) -> Result<Option<i64>, DispatchError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| DispatchError::InvalidParams(format!("Parameter '{key}' must be int"))),
        Some(_) => Err(DispatchError::InvalidParams(format!(
            "Parameter '{key}' must be an integer or null"
        ))),
    }
}

fn opt_str_vec(args: &Map<String, Value>, key: &str) -> Result<Option<Vec<String>>, DispatchError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let s = item.as_str().ok_or_else(|| {
                    DispatchError::InvalidParams(format!(
                        "Parameter '{key}' must be an array of strings"
                    ))
                })?;
                out.push(s.to_string());
            }
            Ok(Some(out))
        }
        Some(_) => Err(DispatchError::InvalidParams(format!(
            "Parameter '{key}' must be an array of strings or null"
        ))),
    }
}

fn opt_str_map(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Option<BTreeMap<String, String>>, DispatchError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(obj)) => {
            let mut out = BTreeMap::new();
            for (k, v) in obj {
                let s = v.as_str().ok_or_else(|| {
                    DispatchError::InvalidParams(format!("Parameter '{key}.{k}' must be a string"))
                })?;
                out.insert(k.clone(), s.to_string());
            }
            Ok(Some(out))
        }
        Some(_) => Err(DispatchError::InvalidParams(format!(
            "Parameter '{key}' must be an object mapping strings to strings or null"
        ))),
    }
}

fn opt_value_vec(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Option<Vec<Value>>, DispatchError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => Ok(Some(items.clone())),
        Some(_) => Err(DispatchError::InvalidParams(format!(
            "Parameter '{key}' must be an array or null"
        ))),
    }
}

fn opt_value<'a>(args: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    match args.get(key) {
        None | Some(Value::Null) => None,
        Some(value) => Some(value),
    }
}

fn resolve_caller(
    client: &ConfluaClient,
    meta_session: Option<&str>,
) -> Result<ConfluaClient, ConfluaClientError> {
    let resolved = meta_session
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            client
                .session_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        })
        .or_else(|| {
            std::env::var("ANTIGRAVITY_CONVERSATION_ID")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .ok_or_else(|| ConfluaClientError::new(2, "session_required", "MCP 调用缺少会话上下文"))?;
    Ok(client.for_session(resolved))
}

fn scoped_caller(
    client: &ConfluaClient,
    meta_session: Option<&str>,
    args: &Map<String, Value>,
) -> Result<ConfluaClient, DispatchError> {
    let caller = resolve_caller(client, meta_session)?;
    let channel_id = req_str(args, "channel_id")?;
    Ok(caller.for_channel(channel_id))
}

fn map_client(result: ClientResult) -> DispatchResult {
    result.map_err(DispatchError::Client)
}

pub async fn call_tool(
    client: &ConfluaClient,
    meta_session: Option<&str>,
    name: &str,
    args: &Map<String, Value>,
) -> DispatchResult {
    // Local tool requires no Conflua session context.
    if name == "codex_queue_list" {
        let raw_sid = req_str(args, "session_id")?;
        let sid = Uuid::parse_str(raw_sid).map_err(|_| {
            DispatchError::InvalidParams(format!("Invalid UUID for 'session_id': {raw_sid}"))
        })?;
        let cwd = opt_str(args, "cwd")?;
        let items = codex::list_queue(sid, cwd)?;
        return Ok(ApiResult::new(
            json!({ "sessionId": sid.to_string(), "items": items }),
            None,
        ));
    }

    match name {
        // --- Unscoped tools (21) ---
        "preferences_get" => {
            let caller = resolve_caller(client, meta_session)?;
            map_client(caller.preferences_get().await)
        }
        "preferences_update" => {
            let caller = resolve_caller(client, meta_session)?;
            let update = PreferencesUpdate {
                language: opt_owned_str(args, "language")?,
                theme: opt_owned_str(args, "theme")?,
                user_name: opt_owned_str(args, "user_name")?,
                codex_path: opt_owned_str(args, "codex_path")?,
                codex_permission: opt_owned_str(args, "codex_permission")?,
                codex_models: opt_str_vec(args, "codex_models")?,
                codex_default_model: opt_owned_str(args, "codex_default_model")?,
                codex_model_reasoning_efforts: opt_str_map(args, "codex_model_reasoning_efforts")?,
                codex_https_proxy: opt_owned_str(args, "codex_https_proxy")?,
                antigravity_path: opt_owned_str(args, "antigravity_path")?,
                antigravity_permission: opt_owned_str(args, "antigravity_permission")?,
                antigravity_models: opt_str_vec(args, "antigravity_models")?,
                antigravity_default_model: opt_owned_str(args, "antigravity_default_model")?,
                antigravity_model_reasoning_efforts: opt_str_map(
                    args,
                    "antigravity_model_reasoning_efforts",
                )?,
                antigravity_https_proxy: opt_owned_str(args, "antigravity_https_proxy")?,
                grok_path: opt_owned_str(args, "grok_path")?,
                grok_permission: opt_owned_str(args, "grok_permission")?,
                grok_models: opt_str_vec(args, "grok_models")?,
                grok_default_model: opt_owned_str(args, "grok_default_model")?,
                grok_model_reasoning_efforts: opt_str_map(args, "grok_model_reasoning_efforts")?,
                grok_https_proxy: opt_owned_str(args, "grok_https_proxy")?,
                claude_path: opt_owned_str(args, "claude_path")?,
                claude_permission: opt_owned_str(args, "claude_permission")?,
                claude_models: opt_str_vec(args, "claude_models")?,
                claude_default_model: opt_owned_str(args, "claude_default_model")?,
                claude_model_reasoning_efforts: opt_str_map(
                    args,
                    "claude_model_reasoning_efforts",
                )?,
                claude_https_proxy: opt_owned_str(args, "claude_https_proxy")?,
            };
            map_client(caller.preferences_update(update).await)
        }
        "preferences_apply_codex_proxy" => {
            let caller = resolve_caller(client, meta_session)?;
            let confirmed = opt_bool(args, "confirmed", false)?;
            map_client(caller.preferences_apply_codex_proxy(confirmed).await)
        }
        "room_list" => {
            let caller = resolve_caller(client, meta_session)?;
            map_client(caller.room_list().await)
        }
        "room_worktree_context" => {
            let caller = resolve_caller(client, meta_session)?;
            let room_id = req_str(args, "room_id")?;
            map_client(caller.room_worktree_context(room_id).await)
        }
        "room_create" => {
            let caller = resolve_caller(client, meta_session)?;
            let room_name = req_str(args, "name")?;
            let workspace_path = req_str(args, "workspace_path")?;
            map_client(caller.room_create(room_name, workspace_path).await)
        }
        "room_update" => {
            let caller = resolve_caller(client, meta_session)?;
            let room_id = req_str(args, "room_id")?;
            let room_name = req_str(args, "name")?;
            let workspace_path = opt_str(args, "workspace_path")?;
            map_client(caller.room_update(room_id, room_name, workspace_path).await)
        }
        "room_delete" => {
            let caller = resolve_caller(client, meta_session)?;
            let room_id = req_str(args, "room_id")?;
            let close_session = opt_bool(args, "close_session", true)?;
            map_client(caller.room_delete(room_id, close_session).await)
        }
        "channel_list" => {
            let caller = resolve_caller(client, meta_session)?;
            let room_id = req_str(args, "room_id")?;
            let status = opt_str(args, "status")?.unwrap_or("active");
            let keyword = opt_str(args, "keyword")?;
            let limit = opt_i64(args, "limit")?;
            let offset = opt_i64(args, "offset")?;
            map_client(
                caller
                    .channel_list(room_id, status, keyword, limit, offset)
                    .await,
            )
        }
        "channel_get" => {
            let caller = resolve_caller(client, meta_session)?;
            let channel_id = req_str(args, "channel_id")?;
            map_client(caller.channel_get(channel_id).await)
        }
        "channel_worktree_removal_preview" => {
            let caller = resolve_caller(client, meta_session)?;
            let channel_id = req_str(args, "channel_id")?;
            map_client(caller.channel_worktree_removal_preview(channel_id).await)
        }
        "channel_create" => {
            let caller = resolve_caller(client, meta_session)?;
            let room_id = req_str(args, "room_id")?;
            let ch_name = req_str(args, "name")?;
            let use_worktree = opt_bool(args, "use_worktree", false)?;
            let description = opt_str(args, "description")?.unwrap_or("");
            let channel_id = opt_str(args, "channel_id")?;
            let worktree_name = opt_str(args, "worktree_name")?;
            let base_branch = opt_str(args, "base_branch")?;
            map_client(
                caller
                    .channel_create(
                        room_id,
                        ch_name,
                        use_worktree,
                        description,
                        channel_id,
                        worktree_name,
                        base_branch,
                    )
                    .await,
            )
        }
        "channel_archive" => {
            let caller = resolve_caller(client, meta_session)?;
            let channel_id = req_str(args, "channel_id")?;
            let close_session = opt_bool(args, "close_session", true)?;
            map_client(caller.channel_archive(channel_id, close_session).await)
        }
        "channel_unarchive" => {
            let caller = resolve_caller(client, meta_session)?;
            let channel_id = req_str(args, "channel_id")?;
            let ch_name = opt_str(args, "name")?;
            map_client(caller.channel_unarchive(channel_id, ch_name).await)
        }
        "channel_update" => {
            let caller = resolve_caller(client, meta_session)?;
            let channel_id = req_str(args, "channel_id")?;
            let ch_name = req_str(args, "name")?;
            let description = opt_str(args, "description")?.unwrap_or("");
            map_client(
                caller
                    .channel_update(channel_id, ch_name, description)
                    .await,
            )
        }
        "channel_delete" => {
            let caller = resolve_caller(client, meta_session)?;
            let channel_id = req_str(args, "channel_id")?;
            let close_session = opt_bool(args, "close_session", true)?;
            let remove_worktree = opt_bool(args, "remove_worktree", false)?;
            let delete_branch = opt_bool(args, "delete_branch", false)?;
            let force_delete_branch = opt_bool(args, "force_delete_branch", false)?;
            map_client(
                caller
                    .channel_delete(
                        channel_id,
                        close_session,
                        remove_worktree,
                        delete_branch,
                        force_delete_branch,
                    )
                    .await,
            )
        }
        "session_create" => {
            let caller = resolve_caller(client, meta_session)?;
            let cwd = req_str(args, "cwd")?;
            let model = opt_str(args, "model")?;
            let runtime = opt_str(args, "runtime")?.unwrap_or("codex");
            let reasoning_effort = opt_str(args, "reasoning_effort")?;
            map_client(
                caller
                    .session_create(cwd, model, runtime, reasoning_effort)
                    .await,
            )
        }
        "session_get" => {
            let caller = resolve_caller(client, meta_session)?;
            let session_id = req_str(args, "session_id")?;
            let runtime = opt_str(args, "runtime")?;
            map_client(caller.session_get(session_id, runtime).await)
        }
        "session_models" => {
            let caller = resolve_caller(client, meta_session)?;
            let runtime = opt_str(args, "runtime")?.unwrap_or("codex");
            let include_all = opt_bool(args, "include_all", false)?;
            map_client(caller.session_models(runtime, include_all).await)
        }
        "session_close" => {
            let caller = resolve_caller(client, meta_session)?;
            let session_id = req_str(args, "session_id")?;
            map_client(caller.session_close(session_id).await)
        }
        "session_bindings" => {
            let caller = resolve_caller(client, meta_session)?;
            let session_id = req_str(args, "session_id")?;
            map_client(caller.session_bindings(session_id).await)
        }

        // --- Scoped tools (33 HTTP) ---
        "channel_clear" => {
            let caller = scoped_caller(client, meta_session, args)?;
            map_client(caller.channel_clear().await)
        }
        "channel_skills" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let force_reload = opt_bool(args, "force_reload", false)?;
            let runtime = opt_str(args, "runtime")?;
            let runtimes = opt_str_vec(args, "runtimes")?;
            map_client(
                caller
                    .channel_skills(force_reload, runtime, runtimes.as_deref())
                    .await,
            )
        }
        "member_tree" => {
            let caller = scoped_caller(client, meta_session, args)?;
            map_client(caller.member_tree().await)
        }
        "member_catalog" => {
            let caller = scoped_caller(client, meta_session, args)?;
            map_client(caller.member_catalog(None).await)
        }
        "member_context" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let message_id = opt_str(args, "message_id")?;
            let message_seq = opt_i64(args, "message_seq")?;
            let keyword = opt_str(args, "keyword")?;
            let before_seq = opt_i64(args, "before_seq")?;
            let after_seq = opt_i64(args, "after_seq")?;
            let limit = opt_i64(args, "limit")?.unwrap_or(50);
            map_client(
                caller
                    .member_context(
                        None,
                        message_id,
                        keyword,
                        before_seq,
                        after_seq,
                        limit,
                        message_seq,
                    )
                    .await,
            )
        }
        "member_sessions" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let runtime = opt_str(args, "runtime")?.unwrap_or("codex");
            map_client(caller.member_sessions(runtime).await)
        }
        "member_add" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let member_name = req_str(args, "name")?;
            let session = opt_value(args, "session");
            let group_id = opt_str(args, "group_id")?;
            let hosting_mode = opt_str(args, "hosting_mode")?;
            map_client(
                caller
                    .member_add(member_name, session, group_id, hosting_mode)
                    .await,
            )
        }
        "member_update" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let member_id = req_str(args, "member_id")?;
            let member_name = opt_str(args, "name")?;
            let group_id = opt_str(args, "group_id")?;
            let clear_group = opt_bool(args, "clear_group", false)?;
            let session_name = opt_str(args, "session_name")?;
            let target_channel_id = opt_str(args, "target_channel_id")?;
            let hosting_mode = opt_str(args, "hosting_mode")?;
            map_client(
                caller
                    .member_update(
                        member_id,
                        member_name,
                        group_id,
                        clear_group,
                        session_name,
                        target_channel_id,
                        hosting_mode,
                    )
                    .await,
            )
        }
        "member_group_create" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let group_name = req_str(args, "name")?;
            let parent_group_id = opt_str(args, "parent_group_id")?;
            map_client(
                caller
                    .member_group_create(group_name, parent_group_id)
                    .await,
            )
        }
        "member_group_update" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let group_id = req_str(args, "group_id")?;
            let group_name = opt_str(args, "name")?;
            let parent_group_id = opt_str(args, "parent_group_id")?;
            let move_to_root = opt_bool(args, "move_to_root", false)?;
            map_client(
                caller
                    .member_group_update(group_id, group_name, parent_group_id, move_to_root)
                    .await,
            )
        }
        "member_group_delete" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let group_id = req_str(args, "group_id")?;
            let confirm_contents = opt_bool(args, "confirm_contents", false)?;
            let close_session = opt_bool(args, "close_session", true)?;
            map_client(
                caller
                    .member_group_delete(group_id, confirm_contents, close_session)
                    .await,
            )
        }
        "member_interrupt" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let member_id = req_str(args, "member_id")?;
            map_client(caller.member_interrupt(member_id).await)
        }
        "member_resume" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let member_id = req_str(args, "member_id")?;
            map_client(caller.member_resume(member_id).await)
        }
        "member_close_session" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let member_id = req_str(args, "member_id")?;
            map_client(caller.member_close_session(member_id).await)
        }
        "member_model" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let member_id = req_str(args, "member_id")?;
            map_client(caller.member_model(member_id).await)
        }
        "member_model_update" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let member_id = req_str(args, "member_id")?;
            let session_id = req_str(args, "session_id")?;
            let model = req_str(args, "model")?;
            let reasoning_effort = opt_str(args, "reasoning_effort")?;
            map_client(
                caller
                    .member_model_update(member_id, session_id, model, reasoning_effort)
                    .await,
            )
        }
        "member_mcp" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let member_id = req_str(args, "member_id")?;
            map_client(caller.member_mcp(member_id).await)
        }
        "member_remove" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let member_id = req_str(args, "member_id")?;
            let close_session = opt_bool(args, "close_session", false)?;
            let expected_session_id = opt_str(args, "expected_session_id")?;
            map_client(
                caller
                    .member_remove(member_id, close_session, expected_session_id)
                    .await,
            )
        }
        "member_bind" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let member_id = req_str(args, "member_id")?;
            let session_id = req_str(args, "session_id")?;
            let runtime = opt_str(args, "runtime")?.unwrap_or("codex");
            let hosting_mode = opt_str(args, "hosting_mode")?;
            map_client(
                caller
                    .member_bind(member_id, session_id, runtime, hosting_mode)
                    .await,
            )
        }
        "member_unbind" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let member_id = req_str(args, "member_id")?;
            map_client(caller.member_unbind(member_id).await)
        }
        "message_list" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let member_id = opt_str(args, "member_id")?;
            let before_seq = opt_i64(args, "before_seq")?;
            let limit = opt_i64(args, "limit")?.unwrap_or(50);
            let keyword = opt_str(args, "keyword")?;
            map_client(
                caller
                    .message_list(member_id, before_seq, limit, keyword)
                    .await,
            )
        }
        "message_get" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let message_id = opt_str(args, "message_id")?;
            let message_seq = opt_i64(args, "message_seq")?;
            map_client(caller.message_get(message_id, message_seq).await)
        }
        "message_publish" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let publication_id = req_str(args, "publication_id")?;
            let content = req_str(args, "content")?;
            let mentioned_member_ids =
                opt_str_vec(args, "mentioned_member_ids")?.unwrap_or_default();
            let reply_to_message_id = opt_str(args, "reply_to_message_id")?;
            let reply_to_message_seq = opt_i64(args, "reply_to_message_seq")?;
            let mentioned_group_ids = opt_str_vec(args, "mentioned_group_ids")?.unwrap_or_default();
            let capabilities = opt_value_vec(args, "capabilities")?;
            let source_channel_id = opt_str(args, "source_channel_id")?;
            map_client(
                caller
                    .message_publish(
                        publication_id,
                        content,
                        &mentioned_member_ids,
                        reply_to_message_id,
                        None,
                        &mentioned_group_ids,
                        reply_to_message_seq,
                        capabilities.as_deref(),
                        source_channel_id,
                    )
                    .await,
            )
        }
        "message_publication_get" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let publication_id = req_str(args, "publication_id")?;
            let source_channel_id = opt_str(args, "source_channel_id")?;
            map_client(
                caller
                    .message_publication_get(publication_id, None, source_channel_id)
                    .await,
            )
        }
        "queue_list" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let member_id = opt_str(args, "member_id")?;
            let before_seq = opt_i64(args, "before_seq")?;
            let limit = opt_i64(args, "limit")?.unwrap_or(50);
            map_client(caller.queue_list(member_id, before_seq, limit).await)
        }
        "queue_clear" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let member_id = opt_str(args, "member_id")?;
            let clear_codex = opt_bool(args, "clear_codex", false)?;
            map_client(caller.queue_clear(member_id, clear_codex).await)
        }
        "queue_delete" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let message_id = opt_str(args, "message_id")?;
            let message_seq = opt_i64(args, "message_seq")?;
            map_client(caller.queue_delete(message_id, message_seq).await)
        }
        "task_list" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let status = opt_str(args, "status")?;
            let assignee_member_id = opt_str(args, "assignee_member_id")?;
            let parent_task_id = opt_str(args, "parent_task_id")?;
            let include_closed = opt_bool(args, "include_closed", true)?;
            map_client(
                caller
                    .list_tasks(status, assignee_member_id, parent_task_id, include_closed)
                    .await,
            )
        }
        "task_get" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let task_id = opt_str(args, "task_id")?;
            let task_seq = opt_i64(args, "task_seq")?;
            map_client(caller.get_task(task_id, task_seq).await)
        }
        "task_create" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let title = req_str(args, "title")?;
            let fields = TaskFields {
                title: None,
                description: opt_owned_str(args, "description")?,
                status: opt_owned_str(args, "status")?,
                parent_task_id: opt_owned_str(args, "parent_task_id")?,
                depends_on_task_ids: opt_str_vec(args, "depends_on_task_ids")?,
                assignee_member_id: opt_owned_str(args, "assignee_member_id")?,
                note: opt_owned_str(args, "note")?,
                source_message_seq: opt_i64(args, "source_message_seq")?,
            };
            map_client(caller.create_task(title, fields).await)
        }
        "task_update" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let task_id = opt_str(args, "task_id")?;
            let task_seq = opt_i64(args, "task_seq")?;
            let fields = TaskFields {
                title: opt_owned_str(args, "title")?,
                description: opt_owned_str(args, "description")?,
                status: opt_owned_str(args, "status")?,
                parent_task_id: opt_owned_str(args, "parent_task_id")?,
                depends_on_task_ids: opt_str_vec(args, "depends_on_task_ids")?,
                assignee_member_id: opt_owned_str(args, "assignee_member_id")?,
                note: opt_owned_str(args, "note")?,
                source_message_seq: opt_i64(args, "source_message_seq")?,
            };
            let clear = TaskClearFlags {
                parent: opt_bool(args, "clear_parent", false)?,
                assignee: opt_bool(args, "clear_assignee", false)?,
                description: opt_bool(args, "clear_description", false)?,
                note: opt_bool(args, "clear_note", false)?,
                source_message_seq: opt_bool(args, "clear_source_message_seq", false)?,
            };
            map_client(caller.update_task(task_id, task_seq, fields, clear).await)
        }
        "task_delete" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let task_id = opt_str(args, "task_id")?;
            let task_seq = opt_i64(args, "task_seq")?;
            map_client(caller.delete_task(task_id, task_seq).await)
        }
        "image_upload" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let file_path = req_str(args, "file_path")?;
            map_client(caller.image_upload(file_path).await)
        }
        "inbox_pull" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let limit = opt_i64(args, "limit")?.unwrap_or(50);
            let include_acked = opt_bool(args, "include_acked", false)?;
            map_client(caller.inbox_pull(None, limit, include_acked).await)
        }
        "inbox_ack" => {
            let caller = scoped_caller(client, meta_session, args)?;
            let delivery_ids = opt_str_vec(args, "delivery_ids")?.unwrap_or_default();
            let up_to_seq = opt_i64(args, "up_to_seq")?;
            map_client(caller.inbox_ack(None, &delivery_ids, up_to_seq).await)
        }
        other => Err(DispatchError::InvalidParams(format!(
            "Unknown tool: {other}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_tools_has_exactly_57_unique_entries() {
        let unique: std::collections::HashSet<&str> = ALL_TOOLS.iter().copied().collect();
        assert_eq!(unique.len(), 57);
        assert_eq!(ALL_TOOLS.len(), 57);
        for name in STRICT_AND_LOCAL_AND_TASK_TOOLS {
            assert!(unique.contains(name), "strict tool {name} missing");
        }
    }

    #[test]
    fn opt_str_map_validates_object_values() {
        let mut args = Map::new();
        assert_eq!(opt_str_map(&args, "efforts").ok().flatten(), None);

        args.insert("efforts".into(), json!({ "gpt-5": "high", "o3": "" }));
        let map = opt_str_map(&args, "efforts").ok().flatten().unwrap();
        assert_eq!(map.get("gpt-5").map(String::as_str), Some("high"));
        assert_eq!(map.get("o3").map(String::as_str), Some(""));

        args.insert("efforts".into(), json!(["bad"]));
        assert!(opt_str_map(&args, "efforts").is_err());

        args.insert("efforts".into(), json!({ "gpt-5": 42 }));
        assert!(opt_str_map(&args, "efforts").is_err());
    }
}
