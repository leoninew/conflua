use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use conflua_domain::VERSION;
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::acp::dialect::{AcpDialect, AcpOpenState};
use crate::acp::rpc::{AcpNotificationHandler, AcpRpcClient};
use crate::process::https_proxy_overrides;
use crate::traits::{
    build_conflua_mcp_server, AgentRuntimeAdapter, BoxFuture, DeliveryReceipt, DeliveryRequest,
    InterruptResult, ModelInfo, RuntimeKind, RuntimeResult, SessionInfo, SessionStatus,
    SubmissionMethod, CONFLUA_SYSTEM_PROMPT_APPEND,
};

#[derive(Debug, Clone)]
pub struct AcpLaunchConfig {
    pub command: Vec<String>,
    pub cli_executable: String,
    pub conflua_url: String,
    pub timeout: Duration,
    pub permission: String,
    pub https_proxy: String,
    pub model_cache_ttl: Duration,
}

impl AcpLaunchConfig {
    pub fn new(command: Vec<String>, conflua_url: impl Into<String>) -> Self {
        Self {
            command,
            cli_executable: "conflua-cli".into(),
            conflua_url: conflua_url.into(),
            timeout: Duration::from_secs(30),
            permission: "full-access".into(),
            https_proxy: String::new(),
            model_cache_ttl: Duration::from_secs(60),
        }
    }
}

struct CachedModels {
    fetched_at: Instant,
    models: Vec<ModelInfo>,
}

/// Shared ACP JSON-RPC 2.0 adapter parameterized by `AcpDialect` (`AntigravityDialect` / `GrokDialect`).
pub struct AcpRuntimeAdapter<D: AcpDialect> {
    dialect: D,
    config: AcpLaunchConfig,
    rpc: Mutex<Option<Arc<AcpRpcClient>>>,
    session_states: Mutex<HashMap<String, AcpOpenState>>,
    model_cache: Mutex<Option<CachedModels>>,
    on_notification: Option<AcpNotificationHandler>,
}

impl<D: AcpDialect + 'static> AcpRuntimeAdapter<D> {
    pub fn new(dialect: D, config: AcpLaunchConfig) -> Self {
        Self {
            dialect,
            config,
            rpc: Mutex::new(None),
            session_states: Mutex::new(HashMap::new()),
            model_cache: Mutex::new(None),
            on_notification: None,
        }
    }

    pub fn with_notification_handler(mut self, handler: AcpNotificationHandler) -> Self {
        self.on_notification = Some(handler);
        self
    }

    async fn ensure_rpc(&self) -> RuntimeResult<Arc<AcpRpcClient>> {
        let mut guard = self.rpc.lock().await;
        if let Some(existing) = guard.as_ref() {
            if !existing.is_closed() {
                return Ok(Arc::clone(existing));
            }
        }
        let launch_cmd = self
            .dialect
            .transform_worker_command(&self.config.command, &self.config.permission)?;
        let mut env: BTreeMap<String, String> = self.dialect.child_env_defaults();
        env.extend(https_proxy_overrides(&self.config.https_proxy));
        let env_opt = (!env.is_empty()).then_some(&env);

        let client = Arc::new(
            AcpRpcClient::spawn(
                &launch_cmd,
                self.dialect.display_name(),
                self.config.timeout,
                env_opt,
                self.on_notification.clone(),
            )
            .await?,
        );
        let _ = client
            .call(
                "initialize",
                json!({
                    "protocolVersion": 1,
                    "clientInfo": { "name": "conflua", "version": VERSION },
                    "clientCapabilities": {}
                }),
            )
            .await?;
        *guard = Some(Arc::clone(&client));
        Ok(client)
    }

    pub async fn open_session(&self, session_id: &str, cwd: &str) -> RuntimeResult<AcpOpenState> {
        let rpc = self.ensure_rpc().await?;
        let mcp = build_conflua_mcp_server(
            &self.config.cli_executable,
            session_id,
            &self.config.conflua_url,
        );
        let params =
            self.dialect
                .build_resume_params(session_id, cwd, &mcp, CONFLUA_SYSTEM_PROMPT_APPEND);
        let resume_res = rpc.call("session/resume", params).await?;
        let state = self.dialect.parse_open_state(&Value::Null, &resume_res);
        self.session_states
            .lock()
            .await
            .insert(session_id.to_string(), state.clone());
        if !state.available_models.is_empty() {
            let models: Vec<ModelInfo> = state
                .available_models
                .iter()
                .cloned()
                .map(ModelInfo::from)
                .collect();
            *self.model_cache.lock().await = Some(CachedModels {
                fetched_at: Instant::now(),
                models,
            });
        }
        Ok(state)
    }

    pub async fn session_model_state(
        &self,
        session_id: &str,
        cwd: Option<&str>,
    ) -> RuntimeResult<(Option<String>, Option<String>, Vec<ModelInfo>)> {
        let existing = self.session_states.lock().await.get(session_id).cloned();
        let state = match existing {
            Some(st) => st,
            None => {
                let resolved_cwd = cwd.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(".");
                self.open_session(session_id, resolved_cwd).await?
            }
        };
        let mut models: Vec<ModelInfo> = state
            .available_models
            .into_iter()
            .map(ModelInfo::from)
            .collect();
        if models.is_empty() {
            models = self.list_models(None).await?;
        }
        Ok((
            state.current_model_id,
            state.current_reasoning_effort,
            models,
        ))
    }

    pub async fn update_session_model_state(
        &self,
        session_id: &str,
        cwd: Option<&str>,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
    ) -> RuntimeResult<(Option<String>, Option<String>, Vec<ModelInfo>)> {
        let current = match self.session_states.lock().await.get(session_id).cloned() {
            Some(st) => st,
            None => {
                let resolved_cwd = cwd.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(".");
                self.open_session(session_id, resolved_cwd).await?
            }
        };
        let rpc = self.ensure_rpc().await?;
        let updated = self
            .dialect
            .apply_model_and_effort(&rpc, session_id, current, model, reasoning_effort)
            .await?;
        self.session_states
            .lock()
            .await
            .insert(session_id.to_string(), updated.clone());
        let mut models: Vec<ModelInfo> = updated
            .available_models
            .into_iter()
            .map(ModelInfo::from)
            .collect();
        if models.is_empty() {
            models = self.list_models(None).await?;
        }
        Ok((
            updated.current_model_id,
            updated.current_reasoning_effort,
            models,
        ))
    }

    fn state_to_session_info(&self, session_id: &str, state: &AcpOpenState) -> SessionInfo {
        SessionInfo {
            id: session_id.to_string(),
            runtime: self.dialect.runtime(),
            provider: self.dialect.runtime().as_str().to_string(),
            name: session_id.to_string(),
            status: SessionStatus::Idle,
            archived: false,
            model: state.current_model_id.clone(),
            reasoning_effort: state.current_reasoning_effort.clone(),
            cwd: None,
            updated_at: None,
            extra: Value::Null,
        }
    }
}

impl<D: AcpDialect + 'static> AgentRuntimeAdapter for AcpRuntimeAdapter<D> {
    fn runtime(&self) -> RuntimeKind {
        self.dialect.runtime()
    }

    fn list_sessions<'a>(
        &'a self,
        workspace_path: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<Vec<SessionInfo>>> {
        Box::pin(async move {
            let rpc = self.ensure_rpc().await?;
            let mut params = json!({});
            if let Some(cwd) = workspace_path {
                params["cwd"] = Value::String(cwd.to_string());
            }
            let resp = rpc.call("session/list", params).await?;
            let mut out = Vec::new();
            if let Some(items) = resp.get("sessions").and_then(Value::as_array) {
                for item in items {
                    let Some(id) = item
                        .get("sessionId")
                        .or_else(|| item.get("id"))
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    let title = item
                        .get("title")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(id);
                    out.push(SessionInfo {
                        id: id.to_string(),
                        runtime: self.dialect.runtime(),
                        provider: self.dialect.runtime().as_str().to_string(),
                        name: title.to_string(),
                        status: SessionStatus::Idle,
                        archived: false,
                        model: item
                            .get("model")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned),
                        reasoning_effort: item
                            .get("reasoningEffort")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned),
                        cwd: item
                            .get("cwd")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned),
                        updated_at: item
                            .get("updatedAt")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned),
                        extra: item.clone(),
                    });
                }
            }
            Ok(out)
        })
    }

    fn list_models<'a>(
        &'a self,
        session_id: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<Vec<ModelInfo>>> {
        Box::pin(async move {
            if let Some(sid) = session_id {
                let state = self.session_states.lock().await.get(sid).cloned();
                if let Some(st) = state {
                    let models: Vec<ModelInfo> = st
                        .available_models
                        .into_iter()
                        .map(ModelInfo::from)
                        .collect();
                    if !models.is_empty() {
                        *self.model_cache.lock().await = Some(CachedModels {
                            fetched_at: Instant::now(),
                            models: models.clone(),
                        });
                        return Ok(models);
                    }
                }
            }
            if let Some(cached) = self.model_cache.lock().await.as_ref() {
                if cached.fetched_at.elapsed() < self.config.model_cache_ttl {
                    return Ok(cached.models.clone());
                }
            }
            {
                let states = self.session_states.lock().await;
                if let Some(st) = states.values().find(|s| !s.available_models.is_empty()) {
                    let models: Vec<ModelInfo> = st
                        .available_models
                        .iter()
                        .cloned()
                        .map(ModelInfo::from)
                        .collect();
                    *self.model_cache.lock().await = Some(CachedModels {
                        fetched_at: Instant::now(),
                        models: models.clone(),
                    });
                    return Ok(models);
                }
            }
            let proxy_env = https_proxy_overrides(&self.config.https_proxy);
            let env_opt = (!proxy_env.is_empty()).then_some(&proxy_env);
            let parsed = self
                .dialect
                .load_cli_models(&self.config.command, self.config.timeout, env_opt)
                .await?;
            let models: Vec<ModelInfo> = parsed.into_iter().map(ModelInfo::from).collect();
            *self.model_cache.lock().await = Some(CachedModels {
                fetched_at: Instant::now(),
                models: models.clone(),
            });
            Ok(models)
        })
    }

    fn deliver<'a>(
        &'a self,
        request: &'a DeliveryRequest,
    ) -> BoxFuture<'a, RuntimeResult<DeliveryReceipt>> {
        Box::pin(async move {
            let rpc = self.ensure_rpc().await?;
            let has_state = self
                .session_states
                .lock()
                .await
                .contains_key(&request.target_session_id);
            if !has_state {
                let _ = self
                    .open_session(&request.target_session_id, &request.workspace_path)
                    .await?;
            }
            let text = request.render_text();
            let resp = rpc
                .call(
                    "session/prompt",
                    json!({
                        "sessionId": request.target_session_id,
                        "prompt": [{ "type": "text", "text": text }],
                    }),
                )
                .await?;
            let sub_id = resp
                .get("turnId")
                .or_else(|| resp.get("id"))
                .and_then(Value::as_str)
                .unwrap_or(&request.client_message_id)
                .to_string();
            Ok(DeliveryReceipt {
                submission_id: sub_id,
                method: SubmissionMethod::Prompt,
                raw: resp,
            })
        })
    }

    fn interrupt<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, RuntimeResult<InterruptResult>> {
        Box::pin(async move {
            let rpc = self.ensure_rpc().await?;
            rpc.notify("session/cancel", json!({ "sessionId": session_id }))
                .await?;
            Ok(InterruptResult {
                session_id: session_id.to_string(),
                interrupted: true,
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
            let rpc = self.ensure_rpc().await?;
            let current = self
                .session_states
                .lock()
                .await
                .get(session_id)
                .cloned()
                .unwrap_or_default();
            let updated = self
                .dialect
                .apply_model_and_effort(&rpc, session_id, current, model, reasoning_effort)
                .await?;
            self.session_states
                .lock()
                .await
                .insert(session_id.to_string(), updated.clone());
            Ok(self.state_to_session_info(session_id, &updated))
        })
    }

    fn close_session<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, RuntimeResult<()>> {
        Box::pin(async move {
            self.session_states.lock().await.remove(session_id);
            Ok(())
        })
    }

    fn shutdown<'a>(&'a self) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.session_states.lock().await.clear();
            let rpc = self.rpc.lock().await.take();
            if let Some(client) = rpc {
                client.close().await;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::antigravity::AntigravityDialect;
    use crate::acp::grok::GrokDialect;
    use crate::traits::RuntimeError;
    use std::fs;
    use tempfile::tempdir;

    fn write_stub_acp(dir: &std::path::Path) -> String {
        let script = dir.join("stub_acp.py");
        let body = r#"import json, sys
thought_key = "reasoning_effort" if "--always-approve" in sys.argv else "thought_level"
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        sys.stdout.write("NOISY LOG LINE\n")
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"protocolVersion":1,"unknown":True}}) + "\n")
    elif method == "session/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"sessions":[{"sessionId":"s-1","title":"Demo","cwd":"/tmp","extra":1}]}}) + "\n")
    elif method == "session/resume":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"configOptions":[{"id":"model","currentValue":"m-a","options":[{"value":"m-a","name":"Model A"},{"value":"m-b","name":"Model B"}]},{"id":thought_key,"currentValue":"medium","options":[{"value":"low"},{"value":"medium"},{"value":"high"}]}]}}) + "\n")
    elif method == "session/set_config_option":
        cid = params.get("configId")
        val = params.get("value")
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"configOptions":[{"id":"model","currentValue":val if cid=="model" else "m-a","options":[{"value":"m-a"},{"value":"m-b"}]},{"id":thought_key,"currentValue":val if cid==thought_key else "medium","options":[{"value":"low"},{"value":"medium"},{"value":"high"}]}]}}) + "\n")
    elif method == "session/prompt":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"turnId":"t-42"}}) + "\n")
    elif method == "session/cancel":
        continue
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#;
        fs::write(&script, body).unwrap();
        script.display().to_string()
    }

    #[tokio::test]
    async fn antigravity_and_grok_dialects_work_over_stub_acp() {
        let dir = tempdir().unwrap();
        let script = write_stub_acp(dir.path());

        let agy = AcpRuntimeAdapter::new(
            AntigravityDialect,
            AcpLaunchConfig::new(
                vec!["python3".into(), script.clone()],
                "http://127.0.0.1:9081",
            ),
        );
        let sessions = agy.list_sessions(Some("/tmp")).await.unwrap();
        assert_eq!(sessions[0].id, "s-1");

        let req = DeliveryRequest {
            delivery_id: "d1".into(),
            channel_id: "c1".into(),
            message_seq: 1,
            sender: "u".into(),
            recipient: "a".into(),
            target_session_id: "s-1".into(),
            client_message_id: "cm-1".into(),
            workspace_path: "/tmp".into(),
            content: "hello".into(),
            refer_message_seq: None,
            capabilities: vec![],
            steer_if_active: false,
        };
        let receipt = agy.deliver(&req).await.unwrap();
        assert_eq!(receipt.method, SubmissionMethod::Prompt);
        assert_eq!(receipt.submission_id, "t-42");

        let models = agy.list_models(Some("s-1")).await.unwrap();
        assert_eq!(models.len(), 2);

        let updated = agy
            .update_session_model("s-1", Some("m-b"), Some("high"))
            .await
            .unwrap();
        assert_eq!(updated.model.as_deref(), Some("m-b"));
        assert_eq!(updated.reasoning_effort.as_deref(), Some("high"));

        let bad_effort = agy
            .update_session_model("s-1", None, Some("bogus"))
            .await
            .unwrap_err();
        assert!(matches!(
            bad_effort,
            RuntimeError::RpcRejected { code: -32602, .. }
        ));
        agy.interrupt("s-1").await.unwrap();
        agy.shutdown().await;

        let grok = AcpRuntimeAdapter::new(
            GrokDialect,
            AcpLaunchConfig::new(
                vec!["python3".into(), script, "agent".into()],
                "http://127.0.0.1:9081",
            ),
        );
        let g_state = grok.open_session("s-1", "/tmp").await.unwrap();
        assert_eq!(g_state.current_model_id.as_deref(), Some("m-a"));
        assert_eq!(g_state.current_reasoning_effort.as_deref(), Some("medium"));
        let g_upd = grok
            .update_session_model("s-1", Some("m-b"), Some("high"))
            .await
            .unwrap();
        assert_eq!(g_upd.reasoning_effort.as_deref(), Some("high"));
        grok.shutdown().await;
    }

    #[test]
    fn grok_cli_models_and_auth_error_detection() {
        let out = "Header\nAvailable models:\n  - grok-4 (default)\n  * grok-3-mini\n";
        let models = GrokDialect::parse_cli_models_output(out).unwrap();
        assert_eq!(models, vec!["grok-4", "grok-3-mini"]);
        assert!(GrokDialect::is_auth_failure_output(
            "401 Unauthorized: invalid API key"
        ));
        assert!(!GrokDialect::is_auth_failure_output("network timeout"));
    }
}
