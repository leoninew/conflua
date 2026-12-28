use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::oneshot;

use super::errors::ClaudeError;
use super::protocol::{ClaudeStreamClient, Frame};
use super::sessions_store::ClaudeSessionInfo;

pub const PLUGIN_MCP: &str = "plugin:conflua:conflua";
pub const CONFLUA_SYSTEM_PROMPT_APPEND: &str =
    "You are participating in a Conflua collaboration room. Ordinary assistant text is NOT visible to other members. Use the conflua MCP tools (e.g. message_publish) to reply.";

pub type ActivityCallback = Arc<dyn Fn(&str) + Send + Sync>;
pub type TerminalCallback = Arc<dyn Fn(&str, &str, &Value) + Send + Sync>;

#[derive(Debug, Clone)]
pub struct ClaudeRuntimeConfig {
    pub command: Vec<String>,
    pub permission: String,
    pub timeout: Duration,
    pub https_proxy: String,
    pub mcp_command: String,
    pub mcp_args: Vec<String>,
}

impl Default for ClaudeRuntimeConfig {
    fn default() -> Self {
        Self {
            command: vec!["claude".to_string()],
            permission: "full-access".to_string(),
            timeout: Duration::from_secs(30),
            https_proxy: String::new(),
            mcp_command: "conflua".to_string(),
            mcp_args: vec!["mcp".to_string()],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeModelOption {
    pub id: String,
    pub model: String,
    pub display_name: String,
    pub description: String,
    pub default_reasoning_effort: Option<String>,
    pub supported_reasoning_efforts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeModelCatalog {
    pub session_id: String,
    pub provider: String,
    pub current_model: Option<String>,
    pub current_reasoning_effort: Option<String>,
    pub models: Vec<ClaudeModelOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeInterruptResult {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeMcpToolOption {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeMcpServerOption {
    pub id: String,
    pub name: String,
    pub available: bool,
    pub status: String,
    pub tools: Vec<ClaudeMcpToolOption>,
}

struct SessionState {
    name: String,
    model: Option<String>,
    effort: Option<String>,
    sending: bool,
    interrupting: bool,
    turn: Option<(String, oneshot::Sender<bool>)>,
    servers: Vec<Frame>,
}

fn parse_models(initialized: &Value) -> Vec<ClaudeModelOption> {
    let mut out = Vec::new();
    let Some(rows) = initialized.get("models").and_then(Value::as_array) else {
        return out;
    };
    for row in rows {
        let Some(obj) = row.as_object() else {
            continue;
        };
        let model = obj
            .get("value")
            .or_else(|| obj.get("resolvedModel"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let Some(model_id) = model else {
            continue;
        };
        let efforts = obj
            .get("supportedEffortLevels")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        out.push(ClaudeModelOption {
            id: model_id.to_string(),
            model: model_id.to_string(),
            display_name: obj
                .get("displayName")
                .and_then(Value::as_str)
                .unwrap_or(model_id)
                .to_string(),
            description: obj
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            default_reasoning_effort: obj
                .get("defaultEffortLevel")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
            supported_reasoning_efforts: efforts,
        });
    }
    out
}

pub fn permission_mode_flag(permission: &str) -> &'static str {
    match permission {
        "accept-edits" => "acceptEdits",
        "default" => "dontAsk",
        _ => "bypassPermissions",
    }
}

pub fn build_claude_cli_args(
    config: &ClaudeRuntimeConfig,
    session_id: &str,
    conflua_url: &str,
    resume: bool,
    model: Option<&str>,
    reasoning_effort: Option<&str>,
) -> Vec<String> {
    let mcp_cfg = json!({
        "mcpServers": {
            "conflua": {
                "type": "stdio",
                "command": config.mcp_command,
                "args": config.mcp_args,
                "env": {
                    "CONFLUA_SESSION_ID": session_id,
                    "CONFLUA_URL": conflua_url.trim_end_matches('/'),
                }
            }
        }
    });
    let mut command = config.command.clone();
    command.extend([
        "-p".into(),
        "--input-format".into(),
        "stream-json".into(),
        "--output-format".into(),
        "stream-json".into(),
        "--verbose".into(),
        "--include-partial-messages".into(),
        "--permission-prompts".into(),
        "none".into(),
        "--permission-mode".into(),
        permission_mode_flag(&config.permission).into(),
        "--system-prompt-snapshot".into(),
        "off".into(),
        "--append-system-prompt".into(),
        CONFLUA_SYSTEM_PROMPT_APPEND.into(),
        "--mcp-config".into(),
        mcp_cfg.to_string(),
        if resume { "--resume" } else { "--session-id" }.into(),
        session_id.into(),
    ]);
    if config.permission != "full-access" {
        command.extend(["--allowedTools".into(), "mcp__conflua__*".into()]);
    }
    if let Some(m) = model.filter(|s| !s.is_empty()) {
        command.extend(["--model".into(), m.into()]);
    }
    if let Some(e) = reasoning_effort.filter(|s| !s.is_empty()) {
        command.extend(["--effort".into(), e.into()]);
    }
    command
}

fn proxy_env(https_proxy: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let trimmed = https_proxy.trim();
    if !trimmed.is_empty() {
        map.insert("HTTPS_PROXY".into(), trimmed.into());
        map.insert("https_proxy".into(), trimmed.into());
        map.insert("HTTP_PROXY".into(), trimmed.into());
        map.insert("http_proxy".into(), trimmed.into());
    }
    map
}

pub struct ManagedClaudeSession {
    pub session_id: String,
    pub cwd: String,
    pub models: Vec<ClaudeModelOption>,
    pub initialized: Value,
    timeout: Duration,
    client: ClaudeStreamClient,
    state: Arc<Mutex<SessionState>>,
    activity: ActivityCallback,
    terminal: TerminalCallback,
}

impl ManagedClaudeSession {
    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        session_id: String,
        cwd: String,
        config: &ClaudeRuntimeConfig,
        conflua_url: &str,
        resume: bool,
        name: String,
        model: Option<String>,
        initial_model: Option<String>,
        reasoning_effort: Option<String>,
        activity: ActivityCallback,
        terminal: TerminalCallback,
    ) -> Result<Self, ClaudeError> {
        let mut env = proxy_env(&config.https_proxy);
        env.insert("CONFLUA_SESSION_ID".into(), session_id.clone());
        env.insert(
            "CONFLUA_URL".into(),
            conflua_url.trim_end_matches('/').to_string(),
        );
        let command = build_claude_cli_args(
            config,
            &session_id,
            conflua_url,
            resume,
            model.as_deref(),
            reasoning_effort.as_deref(),
        );

        let state = Arc::new(Mutex::new(SessionState {
            name,
            model: model.or(initial_model),
            effort: reasoning_effort,
            sending: false,
            interrupting: false,
            turn: None,
            servers: Vec::new(),
        }));

        let sid_ev = session_id.clone();
        let state_ev = Arc::clone(&state);
        let activity_ev = Arc::clone(&activity);
        let terminal_ev = Arc::clone(&terminal);
        let on_event = Arc::new(move |frame: Frame| {
            let event_name = frame.get("type").and_then(Value::as_str);
            if event_name == Some("system")
                && frame.get("subtype").and_then(Value::as_str) == Some("init")
            {
                if let Ok(mut st) = state_ev.lock() {
                    if st.model.is_none() {
                        st.model = frame
                            .get("model")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned);
                    }
                    if let Some(arr) = frame.get("mcp_servers").and_then(Value::as_array) {
                        st.servers = arr.iter().filter(|v| v.is_object()).cloned().collect();
                    }
                }
            } else if event_name == Some("result") {
                let completed = state_ev.lock().ok().and_then(|mut st| st.turn.take());
                if let Some((_, tx)) = completed {
                    let aborted = frame.get("terminal_reason").and_then(Value::as_str)
                        == Some("aborted_streaming");
                    let _ = tx.send(aborted);
                }
                activity_ev(&sid_ev);
            }
            if let Some(ev) = event_name {
                terminal_ev(&sid_ev, ev, &frame);
            }
        });

        let sid_close = session_id.clone();
        let state_close = Arc::clone(&state);
        let activity_close = Arc::clone(&activity);
        let on_close = Arc::new(move || {
            if let Ok(mut st) = state_close.lock() {
                st.turn.take();
            }
            activity_close(&sid_close);
        });

        let client = ClaudeStreamClient::spawn(
            &command,
            config.timeout,
            Path::new(&cwd),
            &env,
            on_event,
            on_close,
        )?;

        let initialized = match client.call("initialize", json!({})).await {
            Ok(resp) => resp,
            Err(err) => {
                client.close();
                return Err(err);
            }
        };
        if initialized
            .get("account")
            .and_then(|a| a.get("tokenSource"))
            .and_then(Value::as_str)
            == Some("none")
        {
            client.close();
            return Err(ClaudeError::login_required());
        }
        let models = parse_models(&initialized);

        let session = Self {
            session_id,
            cwd,
            models,
            initialized,
            timeout: config.timeout,
            client,
            state,
            activity,
            terminal,
        };
        let servers = session.mcp_status().await;
        if servers.iter().any(|row| {
            row.get("name").and_then(Value::as_str) == Some(PLUGIN_MCP)
                && row.get("status").and_then(Value::as_str) != Some("disabled")
        }) {
            if let Err(err) = session
                .client
                .call(
                    "mcp_toggle",
                    json!({ "serverName": PLUGIN_MCP, "enabled": false }),
                )
                .await
            {
                let lower = err.to_string().to_lowercase();
                let ignorable = lower.contains("not found")
                    || lower.contains("unknown server")
                    || lower.contains("does not exist")
                    || lower.contains("no mcp server");
                if !ignorable {
                    session.client.close();
                    return Err(err);
                }
            }
        }
        Ok(session)
    }

    pub fn is_alive(&self) -> bool {
        self.client.is_alive()
    }

    pub fn close(&self) {
        self.client.close();
    }

    pub fn snapshot(&self) -> ClaudeSessionInfo {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let status = if !self.client.is_alive() {
            "offline"
        } else if st.sending || st.turn.is_some() {
            "active"
        } else {
            "idle"
        };
        ClaudeSessionInfo {
            id: self.session_id.clone(),
            provider: "claude".to_string(),
            runtime: "claude".to_string(),
            cwd: Some(self.cwd.clone()),
            name: st.name.clone(),
            model: st.model.clone(),
            reasoning_effort: st.effort.clone(),
            status: status.to_string(),
        }
    }

    pub async fn mcp_status(&self) -> Vec<Frame> {
        let fetched = self.client.call("mcp_status", json!({})).await.ok();
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(arr) = fetched
            .as_ref()
            .and_then(|v| v.get("mcpServers"))
            .and_then(Value::as_array)
        {
            st.servers = arr.iter().filter(|v| v.is_object()).cloned().collect();
        }
        st.servers.clone()
    }

    pub async fn submit(
        &self,
        blocks: Vec<Value>,
    ) -> Result<(String, oneshot::Receiver<bool>), ClaudeError> {
        let turn_id = crate::agent_setup::types::new_uuid_v4().to_string();
        let (tx, rx) = oneshot::channel();
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.turn.is_some() || st.sending || st.interrupting || !self.client.is_alive() {
                return Err(ClaudeError::Rejected(
                    "等待 Claude Code 会话空闲后投递".into(),
                ));
            }
            st.turn = Some((turn_id.clone(), tx));
            st.sending = true;
        }

        (self.activity)(&self.session_id);
        (self.terminal)(
            &self.session_id,
            "prompt_submitted",
            &json!({ "prompt": blocks }),
        );
        let send_res = self.client.send(json!({
            "type": "user",
            "uuid": turn_id,
            "session_id": self.session_id,
            "parent_tool_use_id": null,
            "message": { "role": "user", "content": blocks },
        }));
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.sending = false;
            if send_res.is_err() {
                st.turn.take();
            } else if st.name == "未命名会话" {
                if let Some(text) = blocks
                    .first()
                    .and_then(|b| b.get("text"))
                    .and_then(Value::as_str)
                {
                    let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    let clipped: String = compact.chars().take(160).collect();
                    if !clipped.is_empty() {
                        st.name = clipped;
                    }
                }
            }
        }
        (self.activity)(&self.session_id);
        send_res?;
        Ok((turn_id, rx))
    }

    pub async fn interrupt(&self) -> Result<ClaudeInterruptResult, ClaudeError> {
        let turn_id = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.sending || st.interrupting {
                return Err(ClaudeError::Timeout("Claude interrupt busy".into()));
            }
            let tid = match st.turn.as_ref() {
                Some((id, _)) => id.clone(),
                None => {
                    return Ok(ClaudeInterruptResult {
                        status: "not_running".to_string(),
                        turn_id: None,
                    });
                }
            };
            st.interrupting = true;
            tid
        };

        let call_res = self.client.call("interrupt", json!({})).await;
        if let Ok(mut st) = self.state.lock() {
            st.interrupting = false;
        }
        call_res?;
        Ok(ClaudeInterruptResult {
            status: "interrupted".to_string(),
            turn_id: Some(turn_id),
        })
    }

    pub fn catalog(&self) -> ClaudeModelCatalog {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        ClaudeModelCatalog {
            session_id: self.session_id.clone(),
            provider: "claude".to_string(),
            current_model: st.model.clone(),
            current_reasoning_effort: st.effort.clone(),
            models: self.models.clone(),
        }
    }

    pub async fn set_model(
        &self,
        model: &str,
        effort: Option<&str>,
    ) -> Result<ClaudeModelCatalog, ClaudeError> {
        let current_model = self.state.lock().ok().and_then(|st| st.model.clone());
        let option = self.models.iter().find(|opt| opt.model == model);
        if !self.models.is_empty() && option.is_none() && current_model.as_deref() != Some(model) {
            return Err(ClaudeError::Rejected(
                "Unsupported Claude model or effort".into(),
            ));
        }
        if let (Some(e), Some(opt)) = (effort, option) {
            if !opt.supported_reasoning_efforts.is_empty()
                && !opt.supported_reasoning_efforts.iter().any(|s| s == e)
            {
                return Err(ClaudeError::Rejected(
                    "Unsupported Claude model or effort".into(),
                ));
            }
        }
        if current_model.as_deref() != Some(model) {
            self.client
                .call("set_model", json!({ "model": model }))
                .await?;
            if let Ok(mut st) = self.state.lock() {
                st.model = Some(model.to_string());
            }
        }
        if let Some(e) = effort {
            let need_effort = self
                .state
                .lock()
                .ok()
                .and_then(|st| st.effort.clone())
                .as_deref()
                != Some(e);
            if need_effort {
                self.client
                    .call(
                        "apply_flag_settings",
                        json!({ "settings": { "effortLevel": e } }),
                    )
                    .await?;
                if let Ok(mut st) = self.state.lock() {
                    st.effort = Some(e.to_string());
                }
            }
        }
        let _ = self.timeout;
        Ok(self.catalog())
    }

    pub async fn mcp_catalog(&self) -> Vec<ClaudeMcpServerOption> {
        let mut servers = Vec::new();
        for row in self.mcp_status().await {
            let Some(obj) = row.as_object() else {
                continue;
            };
            let Some(name) = obj.get("name").and_then(Value::as_str) else {
                continue;
            };
            let status_raw = obj.get("status").and_then(Value::as_str).unwrap_or("");
            if name == PLUGIN_MCP || status_raw == "disabled" {
                continue;
            }
            let status = match status_raw {
                "connected" => "ready",
                "needs-auth" => "authentication_required",
                "pending" => "starting",
                _ => "unavailable",
            };
            let tools = obj
                .get("tools")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|t| {
                            let t_obj = t.as_object()?;
                            let t_name = t_obj.get("name").and_then(Value::as_str)?;
                            Some(ClaudeMcpToolOption {
                                name: t_name.to_string(),
                                description: t_obj
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            servers.push(ClaudeMcpServerOption {
                id: format!("mcp-{name}"),
                name: name.to_string(),
                available: status_raw == "connected",
                status: status.to_string(),
                tools,
            });
        }
        servers
    }
}
