use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{CapabilityReference, Delivery, DeliveryStatus, SubmissionMethod};
use conflua_runtimes::agent_setup::AgentSetupService;
use conflua_runtimes::dispatch::{
    ActivationWork, ClaimedDelivery, DeliveryCoordinator, DeliveryOutcome, DeliveryRunner,
    DeliveryRunnerConfig, DispatchLock, FileDispatchLock, PostgresDispatchLease,
    PostgresLeaseStore, PresenceRefresher, PresenceRunner,
};
use conflua_runtimes::manager::{RuntimeManager, RuntimeManagerConfig};
use conflua_runtimes::terminal::TerminalHub;
use conflua_runtimes::traits::{CapabilityRef, DeliveryRequest, RuntimeError, RuntimeKind};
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
            Ok(json!({ "skills": skills, "errors": [] }))
        })
    }

    fn list_channel_skills_for_runtimes<'a>(
        &'a self,
        cwd: &'a str,
        runtimes: &'a [String],
        force_reload: bool,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let mut kinds = Vec::with_capacity(runtimes.len());
            for rt in runtimes {
                kinds.push(parse_runtime(rt)?);
            }
            let skills = self
                .manager
                .list_channel_skills_for_runtimes(cwd, &kinds, force_reload);
            Ok(json!({ "skills": skills, "errors": [] }))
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

/// Thin storage adapter bridging `conflua_storage::Storage` to `PostgresLeaseStore`.
struct StoragePostgresLeaseStore {
    storage: Storage,
}

impl PostgresLeaseStore for StoragePostgresLeaseStore {
    fn acquire_lease<'a>(
        &'a self,
        scope: &'a str,
        owner_id: &'a str,
        ttl_secs: f64,
    ) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            self.storage
                .acquire_dispatch_lease(scope, owner_id, ttl_secs)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn renew_lease<'a>(
        &'a self,
        scope: &'a str,
        owner_id: &'a str,
        ttl_secs: f64,
    ) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            self.storage
                .renew_dispatch_lease(scope, owner_id, ttl_secs)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn release_lease<'a>(
        &'a self,
        scope: &'a str,
        owner_id: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.storage
                .release_dispatch_lease(scope, owner_id)
                .await
                .map_err(|e| e.to_string())
        })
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
        Box::pin(async move {
            let interrupted = self
                .storage
                .interrupt_submitting_deliveries(Utc::now())
                .await
                .map_err(|e| e.to_string())?;
            if !interrupted.is_empty() {
                tracing::info!(
                    count = interrupted.len(),
                    "recovered interrupted submitting deliveries as unknown"
                );
            }
            Ok(())
        })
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
            let channels = self
                .storage
                .list_pending_delivery_channels(excluded_sessions)
                .await
                .map_err(|e| e.to_string())?;
            if channels.is_empty() {
                return Ok(None);
            }

            let now = Utc::now();
            for (room_id, channel_id) in channels {
                let Some(claimed) = self
                    .storage
                    .claim_next_pending_delivery_in_channel(
                        &room_id,
                        &channel_id,
                        excluded_sessions,
                        now,
                    )
                    .await
                    .map_err(|e| e.to_string())?
                else {
                    continue;
                };

                if let Some(ref rt) = claimed.session_runtime {
                    if let Some(kind) = RuntimeKind::parse(rt) {
                        self.manager
                            .remember_session_runtime(&claimed.delivery.target_session_id, kind);
                    }
                }

                let delivery_id = claimed.delivery.id.clone();
                let target_session_id = claimed.delivery.target_session_id.clone();
                let client_message_id = claimed.delivery.client_message_id.clone();
                let sender = format!("{}（{}）", claimed.sender_name, claimed.sender_id);
                let recipient = if claimed.recipient_name.is_empty() {
                    claimed.recipient_id.clone()
                } else {
                    format!("{}（{}）", claimed.recipient_name, claimed.recipient_id)
                };
                let capabilities = claimed
                    .capabilities
                    .into_iter()
                    .map(|cap| match cap {
                        CapabilityReference::Skill { id, name } => CapabilityRef {
                            kind: "skill".to_string(),
                            id,
                            name,
                        },
                        CapabilityReference::McpServer { id, name } => CapabilityRef {
                            kind: "mcp_server".to_string(),
                            id,
                            name,
                        },
                    })
                    .collect();

                if let Ok(mut map) = self.delivery_contexts.lock() {
                    map.insert(
                        delivery_id.clone(),
                        (
                            claimed.room_id,
                            claimed.channel_id.clone(),
                            claimed.message_id,
                            claimed.delivery,
                        ),
                    );
                }

                return Ok(Some(ClaimedDelivery {
                    request: DeliveryRequest {
                        delivery_id,
                        channel_id: claimed.channel_id,
                        message_seq: claimed.message_seq,
                        sender,
                        recipient,
                        target_session_id,
                        client_message_id,
                        workspace_path: claimed.workspace_path,
                        content: claimed.message_content,
                        refer_message_seq: claimed.reply_to_message_seq,
                        capabilities,
                        steer_if_active: false,
                    },
                }));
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
            } else {
                delivery.status = DeliveryStatus::Rejected;
                delivery.error = outcome.error;
            }
            let _ = self
                .storage
                .complete_delivery_atomic(&room_id, &channel_id, &msg_id, &delivery)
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

/// Build and start the live `RuntimeManager`, `LiveRuntimeAdapter`, `DeliveryRunner`, and
/// `PresenceRunner` (defaulting PostgreSQL lease schema to `"public"`).
pub fn start_live_runtimes(
    conflua_url: impl Into<String>,
    user_root: PathBuf,
    storage: Storage,
    preferences: Arc<PreferencesStore>,
) -> (Arc<LiveRuntimeAdapter>, RuntimeBackgroundHandle) {
    start_live_runtimes_with_schema(conflua_url, user_root, storage, preferences, None)
}

/// Build and start the live `RuntimeManager`, `LiveRuntimeAdapter`, `DeliveryRunner`, and
/// `PresenceRunner`, wiring `PostgresDispatchLease` (`ttl = 30s`, `lock_verify_interval = 10s`)
/// for PostgreSQL pools and `FileDispatchLock` (`lock_verify_interval = 30s`) for SQLite pools.
pub fn start_live_runtimes_with_schema(
    conflua_url: impl Into<String>,
    user_root: PathBuf,
    storage: Storage,
    preferences: Arc<PreferencesStore>,
    pg_schema: Option<String>,
) -> (Arc<LiveRuntimeAdapter>, RuntimeBackgroundHandle) {
    let prefs_fn = Arc::new(move || preferences.load().unwrap_or_default());
    let cfg = RuntimeManagerConfig::new(conflua_url, user_root.clone());
    let manager = Arc::new(RuntimeManager::new(cfg, prefs_fn));
    let adapter = Arc::new(LiveRuntimeAdapter::new(Arc::clone(&manager)));

    let (dispatch_lock, lock_verify_interval): (Arc<dyn DispatchLock>, Duration) =
        match storage.pool() {
            DbPool::Sqlite(_) => (
                Arc::new(FileDispatchLock::new(
                    user_root.join("data").join("conflua.db"),
                )),
                Duration::from_secs(30),
            ),
            DbPool::Postgres(_) => {
                let schema = pg_schema
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("public")
                    .to_string();
                let lease_store = Arc::new(StoragePostgresLeaseStore {
                    storage: storage.clone(),
                });
                (
                    Arc::new(PostgresDispatchLease::new(lease_store, schema)),
                    Duration::from_secs(10),
                )
            }
        };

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
            lock_verify_interval,
            complete_delay: Duration::from_millis(50),
            ..Default::default()
        },
    );
    adapter.set_dispatcher_wake(runner.wake_handle());
    let delivery_runner = Some(runner);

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

#[cfg(test)]
mod tests {
    use super::*;
    use conflua_domain::models::{
        Channel, ChannelStatus, Member, MemberKind, Message, Presence, Room, Session, WorkspaceKind,
    };
    use conflua_domain::tsid::new_tsid;
    use conflua_runtimes::traits::{DeliveryReceipt, SubmissionMethod as RtSubmissionMethod};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, PublishOutcome};
    use tempfile::tempdir;

    #[tokio::test]
    async fn storage_delivery_coordinator_probes_claims_atomically_and_completes_with_event() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("coord.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        let room = Room {
            id: "r1".into(),
            name: "room".into(),
            workspace_path: dir.path().to_string_lossy().to_string(),
            raw_workspace_path: dir.path().to_string_lossy().to_string(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
        };
        storage.insert_room(&room).await.unwrap();
        let ch = Channel {
            id: "c1".into(),
            room_id: "r1".into(),
            name: "general".into(),
            description: String::new(),
            working_path: room.workspace_path.clone(),
            is_default: true,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(now),
            archived_at: None,
        };
        storage.insert_channel(&ch).await.unwrap();
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: "sess-1".into(),
                    name: "worker".into(),
                    provider: "openai".into(),
                    runtime: "codex".into(),
                    model: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: true,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "u1".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "用户".into(),
                    initials: "用".into(),
                    presence: Presence::Available,
                    activity: "online".into(),
                    activity_source: "ui".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "a1".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-1".into()),
                    group_id: None,
                    name: "Bot".into(),
                    initials: "BO".into(),
                    presence: Presence::Available,
                    activity: "idle".into(),
                    activity_source: "codex".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                },
            )
            .await
            .unwrap();

        let prefs = Arc::new(PreferencesStore::new(dir.path().join("prefs.json")));
        let prefs_fn = Arc::new(move || prefs.load().unwrap_or_default());
        let manager = Arc::new(RuntimeManager::new(
            RuntimeManagerConfig::new("http://127.0.0.1:0", dir.path().to_path_buf()),
            prefs_fn,
        ));
        let coord = StorageDeliveryCoordinator::new(storage.clone(), manager);

        // Idle probe returns None without mutating anything.
        assert!(coord
            .claim_delivery(&HashSet::new())
            .await
            .unwrap()
            .is_none());

        let delivery_id = new_tsid();
        let mut msg = Message {
            id: new_tsid(),
            publication_id: Some("pub-coord-1".into()),
            seq: 0,
            sender_id: "u1".into(),
            sender_name: "用户".into(),
            content: "hello bot".into(),
            capabilities: vec![CapabilityReference::Skill {
                id: "flow".into(),
                name: "Flow".into(),
            }],
            mentioned_member_ids: vec!["a1".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a1".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![Delivery {
                id: delivery_id.clone(),
                target_member_id: "a1".into(),
                target_session_id: "sess-1".into(),
                client_message_id: "cm-coord-1".into(),
                status: DeliveryStatus::Pending,
                updated_at: now,
                deleted_at: None,
                queued_at: None,
                received_at: None,
                received_item_id: None,
                received_turn_id: None,
                activation_attempted_at: None,
                note: None,
                queued_submission_id: None,
                receipt: None,
                error: None,
                submission_method: None,
                steered_turn_id: None,
            }],
        };
        let created = match storage
            .publish_message_atomic("r1", "c1", &mut msg)
            .await
            .unwrap()
        {
            PublishOutcome::Created(m) => m,
            PublishOutcome::Existing(_) => panic!("expected created"),
        };

        // Excluded session skips claim.
        let excl = HashSet::from(["sess-1".to_string()]);
        assert!(coord.claim_delivery(&excl).await.unwrap().is_none());

        // Atomic claim transitions to submitting and populates full request payload.
        let claimed = coord
            .claim_delivery(&HashSet::new())
            .await
            .unwrap()
            .expect("must claim pending delivery");
        assert_eq!(claimed.request.delivery_id, delivery_id);
        assert_eq!(claimed.request.sender, "用户（u1）");
        assert_eq!(claimed.request.recipient, "Bot（a1）");
        assert_eq!(claimed.request.capabilities.len(), 1);
        assert_eq!(claimed.request.capabilities[0].kind, "skill");
        // Second claim while submitting returns None.
        assert!(coord
            .claim_delivery(&HashSet::new())
            .await
            .unwrap()
            .is_none());

        // Simulate crash recovery on a second submitting delivery
        let crash_delivery_id = new_tsid();
        let mut crash_msg = Message {
            id: new_tsid(),
            publication_id: Some("pub-coord-crash".into()),
            seq: 0,
            sender_id: "u1".into(),
            sender_name: "用户".into(),
            content: "interrupted".into(),
            capabilities: vec![],
            mentioned_member_ids: vec!["a1".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a1".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![Delivery {
                id: crash_delivery_id.clone(),
                target_member_id: "a1".into(),
                target_session_id: "sess-1".into(),
                client_message_id: "cm-coord-crash".into(),
                status: DeliveryStatus::Submitting,
                updated_at: now,
                deleted_at: None,
                queued_at: None,
                received_at: None,
                received_item_id: None,
                received_turn_id: None,
                activation_attempted_at: None,
                note: None,
                queued_submission_id: None,
                receipt: None,
                error: None,
                submission_method: None,
                steered_turn_id: None,
            }],
        };
        let crash_created = match storage
            .publish_message_atomic("r1", "c1", &mut crash_msg)
            .await
            .unwrap()
        {
            PublishOutcome::Created(m) => m,
            PublishOutcome::Existing(_) => panic!("expected created"),
        };
        coord.recover().await.expect("recover must succeed");
        let crash_loaded = storage
            .find_message("r1", "c1", &crash_created.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(crash_loaded.deliveries[0].status, DeliveryStatus::Unknown);
        assert_eq!(
            crash_loaded.deliveries[0].error.as_deref(),
            Some(conflua_storage::repo::messages::INTERRUPTED_SUBMISSION_ERROR)
        );

        // Complete updates delivery + appends room_event atomically.
        let before_ev = storage.latest_event_id("r1", "c1").await.unwrap();
        coord
            .complete(DeliveryOutcome {
                delivery_id: delivery_id.clone(),
                target_session_id: "sess-1".into(),
                receipt: Some(DeliveryReceipt {
                    submission_id: "sub-coord-1".into(),
                    method: RtSubmissionMethod::Queue,
                    raw: json!({ "ok": true }),
                }),
                error: None,
            })
            .await;

        let loaded = storage
            .find_message("r1", "c1", &created.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded.deliveries[0].status, DeliveryStatus::Queued);
        assert_eq!(
            loaded.deliveries[0].queued_submission_id.as_deref(),
            Some("sub-coord-1")
        );
        let events = storage
            .list_room_events_after("r1", "c1", before_ev, 10)
            .await
            .unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "delivery");
        assert_eq!(events[0].entity_id, delivery_id);

        storage.pool().close().await;
    }

    #[tokio::test]
    async fn start_live_runtimes_wires_dispatcher_wake_handle() {
        let dir = tempdir().unwrap();
        let data_dir = dir.path().join("data");
        std::fs::create_dir_all(&data_dir).unwrap();
        let db_path = data_dir.join("conflua.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let prefs = Arc::new(PreferencesStore::new(dir.path().join("prefs.json")));

        let (adapter, handle) = start_live_runtimes_with_schema(
            "http://127.0.0.1:0",
            dir.path().to_path_buf(),
            storage.clone(),
            prefs,
            None,
        );
        assert!(
            adapter.dispatcher_wake.lock().unwrap().is_some(),
            "start_live_runtimes must wire DeliveryRunner::wake_handle() into LiveRuntimeAdapter"
        );
        adapter.wake_dispatcher();
        handle.shutdown().await;
        storage.pool().close().await;
    }
}
