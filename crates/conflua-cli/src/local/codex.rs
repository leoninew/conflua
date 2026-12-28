use conflua_domain::VERSION;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    directory_matches, normalize_workspace_path, stdio_rpc_session, validate_existing_dir,
    StdioRpcError,
};
use crate::client::ConfluaClientError;

fn init_params() -> Value {
    json!({
        "clientInfo": {
            "name": "conflua",
            "title": "Conflua",
            "version": VERSION,
        }
    })
}

fn call_codex(
    method: &str,
    params: Value,
    error_code: &str,
    error_msg: &str,
) -> Result<Value, ConfluaClientError> {
    let responses = stdio_rpc_session(
        "codex",
        &["app-server", "proxy"],
        &[("initialize", init_params()), (method, params)],
    )
    .map_err(|err| match err {
        StdioRpcError::Rejected { code: -32601, .. } if error_code == "codex_queue_list_failed" => {
            ConfluaClientError::new(
                5,
                "codex_queue_unsupported",
                "当前 Codex daemon 不支持查询等待队列",
            )
        }
        _ => ConfluaClientError::new(5, error_code, error_msg),
    })?;
    Ok(responses.into_iter().nth(1).unwrap_or(Value::Null))
}

pub fn list_models() -> Result<Value, ConfluaClientError> {
    let result = call_codex(
        "model/list",
        json!({}),
        "codex_models_failed",
        "无法查询本机共享 Codex daemon 的模型列表",
    )?;
    let models = result
        .get("data")
        .or_else(|| result.get("models"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(Value::Array(models))
}

pub fn list_sessions(cwd: &str) -> Result<Value, ConfluaClientError> {
    let dir = validate_existing_dir(cwd, "codex_directory_invalid")?;
    let working_path = normalize_workspace_path(&dir.to_string_lossy());
    let result = call_codex(
        "thread/list",
        json!({ "cwd": working_path }),
        "codex_session_list_failed",
        "无法查询本机共享 Codex daemon 的会话",
    )?;
    let items = result
        .get("data")
        .or_else(|| result.get("threads"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let current_tid = std::env::var("CODEX_THREAD_ID").ok();
    let mut rows: Vec<Value> = items
        .into_iter()
        .filter(|row| {
            !row.get("archived")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .map(|row| {
            let id = row
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let name = row
                .get("name")
                .or_else(|| row.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let raw_status = row
                .get("status")
                .and_then(|s| s.as_str().or_else(|| s.get("type").and_then(Value::as_str)))
                .unwrap_or("unavailable");
            let daemon_status = if raw_status == "unavailable" {
                "not_loaded"
            } else {
                raw_status
            };
            let status = if raw_status != "unavailable" {
                raw_status
            } else if current_tid.as_deref() == Some(id.as_str()) {
                "open"
            } else {
                "unknown"
            };
            json!({
                "id": id,
                "name": name,
                "status": status,
                "daemonStatus": daemon_status,
            })
        })
        .collect();
    rows.sort_by(|a, b| {
        b.get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .cmp(a.get("id").and_then(Value::as_str).unwrap_or(""))
    });
    Ok(Value::Array(rows))
}

pub fn get_session(session_id: Uuid, cwd: Option<&str>) -> Result<Value, ConfluaClientError> {
    let dir = match cwd {
        Some(c) => Some(validate_existing_dir(c, "codex_directory_invalid")?),
        None => None,
    };
    let result = call_codex(
        "thread/read",
        json!({ "threadId": session_id.to_string(), "includeTurns": false }),
        "codex_session_get_failed",
        "无法查询指定的 Codex 会话",
    )?;
    let thread = result.get("thread").unwrap_or(&result);
    let returned_id = thread.get("id").and_then(Value::as_str).unwrap_or("");
    if returned_id != session_id.to_string() {
        return Err(ConfluaClientError::new(
            5,
            "session_identity_mismatch",
            "Codex 返回的会话身份不匹配",
        ));
    }
    let session_cwd = thread.get("cwd").and_then(Value::as_str);
    if let Some(target_dir) = &dir {
        if !directory_matches(session_cwd, target_dir) {
            return Err(ConfluaClientError::new(
                5,
                "codex_session_directory_mismatch",
                "无法确认会话属于指定目录",
            ));
        }
    }
    let archived = thread
        .get("archived")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let raw_status = thread
        .get("status")
        .and_then(|s| s.as_str().or_else(|| s.get("type").and_then(Value::as_str)))
        .unwrap_or("unavailable");
    let daemon_status = if raw_status == "unavailable" {
        "not_loaded"
    } else {
        raw_status
    };
    let (status, source) = if archived {
        ("archived", Some("archive_index"))
    } else if raw_status != "unavailable" {
        (raw_status, Some("daemon"))
    } else {
        ("unknown", None)
    };
    Ok(json!({
        "id": returned_id,
        "name": thread.get("name").or_else(|| thread.get("title")).and_then(Value::as_str),
        "cwd": session_cwd,
        "daemonStatus": daemon_status,
        "status": status,
        "statusSource": source,
        "modelProvider": thread.get("modelProvider").and_then(Value::as_str),
        "model": thread.get("model").and_then(Value::as_str),
        "reasoningEffort": thread.get("reasoningEffort").and_then(Value::as_str),
    }))
}

pub fn list_queue(session_id: Uuid, cwd: Option<&str>) -> Result<Value, ConfluaClientError> {
    let dir = match cwd {
        Some(c) => Some(validate_existing_dir(c, "codex_directory_invalid")?),
        None => None,
    };
    let session = get_session(session_id, dir.as_deref().and_then(|p| p.to_str()))?;
    let confirmed_id = session.get("id").and_then(Value::as_str).unwrap_or("");
    let result = call_codex(
        "thread/queuedMessages/list",
        json!({ "threadId": confirmed_id }),
        "codex_queue_list_failed",
        "无法查询 Codex 等待队列",
    )?;
    let items = result
        .get("items")
        .or_else(|| result.get("data"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mapped: Vec<Value> = items
        .into_iter()
        .map(|entry| {
            json!({
                "id": entry.get("id").cloned().unwrap_or(Value::Null),
                "clientUserMessageId": entry
                    .get("clientUserMessageId")
                    .or_else(|| entry.get("clientMessageId"))
                    .cloned()
                    .unwrap_or(Value::Null),
            })
        })
        .collect();
    Ok(Value::Array(mapped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_directory_returns_exit_code_2() {
        let err = list_sessions("/nonexistent/conflua/path/xyz").unwrap_err();
        assert_eq!(err.exit_code, 2);
        assert_eq!(err.code(), "codex_directory_invalid");
    }
}
