use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};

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
            remote_access_visible: false,
        }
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
        let images_root = config.user_root.join("data").join("rooms");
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
        self.runtime_adapter = port;
        self
    }

    pub fn attach_room_repository_key(&self, room: &mut Room) {
        room.repository_key = self.repository_resolver.resolve(&room.workspace_path);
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
