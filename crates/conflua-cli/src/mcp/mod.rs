mod dispatch;

use std::collections::HashSet;
use std::sync::OnceLock;

use conflua_domain::{APP_NAME, VERSION};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tokio::io::{self, AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::client::ConfluaClient;

const DEFAULT_PROTOCOL_VERSION: &str = "2025-03-26";
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

const CATALOG_RAW: &str = include_str!("catalog.json");

struct Catalog {
    capabilities: Value,
    instructions: String,
    tools: Vec<Value>,
    tool_names: HashSet<String>,
    allowed_args: std::collections::HashMap<String, HashSet<String>>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let parsed: Value =
            serde_json::from_str(CATALOG_RAW).expect("embedded mcp/catalog.json must be valid");
        let capabilities = parsed
            .get("capabilities")
            .cloned()
            .unwrap_or_else(|| json!({"tools": {"listChanged": false}}));
        let instructions = parsed
            .get("instructions")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let tools = parsed
            .get("tools")
            .and_then(Value::as_array)
            .cloned()
            .expect("embedded mcp/catalog.json must contain tools array");
        let mut tool_names = HashSet::with_capacity(tools.len());
        let mut allowed_args = std::collections::HashMap::with_capacity(tools.len());
        for tool in &tools {
            if let Some(name) = tool.get("name").and_then(Value::as_str) {
                tool_names.insert(name.to_string());
                let keys: HashSet<String> = tool
                    .get("inputSchema")
                    .and_then(|s| s.get("properties"))
                    .and_then(Value::as_object)
                    .map(|m| m.keys().cloned().collect())
                    .unwrap_or_default();
                allowed_args.insert(name.to_string(), keys);
            }
        }
        Catalog {
            capabilities,
            instructions,
            tools,
            tool_names,
            allowed_args,
        }
    })
}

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

fn extract_meta_session_id(params: Option<&Value>) -> Option<String> {
    let meta = params?.get("_meta")?.as_object()?;
    for key in ["threadId", "conversationId", "sessionId"] {
        if let Some(value) = meta.get(key).and_then(Value::as_str) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

async fn handle_tools_call(
    client: &ConfluaClient,
    id: Value,
    params: Option<&Value>,
) -> JsonRpcResponse {
    let Some(params_obj) = params.and_then(Value::as_object) else {
        return JsonRpcResponse::err(id, INVALID_PARAMS, "tools/call requires an object params");
    };
    let Some(name) = params_obj.get("name").and_then(Value::as_str) else {
        return JsonRpcResponse::err(id, INVALID_PARAMS, "tools/call requires string name");
    };
    let empty = Map::new();
    let args = match params_obj.get("arguments") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(map)) => map,
        Some(_) => {
            return JsonRpcResponse::err(
                id,
                INVALID_PARAMS,
                "tools/call arguments must be an object",
            );
        }
    };

    let cat = catalog();
    if !cat.tool_names.contains(name) {
        return JsonRpcResponse::err(id, INVALID_PARAMS, format!("Unknown tool: {name}"));
    }

    if dispatch::is_strict_tool(name) {
        if let Some(allowed) = cat.allowed_args.get(name) {
            if args.keys().any(|k| !allowed.contains(k)) {
                return JsonRpcResponse::err(
                    id,
                    INVALID_PARAMS,
                    format!("Unknown {name} arguments"),
                );
            }
        }
    }

    let meta_session = extract_meta_session_id(params);
    match dispatch::call_tool(client, meta_session.as_deref(), name, args).await {
        Ok(api_result) => {
            let payload = api_result.to_json_envelope();
            let text = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
            JsonRpcResponse::ok(
                id,
                json!({
                    "content": [{ "type": "text", "text": text }],
                    "structuredContent": payload,
                    "isError": false,
                }),
            )
        }
        Err(dispatch::DispatchError::Client(err)) => {
            let payload = err.to_json_envelope();
            let text = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
            JsonRpcResponse::ok(
                id,
                json!({
                    "content": [{ "type": "text", "text": text }],
                    "structuredContent": payload,
                    "isError": true,
                }),
            )
        }
        Err(dispatch::DispatchError::InvalidParams(message)) => {
            JsonRpcResponse::err(id, INVALID_PARAMS, message)
        }
    }
}

/// Pure sync handler for non-I/O JSON-RPC requests (`initialize`, `ping`, `tools/list`).
pub fn handle_line_sync(line: &str) -> Option<String> {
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

    let cat = catalog();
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
                    "capabilities": cat.capabilities,
                    "serverInfo": {
                        "name": APP_NAME,
                        "version": VERSION
                    },
                    "instructions": cat.instructions,
                }),
            )
        }
        "ping" => JsonRpcResponse::ok(id, json!({})),
        "tools/list" => JsonRpcResponse::ok(id, json!({ "tools": cat.tools })),
        other => JsonRpcResponse::err(id, METHOD_NOT_FOUND, format!("Method not found: {other}")),
    };

    serde_json::to_string(&response).ok()
}

pub async fn handle_line(client: &ConfluaClient, line: &str) -> Option<String> {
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

    let Some(id) = request.id else {
        if method == "notifications/initialized" {
            tracing::debug!("MCP client initialized notification received");
        } else {
            tracing::debug!(method, "ignoring MCP notification");
        }
        return None;
    };

    let response = match method {
        "initialize" | "ping" | "tools/list" => return handle_line_sync(trimmed),
        "tools/call" => handle_tools_call(client, id, request.params.as_ref()).await,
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

pub async fn run(client: ConfluaClient) -> i32 {
    let stdin = io::stdin();
    let mut reader = BufReader::new(stdin).lines();
    let mut stdout = io::stdout();

    loop {
        match reader.next_line().await {
            Ok(Some(line)) => {
                if let Some(reply) = handle_line(&client, &line).await {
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
        let init_reply = handle_line_sync(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"test","version":"1.0"}}}"#,
        )
        .expect("initialize returns response");
        let parsed: Value = serde_json::from_str(&init_reply).unwrap();
        assert_eq!(parsed["jsonrpc"], "2.0");
        assert_eq!(parsed["id"], 1);
        assert_eq!(parsed["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(parsed["result"]["serverInfo"]["name"], "conflua");
        assert_eq!(parsed["result"]["serverInfo"]["version"], VERSION);
        assert!(parsed["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("message_publish"));

        assert!(
            handle_line_sync(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none()
        );

        let tools_reply =
            handle_line_sync(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).unwrap();
        let tools_val: Value = serde_json::from_str(&tools_reply).unwrap();
        let tools = tools_val["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 57);
        for tool in tools {
            let name = tool["name"].as_str().unwrap();
            assert!(
                dispatch::is_known_tool(name),
                "tool {name} missing from dispatch table"
            );
            let ann = tool["annotations"].as_object().unwrap();
            for key in [
                "readOnlyHint",
                "destructiveHint",
                "idempotentHint",
                "openWorldHint",
            ] {
                assert!(
                    ann.get(key).and_then(Value::as_bool).is_some(),
                    "tool {name} missing bool annotation {key}"
                );
            }
        }

        let ping_reply = handle_line_sync(r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#).unwrap();
        let ping_val: Value = serde_json::from_str(&ping_reply).unwrap();
        assert_eq!(ping_val["result"], json!({}));
    }

    #[test]
    fn handles_parse_error_and_unknown_method() {
        let parse_err: Value = serde_json::from_str(&handle_line_sync("{bad").unwrap()).unwrap();
        assert_eq!(parse_err["error"]["code"], PARSE_ERROR);

        let not_found: Value = serde_json::from_str(
            &handle_line_sync(r#"{"jsonrpc":"2.0","id":9,"method":"nonexistent/call"}"#).unwrap(),
        )
        .unwrap();
        assert_eq!(not_found["id"], 9);
        assert_eq!(not_found["error"]["code"], METHOD_NOT_FOUND);
    }

    #[tokio::test]
    async fn strict_tool_rejects_unknown_argument() {
        let client = ConfluaClient::new("http://127.0.0.1:9081", None, None, None, true).unwrap();
        let reply = handle_line(
            &client,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"room_delete","arguments":{"room_id":"r1","bogus":1}}}"#,
        )
        .await
        .unwrap();
        let parsed: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(parsed["error"]["code"], INVALID_PARAMS);
    }

    #[tokio::test]
    async fn missing_session_returns_tool_error_envelope() {
        let prev = std::env::var_os("ANTIGRAVITY_CONVERSATION_ID");
        std::env::remove_var("ANTIGRAVITY_CONVERSATION_ID");
        let client = ConfluaClient::new("http://127.0.0.1:9081", None, None, None, true).unwrap();
        let reply = handle_line(
            &client,
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"preferences_get","arguments":{}}}"#,
        )
        .await
        .unwrap();
        if let Some(val) = prev {
            std::env::set_var("ANTIGRAVITY_CONVERSATION_ID", val);
        }
        let parsed: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(parsed["result"]["isError"], true);
        let text = parsed["result"]["content"][0]["text"].as_str().unwrap();
        let body: Value = serde_json::from_str(text).unwrap();
        assert_eq!(body["error"]["code"], "session_required");
    }
}
