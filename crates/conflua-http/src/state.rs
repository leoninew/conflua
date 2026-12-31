use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use conflua_desktop_host::DesktopHostService;
use conflua_domain::models::Room;
use conflua_domain::VERSION;
use conflua_remote::RemoteAccessManager;
use conflua_storage::{LocalImageStore, PreferencesStore, ReadCursorsStore, Storage, UiOrderStore};
use conflua_workspace::{
    build_workspace_roots, resolve_workspace_root, GitRepositoryResolver, WorkspaceFilesService,
};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

use crate::ports::{
    NoopRemoteAccessPort, NoopRuntimeAdapterPort, RemoteAccessPort, RuntimeAdapterPort,
};

/// Default TTL window during which a non-managed session actively calling Conflua APIs is
/// considered live in an external terminal/IDE and must not be cold-started by Conflua.
pub const DEFAULT_EXTERNAL_ACTIVE_WINDOW: Duration = Duration::from_secs(180);

/// Minimum interval between persisted `members.last_external_seen_at` writes per member.
pub const EXTERNAL_SEEN_PERSIST_INTERVAL: Duration = Duration::from_secs(30);

/// In-process tracker of externally active (non-managed) sessions keyed by canonical lowercase
/// `session_id`, providing runtime collision protection for `DeliveryRunner` and `member_resume`.
#[derive(Clone)]
pub struct ExternalSessionTracker {
    entries: Arc<StdMutex<HashMap<String, Instant>>>,
    persisted_at: Arc<StdMutex<HashMap<String, Instant>>>,
    ttl: Duration,
}

impl Default for ExternalSessionTracker {
    fn default() -> Self {
        Self::with_ttl(DEFAULT_EXTERNAL_ACTIVE_WINDOW)
    }
}

impl ExternalSessionTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_ttl(ttl: Duration) -> Self {
        Self {
            entries: Arc::new(StdMutex::new(HashMap::new())),
            persisted_at: Arc::new(StdMutex::new(HashMap::new())),
            ttl,
        }
    }

    pub fn ttl(&self) -> Duration {
        self.ttl
    }

    pub fn mark_seen(&self, session_id: &str) {
        self.mark_seen_at(session_id, Instant::now());
    }

    pub fn mark_seen_at(&self, session_id: &str, at: Instant) {
        let key = session_id.trim().to_ascii_lowercase();
        if key.is_empty() {
            return;
        }
        let mut guard = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.len() > 1024 {
            let ttl = self.ttl;
            guard.retain(|_, ts| at.saturating_duration_since(*ts) <= ttl);
        }
        guard.insert(key, at);
    }

    pub fn is_recently_active(&self, session_id: &str) -> bool {
        self.is_recently_active_at(session_id, Instant::now())
    }

    pub fn is_recently_active_at(&self, session_id: &str, now: Instant) -> bool {
        let key = session_id.trim().to_ascii_lowercase();
        if key.is_empty() {
            return false;
        }
        let guard = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard
            .get(&key)
            .is_some_and(|ts| now.saturating_duration_since(*ts) <= self.ttl)
    }

    pub fn clear(&self, session_id: &str) {
        let key = session_id.trim().to_ascii_lowercase();
        if key.is_empty() {
            return;
        }
        let mut guard = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.remove(&key);
    }

    /// Return `true` when `last_external_seen_at` should be persisted to storage for `member_key`
    /// (throttled to at most once every [`EXTERNAL_SEEN_PERSIST_INTERVAL`]).
    pub fn should_persist_member_seen(&self, member_key: &str) -> bool {
        self.should_persist_member_seen_at(member_key, Instant::now())
    }

    pub fn should_persist_member_seen_at(&self, member_key: &str, now: Instant) -> bool {
        let mut guard = self
            .persisted_at
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.len() > 2048 {
            guard.retain(|_, ts| {
                now.saturating_duration_since(*ts) < EXTERNAL_SEEN_PERSIST_INTERVAL
            });
        }
        if let Some(prev) = guard.get(member_key) {
            if now.saturating_duration_since(*prev) < EXTERNAL_SEEN_PERSIST_INTERVAL {
                return false;
            }
        }
        guard.insert(member_key.to_string(), now);
        true
    }
}

/// In-process per-session async mutex table matching Python `OperationGuard.session(session_id)`.
#[derive(Clone, Default)]
pub struct SessionGuard {
    locks: Arc<StdMutex<HashMap<String, Arc<AsyncMutex<()>>>>>,
}

impl SessionGuard {
    pub async fn lock(&self, session_id: &str) -> OwnedMutexGuard<()> {
        let key = session_id.trim().to_ascii_lowercase();
        let mutex = {
            let mut guard = self
                .locks
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if guard.len() > 2048 {
                guard.retain(|_, lock| Arc::strong_count(lock) > 1);
            }
            guard
                .entry(key)
                .or_insert_with(|| Arc::new(AsyncMutex::new(())))
                .clone()
        };
        mutex.lock_owned().await
    }
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub version: String,
    pub session_name_max_length: usize,
    pub message_max_length: usize,
    pub image_max_bytes: usize,
    pub static_dir: PathBuf,
    pub user_root: PathBuf,
    pub images_root: Option<PathBuf>,
    pub remote_access_visible: bool,
}

impl AppConfig {
    pub fn new(user_root: PathBuf, static_dir: PathBuf) -> Self {
        Self {
            version: VERSION.to_string(),
            session_name_max_length: 40,
            message_max_length: 6000,
            image_max_bytes: 10 * 1024 * 1024,
            static_dir,
            user_root,
            images_root: None,
            remote_access_visible: false,
        }
    }

    pub fn effective_images_root(&self) -> PathBuf {
        self.images_root
            .clone()
            .unwrap_or_else(|| self.user_root.join("data").join("rooms"))
    }
}

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
    pub storage: Storage,
    pub preferences: Arc<PreferencesStore>,
    pub ui_order: Arc<UiOrderStore>,
    pub read_cursors: Arc<ReadCursorsStore>,
    pub images: Arc<LocalImageStore>,
    pub workspace: Arc<WorkspaceFilesService>,
    pub repository_resolver: Arc<GitRepositoryResolver>,
    pub session_guard: SessionGuard,
    pub external_sessions: ExternalSessionTracker,
    pub desktop: Option<Arc<DesktopHostService>>,
    pub desktop_token: Option<Arc<str>>,
    pub activation_token: Option<Arc<str>>,
    pub remote_access: Arc<dyn RemoteAccessPort>,
    pub remote_manager: Option<RemoteAccessManager>,
    pub runtime_adapter: Arc<dyn RuntimeAdapterPort>,
}

impl AppState {
    pub fn new(
        config: AppConfig,
        storage: Storage,
    ) -> Result<Self, conflua_domain::domain_error::DomainError> {
        let prefs_path = config.user_root.join("preferences.json");
        let ui_order_path = config.user_root.join("ui-order.json");
        let read_cursors_path = config.user_root.join("read-cursors.json");
        let images_root = config.effective_images_root();
        let images = LocalImageStore::new(images_root, None, config.image_max_bytes)?;
        Ok(Self {
            config: Arc::new(config),
            storage,
            preferences: Arc::new(PreferencesStore::new(prefs_path)),
            ui_order: Arc::new(UiOrderStore::new(ui_order_path)),
            read_cursors: Arc::new(ReadCursorsStore::new(read_cursors_path)),
            images: Arc::new(images),
            workspace: Arc::new(WorkspaceFilesService::default()),
            repository_resolver: Arc::new(GitRepositoryResolver::default()),
            session_guard: SessionGuard::default(),
            external_sessions: ExternalSessionTracker::default(),
            desktop: None,
            desktop_token: None,
            activation_token: None,
            remote_access: Arc::new(NoopRemoteAccessPort),
            remote_manager: None,
            runtime_adapter: Arc::new(NoopRuntimeAdapterPort),
        })
    }

    pub fn with_desktop(
        mut self,
        desktop: Arc<DesktopHostService>,
        desktop_token: impl Into<Arc<str>>,
    ) -> Self {
        self.desktop = Some(desktop);
        self.desktop_token = Some(desktop_token.into());
        self
    }

    pub fn with_activation_token(mut self, activation_token: impl Into<Arc<str>>) -> Self {
        self.activation_token = Some(activation_token.into());
        self
    }

    pub fn with_remote_access(mut self, port: Arc<dyn RemoteAccessPort>) -> Self {
        self.remote_access = port;
        self
    }

    pub fn with_remote_manager(mut self, manager: RemoteAccessManager) -> Self {
        self.remote_manager = Some(manager);
        self
    }

    pub fn with_runtime_adapter(mut self, port: Arc<dyn RuntimeAdapterPort>) -> Self {
        let ptr = Arc::as_ptr(&port) as *const () as usize;
        if let Some(tracker) = crate::runtime_adapter::lookup_adapter_external_sessions(ptr) {
            self.external_sessions = tracker;
        }
        self.runtime_adapter = port;
        self
    }

    pub fn with_external_sessions(mut self, tracker: ExternalSessionTracker) -> Self {
        self.external_sessions = tracker;
        self
    }

    pub fn attach_room_repository_key(&self, room: &mut Room) {
        room.repository_key = self.repository_resolver.resolve(&room.workspace_path);
    }

    pub async fn attach_room_repository_key_async(&self, room: &mut Room) {
        if let Some(cached) = self
            .repository_resolver
            .try_get_fresh_cached(&room.workspace_path)
        {
            room.repository_key = cached;
            return;
        }
        let resolver = Arc::clone(&self.repository_resolver);
        let ws = room.workspace_path.clone();
        room.repository_key = tokio::task::spawn_blocking(move || resolver.resolve(&ws))
            .await
            .ok()
            .flatten();
    }

    /// Revalidate `room.repository_key` immediately off the Tokio async worker, bypassing
    /// any positive TTL cache so explicit room creation/update reflects recent `.git/config` edits.
    pub async fn attach_room_repository_key_fresh_async(&self, room: &mut Room) {
        self.repository_resolver.invalidate(&room.workspace_path);
        let resolver = Arc::clone(&self.repository_resolver);
        let ws = room.workspace_path.clone();
        room.repository_key = tokio::task::spawn_blocking(move || resolver.resolve(&ws))
            .await
            .ok()
            .flatten();
    }

    pub async fn attach_rooms_repository_keys_async(&self, rooms: &mut [Room]) {
        let mut misses: Vec<(usize, String)> = Vec::new();
        for (idx, room) in rooms.iter_mut().enumerate() {
            if let Some(cached) = self
                .repository_resolver
                .try_get_fresh_cached(&room.workspace_path)
            {
                room.repository_key = cached;
            } else {
                misses.push((idx, room.workspace_path.clone()));
            }
        }
        if misses.is_empty() {
            return;
        }
        let resolver = Arc::clone(&self.repository_resolver);
        let resolved = tokio::task::spawn_blocking(move || {
            misses
                .into_iter()
                .map(|(idx, ws)| (idx, resolver.resolve(&ws)))
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        for (idx, key) in resolved {
            if let Some(room) = rooms.get_mut(idx) {
                room.repository_key = key;
            }
        }
    }
}

/// Resolve a `worktree:<12hex>` workspace root ID under `workspace_path` via Git worktree discovery.
pub fn resolve_git_worktree_path(workspace_path: &str, worktree_root_id: &str) -> Option<PathBuf> {
    let service = WorkspaceFilesService::default();
    let discovered = service.discover_git_worktrees(workspace_path);
    let roots = build_workspace_roots(workspace_path, &[], &discovered);
    resolve_workspace_root(&roots, worktree_root_id)
        .ok()
        .map(|root| PathBuf::from(&root.path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_session_tracker_normalizes_enforces_ttl_and_throttles_db_writes() {
        let tracker = ExternalSessionTracker::with_ttl(Duration::from_secs(180));
        let t0 = Instant::now();
        let sid = "0194F1C1-1111-7000-8000-000000000001";

        assert!(!tracker.is_recently_active_at(sid, t0));
        tracker.mark_seen_at(sid, t0);
        assert!(tracker.is_recently_active_at(sid.to_ascii_lowercase().as_str(), t0));
        assert!(tracker.is_recently_active_at(sid, t0 + Duration::from_secs(180)));
        assert!(!tracker.is_recently_active_at(sid, t0 + Duration::from_secs(181)));

        tracker.mark_seen_at(sid, t0);
        tracker.clear(&sid.to_ascii_lowercase());
        assert!(!tracker.is_recently_active_at(sid, t0));

        assert!(tracker.should_persist_member_seen_at("r1:c1:m1", t0));
        assert!(!tracker.should_persist_member_seen_at("r1:c1:m1", t0 + Duration::from_secs(29)));
        assert!(tracker.should_persist_member_seen_at("r1:c1:m1", t0 + Duration::from_secs(30)));
    }

    #[test]
    fn app_config_effective_images_root_defaults_and_honors_override() {
        let mut cfg = AppConfig::new(PathBuf::from("/data/root"), PathBuf::from("/static"));
        assert_eq!(cfg.images_root, None);
        assert_eq!(
            cfg.effective_images_root(),
            PathBuf::from("/data/root/data/rooms")
        );

        cfg.images_root = Some(PathBuf::from("/custom/rooms"));
        assert_eq!(cfg.effective_images_root(), PathBuf::from("/custom/rooms"));
    }
}
