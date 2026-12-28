use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{Delivery, DeliveryStatus, SubmissionMethod};
use conflua_runtimes::agent_setup::AgentSetupService;
use conflua_runtimes::dispatch::{
    ActivationWork, ClaimedDelivery, DeliveryCoordinator, DeliveryOutcome, DeliveryRunner,
    DeliveryRunnerConfig, DispatchLock, FileDispatchLock, PresenceRefresher, PresenceRunner,
};
use conflua_runtimes::manager::{RuntimeManager, RuntimeManagerConfig};
use conflua_runtimes::terminal::TerminalHub;
use conflua_runtimes::traits::{DeliveryRequest, RuntimeError, RuntimeKind};
use conflua_storage::{DbPool, PreferencesStore, Storage};
use serde_json::{json, Value};

use crate::ports::{BoxFuture, RuntimeAdapterPort};

fn map_runtime_error(err: RuntimeError) -> DomainError {
    match err {
        RuntimeError::Configuration { message, .. } => {
            DomainError::invalid_input("runtime_configuration_error", message)
        }
        RuntimeError::SessionUnavailable { message, .. } => {
            DomainError::unavailable("session_unavailable", message)
        }
        RuntimeError::DeliveryRejected { message, .. } => {
            DomainError::invalid_input("delivery_rejected", message)
        }
        RuntimeError::Timeout { operation, .. } => {
            DomainError::unavailable("runtime_timeout", format!("Timed out during {operation}"))
        }
        RuntimeError::RpcRejected { message, .. } => {
            DomainError::unavailable("runtime_rpc_rejected", message)
        }
        RuntimeError::Disconnected { message, .. }
        | RuntimeError::SubmissionUnknown { message, .. }
        | RuntimeError::Process { message, .. } => {
            DomainError::unavailable("runtime_unavailable", message)
        }
    }
}

fn parse_runtime(raw: &str) -> Result<RuntimeKind, DomainError> {
    RuntimeKind::parse(raw).ok_or_else(|| {
        DomainError::invalid_input("invalid_runtime", format!("Unsupported runtime: {raw}"))
    })
}

/// Live `RuntimeAdapterPort` backed by `conflua_runtimes::RuntimeManager`.
pub struct LiveRuntimeAdapter {
    manager: Arc<RuntimeManager>,
    agent_setup: Arc<AgentSetupService>,
    dispatcher_wake: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl LiveRuntimeAdapter {
    pub fn new(manager: Arc<RuntimeManager>) -> Self {
        let agent_setup = Arc::new(manager.agent_setup().clone());
        Self {
            manager,
            agent_setup,
            dispatcher_wake: Mutex::new(None),
        }
    }

    pub fn manager(&self) -> &Arc<RuntimeManager> {
        &self.manager
    }

    pub fn set_dispatcher_wake(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut guard) = self.dispatcher_wake.lock() {
            *guard = Some(wake);
        }
    }
}

impl RuntimeAdapterPort for LiveRuntimeAdapter {
    fn remember_session_runtime(&self, session_id: &str, runtime: &str) {
        if let Some(kind) = RuntimeKind::parse(runtime) {
            self.manager.remember_session_runtime(session_id, kind);
        }
    }

    fn list_models<'a>(
        &'a self,
        runtime: &'a str,
        session_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let models = self
                .manager
                .list_models(kind, session_id)
                .await
                .map_err(map_runtime_error)?;
            Ok(json!({ "models": models }))
        })
    }

    fn list_session_models<'a>(
        &'a self,
        runtime: &'a str,
        include_all: bool,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let models = self
                .manager
                .list_session_model_options(kind, include_all)
                .await
                .map_err(map_runtime_error)?;
            Ok(serde_json::to_value(models).unwrap_or_else(|_| json!([])))
        })
    }

    fn member_model_catalog<'a>(
        &'a self,
        runtime: &'a str,
        session_id: &'a str,
        cwd: &'a str,
        stored_model: Option<&'a str>,
        stored_provider: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let cwd_opt = (!cwd.trim().is_empty()).then_some(cwd);
            let catalog = self
                .manager
                .model_catalog(kind, session_id, cwd_opt, stored_model, stored_provider)
                .await
                .map_err(map_runtime_error)?;
            Ok(serde_json::to_value(catalog).unwrap_or_else(|_| json!({})))
        })
    }

    fn update_member_model<'a>(
        &'a self,
        runtime: &'a str,
        session_id: &'a str,
        cwd: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let cwd_opt = (!cwd.trim().is_empty()).then_some(cwd);
            let catalog = self
                .manager
                .update_member_model_catalog(kind, session_id, cwd_opt, model, reasoning_effort)
                .await
                .map_err(map_runtime_error)?;
            Ok(serde_json::to_value(catalog).unwrap_or_else(|_| json!({})))
        })
    }

    fn list_sessions<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let cwd_opt = (!cwd.trim().is_empty()).then_some(cwd);
            let sessions = self
                .manager
                .list_sessions(kind, cwd_opt)
                .await
                .map_err(map_runtime_error)?;
            Ok(serde_json::to_value(sessions).unwrap_or_else(|_| json!([])))
        })
    }

    fn create_session<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
        model: Option<&'a str>,
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let session = self
                .manager
                .create_session(kind, cwd, model, effort)
                .await
                .map_err(map_runtime_error)?;
            Ok(serde_json::to_value(session).unwrap_or_else(|_| json!({})))
        })
    }

    fn resume_session<'a>(
        &'a self,
        session_id: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let session = self
                .manager
                .resume_session(session_id, cwd)
                .await
                .map_err(map_runtime_error)?;
            Ok(serde_json::to_value(session).unwrap_or_else(|_| json!({})))
        })
    }

    fn interrupt_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let res = self
                .manager
                .interrupt(session_id)
                .await
                .map_err(map_runtime_error)?;
            Ok(serde_json::to_value(res).unwrap_or_else(|_| json!({ "status": "idle" })))
        })
    }

    fn close_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            self.manager
                .close_session(session_id)
                .await
                .map_err(map_runtime_error)?;
            Ok(json!({
                "sessionId": session_id,
                "status": "closed"
            }))
        })
    }

    fn update_session_model<'a>(
        &'a self,
        session_id: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let session = self
                .manager
                .update_session_model(session_id, model, reasoning_effort)
                .await
                .map_err(map_runtime_error)?;
            Ok(serde_json::to_value(session).unwrap_or_else(|_| json!({})))
        })
    }

    fn list_member_mcp<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let servers = self
                .manager
                .list_mcp_servers(session_id)
                .await
                .map_err(map_runtime_error)?;
            Ok(json!({ "servers": servers }))
        })
    }

    fn list_member_mcp_for_runtime<'a>(
        &'a self,
        runtime: &'a str,
        session_id: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let cwd_opt = (!cwd.trim().is_empty()).then_some(cwd);
            let servers = self
                .manager
                .list_mcp_servers_for_runtime(kind, session_id, cwd_opt)
                .await
                .map_err(map_runtime_error)?;
            Ok(json!({ "servers": servers }))
        })
    }

    fn list_channel_skills<'a>(
        &'a self,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let skills = self.manager.list_channel_skills(cwd);
            Ok(json!({ "skills": skills }))
        })
    }

    fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async move {
            self.manager
                .apply_codex_proxy()
                .await
                .map_err(map_runtime_error)
        })
    }

    fn terminal_hub(&self) -> Option<TerminalHub> {
        Some(self.manager.terminal_hub().clone())
    }

    fn agent_setup(&self) -> Option<Arc<AgentSetupService>> {
        Some(Arc::clone(&self.agent_setup))
    }

    fn invalidate_agent_setup_cache(&self) {
        self.manager.invalidate_setup_cache();
    }

    fn wake_dispatcher(&self) {
        if let Ok(guard) = self.dispatcher_wake.lock() {
            if let Some(ref wake) = *guard {
                wake();
            }
        }
    }
}

/// Persisted-storage-backed `DeliveryCoordinator` driving background agent deliveries.
pub struct StorageDeliveryCoordinator {
    storage: Storage,
    manager: Arc<RuntimeManager>,
    delivery_contexts: Mutex<HashMap<String, (String, String, String, Delivery)>>,
}

impl StorageDeliveryCoordinator {
    pub fn new(storage: Storage, manager: Arc<RuntimeManager>) -> Self {
        Self {
            storage,
            manager,
            delivery_contexts: Mutex::new(HashMap::new()),
        }
    }
}

impl DeliveryCoordinator for StorageDeliveryCoordinator {
    fn recover<'a>(&'a self) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    fn claim_activation<'a>(
        &'a self,
        _excluded_sessions: &'a HashSet<String>,
    ) -> BoxFuture<'a, Result<Option<ActivationWork>, String>> {
        Box::pin(async { Ok(None) })
    }

    fn check_activation<'a>(&'a self, _work: ActivationWork) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }

    fn claim_delivery<'a>(
        &'a self,
        excluded_sessions: &'a HashSet<String>,
    ) -> BoxFuture<'a, Result<Option<ClaimedDelivery>, String>> {
        Box::pin(async move {
            let rooms = self.storage.list_rooms().await.map_err(|e| e.to_string())?;
            for room in rooms {
                let channels = self
                    .storage
                    .list_channels(&room.id, Some("active"))
                    .await
                    .map_err(|e| e.to_string())?;
                for ch in channels {
                    let members = self
                        .storage
                        .list_members(&room.id, &ch.id, false)
                        .await
                        .unwrap_or_default();
                    let msgs = self
                        .storage
                        .select_message_window(
                            &room.id,
                            &ch.id,
                            &conflua_storage::MessageFilter {
                                limit: 50,
                                ..Default::default()
                            },
                        )
                        .await
                        .unwrap_or_default();
                    for msg in msgs {
                        for d in msg.deliveries {
                            if d.deleted_at.is_some() || d.status != DeliveryStatus::Pending {
                                continue;
                            }
                            if excluded_sessions.contains(&d.target_session_id) {
                                continue;
                            }
                            let recipient_name = members
                                .iter()
                                .find(|m| m.id == d.target_member_id)
                                .map(|m| format!("{}（{}）", m.name, m.id))
                                .unwrap_or_else(|| d.target_member_id.clone());
                            let sender_name = format!("{}（{}）", msg.sender_name, msg.sender_id);
                            let cwd = if ch.working_path.is_empty() {
                                room.workspace_path.clone()
                            } else {
                                ch.working_path.clone()
                            };
                            if let Ok(Some(sess)) = self
                                .storage
                                .find_session(&room.id, &d.target_session_id)
                                .await
                            {
                                if let Some(kind) = RuntimeKind::parse(&sess.runtime) {
                                    self.manager
                                        .remember_session_runtime(&d.target_session_id, kind);
                                }
                            }
                            let now = Utc::now();
                            let mut claimed = d.clone();
                            claimed.status = DeliveryStatus::Submitting;
                            claimed.updated_at = now;
                            let _ = self
                                .storage
                                .update_delivery(&room.id, &ch.id, &claimed)
                                .await;
                            if let Ok(mut map) = self.delivery_contexts.lock() {
                                map.insert(
                                    d.id.clone(),
                                    (room.id.clone(), ch.id.clone(), msg.id.clone(), claimed),
                                );
                            }
                            return Ok(Some(ClaimedDelivery {
                                request: DeliveryRequest {
                                    delivery_id: d.id,
                                    channel_id: ch.id.clone(),
                                    message_seq: msg.seq,
                                    sender: sender_name,
                                    recipient: recipient_name,
                                    target_session_id: d.target_session_id,
                                    client_message_id: d.client_message_id,
                                    workspace_path: cwd,
                                    content: msg.content.clone(),
                                    refer_message_seq: None,
                                    capabilities: Vec::new(),
                                    steer_if_active: false,
                                },
                            }));
                        }
                    }
                }
            }
            Ok(None)
        })
    }

    fn submit<'a>(&'a self, work: ClaimedDelivery) -> BoxFuture<'a, Option<DeliveryOutcome>> {
        Box::pin(async move {
            let delivery_id = work.request.delivery_id.clone();
            let sid = work.request.target_session_id.clone();
            match self.manager.deliver(&work.request).await {
                Ok(receipt) => Some(DeliveryOutcome {
                    delivery_id,
                    target_session_id: sid,
                    receipt: Some(receipt),
                    error: None,
                }),
                Err(err) => Some(DeliveryOutcome {
                    delivery_id,
                    target_session_id: sid,
                    receipt: None,
                    error: Some(err.to_string()),
                }),
            }
        })
    }

    fn complete<'a>(&'a self, outcome: DeliveryOutcome) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let ctx = self
                .delivery_contexts
                .lock()
                .ok()
                .and_then(|mut m| m.remove(&outcome.delivery_id));
            let Some((room_id, channel_id, msg_id, mut delivery)) = ctx else {
                return;
            };
            let now = Utc::now();
            delivery.updated_at = now;
            if let Some(receipt) = outcome.receipt {
                let method = match receipt.method {
                    conflua_runtimes::traits::SubmissionMethod::Queue => {
                        Some(SubmissionMethod::Queue)
                    }
                    conflua_runtimes::traits::SubmissionMethod::Steer => {
                        Some(SubmissionMethod::Steer)
                    }
                    conflua_runtimes::traits::SubmissionMethod::Prompt => None,
                };
                if method.is_some() {
                    delivery.status = DeliveryStatus::Queued;
                    delivery.queued_at = Some(now);
                    delivery.queued_submission_id = Some(receipt.submission_id);
                    delivery.submission_method = method;
                    delivery.receipt = (!receipt.raw.is_null()).then_some(receipt.raw);
                } else {
                    delivery.status = DeliveryStatus::Received;
                    delivery.received_at = Some(now);
                    delivery.received_turn_id = Some(receipt.submission_id);
                }
                let _ = self
                    .storage
                    .update_delivery(&room_id, &channel_id, &delivery)
                    .await;
            } else {
                delivery.status = DeliveryStatus::Rejected;
                delivery.error = outcome.error;
                let _ = self
                    .storage
                    .update_delivery(&room_id, &channel_id, &delivery)
                    .await;
            }
            let _ = self
                .storage
                .append_room_event(
                    &room_id,
                    &channel_id,
                    "delivery",
                    &outcome.delivery_id,
                    Some(&msg_id),
                )
                .await;
        })
    }

    fn unconfirmed_inputs<'a>(
        &'a self,
    ) -> BoxFuture<'a, Result<HashMap<String, Vec<String>>, String>> {
        Box::pin(async { Ok(HashMap::new()) })
    }

    fn observe<'a>(&'a self, _session_id: String, _client_ids: Vec<String>) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}

struct NoopPresenceRefresher;

impl PresenceRefresher for NoopPresenceRefresher {
    fn refresh_all<'a>(&'a self, _full: bool) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }

    fn refresh_session<'a>(&'a self, _session_id: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}

/// Owned handle keeping background runtime dispatcher & presence runners alive until shutdown.
pub struct RuntimeBackgroundHandle {
    manager: Arc<RuntimeManager>,
    delivery_runner: Option<DeliveryRunner>,
    presence_runner: Option<PresenceRunner>,
}

impl RuntimeBackgroundHandle {
    /// Gracefully stop background runners and reap all hosted runtime child processes.
    pub async fn shutdown(mut self) {
        if let Some(runner) = self.delivery_runner.take() {
            runner.close().await;
        }
        if let Some(presence) = self.presence_runner.take() {
            presence.close().await;
        }
        self.manager.shutdown().await;
    }
}

/// Build and start the live `RuntimeManager`, `LiveRuntimeAdapter`, `DeliveryRunner`, and `PresenceRunner`.
pub fn start_live_runtimes(
    conflua_url: impl Into<String>,
    user_root: PathBuf,
    storage: Storage,
    preferences: Arc<PreferencesStore>,
) -> (Arc<LiveRuntimeAdapter>, RuntimeBackgroundHandle) {
    let prefs_fn = Arc::new(move || preferences.load().unwrap_or_default());
    let cfg = RuntimeManagerConfig::new(conflua_url, user_root.clone());
    let manager = Arc::new(RuntimeManager::new(cfg, prefs_fn));
    let adapter = Arc::new(LiveRuntimeAdapter::new(Arc::clone(&manager)));

    let lock: Option<Arc<dyn DispatchLock>> = match storage.pool() {
        DbPool::Sqlite(_) => Some(Arc::new(FileDispatchLock::new(
            user_root.join("data").join("conflua.db"),
        ))),
        DbPool::Postgres(_) => None,
    };

    let delivery_runner = lock.map(|dispatch_lock| {
        let coord = Arc::new(StorageDeliveryCoordinator::new(
            storage,
            Arc::clone(&manager),
        ));
        let runner = DeliveryRunner::start(
            coord,
            dispatch_lock,
            DeliveryRunnerConfig {
                concurrency: 4,
                poll_interval: Duration::from_millis(150),
                complete_delay: Duration::from_millis(50),
                ..Default::default()
            },
        );
        // Keep wake handle lightweight without retaining ownership of runner.
        let _ = &runner;
        runner
    });

    let presence_runner = Some(PresenceRunner::start(
        Arc::new(NoopPresenceRefresher),
        Duration::from_secs(30),
    ));

    (
        adapter,
        RuntimeBackgroundHandle {
            manager,
            delivery_runner,
            presence_runner,
        },
    )
}
