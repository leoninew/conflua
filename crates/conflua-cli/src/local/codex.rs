use std::collections::HashSet;

use conflua_domain::VERSION;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    canonical_session_id, directory_matches, load_local_agent_config, normalize_workspace_path,
    proxy_env_overrides, run_local_async, same_session_id, validate_existing_dir, LocalAgentConfig,
    LocalRpcSession, StdioRpcError,
};
use crate::client::ConfluaClientError;

const SESSION_NAME_MAX_LENGTH: usize = 40;
const CODEX_SOURCE_KINDS: &[&str] = &[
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
const LEGACY_DELIVERY_FIELDS: &[&str] = &["channelId: ", "messageSeq: ", "sender: ", "recipient: "];

fn init_params() -> Value {
    json!({
        "clientInfo": {
            "name": "conflua",
            "title": "Conflua",
            "version": VERSION,
        },
        "capabilities": {
            "experimentalApi": true,
        },
    })
}

async fn open_codex_session(cfg: &LocalAgentConfig) -> Result<LocalRpcSession, StdioRpcError> {
    let env = proxy_env_overrides(&cfg.https_proxy);
    let mut session = LocalRpcSession::spawn(
        &cfg.program,
        &["app-server", "--listen", "stdio://"],
        &env,
        cfg.timeout,
    )
    .await?;
    if let Err(err) = session.call("initialize", init_params()).await {
        session.close().await;
        return Err(err);
    }
    if let Err(err) = session.notify("initialized", json!({})).await {
        session.close().await;
        return Err(err);
    }
    Ok(session)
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

fn preview_title(preview: &str, max_chars: usize) -> String {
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

fn extract_thread_name(thread: &Value) -> String {
    if let Some(explicit) = thread
        .get("name")
        .or_else(|| thread.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return explicit.to_string();
    }
    if let Some(preview) = thread.get("preview").and_then(Value::as_str) {
        let title = preview_title(preview, SESSION_NAME_MAX_LENGTH);
        if !title.is_empty() {
            return title;
        }
    }
    "未命名会话".to_string()
}

fn normalize_thread_status(raw: Option<&str>) -> &'static str {
    match raw.unwrap_or("notLoaded") {
        "idle" => "idle",
        "active" => "active",
        "systemError" | "error" => "error",
        _ => "unavailable",
    }
}

fn parse_model_items(payload: &Value) -> Vec<Value> {
    let Some(items) = payload
        .get("data")
        .or_else(|| payload.get("models"))
        .and_then(Value::as_array)
    else {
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
        let display_name = item
            .get("displayName")
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(model_id);
        let description = item
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("");
        let default_effort = item
            .get("defaultReasoningEffort")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let efforts: Vec<String> = item
            .get("supportedReasoningEfforts")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|entry| {
                        entry
                            .as_str()
                            .or_else(|| entry.get("reasoningEffort").and_then(Value::as_str))
                            .map(ToOwned::to_owned)
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push(json!({
            "id": model_id,
            "model": model_id,
            "displayName": display_name,
            "description": description,
            "defaultReasoningEffort": default_effort,
            "supportedReasoningEfforts": efforts,
        }));
    }
    out
}

async fn has_archived_thread(
    session: &mut LocalRpcSession,
    thread_id: &str,
    cwd: Option<&str>,
) -> bool {
    let mut cursor: Option<String> = None;
    let mut seen = HashSet::new();
    loop {
        let mut params = json!({
            "cursor": cursor,
            "limit": 100,
            "modelProviders": [],
            "sourceKinds": CODEX_SOURCE_KINDS,
            "archived": true,
            "useStateDbOnly": true,
        });
        if let Some(dir) = cwd.map(str::trim).filter(|s| !s.is_empty()) {
            params["cwd"] = Value::String(normalize_workspace_path(dir));
        }
        let Ok(page) = session.call("thread/list", params).await else {
            return false;
        };
        if let Some(rows) = page.get("data").and_then(Value::as_array) {
            if rows.iter().any(|row| {
                row.get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| same_session_id(id, thread_id))
            }) {
                return true;
            }
        }
        match page
            .get("nextCursor")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            Some(next) if seen.insert(next.to_string()) => cursor = Some(next.to_string()),
            _ => return false,
        }
    }
}

pub(crate) fn list_models_with_config(cfg: &LocalAgentConfig) -> Result<Value, ConfluaClientError> {
    run_local_async(async {
        let mut session = open_codex_session(cfg).await.map_err(|_| {
            ConfluaClientError::new(
                5,
                "codex_models_failed",
                "无法查询本机共享 Codex daemon 的模型列表",
            )
        })?;
        let res = async {
            let mut all = Vec::new();
            let mut cursor: Option<String> = None;
            let mut seen = HashSet::new();
            loop {
                let page = session
                    .call(
                        "model/list",
                        json!({
                            "includeHidden": false,
                            "limit": 100,
                            "cursor": cursor,
                        }),
                    )
                    .await?;
                all.extend(parse_model_items(&page));
                match page
                    .get("nextCursor")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    Some(next) if seen.insert(next.to_string()) => cursor = Some(next.to_string()),
                    _ => return Ok::<Vec<Value>, StdioRpcError>(all),
                }
            }
        }
        .await;
        session.close().await;
        let models = res.map_err(|_| {
            ConfluaClientError::new(
                5,
                "codex_models_failed",
                "无法查询本机共享 Codex daemon 的模型列表",
            )
        })?;
        Ok(Value::Array(models))
    })
}

pub fn list_models() -> Result<Value, ConfluaClientError> {
    let cfg = load_local_agent_config("codex", "codex");
    list_models_with_config(&cfg)
}

pub(crate) fn list_sessions_with_config(
    cwd: &str,
    cfg: &LocalAgentConfig,
) -> Result<Value, ConfluaClientError> {
    let dir = validate_existing_dir(cwd, "codex_directory_invalid")?;
    let working_path = normalize_workspace_path(&dir.to_string_lossy());
    let current_tid = std::env::var("CODEX_THREAD_ID").ok();

    run_local_async(async {
        let mut session = open_codex_session(cfg).await.map_err(|_| {
            ConfluaClientError::new(
                5,
                "codex_session_list_failed",
                "无法查询本机共享 Codex daemon 的会话",
            )
        })?;
        let res = async {
            let mut items = Vec::new();
            let mut cursor: Option<String> = None;
            let mut seen = HashSet::new();
            loop {
                let page = session
                    .call(
                        "thread/list",
                        json!({
                            "cursor": cursor,
                            "limit": 100,
                            "modelProviders": [],
                            "sourceKinds": CODEX_SOURCE_KINDS,
                            "archived": false,
                            "useStateDbOnly": true,
                            "cwd": working_path,
                        }),
                    )
                    .await?;
                if let Some(batch) = page
                    .get("data")
                    .or_else(|| page.get("threads"))
                    .and_then(Value::as_array)
                {
                    items.extend(batch.iter().cloned());
                }
                match page
                    .get("nextCursor")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    Some(next) if seen.insert(next.to_string()) => cursor = Some(next.to_string()),
                    _ => return Ok::<Vec<Value>, StdioRpcError>(items),
                }
            }
        }
        .await;
        session.close().await;

        let items = res.map_err(|_| {
            ConfluaClientError::new(
                5,
                "codex_session_list_failed",
                "无法查询本机共享 Codex daemon 的会话",
            )
        })?;
        let mut rows: Vec<Value> = items
            .into_iter()
            .filter(|row| {
                !row.get("archived")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            })
            .filter_map(|row| {
                let raw_id = row.get("id").and_then(Value::as_str)?.trim();
                if raw_id.is_empty() {
                    return None;
                }
                let id = canonical_session_id(raw_id);
                let name = extract_thread_name(&row);
                let raw_status =
                    normalize_thread_status(row.get("status").and_then(|s| {
                        s.as_str().or_else(|| s.get("type").and_then(Value::as_str))
                    }));
                let daemon_status = if raw_status == "unavailable" {
                    "not_loaded"
                } else {
                    raw_status
                };
                let status = if raw_status != "unavailable" {
                    raw_status
                } else if current_tid
                    .as_deref()
                    .is_some_and(|tid| same_session_id(tid, &id))
                {
                    "open"
                } else {
                    "unknown"
                };
                Some(json!({
                    "id": id,
                    "name": name,
                    "status": status,
                    "daemonStatus": daemon_status,
                }))
            })
            .collect();
        rows.sort_by(|a, b| {
            b.get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .cmp(a.get("id").and_then(Value::as_str).unwrap_or(""))
        });
        Ok(Value::Array(rows))
    })
}

pub fn list_sessions(cwd: &str) -> Result<Value, ConfluaClientError> {
    let cfg = load_local_agent_config("codex", "codex");
    list_sessions_with_config(cwd, &cfg)
}

async fn read_and_validate_session(
    session: &mut LocalRpcSession,
    session_id: Uuid,
    target_dir: Option<&std::path::Path>,
    check_archived: bool,
) -> Result<Value, ConfluaClientError> {
    let expected_id = session_id.to_string();
    let result = session
        .call(
            "thread/read",
            json!({
                "threadId": expected_id,
                "includeTurns": false,
            }),
        )
        .await
        .map_err(|_| {
            ConfluaClientError::new(5, "codex_session_get_failed", "无法查询指定的 Codex 会话")
        })?;
    let thread = result.get("thread").unwrap_or(&result);
    let returned_raw = thread.get("id").and_then(Value::as_str).unwrap_or("");
    if !same_session_id(returned_raw, &expected_id) {
        return Err(ConfluaClientError::new(
            5,
            "session_identity_mismatch",
            "Codex 返回的会话身份不匹配",
        ));
    }
    let returned_id = canonical_session_id(returned_raw);
    let session_cwd = thread
        .get("cwd")
        .or_else(|| result.get("cwd"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(dir) = target_dir {
        if !directory_matches(session_cwd, dir) {
            return Err(ConfluaClientError::new(
                5,
                "codex_session_directory_mismatch",
                "无法确认会话属于指定目录",
            ));
        }
    }
    let raw_status = normalize_thread_status(
        thread
            .get("status")
            .and_then(|s| s.as_str().or_else(|| s.get("type").and_then(Value::as_str))),
    );
    let mut archived = thread
        .get("archived")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !archived && check_archived && raw_status == "unavailable" {
        archived = has_archived_thread(session, &returned_id, session_cwd).await;
    }
    let daemon_status = if raw_status == "unavailable" {
        "not_loaded"
    } else {
        raw_status
    };
    let current_tid = std::env::var("CODEX_THREAD_ID").ok();
    let (status, source) = if archived {
        ("archived", Some("archive_index"))
    } else if raw_status != "unavailable" {
        (raw_status, Some("daemon"))
    } else if current_tid
        .as_deref()
        .is_some_and(|tid| same_session_id(tid, &returned_id))
    {
        ("open", Some("current_session"))
    } else {
        ("unknown", None)
    };
    let model_provider = thread
        .get("modelProvider")
        .or_else(|| result.get("modelProvider"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(Some("openai"));
    let model = thread
        .get("model")
        .or_else(|| result.get("model"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let reasoning_effort = thread
        .get("reasoningEffort")
        .or_else(|| result.get("reasoningEffort"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    Ok(json!({
        "id": returned_id,
        "name": extract_thread_name(thread),
        "cwd": session_cwd,
        "daemonStatus": daemon_status,
        "status": status,
        "statusSource": source,
        "modelProvider": model_provider,
        "model": model,
        "reasoningEffort": reasoning_effort,
    }))
}

pub(crate) fn get_session_with_config(
    session_id: Uuid,
    cwd: Option<&str>,
    cfg: &LocalAgentConfig,
) -> Result<Value, ConfluaClientError> {
    let dir = match cwd {
        Some(c) => Some(validate_existing_dir(c, "codex_directory_invalid")?),
        None => None,
    };
    run_local_async(async {
        let mut session = open_codex_session(cfg).await.map_err(|_| {
            ConfluaClientError::new(5, "codex_session_get_failed", "无法查询指定的 Codex 会话")
        })?;
        let result =
            read_and_validate_session(&mut session, session_id, dir.as_deref(), true).await;
        session.close().await;
        result
    })
}

pub fn get_session(session_id: Uuid, cwd: Option<&str>) -> Result<Value, ConfluaClientError> {
    let cfg = load_local_agent_config("codex", "codex");
    get_session_with_config(session_id, cwd, &cfg)
}

pub(crate) fn list_queue_with_config(
    session_id: Uuid,
    cwd: Option<&str>,
    cfg: &LocalAgentConfig,
) -> Result<Value, ConfluaClientError> {
    let dir = match cwd {
        Some(c) => Some(validate_existing_dir(c, "codex_directory_invalid")?),
        None => None,
    };
    run_local_async(async {
        let mut session = open_codex_session(cfg).await.map_err(|_| {
            ConfluaClientError::new(5, "codex_session_get_failed", "无法查询指定的 Codex 会话")
        })?;
        let session_info = match read_and_validate_session(
            &mut session,
            session_id,
            dir.as_deref(),
            false,
        )
        .await
        {
            Ok(info) => info,
            Err(err) => {
                session.close().await;
                return Err(err);
            }
        };
        let confirmed_id = session_info
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let queue_res = async {
            let mut entries = Vec::new();
            let mut cursor: Option<String> = None;
            let mut seen = HashSet::new();
            loop {
                let page = session
                    .call(
                        "thread/queue/list",
                        json!({
                            "threadId": confirmed_id,
                            "cursor": cursor,
                            "limit": 100,
                        }),
                    )
                    .await?;
                if let Some(items) = page
                    .get("data")
                    .or_else(|| page.get("items"))
                    .and_then(Value::as_array)
                {
                    for entry in items {
                        entries.push(json!({
                            "id": entry.get("id").cloned().unwrap_or(Value::Null),
                            "clientUserMessageId": entry
                                .get("clientUserMessageId")
                                .or_else(|| entry.get("clientMessageId"))
                                .cloned()
                                .unwrap_or(Value::Null),
                        }));
                    }
                }
                match page
                    .get("nextCursor")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    Some(next) if seen.insert(next.to_string()) => cursor = Some(next.to_string()),
                    _ => return Ok::<Vec<Value>, StdioRpcError>(entries),
                }
            }
        }
        .await;
        session.close().await;

        let mapped = queue_res.map_err(|err| match err {
            StdioRpcError::Rejected { code: -32601, .. } => ConfluaClientError::new(
                5,
                "codex_queue_unsupported",
                "当前 Codex daemon 不支持查询等待队列",
            ),
            _ => ConfluaClientError::new(5, "codex_queue_list_failed", "无法查询 Codex 等待队列"),
        })?;
        Ok(Value::Array(mapped))
    })
}

pub fn list_queue(session_id: Uuid, cwd: Option<&str>) -> Result<Value, ConfluaClientError> {
    let cfg = load_local_agent_config("codex", "codex");
    list_queue_with_config(session_id, cwd, &cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::time::Duration;

    #[test]
    fn invalid_directory_returns_exit_code_2() {
        let err = list_sessions("/nonexistent/conflua/path/xyz").unwrap_err();
        assert_eq!(err.exit_code, 2);
        assert_eq!(err.code(), "codex_directory_invalid");
    }

    #[cfg(unix)]
    fn write_stub_codex_script(dir: &std::path::Path, body: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("stub-codex");
        std::fs::write(&path, body).unwrap();
        let mut perms = std::fs::metadata(&path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[cfg(unix)]
    #[test]
    fn codex_local_models_sessions_get_queue_and_errors_over_stdio() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().join("workspace");
        std::fs::create_dir_all(&ws).unwrap();
        let ws_canon =
            normalize_workspace_path(&std::fs::canonicalize(&ws).unwrap().to_string_lossy());
        let env_log = dir.path().join("env.json");
        let sid = Uuid::parse_str("11111111-1111-4111-8111-111111111111").unwrap();
        let sid_unsupported = Uuid::parse_str("22222222-2222-4222-8222-222222222222").unwrap();

        let script = write_stub_codex_script(
            dir.path(),
            &format!(
                r#"#!/usr/bin/env python3
import json, os, sys
from pathlib import Path

# Reject buggy proxy mode! Must be `app-server --listen stdio://`.
assert sys.argv[1:] == ["app-server", "--listen", "stdio://"], f"bad argv: {{sys.argv[1:]}}"
Path({env_log:?}).write_text(json.dumps({{
    "HTTPS_PROXY": os.environ.get("HTTPS_PROXY", ""),
}}), encoding="utf-8")

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}
    if method == "initialized":
        continue
    if method == "initialize":
        result = {{"serverInfo": {{"name": "stub-codex"}}}}
    elif method == "model/list":
        result = {{
            "data": [
                {{
                    "id": "gpt-5.4",
                    "model": "gpt-5.4",
                    "displayName": "GPT 5.4",
                    "description": "Flagship",
                    "defaultReasoningEffort": "high",
                    "supportedReasoningEfforts": [
                        {{"reasoningEffort": "low"}},
                        {{"reasoningEffort": "high"}}
                    ]
                }},
                {{"id": "hidden-m", "hidden": True}}
            ]
        }}
    elif method == "thread/list":
        if params.get("archived"):
            result = {{"data": []}}
        else:
            result = {{
                "data": [
                    {{
                        "id": "{sid}",
                        "preview": "Fix CLI hang\n\nchannelId:c1 messageSeq:1 sender:u1 recipient:a1",
                        "status": {{"type": "idle"}},
                        "cwd": "{ws_canon}",
                        "modelProvider": "openai",
                        "model": "gpt-5.4",
                        "reasoningEffort": "high"
                    }},
                    {{
                        "id": "{sid_unsupported}",
                        "name": "Archived Thread",
                        "archived": True,
                        "status": {{"type": "notLoaded"}},
                        "cwd": "{ws_canon}"
                    }}
                ]
            }}
    elif method == "thread/read":
        tid = params.get("threadId")
        result = {{
            "thread": {{
                "id": tid,
                "preview": "Fix CLI hang\n\nchannelId:c1 messageSeq:1 sender:u1 recipient:a1",
                "status": {{"type": "idle"}},
                "cwd": "{ws_canon}",
                "modelProvider": "openai",
                "model": "gpt-5.4",
                "reasoningEffort": "high"
            }}
        }}
    elif method == "thread/queue/list":
        if params.get("threadId") == "{sid_unsupported}":
            sys.stdout.write(json.dumps({{
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {{"code": -32601, "message": "Method not found"}}
            }}) + "\n")
            sys.stdout.flush()
            continue
        result = {{
            "data": [
                {{"id": "qs-1", "clientUserMessageId": "cm-1"}}
            ]
        }}
    else:
        result = {{}}
    sys.stdout.write(json.dumps({{"jsonrpc": "2.0", "id": req_id, "result": result}}) + "\n")
    sys.stdout.flush()
"#,
                env_log = env_log.to_string_lossy(),
            ),
        );

        let cfg = LocalAgentConfig {
            program: script,
            https_proxy: "http://127.0.0.1:7890".into(),
            timeout: Duration::from_secs(5),
        };

        let models = list_models_with_config(&cfg).unwrap();
        let arr = models.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["id"], "gpt-5.4");
        assert_eq!(arr[0]["model"], "gpt-5.4");
        assert_eq!(arr[0]["displayName"], "GPT 5.4");
        assert_eq!(arr[0]["description"], "Flagship");
        assert_eq!(arr[0]["defaultReasoningEffort"], "high");
        assert_eq!(arr[0]["supportedReasoningEfforts"], json!(["low", "high"]));

        // Verify HTTPS_PROXY preference was forwarded.
        let captured_env: Value =
            serde_json::from_str(&std::fs::read_to_string(&env_log).unwrap()).unwrap();
        assert_eq!(captured_env["HTTPS_PROXY"], "http://127.0.0.1:7890");

        let sessions = list_sessions_with_config(&ws.to_string_lossy(), &cfg).unwrap();
        let s_arr = sessions.as_array().unwrap();
        assert_eq!(s_arr.len(), 1);
        assert_eq!(s_arr[0]["id"], sid.to_string());
        assert_eq!(s_arr[0]["name"], "Fix CLI hang");
        assert_eq!(s_arr[0]["status"], "idle");
        assert_eq!(s_arr[0]["daemonStatus"], "idle");

        let detail = get_session_with_config(sid, Some(&ws.to_string_lossy()), &cfg).unwrap();
        assert_eq!(detail["id"], sid.to_string());
        assert_eq!(detail["name"], "Fix CLI hang");
        assert_eq!(detail["cwd"], ws_canon);
        assert_eq!(detail["daemonStatus"], "idle");
        assert_eq!(detail["status"], "idle");
        assert_eq!(detail["statusSource"], "daemon");
        assert_eq!(detail["modelProvider"], "openai");
        assert_eq!(detail["model"], "gpt-5.4");
        assert_eq!(detail["reasoningEffort"], "high");

        let other_dir = dir.path().join("other");
        std::fs::create_dir_all(&other_dir).unwrap();
        let mismatch =
            get_session_with_config(sid, Some(&other_dir.to_string_lossy()), &cfg).unwrap_err();
        assert_eq!(mismatch.exit_code, 5);
        assert_eq!(mismatch.code(), "codex_session_directory_mismatch");

        let queue = list_queue_with_config(sid, Some(&ws.to_string_lossy()), &cfg).unwrap();
        assert_eq!(
            queue,
            json!([{"id": "qs-1", "clientUserMessageId": "cm-1"}])
        );

        let unsup = list_queue_with_config(sid_unsupported, None, &cfg).unwrap_err();
        assert_eq!(unsup.exit_code, 5);
        assert_eq!(unsup.code(), "codex_queue_unsupported");
    }

    #[cfg(unix)]
    #[test]
    fn codex_local_times_out_and_kills_hanging_process() {
        let dir = tempfile::tempdir().unwrap();
        let script = write_stub_codex_script(
            dir.path(),
            "#!/usr/bin/env python3\nimport time\ntime.sleep(30)\n",
        );
        let cfg = LocalAgentConfig {
            program: script,
            https_proxy: String::new(),
            timeout: Duration::from_millis(200),
        };
        let started = std::time::Instant::now();
        let err = list_models_with_config(&cfg).unwrap_err();
        assert_eq!(err.exit_code, 5);
        assert_eq!(err.code(), "codex_models_failed");
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "timed out call took too long: {:?}",
            started.elapsed()
        );
    }
}
