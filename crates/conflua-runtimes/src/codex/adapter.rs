use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use conflua_domain::VERSION;
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::codex::parsing::{
    is_thread_not_loaded_error, parse_mcp_catalog, parse_model_list, parse_session,
    parse_skill_list, permission_policy, CODEX_SOURCE_KINDS,
};
use crate::codex::rpc::{CodexNotificationHandler, CodexStdioClient};
use crate::process::https_proxy_overrides;
use crate::traits::{
    build_conflua_mcp_server, AgentRuntimeAdapter, BoxFuture, DeliveryReceipt, DeliveryRequest,
    InterruptResult, McpServerOption, ModelInfo, RuntimeError, RuntimeKind, RuntimeResult,
    SessionInfo, SkillOption, SubmissionMethod,
};

#[derive(Debug, Clone)]
pub struct CodexConfig {
    pub command: Vec<String>,
    pub cli_executable: String,
    pub conflua_url: String,
    pub timeout: Duration,
    pub permission: String,
    pub https_proxy: String,
    pub session_name_max_length: usize,
}

impl Default for CodexConfig {
    fn default() -> Self {
        Self {
            command: vec![
                "codex".into(),
                "app-server".into(),
                "--listen".into(),
                "stdio://".into(),
            ],
            cli_executable: "conflua-cli".into(),
            conflua_url: "http://127.0.0.1:9081".into(),
            timeout: Duration::from_secs(30),
            permission: "full-access".into(),
            https_proxy: String::new(),
            session_name_max_length: 40,
        }
    }
}

/// Codex app-server JSON-RPC 2.0 runtime adapter.
pub struct CodexAdapter {
    config: CodexConfig,
    client: Mutex<Option<Arc<CodexStdioClient>>>,
    on_notification: Option<CodexNotificationHandler>,
}

impl CodexAdapter {
    pub fn new(config: CodexConfig) -> Self {
        Self {
            config,
            client: Mutex::new(None),
            on_notification: None,
        }
    }

    pub fn with_notification_handler(mut self, handler: CodexNotificationHandler) -> Self {
        self.on_notification = Some(handler);
        self
    }

    async fn ensure_client(&self) -> RuntimeResult<Arc<CodexStdioClient>> {
        let mut guard = self.client.lock().await;
        if let Some(existing) = guard.as_ref() {
            if !existing.is_closed() {
                return Ok(Arc::clone(existing));
            }
        }
        let env: BTreeMap<String, String> = https_proxy_overrides(&self.config.https_proxy);
        let env_opt = (!env.is_empty()).then_some(&env);
        let client = Arc::new(
            CodexStdioClient::spawn(
                &self.config.command,
                self.config.timeout,
                env_opt,
                self.on_notification.clone(),
            )
            .await?,
        );
        client
            .call(
                "initialize",
                json!({
                    "clientInfo": { "name": "conflua", "version": VERSION }
                }),
            )
            .await?;
        client.notify("initialized", json!({})).await?;
        *guard = Some(Arc::clone(&client));
        Ok(client)
    }

    /// Persist a single Codex config key via `config/batchWrite`.
    pub async fn write_config(&self, key_path: &str, value: Value) -> RuntimeResult<()> {
        let client = self.ensure_client().await?;
        let res = client
            .call(
                "config/batchWrite",
                json!({
                    "edits": [{
                        "keyPath": key_path,
                        "value": value,
                        "mergeStrategy": "replace"
                    }]
                }),
            )
            .await?;
        if res.get("status").and_then(Value::as_str) != Some("ok") {
            return Err(RuntimeError::Configuration {
                runtime: "codex".into(),
                message: format!("Codex settings write was overridden for {key_path}"),
            });
        }
        Ok(())
    }

    pub async fn list_skills(
        &self,
        workspace_path: &str,
        force_reload: bool,
    ) -> RuntimeResult<Vec<SkillOption>> {
        let client = self.ensure_client().await?;
        let payload = client
            .call(
                "skills/list",
                json!({
                    "cwds": [workspace_path],
                    "forceReload": force_reload
                }),
            )
            .await?;
        Ok(parse_skill_list(&payload))
    }

    pub async fn read_thread(&self, thread_id: &str) -> RuntimeResult<SessionInfo> {
        let client = self.ensure_client().await?;
        let payload = client
            .call(
                "thread/read",
                json!({
                    "threadId": thread_id,
                    "includeTurns": false
                }),
            )
            .await?;
        let thread = payload.get("thread").unwrap_or(&payload);
        parse_session(thread, self.config.session_name_max_length, false)
    }

    pub async fn list_models_for_provider(
        &self,
        provider: Option<&str>,
    ) -> RuntimeResult<Vec<ModelInfo>> {
        let client = self.ensure_client().await?;
        let mut all = Vec::new();
        let mut cursor: Option<String> = None;
        let mut seen = std::collections::HashSet::new();
        loop {
            let mut params = json!({
                "includeHidden": false,
                "limit": 100,
                "cursor": cursor,
            });
            if let Some(p) = provider.map(str::trim).filter(|s| !s.is_empty()) {
                params["modelProvider"] = Value::String(p.to_string());
            }
            let payload = client.call("model/list", params).await?;
            all.extend(parse_model_list(&payload));
            let next = payload
                .get("nextCursor")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            match next {
                Some(c) if seen.insert(c.clone()) => cursor = Some(c),
                _ => return Ok(all),
            }
        }
    }

    pub async fn list_mcp_servers(&self, thread_id: &str) -> RuntimeResult<Vec<McpServerOption>> {
        let client = self.ensure_client().await?;
        let mut servers = Vec::new();
        let mut cursor: Option<String> = None;
        let mut include_thread_id = !thread_id.trim().is_empty();
        loop {
            let mut params = json!({
                "cursor": cursor,
                "limit": 100,
                "detail": "toolsAndAuthOnly"
            });
            if include_thread_id {
                params["threadId"] = Value::String(thread_id.to_string());
            }
            let payload = match client.call("mcpServerStatus/list", params).await {
                Ok(p) => p,
                Err(RuntimeError::RpcRejected { code: -32600, .. })
                    if include_thread_id && cursor.is_none() =>
                {
                    include_thread_id = false;
                    continue;
                }
                Err(err) => return Err(err),
            };
            let (page, next) = parse_mcp_catalog(&payload);
            servers.extend(page);
            match next {
                Some(c) => cursor = Some(c),
                None => return Ok(servers),
            }
        }
    }

    pub async fn update_session_model_with_cwd(
        &self,
        session_id: &str,
        cwd: Option<&str>,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
    ) -> RuntimeResult<SessionInfo> {
        let client = self.ensure_client().await?;
        let mut settings_params = json!({ "threadId": session_id });
        if let Some(m) = model {
            settings_params["model"] = Value::String(m.to_string());
        }
        if let Some(e) = reasoning_effort {
            settings_params["effort"] = Value::String(e.to_string());
        }
        let res = match client
            .call("thread/settings/update", settings_params.clone())
            .await
        {
            Ok(val) => val,
            Err(err) if is_thread_not_loaded_error(&err, session_id) => {
                if let Some(dir) = cwd.map(str::trim).filter(|s| !s.is_empty()) {
                    let _ = self.resume_thread(session_id, dir).await?;
                    client
                        .call("thread/settings/update", settings_params)
                        .await?
                } else {
                    return Err(err);
                }
            }
            Err(RuntimeError::RpcRejected { code: -32601, .. }) => {
                let mut fallback = json!({ "threadId": session_id });
                if let Some(m) = model {
                    fallback["model"] = Value::String(m.to_string());
                }
                if let Some(e) = reasoning_effort {
                    fallback["reasoningEffort"] = Value::String(e.to_string());
                }
                client.call("thread/setModel", fallback).await?
            }
            Err(err) => return Err(err),
        };
        let thread = res.get("thread").unwrap_or(&res);
        if let Ok(parsed) = parse_session(thread, self.config.session_name_max_length, false) {
            return Ok(parsed);
        }
        self.read_thread(session_id).await
    }

    /// Resume a thread injecting the `conflua` MCP server and permission policy.
    pub async fn resume_thread(&self, thread_id: &str, cwd: &str) -> RuntimeResult<SessionInfo> {
        let client = self.ensure_client().await?;
        let (approval, sandbox) = permission_policy(&self.config.permission);
        let mcp = build_conflua_mcp_server(
            &self.config.cli_executable,
            thread_id,
            &self.config.conflua_url,
        );
        let result = client
            .call(
                "thread/resume",
                json!({
                    "threadId": thread_id,
                    "cwd": cwd,
                    "approvalPolicy": approval,
                    "sandboxPolicy": sandbox,
                    "mcpServers": [mcp],
                }),
            )
            .await?;
        let thread = result.get("thread").unwrap_or(&result);
        parse_session(thread, self.config.session_name_max_length, false)
    }

    async fn enqueue_or_steer(
        &self,
        client: &CodexStdioClient,
        request: &DeliveryRequest,
    ) -> RuntimeResult<DeliveryReceipt> {
        let text = request.render_text();
        let input = json!([{ "type": "text", "text": text }]);

        if request.steer_if_active {
            let steer_res = client
                .call(
                    "turn/steer",
                    json!({
                        "threadId": request.target_session_id,
                        "clientUserMessageId": request.client_message_id,
                        "input": input,
                    }),
                )
                .await;
            match steer_res {
                Ok(val) => {
                    let sub_id = val
                        .get("turnId")
                        .or_else(|| val.get("id"))
                        .and_then(Value::as_str)
                        .unwrap_or(&request.client_message_id)
                        .to_string();
                    return Ok(DeliveryReceipt {
                        submission_id: sub_id,
                        method: SubmissionMethod::Steer,
                        raw: val,
                    });
                }
                Err(RuntimeError::RpcRejected { code: -32601, .. }) => {
                    // Fall back to thread/queue/add if server does not implement turn/steer.
                }
                Err(err) => return Err(err),
            }
        }

        let res = client
            .call(
                "thread/queue/add",
                json!({
                    "threadId": request.target_session_id,
                    "clientUserMessageId": request.client_message_id,
                    "input": input,
                }),
            )
            .await
            .map_err(|err| match err {
                RuntimeError::RpcRejected {
                    code: -32602..=-32600,
                    message,
                    ..
                } => RuntimeError::DeliveryRejected {
                    runtime: "codex".into(),
                    message,
                },
                RuntimeError::RpcRejected { message, .. } => RuntimeError::SubmissionUnknown {
                    runtime: "codex".into(),
                    method: "queue".into(),
                    message,
                },
                other => other,
            })?;

        let receipt = res.get("queuedSubmission").unwrap_or(&res);
        let sub_id = receipt
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Queue receipt missing submission id".into(),
            })?
            .to_string();
        if let Some(cid) = receipt.get("clientUserMessageId").and_then(Value::as_str) {
            if cid != request.client_message_id {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Queue receipt clientUserMessageId mismatch".into(),
                });
            }
        }
        Ok(DeliveryReceipt {
            submission_id: sub_id,
            method: SubmissionMethod::Queue,
            raw: receipt.clone(),
        })
    }
}

impl AgentRuntimeAdapter for CodexAdapter {
    fn runtime(&self) -> RuntimeKind {
        RuntimeKind::Codex
    }

    fn list_sessions<'a>(
        &'a self,
        workspace_path: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<Vec<SessionInfo>>> {
        Box::pin(async move {
            let client = self.ensure_client().await?;
            let mut params = json!({
                "sourceKinds": CODEX_SOURCE_KINDS,
                "limit": 100
            });
            if let Some(cwd) = workspace_path {
                params["cwd"] = Value::String(cwd.to_string());
            }
            let payload = client.call("thread/list", params).await?;
            let mut sessions = Vec::new();
            if let Some(items) = payload.get("data").and_then(Value::as_array) {
                for item in items {
                    if let Ok(info) =
                        parse_session(item, self.config.session_name_max_length, false)
                    {
                        sessions.push(info);
                    }
                }
            }
            Ok(sessions)
        })
    }

    fn list_models<'a>(
        &'a self,
        _session_id: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<Vec<ModelInfo>>> {
        Box::pin(async move { self.list_models_for_provider(None).await })
    }

    fn deliver<'a>(
        &'a self,
        request: &'a DeliveryRequest,
    ) -> BoxFuture<'a, RuntimeResult<DeliveryReceipt>> {
        Box::pin(async move {
            let client = self.ensure_client().await?;
            match self.enqueue_or_steer(&client, request).await {
                Err(err) if is_thread_not_loaded_error(&err, &request.target_session_id) => {
                    self.resume_thread(&request.target_session_id, &request.workspace_path)
                        .await?;
                    self.enqueue_or_steer(&client, request).await
                }
                other => other,
            }
        })
    }

    fn interrupt<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, RuntimeResult<InterruptResult>> {
        Box::pin(async move {
            let client = self.ensure_client().await?;
            let res = client
                .call("turn/interrupt", json!({ "threadId": session_id }))
                .await?;
            Ok(InterruptResult {
                session_id: session_id.to_string(),
                interrupted: res
                    .get("interrupted")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
                detail: None,
            })
        })
    }

    fn update_session_model<'a>(
        &'a self,
        session_id: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<SessionInfo>> {
        Box::pin(async move {
            self.update_session_model_with_cwd(session_id, None, model, reasoning_effort)
                .await
        })
    }

    fn close_session<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, RuntimeResult<()>> {
        Box::pin(async move {
            let client = self.ensure_client().await?;
            let _ = client
                .call("thread/unsubscribe", json!({ "threadId": session_id }))
                .await?;
            Ok(())
        })
    }

    fn shutdown<'a>(&'a self) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let client = self.client.lock().await.take();
            if let Some(c) = client {
                c.close().await;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn write_stub_codex(dir: &std::path::Path) -> String {
        let script = dir.join("stub_codex.py");
        let body = r#"import json, sys, time
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        sys.stdout.write("NON-JSON BANNER LINE\n")
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"serverInfo":{"name":"stub-codex"},"unknownField":42}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":[{"id":"th-1","modelProvider":"openai","status":{"type":"idle"},"preview":"Hello\n\nchannelId:ch1 messageSeq:1 sender:u recipient:a","extra":True}]}}) + "\n")
    elif method == "model/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":[{"id":"gpt-5.4","displayName":"GPT 5.4","isDefault":True,"supportedReasoningEfforts":["low","high"]}]}}) + "\n")
    elif method == "thread/queue/add":
        cid = params.get("clientUserMessageId")
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"queuedSubmission":{"id":"qs-99","clientUserMessageId":cid,"futureField":"ok"}}}) + "\n")
    elif method == "turn/steer":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"turnId":"turn-7","ok":True}}) + "\n")
    elif method == "turn/interrupt":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"interrupted":True}}) + "\n")
    elif method == "config/batchWrite":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"status":"ok"}}) + "\n")
    elif method == "slow/method":
        time.sleep(2.0)
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#;
        fs::write(&script, body).unwrap();
        script.display().to_string()
    }

    #[tokio::test]
    async fn codex_adapter_full_lifecycle_tolerance_and_timeout() {
        let dir = tempdir().unwrap();
        let script = write_stub_codex(dir.path());
        let adapter = CodexAdapter::new(CodexConfig {
            command: vec!["python3".into(), script],
            timeout: Duration::from_secs(3),
            ..Default::default()
        });

        let sessions = adapter.list_sessions(Some("/tmp/ws")).await.unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].name, "Hello");

        let models = adapter.list_models(None).await.unwrap();
        assert_eq!(models[0].model_id, "gpt-5.4");

        let req = DeliveryRequest {
            delivery_id: "d1".into(),
            channel_id: "ch1".into(),
            message_seq: 1,
            sender: "u1".into(),
            recipient: "a1".into(),
            target_session_id: "th-1".into(),
            client_message_id: "cm-1".into(),
            workspace_path: "/tmp/ws".into(),
            content: "ping".into(),
            refer_message_seq: None,
            capabilities: vec![],
            steer_if_active: false,
        };
        let queued = adapter.deliver(&req).await.unwrap();
        assert_eq!(queued.method, SubmissionMethod::Queue);
        assert_eq!(queued.submission_id, "qs-99");

        let steered = adapter
            .deliver(&DeliveryRequest {
                steer_if_active: true,
                ..req
            })
            .await
            .unwrap();
        assert_eq!(steered.method, SubmissionMethod::Steer);
        assert_eq!(steered.submission_id, "turn-7");

        let intr = adapter.interrupt("th-1").await.unwrap();
        assert!(intr.interrupted);

        adapter
            .write_config("model", json!("gpt-5.4"))
            .await
            .unwrap();

        let client = adapter.ensure_client().await.unwrap();
        let err = client
            .call_with_timeout("slow/method", json!({}), Duration::from_millis(80))
            .await
            .unwrap_err();
        assert!(matches!(err, RuntimeError::Timeout { .. }));

        adapter.shutdown().await;
    }
}
