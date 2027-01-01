use crate::dialog_paths::resolve_initial_directory;
use crate::events::DesktopEventBus;
use crate::exit_flow::{DesktopExitSessionFailure, ExitSessionPort, NullExitSessionPort};
use crate::messages::{shell_messages, ResolvedLanguage};
use crate::shell_actions::{
    DesktopWorkspaceActionService, UnavailableWorkspaceResolver, WorkspaceActionResult,
    WorkspaceDirectoryResolver,
};
use crate::tray::{render_tray_icon_png, DesktopTrayController, NullTrayController, TrayError};
use crate::update::bridge::{
    detect_current_install_dir, dismiss_portable_migration_marker, read_portable_migration_marker,
    PortableMigrationMarker,
};
use crate::update::manager::DesktopUpdateManager;
use crate::update::state::UpdateSnapshot;
use crate::window_state::{DesktopWindowState, DesktopWindowStateStore, WindowStateError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;

const SHUTDOWN_REPLY_GRACE_MS: u64 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdaterMode {
    #[default]
    Bridge,
    Tauri,
}

impl UpdaterMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bridge => "bridge",
            Self::Tauri => "tauri",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellStateResponse {
    pub tray_available: bool,
    pub close_behavior: String,
    pub platform: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellInfoResponse {
    pub tray_available: bool,
    pub close_behavior: String,
    pub platform: String,
    pub language: ResolvedLanguage,
    pub background_color: String,
    pub messages: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portable_migration: Option<PortableMigrationMarker>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DismissPortableMigrationResponse {
    pub dismissed: bool,
    pub removed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CloseBehaviorRequest {
    pub behavior: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowGeometryRequest {
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub x: Option<i64>,
    pub y: Option<i64>,
    pub maximized: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShutdownRequest {
    #[serde(default)]
    pub notify_offline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveExitSessionsResponse {
    pub count: usize,
    pub session_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloseExitSessionsResponse {
    pub status: String,
    pub failures: Vec<DesktopExitSessionFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusResponse {
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateCheckRequest {
    #[serde(default = "default_true")]
    pub manual: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceActionRequest {
    pub room_id: String,
    #[serde(default)]
    pub channel_id: Option<String>,
    #[serde(default)]
    pub root_id: Option<String>,
    #[serde(default)]
    pub relative_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceEditorRequest {
    pub room_id: String,
    #[serde(default)]
    pub channel_id: Option<String>,
    #[serde(default)]
    pub root_id: Option<String>,
    #[serde(default)]
    pub relative_path: Option<String>,
    #[serde(default)]
    pub line: Option<u32>,
    #[serde(default)]
    pub column: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InitialDirectoryRequest {
    #[serde(default)]
    pub initial_path: String,
    #[serde(default)]
    pub resolve_command: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitialDirectoryResponse {
    pub path: String,
}

#[derive(Debug, Error)]
pub enum DesktopServiceError {
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    Unavailable(String),
}

impl From<WindowStateError> for DesktopServiceError {
    fn from(err: WindowStateError) -> Self {
        match err {
            WindowStateError::InvalidCloseBehavior(msg) => {
                Self::BadRequest(format!("Invalid desktop close behavior: {msg:?}"))
            }
            other => Self::Unavailable(other.to_string()),
        }
    }
}

pub type LanguageProvider = Arc<dyn Fn() -> ResolvedLanguage + Send + Sync>;
pub type BackgroundColorProvider = Arc<dyn Fn() -> String + Send + Sync>;
pub type NotifyOfflineFn = Arc<dyn Fn(ResolvedLanguage) + Send + Sync>;
pub type ShutdownFn = Arc<dyn Fn(bool) + Send + Sync>;
pub type ActivateFn = Arc<dyn Fn() + Send + Sync>;

/// Canonical Python-compatible platform string for `/local/desktop/shell`.
pub fn current_platform_string() -> &'static str {
    if cfg!(target_os = "windows") {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        std::env::consts::OS
    }
}

pub struct DesktopHostServiceBuilder {
    current_version: String,
    window_state_store: Option<Arc<DesktopWindowStateStore>>,
    tray_controller: Arc<dyn DesktopTrayController>,
    update_manager: Option<DesktopUpdateManager>,
    workspace_resolver: Arc<dyn WorkspaceDirectoryResolver>,
    exit_sessions: Arc<dyn ExitSessionPort>,
    event_bus: DesktopEventBus,
    language: LanguageProvider,
    background_color: BackgroundColorProvider,
    notify_offline: Option<NotifyOfflineFn>,
    on_shutdown: Option<ShutdownFn>,
    on_activate: Option<ActivateFn>,
    tray_icon_path: Option<PathBuf>,
    tray_available_override: Option<bool>,
    updater_mode: UpdaterMode,
    user_root: Option<PathBuf>,
    current_install_dir: Option<PathBuf>,
}

impl Default for DesktopHostServiceBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopHostServiceBuilder {
    pub fn new() -> Self {
        Self {
            current_version: env!("CARGO_PKG_VERSION").to_string(),
            window_state_store: None,
            tray_controller: Arc::new(NullTrayController),
            update_manager: None,
            workspace_resolver: Arc::new(UnavailableWorkspaceResolver),
            exit_sessions: Arc::new(NullExitSessionPort),
            event_bus: DesktopEventBus::default(),
            language: Arc::new(|| ResolvedLanguage::ZhCn),
            background_color: Arc::new(|| "#f5f7fa".to_string()),
            notify_offline: None,
            on_shutdown: None,
            on_activate: None,
            tray_icon_path: None,
            tray_available_override: None,
            updater_mode: UpdaterMode::Bridge,
            user_root: None,
            current_install_dir: detect_current_install_dir(false, None),
        }
    }

    pub fn current_version(mut self, version: impl Into<String>) -> Self {
        self.current_version = version.into();
        self
    }

    pub fn window_state_store(mut self, store: Arc<DesktopWindowStateStore>) -> Self {
        self.window_state_store = Some(store);
        self
    }

    pub fn tray_controller(mut self, controller: Arc<dyn DesktopTrayController>) -> Self {
        self.tray_controller = controller;
        self
    }

    pub fn update_manager(mut self, manager: DesktopUpdateManager) -> Self {
        self.update_manager = Some(manager);
        self
    }

    pub fn workspace_resolver(mut self, resolver: Arc<dyn WorkspaceDirectoryResolver>) -> Self {
        self.workspace_resolver = resolver;
        self
    }

    pub fn exit_sessions(mut self, port: Arc<dyn ExitSessionPort>) -> Self {
        self.exit_sessions = port;
        self
    }

    pub fn event_bus(mut self, bus: DesktopEventBus) -> Self {
        self.event_bus = bus;
        self
    }

    pub fn language(mut self, provider: LanguageProvider) -> Self {
        self.language = provider;
        self
    }

    pub fn background_color(mut self, provider: BackgroundColorProvider) -> Self {
        self.background_color = provider;
        self
    }

    pub fn notify_offline(mut self, callback: NotifyOfflineFn) -> Self {
        self.notify_offline = Some(callback);
        self
    }

    pub fn on_shutdown(mut self, callback: ShutdownFn) -> Self {
        self.on_shutdown = Some(callback);
        self
    }

    pub fn on_activate(mut self, callback: ActivateFn) -> Self {
        self.on_activate = Some(callback);
        self
    }

    pub fn tray_icon_path(mut self, path: Option<PathBuf>) -> Self {
        self.tray_icon_path = path;
        self
    }

    pub fn tray_available(mut self, available: Option<bool>) -> Self {
        self.tray_available_override = available;
        self
    }

    pub fn updater_mode(mut self, mode: UpdaterMode) -> Self {
        self.updater_mode = mode;
        self
    }

    pub fn user_root(mut self, path: PathBuf) -> Self {
        self.user_root = Some(crate::canonicalize_clean(&path));
        self
    }

    pub fn current_install_dir(mut self, path: Option<PathBuf>) -> Self {
        self.current_install_dir = path.map(|p| crate::canonicalize_clean(&p));
        self
    }

    pub fn build(self) -> DesktopHostService {
        if let Some(ref mgr) = self.update_manager {
            mgr.attach_event_sink(Some(Arc::new(self.event_bus.clone())));
        }
        DesktopHostService {
            current_version: self.current_version,
            window_state_store: self.window_state_store,
            tray_controller: self.tray_controller,
            update_manager: self.update_manager,
            workspace_resolver: self.workspace_resolver,
            exit_sessions: self.exit_sessions,
            event_bus: self.event_bus,
            language: self.language,
            background_color: self.background_color,
            notify_offline: self.notify_offline,
            on_shutdown: self.on_shutdown,
            on_activate: self.on_activate,
            tray_icon_path: self.tray_icon_path,
            tray_available_override: self.tray_available_override,
            updater_mode: self.updater_mode,
            user_root: self.user_root,
            current_install_dir: self.current_install_dir,
            shutdown_requested: Arc::new(AtomicBool::new(false)),
        }
    }
}

struct ArcWorkspaceResolver(Arc<dyn WorkspaceDirectoryResolver>);

impl WorkspaceDirectoryResolver for ArcWorkspaceResolver {
    fn resolve_workspace_directory(
        &self,
        room_id: &str,
        channel_id: Option<&str>,
    ) -> Result<PathBuf, WorkspaceActionResult> {
        self.0.resolve_workspace_directory(room_id, channel_id)
    }

    fn resolve_git_worktree_directory(
        &self,
        room_id: &str,
        worktree_root_id: &str,
    ) -> Result<PathBuf, WorkspaceActionResult> {
        self.0
            .resolve_git_worktree_directory(room_id, worktree_root_id)
    }

    fn editor_preferences(&self) -> (crate::shell_actions::ExternalEditorPreference, String) {
        self.0.editor_preferences()
    }
}

/// Shared service backing all 21 `/local/desktop/*` HTTP/SSE routes mounted by `T14`.
#[derive(Clone)]
pub struct DesktopHostService {
    current_version: String,
    window_state_store: Option<Arc<DesktopWindowStateStore>>,
    tray_controller: Arc<dyn DesktopTrayController>,
    update_manager: Option<DesktopUpdateManager>,
    workspace_resolver: Arc<dyn WorkspaceDirectoryResolver>,
    exit_sessions: Arc<dyn ExitSessionPort>,
    event_bus: DesktopEventBus,
    language: LanguageProvider,
    background_color: BackgroundColorProvider,
    notify_offline: Option<NotifyOfflineFn>,
    on_shutdown: Option<ShutdownFn>,
    on_activate: Option<ActivateFn>,
    tray_icon_path: Option<PathBuf>,
    tray_available_override: Option<bool>,
    updater_mode: UpdaterMode,
    user_root: Option<PathBuf>,
    current_install_dir: Option<PathBuf>,
    shutdown_requested: Arc<AtomicBool>,
}

impl DesktopHostService {
    pub fn builder() -> DesktopHostServiceBuilder {
        DesktopHostServiceBuilder::new()
    }

    pub fn event_bus(&self) -> &DesktopEventBus {
        &self.event_bus
    }

    pub fn tray_available(&self) -> bool {
        self.tray_available_override
            .unwrap_or_else(|| self.tray_controller.available())
    }

    /// `GET /local/desktop/shell` (core state subset).
    pub fn get_shell_state(&self) -> ShellStateResponse {
        let close_behavior = self
            .window_state_store
            .as_ref()
            .map(|s| s.load().close_behavior.as_str().to_string())
            .unwrap_or_else(|| "ask".to_string());
        ShellStateResponse {
            tray_available: self.tray_available(),
            close_behavior,
            platform: current_platform_string().to_string(),
        }
    }

    /// `GET /local/desktop/shell`
    pub fn get_shell_info(&self) -> ShellInfoResponse {
        let language = (self.language)();
        let state = self.get_shell_state();
        let portable_migration = self.user_root.as_deref().and_then(|root| {
            read_portable_migration_marker(root, self.current_install_dir.as_deref())
        });
        ShellInfoResponse {
            tray_available: state.tray_available,
            close_behavior: state.close_behavior,
            platform: state.platform,
            language,
            background_color: (self.background_color)(),
            messages: shell_messages(language),
            portable_migration,
        }
    }

    /// `DELETE /local/desktop/shell/portable-migration`
    pub fn dismiss_portable_migration(&self) -> DismissPortableMigrationResponse {
        let removed = self
            .user_root
            .as_deref()
            .is_some_and(dismiss_portable_migration_marker);
        DismissPortableMigrationResponse {
            dismissed: true,
            removed,
        }
    }

    /// `PUT /local/desktop/shell/close-behavior`
    pub fn set_close_behavior(
        &self,
        behavior: &str,
    ) -> Result<ShellStateResponse, DesktopServiceError> {
        let store = self.window_state_store.as_ref().ok_or_else(|| {
            DesktopServiceError::Unavailable("Desktop window state store is unavailable".into())
        })?;
        let updated = store.set_close_behavior(behavior)?;
        Ok(ShellStateResponse {
            tray_available: self.tray_available(),
            close_behavior: updated.close_behavior.as_str().to_string(),
            platform: current_platform_string().to_string(),
        })
    }

    /// `PUT /local/desktop/window/geometry`
    pub fn update_window_geometry(
        &self,
        req: &WindowGeometryRequest,
    ) -> Result<DesktopWindowState, DesktopServiceError> {
        let store = self.window_state_store.as_ref().ok_or_else(|| {
            DesktopServiceError::Unavailable("Desktop window state store is unavailable".into())
        })?;
        Ok(store.update_geometry(req.width, req.height, req.x, req.y, req.maximized)?)
    }

    /// `GET /local/desktop/exit/active-sessions`
    pub fn get_active_exit_sessions(&self) -> ActiveExitSessionsResponse {
        let session_ids = self.exit_sessions.active_session_ids();
        ActiveExitSessionsResponse {
            count: session_ids.len(),
            session_ids,
        }
    }

    /// `POST /local/desktop/exit/close-sessions`
    pub fn close_exit_sessions(&self) -> Result<CloseExitSessionsResponse, DesktopServiceError> {
        let failures = self
            .exit_sessions
            .close_active_sessions()
            .map_err(DesktopServiceError::Unavailable)?;
        let status = if failures.is_empty() {
            "closing"
        } else {
            "partial"
        };
        Ok(CloseExitSessionsResponse {
            status: status.to_string(),
            failures,
        })
    }

    /// `POST /local/desktop/exit/notify-offline`
    pub fn notify_offline(&self) -> StatusResponse {
        if let Some(ref cb) = self.notify_offline {
            cb((self.language)());
        }
        StatusResponse {
            status: "ok".to_string(),
        }
    }

    /// `POST /local/desktop/shutdown`
    pub fn request_shutdown(
        &self,
        notify_offline: bool,
    ) -> Result<StatusResponse, DesktopServiceError> {
        let callback = self.on_shutdown.clone().ok_or_else(|| {
            DesktopServiceError::Unavailable("Desktop shutdown handler is unavailable".into())
        })?;
        if !self.shutdown_requested.swap(true, Ordering::SeqCst) {
            std::thread::Builder::new()
                .name("conflua-desktop-shutdown".to_string())
                .spawn(move || {
                    std::thread::sleep(Duration::from_millis(SHUTDOWN_REPLY_GRACE_MS));
                    callback(notify_offline);
                })
                .map_err(|e| DesktopServiceError::Unavailable(e.to_string()))?;
        }
        Ok(StatusResponse {
            status: "stopping".to_string(),
        })
    }

    /// `GET /local/desktop/update/state`
    pub fn update_state(&self) -> Result<UpdateSnapshot, DesktopServiceError> {
        if self.updater_mode == UpdaterMode::Tauri {
            return Ok(UpdateSnapshot::shell_managed(&self.current_version));
        }
        Ok(self.require_update_manager()?.get_state())
    }

    /// `POST /local/desktop/update/check`
    pub fn update_check(&self, manual: bool) -> Result<UpdateSnapshot, DesktopServiceError> {
        if self.updater_mode == UpdaterMode::Tauri {
            return Ok(UpdateSnapshot::shell_managed(&self.current_version));
        }
        Ok(self.require_update_manager()?.check_for_update(manual))
    }

    /// `POST /local/desktop/update/download`
    pub fn update_download(&self) -> Result<UpdateSnapshot, DesktopServiceError> {
        if self.updater_mode == UpdaterMode::Tauri {
            return Ok(UpdateSnapshot::shell_managed(&self.current_version));
        }
        Ok(self.require_update_manager()?.download_update())
    }

    /// `POST /local/desktop/update/cancel`
    pub fn update_cancel(&self) -> Result<UpdateSnapshot, DesktopServiceError> {
        if self.updater_mode == UpdaterMode::Tauri {
            return Ok(UpdateSnapshot::shell_managed(&self.current_version));
        }
        Ok(self.require_update_manager()?.cancel_download())
    }

    /// `POST /local/desktop/update/install`
    pub fn update_install(&self) -> Result<UpdateSnapshot, DesktopServiceError> {
        if self.updater_mode == UpdaterMode::Tauri {
            return Ok(UpdateSnapshot::shell_managed(&self.current_version));
        }
        Ok(self.require_update_manager()?.install_update())
    }

    /// `POST /local/desktop/update/open-download`
    pub fn update_open_download(&self) -> Result<serde_json::Value, DesktopServiceError> {
        if self.updater_mode == UpdaterMode::Tauri {
            let mut value =
                serde_json::to_value(UpdateSnapshot::shell_managed(&self.current_version))
                    .map_err(|e| DesktopServiceError::Unavailable(e.to_string()))?;
            if let Some(obj) = value.as_object_mut() {
                obj.insert("ok".to_string(), serde_json::Value::Bool(false));
            }
            return Ok(value);
        }
        Ok(self.require_update_manager()?.open_download_location())
    }

    /// `POST /local/desktop/workspace/explorer`
    pub fn open_workspace_in_explorer(
        &self,
        req: &WorkspaceActionRequest,
    ) -> WorkspaceActionResult {
        DesktopWorkspaceActionService::new(ArcWorkspaceResolver(Arc::clone(
            &self.workspace_resolver,
        )))
        .open_in_explorer(
            &req.room_id,
            req.channel_id.as_deref(),
            req.root_id.as_deref(),
            req.relative_path.as_deref(),
        )
    }

    /// `POST /local/desktop/workspace/terminal`
    pub fn open_workspace_in_terminal(
        &self,
        req: &WorkspaceActionRequest,
    ) -> WorkspaceActionResult {
        DesktopWorkspaceActionService::new(ArcWorkspaceResolver(Arc::clone(
            &self.workspace_resolver,
        )))
        .open_in_terminal(
            &req.room_id,
            req.channel_id.as_deref(),
            req.root_id.as_deref(),
            req.relative_path.as_deref(),
        )
    }

    /// `POST /local/desktop/workspace/editor`
    pub fn open_workspace_in_editor(&self, req: &WorkspaceEditorRequest) -> WorkspaceActionResult {
        DesktopWorkspaceActionService::new(ArcWorkspaceResolver(Arc::clone(
            &self.workspace_resolver,
        )))
        .open_in_editor(
            &req.room_id,
            req.channel_id.as_deref(),
            req.root_id.as_deref(),
            req.relative_path.as_deref(),
            req.line,
            req.column,
        )
    }

    /// `POST /local/desktop/dialog/initial-directory`
    pub fn resolve_initial_directory(
        &self,
        req: &InitialDirectoryRequest,
    ) -> InitialDirectoryResponse {
        InitialDirectoryResponse {
            path: resolve_initial_directory(&req.initial_path, req.resolve_command),
        }
    }

    /// `GET /local/desktop/tray/icon`
    pub fn render_tray_icon(&self, unread: bool) -> Result<Vec<u8>, TrayError> {
        render_tray_icon_png(self.tray_icon_path.as_deref(), unread)
    }

    /// `POST /local/desktop/activate`
    pub fn activate(&self) -> StatusResponse {
        if let Some(ref cb) = self.on_activate {
            cb();
        }
        StatusResponse {
            status: "activated".to_string(),
        }
    }

    fn require_update_manager(&self) -> Result<&DesktopUpdateManager, DesktopServiceError> {
        self.update_manager.as_ref().ok_or_else(|| {
            DesktopServiceError::Unavailable("Desktop update manager is unavailable".into())
        })
    }
}
