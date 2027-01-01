use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use conflua_domain::models::{HostingMode, Presence};
use conflua_runtimes::dispatch::{
    DeliveryRunner, DeliveryRunnerConfig, DispatchLock, FileDispatchLock, PostgresDispatchLease,
    PostgresLeaseStore, PresenceRefresher, PresenceRunner,
};
use conflua_runtimes::manager::{RuntimeManager, RuntimeManagerConfig};
use conflua_runtimes::traits::{RuntimeKind, SessionActivityCallback, SessionStatus};
use conflua_storage::repo::member_ops::ActiveBoundSessionRow;
use conflua_storage::{DbPool, PreferencesStore, Storage};
use futures_util::stream::{self, StreamExt};

use crate::ports::BoxFuture;
use crate::state::ExternalSessionTracker;

use super::port::register_adapter_external_sessions;
use super::*;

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

const PRESENCE_REFRESH_CONCURRENCY: usize = 8;
const PRESENCE_INSPECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Persisted-storage-backed `PresenceRefresher` inspecting live runtime status and persisting
/// changes atomically (only when `presence` or `activity` actually changed).
pub struct StoragePresenceRefresher {
    storage: Storage,
    manager: Arc<RuntimeManager>,
}

impl StoragePresenceRefresher {
    pub fn new(storage: Storage, manager: Arc<RuntimeManager>) -> Self {
        Self { storage, manager }
    }

    async fn refresh_rows(&self, rows: Vec<ActiveBoundSessionRow>) {
        let rows: Vec<ActiveBoundSessionRow> = rows
            .into_iter()
            .filter(|row| row.hosting_mode != HostingMode::External)
            .collect();
        if rows.is_empty() {
            return;
        }
        let mut grouped: HashMap<String, Vec<ActiveBoundSessionRow>> = HashMap::new();
        for row in rows {
            let key = row.session_id.to_ascii_lowercase();
            grouped.entry(key).or_default().push(row);
        }

        let manager = Arc::clone(&self.manager);
        let storage = self.storage.clone();
        stream::iter(grouped.into_values())
            .map(move |group| {
                let manager = Arc::clone(&manager);
                let storage = storage.clone();
                async move {
                    let Some(first) = group.first() else {
                        return;
                    };
                    let kind = RuntimeKind::parse(&first.runtime).unwrap_or(RuntimeKind::Codex);
                    let sid = first.session_id.clone();
                    let (status, activity) = match tokio::time::timeout(
                        PRESENCE_INSPECT_TIMEOUT,
                        manager.inspect_session_presence(kind, &sid),
                    )
                    .await
                    {
                        Ok(result) => result,
                        Err(_) => {
                            tracing::warn!(
                                runtime = kind.as_str(),
                                session_id = %sid,
                                timeout_secs = PRESENCE_INSPECT_TIMEOUT.as_secs(),
                                "timed out inspecting session presence"
                            );
                            return;
                        }
                    };
                    let next_presence = match status {
                        SessionStatus::Active => Presence::Busy,
                        SessionStatus::Idle => Presence::Available,
                        SessionStatus::Offline
                        | SessionStatus::Unavailable
                        | SessionStatus::Error => Presence::Offline,
                    };
                    let changed = group.iter().any(|row| {
                        row.current_presence != next_presence || row.current_activity != activity
                    });
                    if !changed {
                        return;
                    }
                    if let Err(err) = storage
                        .update_member_and_session_presence_atomic(
                            &first.room_id,
                            &first.channel_id,
                            &first.member_id,
                            &sid,
                            next_presence,
                            &activity,
                            kind.as_str(),
                            None,
                            None,
                            None,
                            Utc::now(),
                        )
                        .await
                    {
                        tracing::warn!(
                            session_id = %sid,
                            error = %err,
                            "unable to persist refreshed session presence"
                        );
                    }
                }
            })
            .buffer_unordered(PRESENCE_REFRESH_CONCURRENCY)
            .collect::<Vec<()>>()
            .await;
    }
}

impl PresenceRefresher for StoragePresenceRefresher {
    fn refresh_all<'a>(&'a self, _full: bool) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            match self.storage.list_active_bound_sessions().await {
                Ok(rows) => self.refresh_rows(rows).await,
                Err(err) => {
                    tracing::warn!(error = %err, "unable to list active bound sessions for presence refresh");
                }
            }
        })
    }

    fn refresh_session<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, ()> {
        let target = session_id.to_string();
        Box::pin(async move {
            match self.storage.list_active_bound_sessions().await {
                Ok(rows) => {
                    let filtered: Vec<ActiveBoundSessionRow> = rows
                        .into_iter()
                        .filter(|r| r.session_id.eq_ignore_ascii_case(&target))
                        .collect();
                    self.refresh_rows(filtered).await;
                }
                Err(err) => {
                    tracing::warn!(
                        session_id = %target,
                        error = %err,
                        "unable to list active bound sessions for targeted presence refresh"
                    );
                }
            }
        })
    }
}

/// Owned handle keeping background runtime dispatcher & presence runners alive until shutdown.
pub struct RuntimeBackgroundHandle {
    manager: Arc<RuntimeManager>,
    delivery_runner: Option<DeliveryRunner>,
    presence_runner: Arc<Mutex<Option<PresenceRunner>>>,
}

impl RuntimeBackgroundHandle {
    /// Spawn background bundled plugin synchronization for all configured hosts (`codex`, `agy`,
    /// `claude`, `grok`) using the active runtime manager's preferences, user root, and CLI path.
    pub fn start_plugin_sync_with_timeouts(
        &self,
        host_timeout: Duration,
        command_timeout: Duration,
    ) -> bool {
        self.manager
            .start_bundled_plugin_sync_with_timeouts(host_timeout, command_timeout)
    }

    /// Gracefully stop background runners and reap all hosted runtime child processes.
    pub async fn shutdown(mut self) {
        if let Some(runner) = self.delivery_runner.take() {
            runner.close().await;
        }
        let taken_presence = self
            .presence_runner
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        if let Some(presence) = taken_presence {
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
    start_live_runtimes_with_schema_and_images_root(
        conflua_url,
        user_root,
        storage,
        preferences,
        pg_schema,
        None,
        None,
    )
}

/// Resolve the SQLite dispatch lock path from the actual configured SQLite database file path,
/// falling back to `<user_root>/data/conflua.db` for in-memory or default desktop databases.
pub fn resolve_sqlite_dispatch_lock_path(
    user_root: &std::path::Path,
    sqlite_db_path: Option<&std::path::Path>,
) -> PathBuf {
    sqlite_db_path
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| user_root.join("data").join("conflua.db"))
}

/// Same as [`start_live_runtimes_with_schema`], allowing explicit `images_root` and
/// `sqlite_db_path` overrides so attachment reads and SQLite dispatch locking align with the
/// active server configuration.
pub fn start_live_runtimes_with_schema_and_images_root(
    conflua_url: impl Into<String>,
    user_root: PathBuf,
    storage: Storage,
    preferences: Arc<PreferencesStore>,
    pg_schema: Option<String>,
    images_root: Option<PathBuf>,
    sqlite_db_path: Option<PathBuf>,
) -> (Arc<LiveRuntimeAdapter>, RuntimeBackgroundHandle) {
    start_live_runtimes_with_schema_images_and_exe(
        conflua_url,
        user_root,
        storage,
        preferences,
        pg_schema,
        images_root,
        sqlite_db_path,
        None,
    )
}

/// Same as [`start_live_runtimes_with_schema_and_images_root`], also allowing callers (such as
/// the embedded desktop runtime) to pass an explicit `current_exe` for MCP CLI resolution.
#[allow(clippy::too_many_arguments)]
pub fn start_live_runtimes_with_schema_images_and_exe(
    conflua_url: impl Into<String>,
    user_root: PathBuf,
    storage: Storage,
    preferences: Arc<PreferencesStore>,
    pg_schema: Option<String>,
    images_root: Option<PathBuf>,
    sqlite_db_path: Option<PathBuf>,
    current_exe: Option<&Path>,
) -> (Arc<LiveRuntimeAdapter>, RuntimeBackgroundHandle) {
    let prefs_fn = Arc::new(move || preferences.load().unwrap_or_default());
    let cfg = match current_exe {
        Some(exe) => RuntimeManagerConfig::new_with_exe(conflua_url, user_root.clone(), Some(exe)),
        None => RuntimeManagerConfig::new(conflua_url, user_root.clone()),
    };
    let manager = Arc::new(RuntimeManager::new(cfg, prefs_fn));
    let external_sessions = ExternalSessionTracker::default();
    let adapter = Arc::new(LiveRuntimeAdapter::new_with_external_sessions(
        Arc::clone(&manager),
        external_sessions.clone(),
    ));
    register_adapter_external_sessions(
        Arc::as_ptr(&adapter) as *const () as usize,
        external_sessions.clone(),
    );

    let (dispatch_lock, lock_verify_interval): (Arc<dyn DispatchLock>, Duration) =
        match storage.pool() {
            DbPool::Sqlite(_) => (
                Arc::new(FileDispatchLock::new(resolve_sqlite_dispatch_lock_path(
                    &user_root,
                    sqlite_db_path.as_deref(),
                ))),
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

    let presence_refresher = Arc::new(StoragePresenceRefresher::new(
        storage.clone(),
        Arc::clone(&manager),
    ));
    let presence_runner = Arc::new(Mutex::new(Some(PresenceRunner::start(
        presence_refresher,
        Duration::from_secs(30),
    ))));
    let presence_slot = Arc::clone(&presence_runner);
    let request_presence: SessionActivityCallback = Arc::new(move |sid: &str| {
        if let Ok(guard) = presence_slot.lock() {
            if let Some(ref runner) = *guard {
                runner.request_session_refresh(sid.to_string());
            }
        }
    });
    manager.set_activity_callback(Arc::clone(&request_presence));

    let effective_images_root = images_root.unwrap_or_else(|| user_root.join("data").join("rooms"));
    let coord = Arc::new(
        StorageDeliveryCoordinator::new(storage, Arc::clone(&manager))
            .with_images_root(effective_images_root)
            .with_external_sessions(external_sessions),
    );
    coord.set_request_presence(request_presence);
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

    (
        adapter,
        RuntimeBackgroundHandle {
            manager,
            delivery_runner,
            presence_runner,
        },
    )
}
