use conflua_domain::{APP_NAME, VERSION};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{self, AsyncBufReadExt, AsyncWriteExt, BufReader};

const DEFAULT_PROTOCOL_VERSION: &str = "2024-11-05";
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: Option<String>,
    #[serde(default)]
    params: Option<Value>,
}

#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
struct JsonRpcError {
    code: i64,
    message: String,
}

impl JsonRpcResponse {
    fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: Some(result),
            error: None,
        }
    }

    fn err(id: Value, code: i64, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
            }),
        }
    }
}

/// Pure dispatcher returning `Some(response)` for requests and `None` for notifications.
pub fn handle_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let request: JsonRpcRequest = match serde_json::from_str(trimmed) {
        Ok(req) => req,
        Err(err) => {
            let resp =
                JsonRpcResponse::err(Value::Null, PARSE_ERROR, format!("Parse error: {err}"));
            return serde_json::to_string(&resp).ok();
        }
    };

    if request.jsonrpc.as_deref() != Some("2.0") {
        let id = request.id.unwrap_or(Value::Null);
        let resp = JsonRpcResponse::err(
            id,
            INVALID_REQUEST,
            "Invalid Request: jsonrpc must be '2.0'",
        );
        return serde_json::to_string(&resp).ok();
    }

    let Some(method) = request.method.as_deref() else {
        let id = request.id.unwrap_or(Value::Null);
        let resp = JsonRpcResponse::err(id, INVALID_REQUEST, "Invalid Request: missing method");
        return serde_json::to_string(&resp).ok();
    };

    // Notifications carry no `id` and never produce a response.
    let id = match request.id {
        Some(id) => id,
        None => {
            if method == "notifications/initialized" {
                tracing::debug!("MCP client initialized notification received");
            } else {
                tracing::debug!(method, "ignoring MCP notification");
            }
            return None;
        }
    };

    let response = match method {
        "initialize" => {
            let protocol_version = request
                .params
                .as_ref()
                .and_then(|p| p.get("protocolVersion"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(DEFAULT_PROTOCOL_VERSION);
            JsonRpcResponse::ok(
                id,
                json!({
                    "protocolVersion": protocol_version,
                    "capabilities": {
                        "tools": {
                            "listChanged": false
                        }
                    },
                    "serverInfo": {
                        "name": APP_NAME,
                        "version": VERSION
                    }
                }),
            )
        }
        "ping" => JsonRpcResponse::ok(id, json!({})),
        "tools/list" => JsonRpcResponse::ok(
            id,
            json!({
                "tools": [
                    {
                        "name": "member_catalog",
                        "description": "Discover your room/project context, member identity and peers.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "channel_id": {
                                    "type": "string",
                                    "title": "Channel Id"
                                }
                            },
                            "required": ["channel_id"]
                        }
                    }
                ]
            }),
        ),
        other => JsonRpcResponse::err(id, METHOD_NOT_FOUND, format!("Method not found: {other}")),
    };

    serde_json::to_string(&response).ok()
}

fn is_closed_pipe(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::BrokenPipe
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::UnexpectedEof
    )
}

pub async fn run() -> i32 {
    let stdin = io::stdin();
    let mut reader = BufReader::new(stdin).lines();
    let mut stdout = io::stdout();

    loop {
        match reader.next_line().await {
            Ok(Some(line)) => {
                if let Some(reply) = handle_line(&line) {
                    if let Err(err) = stdout.write_all(reply.as_bytes()).await {
                        if is_closed_pipe(&err) {
                            return 0;
                        }
                        tracing::error!(error = %err, "failed writing MCP response");
                        return 1;
                    }
                    if let Err(err) = stdout.write_all(b"\n").await {
                        if is_closed_pipe(&err) {
                            return 0;
                        }
                        tracing::error!(error = %err, "failed writing MCP newline");
                        return 1;
                    }
                    if let Err(err) = stdout.flush().await {
                        if is_closed_pipe(&err) {
                            return 0;
                        }
                        tracing::error!(error = %err, "failed flushing MCP stdout");
                        return 1;
                    }
                }
            }
            Ok(None) => return 0,
            Err(err) => {
                if is_closed_pipe(&err) {
                    return 0;
                }
                tracing::error!(error = %err, "failed reading MCP stdin");
                return 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_tools_list_ping_and_notification() {
        let init_reply = handle_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"1.0"}}}"#,
        )
        .expect("initialize returns response");
        let parsed: Value = serde_json::from_str(&init_reply).unwrap();
        assert_eq!(parsed["jsonrpc"], "2.0");
        assert_eq!(parsed["id"], 1);
        assert_eq!(parsed["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(parsed["result"]["serverInfo"]["name"], "conflua");
        assert_eq!(parsed["result"]["serverInfo"]["version"], VERSION);

        assert!(handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());

        let tools_reply = handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).unwrap();
        let tools_val: Value = serde_json::from_str(&tools_reply).unwrap();
        assert_eq!(tools_val["id"], 2);
        let tools = tools_val["result"]["tools"].as_array().unwrap();
        assert!(!tools.is_empty());
        assert!(tools.iter().any(|tool| tool["name"] == "member_catalog"));
        assert!(tools
            .iter()
            .find(|tool| tool["name"] == "member_catalog")
            .unwrap()["inputSchema"]["properties"]["channel_id"]
            .is_object());

        let ping_reply = handle_line(r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#).unwrap();
        let ping_val: Value = serde_json::from_str(&ping_reply).unwrap();
        assert_eq!(ping_val["result"], json!({}));
    }

    #[test]
    fn handles_parse_error_and_unknown_method() {
        let parse_err: Value = serde_json::from_str(&handle_line("{bad").unwrap()).unwrap();
        assert_eq!(parse_err["error"]["code"], PARSE_ERROR);

        let not_found: Value = serde_json::from_str(
            &handle_line(r#"{"jsonrpc":"2.0","id":9,"method":"nonexistent/call"}"#).unwrap(),
        )
        .unwrap();
        assert_eq!(not_found["id"], 9);
        assert_eq!(not_found["error"]["code"], METHOD_NOT_FOUND);
    }
}
