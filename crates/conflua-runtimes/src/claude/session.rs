use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::oneshot;

use super::errors::ClaudeError;
use super::protocol::{ClaudeStreamClient, Frame};
use super::sessions_store::ClaudeSessionInfo;
use super::terminal::ClaudeEventNormalizer;
use crate::traits::PromptMode;

pub const PLUGIN_MCP: &str = "plugin:conflua:conflua";
pub const CLAUDE_DISCONNECTED_ERROR: &str = "Claude Code 会话已断开";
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

struct ActiveTurn {
    turn_id: String,
    done_tx: oneshot::Sender<bool>,
    started_at: Instant,
}

struct SessionState {
    name: String,
    model: Option<String>,
    effort: Option<String>,
    sending: bool,
    interrupting: bool,
    turn: Option<ActiveTurn>,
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
    build_claude_cli_args_with_mode(
        config,
        session_id,
        conflua_url,
        resume,
        model,
        reasoning_effort,
        PromptMode::Collaboration,
    )
}

pub fn build_claude_cli_args_with_mode(
    config: &ClaudeRuntimeConfig,
    session_id: &str,
    conflua_url: &str,
    resume: bool,
    model: Option<&str>,
    reasoning_effort: Option<&str>,
    prompt_mode: PromptMode,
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
    let system_prompt_append = match prompt_mode {
        PromptMode::Collaboration => CONFLUA_SYSTEM_PROMPT_APPEND,
        PromptMode::Direct => crate::traits::CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND,
    };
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
        system_prompt_append.into(),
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

/// Hosted Claude Code subprocess session.
///
/// Terminal event contract for callers (such as `RuntimeManager`):
/// every turn that emits `"prompt_submitted"` is guaranteed to emit exactly one matching
/// `"result"` frame through the same `TerminalCallback` in strict order—either the real CLI
/// `"result"` frame, or a canonical error `"result"` frame constructed via
/// `ClaudeEventNormalizer::build_error_result_frame` when `submit()` fails after emitting
/// `"prompt_submitted"` or when the subprocess disconnects mid-turn. Callers should NOT
/// fabricate manual `TurnFinished` events on `TerminalHub`.
pub struct ManagedClaudeSession {
    pub session_id: String,
    pub cwd: String,
    pub prompt_mode: PromptMode,
    pub models: Vec<ClaudeModelOption>,
    pub initialized: Value,
    timeout: Duration,
    client: ClaudeStreamClient,
    state: Arc<Mutex<SessionState>>,
    /// Serializes `terminal` callback delivery with turn state transitions (lock order:
    /// `terminal_lock` -> `state`, never reversed) so `"prompt_submitted"` and synthetic
    /// error `"result"` frames never race with stdout reader frames or `on_close`.
    terminal_lock: Arc<Mutex<()>>,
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
        effort_resolver: Option<crate::traits::ModelEffortResolver>,
        activity: ActivityCallback,
        terminal: TerminalCallback,
    ) -> Result<Self, ClaudeError> {
        Self::start_with_mode(
            session_id,
            cwd,
            config,
            conflua_url,
            resume,
            name,
            model,
            initial_model,
            reasoning_effort,
            effort_resolver,
            PromptMode::Collaboration,
            activity,
            terminal,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn start_with_mode(
        session_id: String,
        cwd: String,
        config: &ClaudeRuntimeConfig,
        conflua_url: &str,
        resume: bool,
        name: String,
        model: Option<String>,
        initial_model: Option<String>,
        reasoning_effort: Option<String>,
        effort_resolver: Option<crate::traits::ModelEffortResolver>,
        prompt_mode: PromptMode,
        activity: ActivityCallback,
        terminal: TerminalCallback,
    ) -> Result<Self, ClaudeError> {
        let mut env = proxy_env(&config.https_proxy);
        env.insert("CONFLUA_SESSION_ID".into(), session_id.clone());
        env.insert(
            "CONFLUA_URL".into(),
            conflua_url.trim_end_matches('/').to_string(),
        );
        // On resume, defer effort application until after `initialize` so we can validate against
        // the active model's supported effort levels and degrade gracefully instead of failing launch.
        let cli_effort = if resume {
            None
        } else {
            reasoning_effort.as_deref()
        };
        let command = build_claude_cli_args_with_mode(
            config,
            &session_id,
            conflua_url,
            resume,
            model.as_deref(),
            cli_effort,
            prompt_mode,
        );

        let initial_state_effort = if resume {
            None
        } else {
            reasoning_effort.clone()
        };
        let state = Arc::new(Mutex::new(SessionState {
            name,
            model: model.or(initial_model),
            effort: initial_state_effort,
            sending: false,
            interrupting: false,
            turn: None,
            servers: Vec::new(),
        }));
        let terminal_lock = Arc::new(Mutex::new(()));

        let sid_ev = session_id.clone();
        let state_ev = Arc::clone(&state);
        let terminal_lock_ev = Arc::clone(&terminal_lock);
        let activity_ev = Arc::clone(&activity);
        let terminal_ev = Arc::clone(&terminal);
        let on_event = Arc::new(move |frame: Frame| {
            let event_name = frame.get("type").and_then(Value::as_str);
            let mut completed_turn: Option<(ActiveTurn, bool)> = None;
            let mut notify_activity = false;
            {
                let _term_guard = terminal_lock_ev.lock().unwrap_or_else(|e| e.into_inner());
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
                    if let Some(active) = completed {
                        let aborted = frame.get("terminal_reason").and_then(Value::as_str)
                            == Some("aborted_streaming");
                        completed_turn = Some((active, aborted));
                    }
                    notify_activity = true;
                }
                if let Some(ev) = event_name {
                    terminal_ev(&sid_ev, ev, &frame);
                }
            }
            if let Some((active, aborted)) = completed_turn {
                let _ = active.done_tx.send(aborted);
            }
            if notify_activity {
                activity_ev(&sid_ev);
            }
        });

        let sid_close = session_id.clone();
        let state_close = Arc::clone(&state);
        let terminal_lock_close = Arc::clone(&terminal_lock);
        let activity_close = Arc::clone(&activity);
        let terminal_close = Arc::clone(&terminal);
        let on_close = Arc::new(move || {
            let unfinished = {
                let _term_guard = terminal_lock_close
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let unfinished = state_close.lock().ok().and_then(|mut st| st.turn.take());
                if let Some(ref active) = unfinished {
                    let duration_ms = Some(active.started_at.elapsed().as_millis() as i64);
                    let error_frame = ClaudeEventNormalizer::build_error_result_frame(
                        CLAUDE_DISCONNECTED_ERROR,
                        duration_ms,
                    );
                    terminal_close(&sid_close, "result", &error_frame);
                }
                unfinished
            };
            // Drop `done_tx` only after `terminal_close` has finished recording `TurnFinished`.
            drop(unfinished);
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
            prompt_mode,
            models,
            initialized,
            timeout: config.timeout,
            client,
            state,
            terminal_lock,
            activity,
            terminal,
        };
        if resume && (reasoning_effort.is_some() || effort_resolver.is_some()) {
            let current_model = session
                .state
                .lock()
                .ok()
                .and_then(|st| st.model.clone())
                .or_else(|| {
                    session
                        .initialized
                        .get("model")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                });
            let supported_efforts = current_model
                .as_deref()
                .and_then(|m| session.models.iter().find(|opt| opt.model == m))
                .map(|opt| opt.supported_reasoning_efforts.clone())
                .unwrap_or_default();
            let configured = effort_resolver
                .as_ref()
                .and_then(|f| f(current_model.as_deref()));
            if let Some(target_effort) =
                conflua_domain::preferences::resolve_resume_reasoning_effort(
                    reasoning_effort.as_deref(),
                    configured.as_deref(),
                    &supported_efforts,
                )
            {
                match session
                    .client
                    .call(
                        "apply_flag_settings",
                        json!({ "settings": { "effortLevel": target_effort } }),
                    )
                    .await
                {
                    Ok(_) => {
                        if let Ok(mut st) = session.state.lock() {
                            st.effort = Some(target_effort);
                        }
                    }
                    Err(err) => {
                        tracing::warn!(
                            session_id = %session.session_id,
                            effort = %target_effort,
                            error = %err,
                            "failed to restore reasoning effort on Claude resume; continuing"
                        );
                    }
                }
            }
        }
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

    /// Submit a prompt turn to the hosted Claude Code process.
    ///
    /// Emits `"prompt_submitted"` before writing to stdin and guarantees that if `send()` fails
    /// (or the subprocess subsequently closes without sending `"result"`), a single canonical error
    /// `"result"` frame is emitted via `self.terminal` in strict order so `ClaudeEventNormalizer`
    /// closes the exact `claude-turn-N` turn cleanly.
    pub async fn submit(
        &self,
        blocks: Vec<Value>,
    ) -> Result<(String, oneshot::Receiver<bool>), ClaudeError> {
        let turn_id = crate::agent_setup::types::new_uuid_v4().to_string();
        let (tx, rx) = oneshot::channel();
        {
            let _term_guard = self.terminal_lock.lock().unwrap_or_else(|e| e.into_inner());
            {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if st.turn.is_some() || st.sending || st.interrupting || !self.client.is_alive() {
                    return Err(ClaudeError::Rejected(
                        "等待 Claude Code 会话空闲后投递".into(),
                    ));
                }
                st.turn = Some(ActiveTurn {
                    turn_id: turn_id.clone(),
                    done_tx: tx,
                    started_at: Instant::now(),
                });
                st.sending = true;
            }
            (self.terminal)(
                &self.session_id,
                "prompt_submitted",
                &json!({ "prompt": blocks }),
            );
        }

        (self.activity)(&self.session_id);
        let send_res = self.client.send(json!({
            "type": "user",
            "uuid": turn_id,
            "session_id": self.session_id,
            "parent_tool_use_id": null,
            "message": { "role": "user", "content": blocks },
        }));
        if let Err(err) = send_res {
            let failed_turn = {
                let _term_guard = self.terminal_lock.lock().unwrap_or_else(|e| e.into_inner());
                let failed_turn = {
                    let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    st.sending = false;
                    st.turn.take()
                };
                if let Some(ref active) = failed_turn {
                    let duration_ms = Some(active.started_at.elapsed().as_millis() as i64);
                    let error_frame = ClaudeEventNormalizer::build_error_result_frame(
                        &err.to_string(),
                        duration_ms,
                    );
                    (self.terminal)(&self.session_id, "result", &error_frame);
                }
                failed_turn
            };
            drop(failed_turn);
            (self.activity)(&self.session_id);
            return Err(err);
        }
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.sending = false;
            if st.name == "未命名会话" {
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
        Ok((turn_id, rx))
    }

    pub async fn interrupt(&self) -> Result<ClaudeInterruptResult, ClaudeError> {
        let turn_id = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.sending || st.interrupting {
                return Err(ClaudeError::Timeout("Claude interrupt busy".into()));
            }
            let tid = match st.turn.as_ref() {
                Some(active) => active.turn_id.clone(),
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
                "session_model_not_available: 模型已不可用，请刷新列表".into(),
            ));
        }
        if let (Some(e), Some(opt)) = (effort, option) {
            if !opt.supported_reasoning_efforts.is_empty()
                && !opt.supported_reasoning_efforts.iter().any(|s| s == e)
            {
                return Err(ClaudeError::Rejected(
                    "session_model_update_rejected: 推理强度不受当前模型支持，请刷新列表".into(),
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
                id: crate::inline_skills::make_mcp_server_id("claude", name),
                name: name.to_string(),
                available: status_raw == "connected",
                status: status.to_string(),
                tools,
            });
        }
        servers
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::OnceLock;

    use tempfile::tempdir;

    use super::*;
    use crate::terminal::{
        TerminalActivityEvent, TerminalHub, TerminalStepKind, TerminalStepStatus,
        TerminalTurnStatus,
    };

    fn event_turn_id(ev: &TerminalActivityEvent) -> Option<&str> {
        match ev {
            TerminalActivityEvent::TurnStarted { turn_id, .. }
            | TerminalActivityEvent::TurnFinished { turn_id, .. }
            | TerminalActivityEvent::ReasoningDelta { turn_id, .. }
            | TerminalActivityEvent::ReasoningCompleted { turn_id, .. }
            | TerminalActivityEvent::StepStarted { turn_id, .. }
            | TerminalActivityEvent::StepOutputDelta { turn_id, .. }
            | TerminalActivityEvent::StepFinished { turn_id, .. }
            | TerminalActivityEvent::PlanUpdated { turn_id, .. }
            | TerminalActivityEvent::AssistantDelta { turn_id, .. }
            | TerminalActivityEvent::AssistantCompleted { turn_id, .. } => Some(turn_id.as_str()),
            TerminalActivityEvent::Error { turn_id, .. } => turn_id.as_deref(),
        }
    }

    fn write_stub_script(dir: &Path, name: &str, body: &str) -> String {
        let path = dir.join(name);
        fs::write(&path, body).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path.to_string_lossy().to_string()
    }

    #[tokio::test]
    async fn normal_session_turn_routes_thinking_tools_text_and_result_to_claude_turn_1() {
        let dir = tempdir().unwrap();
        let stub = write_stub_script(
            dir.path(),
            "claude-normal-stub",
            r#"#!/usr/bin/env python3
import json, sys
for raw in sys.stdin:
    msg = json.loads(raw)
    if msg.get("type") == "control_request":
        rid = msg["request_id"]
        sub = msg["request"]["subtype"]
        if sub == "initialize":
            print(json.dumps({
                "type": "control_response",
                "response": {
                    "subtype": "success",
                    "request_id": rid,
                    "response": {
                        "account": {"tokenSource": "oauth"},
                        "models": [{"value": "claude-sonnet-4-5", "displayName": "Sonnet"}],
                    },
                },
            }), flush=True)
        elif sub == "mcp_status":
            print(json.dumps({
                "type": "control_response",
                "response": {"subtype": "success", "request_id": rid, "response": {"mcpServers": []}},
            }), flush=True)
    elif msg.get("type") == "user":
        print(json.dumps({"type": "stream_event", "event": {"type": "content_block_start", "index": 0, "content_block": {"type": "thinking"}}}), flush=True)
        print(json.dumps({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "inspecting"}}}), flush=True)
        print(json.dumps({"type": "stream_event", "event": {"type": "content_block_stop", "index": 0}}), flush=True)
        print(json.dumps({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "tu-check", "name": "Bash", "input": {"command": "echo hi"}}]}}), flush=True)
        print(json.dumps({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "tu-check", "content": "hi", "is_error": False}]}}), flush=True)
        print(json.dumps({"type": "stream_event", "event": {"type": "content_block_start", "index": 1, "content_block": {"type": "text"}}}), flush=True)
        print(json.dumps({"type": "stream_event", "event": {"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "done"}}}), flush=True)
        print(json.dumps({"type": "stream_event", "event": {"type": "content_block_stop", "index": 1}}), flush=True)
        print(json.dumps({"type": "result", "is_error": False, "subtype": "success", "duration_ms": 11}), flush=True)
"#,
        );

        let hub = TerminalHub::default();
        let normalizer = Arc::new(ClaudeEventNormalizer::new(hub.clone()));
        let norm_cb = Arc::clone(&normalizer);
        let config = ClaudeRuntimeConfig {
            command: vec![stub],
            timeout: Duration::from_secs(5),
            ..Default::default()
        };
        let sid = crate::agent_setup::types::new_uuid_v4().to_string();
        let session = ManagedClaudeSession::start(
            sid.clone(),
            dir.path().to_string_lossy().to_string(),
            &config,
            "http://127.0.0.1:9081",
            false,
            "未命名会话".to_string(),
            None,
            None,
            None,
            None,
            Arc::new(|_| {}),
            Arc::new(move |s, ev, data| norm_cb.handle_event(s, ev, data)),
        )
        .await
        .expect("stub session starts");

        let (submitted_uuid, done_rx) = session
            .submit(vec![json!({ "type": "text", "text": "run check" })])
            .await
            .expect("submit succeeds");
        let aborted = tokio::time::timeout(Duration::from_secs(5), done_rx)
            .await
            .unwrap()
            .unwrap();
        assert!(!aborted);
        assert!(!normalizer.has_active_turn(&sid));

        let sub = hub.subscribe_events(&sid).unwrap();
        let events = &sub.initial_events;
        assert!(events
            .iter()
            .all(|ev| event_turn_id(ev) == Some("claude-turn-1")));
        assert!(events
            .iter()
            .all(|ev| event_turn_id(ev) != Some(submitted_uuid.as_str())));
        assert!(matches!(
            events.last(),
            Some(TerminalActivityEvent::TurnFinished {
                turn_id,
                status: TerminalTurnStatus::Completed,
                duration_ms: Some(11),
                ..
            }) if turn_id == "claude-turn-1"
        ));

        session.close();
    }

    #[tokio::test]
    async fn mid_turn_disconnect_closes_active_claude_turn_via_normalizer() {
        let dir = tempdir().unwrap();
        let stub = write_stub_script(
            dir.path(),
            "claude-crash-stub",
            r#"#!/usr/bin/env python3
import json, sys
for raw in sys.stdin:
    msg = json.loads(raw)
    if msg.get("type") == "control_request":
        rid = msg["request_id"]
        sub = msg["request"]["subtype"]
        if sub == "initialize":
            print(json.dumps({
                "type": "control_response",
                "response": {
                    "subtype": "success",
                    "request_id": rid,
                    "response": {
                        "account": {"tokenSource": "oauth"},
                        "models": [{"value": "claude-sonnet-4-5", "displayName": "Sonnet"}],
                    },
                },
            }), flush=True)
        elif sub == "mcp_status":
            print(json.dumps({
                "type": "control_response",
                "response": {"subtype": "success", "request_id": rid, "response": {"mcpServers": []}},
            }), flush=True)
    elif msg.get("type") == "user":
        # Emit open reasoning, open tool, and open assistant stream, then exit without "result".
        print(json.dumps({"type": "stream_event", "event": {"type": "content_block_start", "index": 0, "content_block": {"type": "thinking"}}}), flush=True)
        print(json.dumps({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "half thought"}}}), flush=True)
        print(json.dumps({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "tu-mid", "name": "Bash", "input": {"command": "long-job"}}]}}), flush=True)
        print(json.dumps({"type": "stream_event", "event": {"type": "content_block_start", "index": 1, "content_block": {"type": "text"}}}), flush=True)
        print(json.dumps({"type": "stream_event", "event": {"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "partial answer"}}}), flush=True)
        sys.exit(1)
"#,
        );

        let hub = TerminalHub::default();
        let normalizer = Arc::new(ClaudeEventNormalizer::new(hub.clone()));
        let norm_cb = Arc::clone(&normalizer);
        let config = ClaudeRuntimeConfig {
            command: vec![stub],
            timeout: Duration::from_secs(5),
            ..Default::default()
        };
        let sid = crate::agent_setup::types::new_uuid_v4().to_string();
        let session = ManagedClaudeSession::start(
            sid.clone(),
            dir.path().to_string_lossy().to_string(),
            &config,
            "http://127.0.0.1:9081",
            false,
            "未命名会话".to_string(),
            None,
            None,
            None,
            None,
            Arc::new(|_| {}),
            Arc::new(move |s, ev, data| norm_cb.handle_event(s, ev, data)),
        )
        .await
        .expect("stub session starts");

        let (submitted_uuid, done_rx) = session
            .submit(vec![json!({ "type": "text", "text": "crash mid turn" })])
            .await
            .expect("submit succeeds before crash");

        // Subprocess crashes before sending CLI "result"; done_rx resolves with Err only AFTER
        // on_close emits the canonical error "result" through the terminal callback.
        let wait_res = tokio::time::timeout(Duration::from_secs(5), done_rx)
            .await
            .expect("done_rx wakes promptly on disconnect");
        assert!(wait_res.is_err());
        assert!(!normalizer.has_active_turn(&sid));

        let sub = hub.subscribe_events(&sid).unwrap();
        let events = &sub.initial_events;
        assert!(events
            .iter()
            .all(|ev| event_turn_id(ev) == Some("claude-turn-1")));
        assert!(events
            .iter()
            .all(|ev| event_turn_id(ev) != Some(submitted_uuid.as_str())));

        let finished_turns: Vec<_> = events
            .iter()
            .filter(|ev| matches!(ev, TerminalActivityEvent::TurnFinished { .. }))
            .collect();
        assert_eq!(finished_turns.len(), 1);
        assert!(events
            .iter()
            .any(|ev| matches!(ev, TerminalActivityEvent::ReasoningCompleted { .. })));
        assert!(events
            .iter()
            .any(|ev| matches!(ev, TerminalActivityEvent::AssistantCompleted { .. })));
        assert!(events.iter().any(|ev| matches!(
            ev,
            TerminalActivityEvent::StepFinished {
                item_id,
                kind: TerminalStepKind::Command,
                status: TerminalStepStatus::Failed,
                error: Some(msg),
                ..
            } if item_id == "tu-mid" && msg == CLAUDE_DISCONNECTED_ERROR
        )));
        assert!(matches!(
            events.last(),
            Some(TerminalActivityEvent::TurnFinished {
                turn_id,
                status: TerminalTurnStatus::Failed,
                error: Some(msg),
                duration_ms: Some(_),
                ..
            }) if turn_id == "claude-turn-1" && msg == CLAUDE_DISCONNECTED_ERROR
        ));
    }

    #[tokio::test]
    async fn submit_send_failure_after_prompt_submitted_closes_claude_turn_once() {
        let dir = tempdir().unwrap();
        let stub = write_stub_script(
            dir.path(),
            "claude-idle-stub",
            r#"#!/usr/bin/env python3
import json, sys
for raw in sys.stdin:
    msg = json.loads(raw)
    if msg.get("type") == "control_request":
        rid = msg["request_id"]
        sub = msg["request"]["subtype"]
        if sub == "initialize":
            print(json.dumps({
                "type": "control_response",
                "response": {
                    "subtype": "success",
                    "request_id": rid,
                    "response": {
                        "account": {"tokenSource": "oauth"},
                        "models": [{"value": "claude-sonnet-4-5", "displayName": "Sonnet"}],
                    },
                },
            }), flush=True)
        elif sub == "mcp_status":
            print(json.dumps({
                "type": "control_response",
                "response": {"subtype": "success", "request_id": rid, "response": {"mcpServers": []}},
            }), flush=True)
"#,
        );

        let hub = TerminalHub::default();
        let normalizer = Arc::new(ClaudeEventNormalizer::new(hub.clone()));
        let norm_cb = Arc::clone(&normalizer);
        let session_slot: Arc<OnceLock<Arc<ManagedClaudeSession>>> = Arc::new(OnceLock::new());
        let slot_cb = Arc::clone(&session_slot);

        let config = ClaudeRuntimeConfig {
            command: vec![stub],
            timeout: Duration::from_secs(5),
            ..Default::default()
        };
        let sid = crate::agent_setup::types::new_uuid_v4().to_string();
        let session = Arc::new(
            ManagedClaudeSession::start(
                sid.clone(),
                dir.path().to_string_lossy().to_string(),
                &config,
                "http://127.0.0.1:9081",
                false,
                "未命名会话".to_string(),
                None,
                None,
                None,
                None,
                Arc::new(|_| {}),
                Arc::new(move |s, ev, data| {
                    norm_cb.handle_event(s, ev, data);
                    // Simulate stream disconnect right after "prompt_submitted" and before send().
                    if ev == "prompt_submitted" {
                        if let Some(sess) = slot_cb.get() {
                            sess.close();
                        }
                    }
                }),
            )
            .await
            .expect("stub session starts"),
        );
        let _ = session_slot.set(Arc::clone(&session));

        let err = session
            .submit(vec![json!({ "type": "text", "text": "will fail send" })])
            .await
            .expect_err("send must fail after stream close");
        assert!(matches!(err, ClaudeError::Disconnected(_)));

        // Give the background reader/on_close task a chance to complete so we also verify
        // no duplicate TurnFinished or orphan claude-turn-2 is emitted on close.
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!normalizer.has_active_turn(&sid));

        let sub = hub.subscribe_events(&sid).unwrap();
        let events = &sub.initial_events;
        assert_eq!(events.len(), 2);
        assert!(matches!(
            &events[0],
            TerminalActivityEvent::TurnStarted { turn_id, .. } if turn_id == "claude-turn-1"
        ));
        assert!(matches!(
            &events[1],
            TerminalActivityEvent::TurnFinished {
                turn_id,
                status: TerminalTurnStatus::Failed,
                error: Some(_),
                duration_ms: Some(_),
                ..
            } if turn_id == "claude-turn-1"
        ));
    }
}

#[cfg(test)]
mod resume_effort_tests {
    use super::*;

    #[tokio::test]
    async fn resume_applies_reasoning_effort_via_apply_flag_settings() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("stub_claude_resume_effort.py");
        std::fs::write(
            &script,
            r#"import json, sys
sys.stdin.reconfigure(encoding="utf-8", errors="strict")
sys.stdout.reconfigure(encoding="utf-8", errors="strict")
for raw in sys.stdin:
    msg = json.loads(raw)
    if msg.get("type") == "control_request":
        rid = msg["request_id"]
        sub = msg["request"]["subtype"]
        if sub == "initialize":
            print(json.dumps({
                "type": "control_response",
                "response": {
                    "subtype": "success",
                    "request_id": rid,
                    "response": {
                        "account": {"tokenSource": "oauth"},
                        "models": [{
                            "value": "claude-opus-4-6",
                            "displayName": "Opus",
                            "defaultEffortLevel": "medium",
                            "supportedEffortLevels": ["low", "medium", "high", "max"],
                        }],
                    },
                },
            }), flush=True)
        elif sub == "apply_flag_settings":
            effort = msg["request"].get("settings", {}).get("effortLevel")
            if effort == "unsupported":
                print(json.dumps({
                    "type": "control_response",
                    "response": {"subtype": "error", "request_id": rid, "error": "unsupported effort"},
                }), flush=True)
            else:
                print(json.dumps({
                    "type": "control_response",
                    "response": {"subtype": "success", "request_id": rid, "response": {"effortLevel": effort}},
                }), flush=True)
        elif sub == "mcp_status":
            print(json.dumps({
                "type": "control_response",
                "response": {"subtype": "success", "request_id": rid, "response": {"mcpServers": []}},
            }), flush=True)
"#,
        )
        .unwrap();

        let config = ClaudeRuntimeConfig {
            command: vec!["python3".into(), script.display().to_string()],
            timeout: Duration::from_secs(5),
            ..Default::default()
        };
        let sid = crate::agent_setup::types::new_uuid_v4().to_string();
        let session = ManagedClaudeSession::start(
            sid,
            dir.path().to_string_lossy().to_string(),
            &config,
            "http://127.0.0.1:9081",
            true,
            "Claude Worker".to_string(),
            None,
            Some("claude-opus-4-6".to_string()),
            Some("max".to_string()),
            Some(Arc::new(|_| Some("low".to_string()))),
            Arc::new(|_| {}),
            Arc::new(|_, _, _| {}),
        )
        .await
        .expect("resume must succeed and apply stored effort");
        assert_eq!(session.snapshot().reasoning_effort.as_deref(), Some("max"));
        session.close();

        // Fallback to configured effort when stored effort is unsupported by model.
        let sid2 = crate::agent_setup::types::new_uuid_v4().to_string();
        let session2 = ManagedClaudeSession::start(
            sid2,
            dir.path().to_string_lossy().to_string(),
            &config,
            "http://127.0.0.1:9081",
            true,
            "Claude Worker 2".to_string(),
            None,
            Some("claude-opus-4-6".to_string()),
            Some("xhigh".to_string()),
            Some(Arc::new(|_| Some("high".to_string()))),
            Arc::new(|_| {}),
            Arc::new(|_, _, _| {}),
        )
        .await
        .expect("resume must fall back cleanly when stored effort is unsupported");
        assert_eq!(
            session2.snapshot().reasoning_effort.as_deref(),
            Some("high")
        );
        session2.close();
    }

    #[test]
    fn build_claude_cli_args_switches_append_system_prompt_and_keeps_mcp_by_mode() {
        let cfg = ClaudeRuntimeConfig::default();
        let collab_args = build_claude_cli_args_with_mode(
            &cfg,
            "sid-collab",
            "http://127.0.0.1:9081",
            false,
            Some("claude-sonnet-4-5"),
            None,
            PromptMode::Collaboration,
        );
        let collab_pos = collab_args
            .iter()
            .position(|a| a == "--append-system-prompt")
            .expect("--append-system-prompt present");
        assert_eq!(collab_args[collab_pos + 1], CONFLUA_SYSTEM_PROMPT_APPEND);
        let collab_mcp_pos = collab_args
            .iter()
            .position(|a| a == "--mcp-config")
            .expect("--mcp-config present");
        assert!(collab_args[collab_mcp_pos + 1].contains("\"conflua\""));

        // Default wrapper stays 100% identical to Collaboration mode.
        assert_eq!(
            build_claude_cli_args(
                &cfg,
                "sid-collab",
                "http://127.0.0.1:9081",
                false,
                Some("claude-sonnet-4-5"),
                None,
            ),
            collab_args
        );

        let direct_args = build_claude_cli_args_with_mode(
            &cfg,
            "sid-direct",
            "http://127.0.0.1:9081",
            false,
            Some("claude-sonnet-4-5"),
            None,
            PromptMode::Direct,
        );
        let direct_pos = direct_args
            .iter()
            .position(|a| a == "--append-system-prompt")
            .expect("--append-system-prompt present");
        assert_eq!(
            direct_args[direct_pos + 1],
            crate::traits::CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND
        );
        assert_ne!(direct_args[direct_pos + 1], CONFLUA_SYSTEM_PROMPT_APPEND);
        let direct_mcp_pos = direct_args
            .iter()
            .position(|a| a == "--mcp-config")
            .expect("--mcp-config present in direct mode");
        assert!(direct_args[direct_mcp_pos + 1].contains("\"conflua\""));
        assert!(direct_args[direct_mcp_pos + 1].contains("sid-direct"));
    }
}
