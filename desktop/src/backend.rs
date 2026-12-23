use crate::geometry::GeometrySnapshot;
use crate::messages::NativeMessagesOverride;
use crate::protocol::CloseBehavior;
use serde::Deserialize;
use std::time::Duration;
use ureq::Agent;

pub const DESKTOP_TOKEN_HEADER: &str = "X-Conflua-Desktop-Token";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellStateResponse {
    #[serde(default, alias = "close_behavior")]
    pub close_behavior: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub messages: Option<NativeMessagesOverride>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActiveSessionsResponse {
    #[serde(default)]
    count: Option<u64>,
    #[serde(default, alias = "active_session_count", alias = "activeSessionCount")]
    active_session_count: Option<u64>,
    #[serde(default, alias = "session_ids")]
    session_ids: Option<Vec<serde_json::Value>>,
}

#[derive(Clone)]
pub struct BackendClient {
    base_url: String,
    token: String,
    agent: Agent,
    shutdown_agent: Agent,
}

impl BackendClient {
    pub fn new(base_url: &str, token: &str) -> Self {
        let agent: Agent = Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(3)))
            .http_status_as_error(true)
            .build()
            .into();
        let shutdown_agent: Agent = Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(8)))
            .http_status_as_error(true)
            .build()
            .into();
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            token: token.to_string(),
            agent,
            shutdown_agent,
        }
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    pub fn fetch_tray_icon(&self, unread: bool) -> Result<Vec<u8>, String> {
        let flag = if unread { "1" } else { "0" };
        let url = self.endpoint(&format!("/local/desktop/tray/icon?unread={flag}"));
        let mut response = self
            .agent
            .get(&url)
            .header(DESKTOP_TOKEN_HEADER, &self.token)
            .call()
            .map_err(|err| format!("GET /local/desktop/tray/icon failed: {err}"))?;
        response
            .body_mut()
            .read_to_vec()
            .map_err(|err| format!("Reading tray icon body failed: {err}"))
    }

    pub fn fetch_shell_state(&self) -> Result<ShellStateResponse, String> {
        let url = self.endpoint("/local/desktop/shell");
        let mut response = self
            .agent
            .get(&url)
            .header(DESKTOP_TOKEN_HEADER, &self.token)
            .call()
            .map_err(|err| format!("GET /local/desktop/shell failed: {err}"))?;
        let body = response
            .body_mut()
            .read_to_vec()
            .map_err(|err| format!("Reading /local/desktop/shell body failed: {err}"))?;
        serde_json::from_slice::<ShellStateResponse>(&body)
            .map_err(|err| format!("Parsing /local/desktop/shell response failed: {err}"))
    }

    pub fn fetch_close_behavior(&self, fallback: CloseBehavior) -> CloseBehavior {
        self.fetch_shell_state()
            .ok()
            .and_then(|s| s.close_behavior)
            .map(|raw| CloseBehavior::parse(&raw))
            .unwrap_or(fallback)
    }

    pub fn put_window_geometry(&self, snapshot: &GeometrySnapshot) -> Result<(), String> {
        let url = self.endpoint("/local/desktop/window/geometry");
        let body = serde_json::to_string(snapshot)
            .map_err(|err| format!("Serializing geometry failed: {err}"))?;
        self.agent
            .put(&url)
            .header(DESKTOP_TOKEN_HEADER, &self.token)
            .header("Content-Type", "application/json")
            .send(body.as_bytes())
            .map_err(|err| format!("PUT /local/desktop/window/geometry failed: {err}"))?;
        Ok(())
    }

    pub fn get_active_session_count(&self) -> Result<u64, String> {
        let url = self.endpoint("/local/desktop/exit/active-sessions");
        let mut response = self
            .agent
            .get(&url)
            .header(DESKTOP_TOKEN_HEADER, &self.token)
            .call()
            .map_err(|err| format!("GET /local/desktop/exit/active-sessions failed: {err}"))?;
        let body = response
            .body_mut()
            .read_to_vec()
            .map_err(|err| format!("Reading active sessions body failed: {err}"))?;
        let parsed = serde_json::from_slice::<ActiveSessionsResponse>(&body)
            .map_err(|err| format!("Parsing active sessions response failed: {err}"))?;
        if let Some(count) = parsed.count.or(parsed.active_session_count) {
            return Ok(count);
        }
        if let Some(ids) = parsed.session_ids {
            return Ok(ids.len() as u64);
        }
        Ok(0)
    }

    pub fn post_shutdown(&self, notify_offline: bool) -> Result<(), String> {
        let url = self.endpoint("/local/desktop/shutdown");
        let body = serde_json::json!({ "notifyOffline": notify_offline }).to_string();
        self.shutdown_agent
            .post(&url)
            .header(DESKTOP_TOKEN_HEADER, &self.token)
            .header("Content-Type", "application/json")
            .send(body.as_bytes())
            .map_err(|err| format!("POST /local/desktop/shutdown failed: {err}"))?;
        Ok(())
    }
}
