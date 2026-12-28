use conflua_domain::VERSION;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    directory_matches, normalize_workspace_path, stdio_rpc_session, validate_existing_dir,
};
use crate::client::ConfluaClientError;

fn init_params() -> Value {
    json!({
        "protocolVersion": 1,
        "clientInfo": {
            "name": "conflua",
            "version": VERSION,
        }
    })
}

fn call_agy(
    method: &str,
    params: Value,
    error_code: &str,
    error_msg: &str,
) -> Result<Value, ConfluaClientError> {
    let responses = stdio_rpc_session(
        "agy",
        &["acp", "--stdio"],
        &[("initialize", init_params()), (method, params)],
    )
    .map_err(|_| ConfluaClientError::new(5, error_code, error_msg))?;
    Ok(responses.into_iter().nth(1).unwrap_or(Value::Null))
}

pub fn list_models() -> Result<Value, ConfluaClientError> {
    let result = call_agy(
        "models/list",
        json!({}),
        "agy_models_failed",
        "无法查询本机 Antigravity 模型列表",
    )?;
    let models = result
        .get("models")
        .or_else(|| result.get("data"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(Value::Array(models))
}

pub fn list_sessions(cwd: &str) -> Result<Value, ConfluaClientError> {
    let dir = validate_existing_dir(cwd, "agy_directory_invalid")?;
    let working_path = normalize_workspace_path(&dir.to_string_lossy());
    let result = call_agy(
        "session/list",
        json!({ "cwd": working_path }),
        "agy_session_list_failed",
        "无法查询本机 Antigravity 会话",
    )?;
    let sessions = result
        .get("sessions")
        .or_else(|| result.get("data"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let rows: Vec<Value> = sessions
        .into_iter()
        .map(|s| {
            json!({
                "id": s.get("sessionId").or_else(|| s.get("id")).cloned().unwrap_or(Value::Null),
                "name": s.get("title").or_else(|| s.get("name")).cloned().unwrap_or(Value::Null),
                "cwd": s.get("cwd").cloned().unwrap_or(Value::Null),
                "status": s.get("status").cloned().unwrap_or(json!("available")),
            })
        })
        .collect();
    Ok(Value::Array(rows))
}

pub fn get_session(session_id: Uuid, cwd: Option<&str>) -> Result<Value, ConfluaClientError> {
    let dir = match cwd {
        Some(c) => Some(validate_existing_dir(c, "agy_directory_invalid")?),
        None => None,
    };
    let result = call_agy(
        "session/list",
        json!({}),
        "agy_session_get_failed",
        "无法查询指定的 Antigravity 会话",
    )?;
    let target = session_id.to_string();
    let found = result
        .get("sessions")
        .or_else(|| result.get("data"))
        .and_then(Value::as_array)
        .and_then(|items| {
            items.iter().find(|s| {
                s.get("sessionId")
                    .or_else(|| s.get("id"))
                    .and_then(Value::as_str)
                    == Some(target.as_str())
            })
        })
        .ok_or_else(|| {
            ConfluaClientError::new(
                3,
                "agy_session_not_found",
                "本机不存在指定的 Antigravity 会话",
            )
        })?;

    let returned_id = found
        .get("sessionId")
        .or_else(|| found.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if returned_id != target {
        return Err(ConfluaClientError::new(
            5,
            "session_identity_mismatch",
            "Antigravity 返回的会话身份不匹配",
        ));
    }
    let session_cwd = found.get("cwd").and_then(Value::as_str);
    if let Some(target_dir) = &dir {
        if !directory_matches(session_cwd, target_dir) {
            return Err(ConfluaClientError::new(
                5,
                "agy_session_directory_mismatch",
                "无法确认会话属于指定目录",
            ));
        }
    }
    Ok(json!({
        "id": returned_id,
        "name": found.get("title").or_else(|| found.get("name")).cloned().unwrap_or(Value::Null),
        "cwd": session_cwd,
        "runtime": "antigravity",
        "provider": found.get("provider").cloned().unwrap_or(json!("antigravity")),
        "status": found.get("status").cloned().unwrap_or(json!("available")),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_directory_returns_exit_code_2() {
        let err = list_sessions("/nonexistent/conflua/agy/xyz").unwrap_err();
        assert_eq!(err.exit_code, 2);
        assert_eq!(err.code(), "agy_directory_invalid");
    }
}
