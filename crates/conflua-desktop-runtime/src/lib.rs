//! Headless embedded desktop backend assembly for the Conflua Tauri shell.
//!
//! Combines configuration loading, rotating file logging, local port fallback,
//! database initialization/migrations, agent runtimes, remote access, bridge updater,
//! single-instance locking, `runtime.json` management, and graceful shutdown without
//! any GUI or Tauri dependencies.

pub mod logging;
pub mod ports;
pub mod resources;
pub mod smoke;

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use conflua_desktop_host::update::{
    detect_current_install_dir, detect_desktop_target, detect_install_capability,
    is_packaged_desktop_executable, DesktopUpdateManager, ReqwestHttpTransport,
};
use conflua_desktop_host::{
    clear_desktop_exited_marker, clear_runtime_endpoint, write_desktop_exited_marker,
    write_runtime_endpoint, CloseBehavior, DesktopEventBus, DesktopHostService,
    DesktopInstanceLock, DesktopUiEventSink, DesktopWindowStateStore, ResolvedLanguage,
    RuntimeError, UpdaterMode, REMOTE_ACCESS_UPDATED_EVENT_NAME,
};
use conflua_domain::config::{default_user_data_root, resolve_path, AppPaths};
use conflua_domain::desktop_shell::{
    shell_messages, WindowGeometry, DEFAULT_BACKGROUND_COLOR, DEFAULT_LANGUAGE,
    DEFAULT_WINDOW_REVEAL_TIMEOUT_SECONDS,
};
use conflua_domain::tsid::{configure_tsid_node, new_tsid};
use conflua_domain::VERSION;
use conflua_http::desktop_routes::notify_desktop_offline;
use conflua_http::runtime_adapter::start_live_runtimes_with_schema_images_and_exe;
use conflua_http::{build_app, prepare_remote_access, AppConfig, AppState};
use conflua_storage::{
    migrate_postgres, migrate_sqlite, normalize_database_url, open_postgres_pool_with_config,
    open_sqlite_pool, DbPool, ParsedDatabaseUrl, PostgresPoolConfig, Storage,
    DEFAULT_SQLITE_BUSY_TIMEOUT_MS,
};
use thiserror::Error;
use tokio::net::TcpListener;
use tokio::sync::{watch, Notify};

pub use logging::{
    build_desktop_runtime_subscriber_with_filters, init_desktop_runtime_logging,
    RotatingFileWriter, DEFAULT_DESKTOP_FILE_FILTER, DEFAULT_LOG_BACKUP_COUNT,
    DEFAULT_LOG_MAX_BYTES,
};
pub use ports::{LiveExitSessionPort, StorageWorkspaceDirectoryResolver};
pub use resources::{
    bundled_resources_candidates, resolve_bundled_tray_icon_path,
    resolve_bundled_tray_icon_path_for_platform, resolve_static_dir_with_exe,
};
pub use smoke::{run_embedded_smoke, run_embedded_smoke_with_options, EmbeddedSmokeOptions};

pub const DARK_BACKGROUND_COLOR: &str = "#101216";
pub const DEFAULT_DATABASE_URL: &str = "sqlite+pysqlite:///./data/conflua.db";
pub const DEFAULT_DESKTOP_PORT: u16 = 9081;
pub const DEFAULT_PORT_FALLBACK_SPAN: u16 = 20;
pub const MAX_PORT_FALLBACK_SPAN: u16 = 1000;
const HTTP_SHUTDOWN_DRAIN_GRACE: Duration = Duration::from_secs(2);

pub type ActivateCallback = Arc<dyn Fn() + Send + Sync>;
pub type UpdateExitCallback = Arc<dyn Fn() + Send + Sync>;
pub type UiEventCallback = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;

struct ForwardingUiEventSink {
    event_bus: DesktopEventBus,
    callback: Option<UiEventCallback>,
}

impl DesktopUiEventSink for ForwardingUiEventSink {
    fn publish(&self, event_name: &str, detail: serde_json::Value) {
        self.event_bus.publish_event(event_name, detail.clone());
        if let Some(ref cb) = self.callback {
            cb(event_name, detail);
        }
    }
}

struct ShutdownSignal {
    requested: OnceLock<()>,
    notify: Notify,
}

impl ShutdownSignal {
    fn new() -> Self {
        Self {
            requested: OnceLock::new(),
            notify: Notify::new(),
        }
    }

    fn request(&self) {
        if self.requested.set(()).is_ok() {
            self.notify.notify_waiters();
        }
    }

    async fn wait(&self) {
        if self.requested.get().is_some() {
            return;
        }
        self.notify.notified().await;
    }
}

/// Configuration for launching the embedded desktop backend in-process.
pub struct DesktopRuntimeOptions {
    pub updater_mode: UpdaterMode,
    pub cli_port: Option<u16>,
    pub current_exe: Option<PathBuf>,
    pub tray_available: Option<bool>,
    pub on_activate: Option<ActivateCallback>,
    pub on_update_exit: Option<UpdateExitCallback>,
    /// Native UI event callback receiving `(event_name, detail)` for update & remote-access events.
    pub on_ui_event: Option<UiEventCallback>,
    /// Override `~/.conflua` root directory (primarily for isolated tests).
    pub user_root_override: Option<PathBuf>,
    /// Whether to initialize global tracing file logging (`<user_root>/logs/conflua.log`).
    pub init_logging: bool,
    /// Ignore ambient process `CONFLUA_*` environment variables (for hermetic tests).
    pub ignore_process_env: bool,
    /// Whether to synchronize the bundled Conflua plugin to installed agent hosts on startup.
    pub enable_plugin_sync: bool,
}

impl Default for DesktopRuntimeOptions {
    fn default() -> Self {
        Self {
            updater_mode: UpdaterMode::Bridge,
            cli_port: None,
            current_exe: None,
            tray_available: Some(true),
            on_activate: None,
            on_update_exit: None,
            on_ui_event: None,
            user_root_override: None,
            init_logging: true,
            ignore_process_env: false,
            enable_plugin_sync: true,
        }
    }
}

/// Startup metadata returned once the embedded desktop backend is listening and ready.
#[derive(Clone)]
pub struct DesktopLaunchInfo {
    pub url: String,
    pub user_root: PathBuf,
    pub webview_data_dir: PathBuf,
    pub background_color: String,
    pub window: WindowGeometry,
    pub close_behavior: CloseBehavior,
    pub language: ResolvedLanguage,
    pub reveal_timeout_seconds: f64,
    pub messages: BTreeMap<String, String>,
    pub service: Arc<DesktopHostService>,
}

impl DesktopLaunchInfo {
    pub fn app_url(&self) -> String {
        let trimmed = self.url.trim_end_matches('/');
        if trimmed.ends_with("/static") {
            format!("{trimmed}/")
        } else {
            format!("{trimmed}/static/")
        }
    }
}

/// Errors returned by [`start_embedded_desktop`].
#[derive(Debug, Error)]
pub enum DesktopLaunchError {
    /// Fatal startup failure that should be surfaced to the user.
    #[error("{message}")]
    Failed {
        code: String,
        message: String,
        log_path: Option<String>,
    },
}

/// Handle controlling a running in-process embedded desktop backend.
pub struct EmbeddedDesktopHandle {
    launch_info: DesktopLaunchInfo,
    shutdown: Arc<ShutdownSignal>,
    notify_offline_on_shutdown: Arc<AtomicBool>,
    runtime_handle: tokio::runtime::Handle,
    stopped_rx: watch::Receiver<bool>,
}

impl EmbeddedDesktopHandle {
    pub fn launch_info(&self) -> &DesktopLaunchInfo {
        &self.launch_info
    }

    pub fn service(&self) -> Arc<DesktopHostService> {
        Arc::clone(&self.launch_info.service)
    }

    /// Signal the embedded server and background services to begin graceful shutdown.
    pub fn request_shutdown(&self, notify_offline: bool) {
        if notify_offline {
            self.notify_offline_on_shutdown
                .store(true, Ordering::SeqCst);
        }
        self.shutdown.request();
    }

    /// Signal graceful shutdown and block until all embedded resources (`axum`, remote
    /// access, runtimes, update manager, DB pool, `runtime.json`, `desktop.lock`) finish
    /// shutting down or `timeout` elapses. Returns `true` when shutdown completed cleanly.
    pub fn shutdown_blocking(&self, notify_offline: bool, timeout: Duration) -> bool {
        self.request_shutdown(notify_offline);
        let mut rx = self.stopped_rx.clone();
        if *rx.borrow() {
            return true;
        }
        ports::run_async_blocking(&self.runtime_handle, async move {
            match tokio::time::timeout(timeout, rx.wait_for(|done| *done)).await {
                Ok(Ok(_)) => true,
                Ok(Err(_)) => true,
                Err(_) => false,
            }
        })
    }
}

impl Drop for EmbeddedDesktopHandle {
    fn drop(&mut self) {
        self.request_shutdown(false);
    }
}

fn load_dotenv(path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if !path.is_file() {
        return map;
    }
    if let Ok(iter) = dotenvy::from_path_iter(path) {
        for item in iter.flatten() {
            map.insert(item.0, item.1);
        }
    }
    map
}

fn env_or_dotenv(
    key: &str,
    dotenv: &HashMap<String, String>,
    allow_process_env: bool,
) -> Option<String> {
    let raw = if allow_process_env {
        std::env::var(key).ok().or_else(|| dotenv.get(key).cloned())
    } else {
        dotenv.get(key).cloned()
    };
    raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn resolve_port(
    cli_port: Option<u16>,
    dotenv: &HashMap<String, String>,
    allow_process_env: bool,
) -> Result<u16, String> {
    if let Some(port) = cli_port {
        return Ok(port);
    }
    match env_or_dotenv("CONFLUA_SERVER__PORT", dotenv, allow_process_env) {
        Some(raw) => raw
            .parse::<u16>()
            .map_err(|_| format!("Invalid CONFLUA_SERVER__PORT: {raw}")),
        None => Ok(DEFAULT_DESKTOP_PORT),
    }
}

pub fn resolve_port_fallback_span(
    dotenv: &HashMap<String, String>,
    allow_process_env: bool,
) -> Result<u16, String> {
    match env_or_dotenv(
        "CONFLUA_DESKTOP__PORT_FALLBACK_SPAN",
        dotenv,
        allow_process_env,
    ) {
        Some(raw) => {
            let span = raw
                .parse::<u16>()
                .map_err(|_| format!("Invalid CONFLUA_DESKTOP__PORT_FALLBACK_SPAN: {raw}"))?;
            if span > MAX_PORT_FALLBACK_SPAN {
                return Err(format!(
                    "Invalid CONFLUA_DESKTOP__PORT_FALLBACK_SPAN: {raw} (must be <= {MAX_PORT_FALLBACK_SPAN})"
                ));
            }
            Ok(span)
        }
        None => Ok(DEFAULT_PORT_FALLBACK_SPAN),
    }
}

fn is_port_in_use(err: &io::Error) -> bool {
    #[cfg(windows)]
    {
        // Match WSAEADDRINUSE (10048) and WSAEACCES (10013, e.g. Windows/Hyper-V excluded ports).
        err.kind() == io::ErrorKind::AddrInUse || matches!(err.raw_os_error(), Some(10048 | 10013))
    }
    #[cfg(not(windows))]
    {
        err.kind() == io::ErrorKind::AddrInUse
    }
}

pub fn build_port_candidates(preferred_port: u16, fallback_span: u16) -> Vec<u16> {
    if preferred_port == 0 {
        return vec![0];
    }
    let max_port = preferred_port.saturating_add(fallback_span);
    let mut candidates: Vec<u16> = (preferred_port..=max_port).collect();
    candidates.push(0);
    candidates
}

pub async fn bind_local_listener(
    preferred_port: u16,
    fallback_span: u16,
) -> Result<(TcpListener, u16), (u16, io::Error)> {
    let candidates = build_port_candidates(preferred_port, fallback_span);
    let mut last_error: Option<io::Error> = None;
    for (index, candidate) in candidates.into_iter().enumerate() {
        let bind_addr = SocketAddr::from(([127, 0, 0, 1], candidate));
        match TcpListener::bind(bind_addr).await {
            Ok(listener) => {
                let bound_port = listener
                    .local_addr()
                    .map_err(|err| (candidate, err))?
                    .port();
                if index > 0 {
                    tracing::warn!(
                        preferred_port,
                        bound_port,
                        "preferred local port unavailable; using fallback port"
                    );
                }
                return Ok((listener, bound_port));
            }
            Err(err) => {
                if preferred_port == 0 || !is_port_in_use(&err) {
                    return Err((candidate, err));
                }
                last_error = Some(err);
            }
        }
    }
    Err((
        preferred_port,
        last_error.unwrap_or_else(|| io::Error::new(io::ErrorKind::AddrInUse, "port unavailable")),
    ))
}

fn resolve_initial_ui_prefs(prefs_path: &Path) -> (ResolvedLanguage, String) {
    let Ok(raw) = std::fs::read_to_string(prefs_path) else {
        return (ResolvedLanguage::ZhCn, DEFAULT_BACKGROUND_COLOR.to_string());
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return (ResolvedLanguage::ZhCn, DEFAULT_BACKGROUND_COLOR.to_string());
    };
    let language = val
        .get("language")
        .and_then(|v| v.as_str())
        .and_then(ResolvedLanguage::parse)
        .unwrap_or(ResolvedLanguage::ZhCn);
    let bg = if val
        .get("theme")
        .and_then(|v| v.as_str())
        .is_some_and(|t| t.eq_ignore_ascii_case("dark"))
    {
        DARK_BACKGROUND_COLOR.to_string()
    } else {
        DEFAULT_BACKGROUND_COLOR.to_string()
    };
    (language, bg)
}

fn resolve_language_from_prefs(prefs_path: &Path) -> ResolvedLanguage {
    resolve_initial_ui_prefs(prefs_path).0
}

fn resolve_background_color_from_prefs(prefs_path: &Path) -> String {
    resolve_initial_ui_prefs(prefs_path).1
}

async fn init_database_pool(
    db_url_raw: &str,
    path_root: &Path,
    pg_schema: &str,
    busy_timeout_ms: u64,
) -> Result<(DbPool, Option<PathBuf>), String> {
    let parsed = normalize_database_url(db_url_raw, path_root).map_err(|e| e.to_string())?;
    match &parsed {
        ParsedDatabaseUrl::Sqlite { file_path, .. } => {
            let sqlite_pool = open_sqlite_pool(file_path.as_deref(), busy_timeout_ms, 8)
                .await
                .map_err(|e| format!("failed to open SQLite pool: {e}"))?;
            migrate_sqlite(&sqlite_pool)
                .await
                .map_err(|e| format!("failed to migrate SQLite database: {e}"))?;
            Ok((DbPool::Sqlite(sqlite_pool), file_path.clone()))
        }
        ParsedDatabaseUrl::Postgres { url, .. } => {
            let mut cfg = PostgresPoolConfig::new(url);
            cfg.schema = pg_schema.to_string();
            let pg_pool = open_postgres_pool_with_config(&cfg).await.map_err(|e| {
                format!(
                    "failed to open PostgreSQL pool: {}",
                    parsed.redact(&e.to_string())
                )
            })?;
            migrate_postgres(&pg_pool, pg_schema).await.map_err(|e| {
                format!(
                    "failed to migrate PostgreSQL database: {}",
                    parsed.redact(&e.to_string())
                )
            })?;
            Ok((DbPool::Postgres(pg_pool), None))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_bridge_update_manager(
    user_root: &Path,
    parent_pid: Option<u32>,
    event_sink: Arc<dyn DesktopUiEventSink>,
    shutdown: Arc<ShutdownSignal>,
    notify_offline_on_shutdown: Arc<AtomicBool>,
    on_update_exit: Option<UpdateExitCallback>,
    runtime_handle: tokio::runtime::Handle,
    current_exe: Option<&Path>,
) -> Option<DesktopUpdateManager> {
    let transport = match ReqwestHttpTransport::new(runtime_handle) {
        Ok(t) => Arc::new(t),
        Err(err) => {
            tracing::warn!(error = %err, "failed to initialize desktop update HTTP transport");
            return None;
        }
    };
    let packaged = is_packaged_desktop_executable(current_exe, None);
    let manager = DesktopUpdateManager::with_options(
        user_root,
        VERSION,
        detect_desktop_target(None, None),
        detect_install_capability(packaged, current_exe, None),
        transport,
        None,
        None,
        parent_pid,
    );
    manager.attach_event_sink(Some(event_sink));
    manager.set_exit_trigger(Some(Arc::new(move || {
        let signal = Arc::clone(&shutdown);
        let notify_flag = Arc::clone(&notify_offline_on_shutdown);
        let update_exit_cb = on_update_exit.clone();
        let _ = std::thread::Builder::new()
            .name("conflua-update-exit".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                notify_flag.store(true, Ordering::SeqCst);
                if let Some(cb) = update_exit_cb {
                    cb();
                } else {
                    signal.request();
                }
            });
    })));
    Some(manager)
}

/// Start the Conflua business backend embedded in the current process on `runtime_handle`.
///
/// This function blocks until the local loopback HTTP listener is bound, database migrations
/// have completed, `runtime.json` is published, and all services are ready to serve requests.
pub fn start_embedded_desktop(
    options: DesktopRuntimeOptions,
    runtime_handle: tokio::runtime::Handle,
) -> Result<EmbeddedDesktopHandle, DesktopLaunchError> {
    // Idempotently install the ring CryptoProvider before any rustls/reqwest TLS usage.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let handle_clone = runtime_handle.clone();
    ports::run_async_blocking(&runtime_handle, async move {
        start_embedded_desktop_async(options, handle_clone).await
    })
}

async fn start_embedded_desktop_async(
    options: DesktopRuntimeOptions,
    runtime_handle: tokio::runtime::Handle,
) -> Result<EmbeddedDesktopHandle, DesktopLaunchError> {
    let allow_process_env = !options.ignore_process_env;
    let user_root = match options.user_root_override {
        Some(path) => path,
        None => default_user_data_root().ok_or_else(|| DesktopLaunchError::Failed {
            code: "startup_failed".into(),
            message: "Unable to determine user data root (~/.conflua)".into(),
            log_path: None,
        })?,
    };
    let paths = AppPaths::from_user_root(user_root);
    let _ = std::fs::create_dir_all(&paths.user_root);
    let _ = std::fs::create_dir_all(&paths.data_dir);
    let _ = std::fs::create_dir_all(&paths.logs_dir);
    let log_path = paths.logs_dir.join("conflua.log");
    let log_path_str = log_path.display().to_string();

    if options.init_logging {
        init_desktop_runtime_logging(&log_path);
    }

    tracing::info!(
        updater_mode = options.updater_mode.as_str(),
        version = VERSION,
        log_path = %log_path_str,
        "starting embedded desktop runtime"
    );

    let mut lock = DesktopInstanceLock::new(&paths.user_root);
    if let Err(err) = lock.acquire() {
        let code = match err {
            RuntimeError::AlreadyRunning { .. } => "already_running",
            RuntimeError::Io(_) => "startup_failed",
        };
        tracing::warn!(code, error = %err, "desktop instance lock failed");
        return Err(DesktopLaunchError::Failed {
            code: code.into(),
            message: err.to_string(),
            log_path: Some(log_path_str),
        });
    }

    let profile = if allow_process_env {
        std::env::var("CONFLUA_PROFILE")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    let (dotenv_path, path_root) = if let Some(ref p) = profile {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        (cwd.join(format!(".env.{p}")), cwd)
    } else {
        (paths.user_root.join(".env"), paths.user_root.clone())
    };
    let dotenv = load_dotenv(&dotenv_path);

    let port = resolve_port(options.cli_port, &dotenv, allow_process_env).map_err(|msg| {
        DesktopLaunchError::Failed {
            code: "startup_failed".into(),
            message: msg,
            log_path: Some(log_path_str.clone()),
        }
    })?;
    let port_fallback_span =
        resolve_port_fallback_span(&dotenv, allow_process_env).map_err(|msg| {
            DesktopLaunchError::Failed {
                code: "startup_failed".into(),
                message: msg,
                log_path: Some(log_path_str.clone()),
            }
        })?;

    let tsid_node: u16 = env_or_dotenv("CONFLUA_DATABASE__TSID_NODE", &dotenv, allow_process_env)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if let Err(err) = configure_tsid_node(tsid_node) {
        return Err(DesktopLaunchError::Failed {
            code: "startup_failed".into(),
            message: err.to_string(),
            log_path: Some(log_path_str),
        });
    }

    let db_url_raw = env_or_dotenv("CONFLUA_DATABASE__URL", &dotenv, allow_process_env)
        .unwrap_or_else(|| DEFAULT_DATABASE_URL.to_string());
    let pg_schema = env_or_dotenv(
        "CONFLUA_DATABASE__POSTGRESQL_SCHEMA",
        &dotenv,
        allow_process_env,
    )
    .unwrap_or_else(|| "public".to_string());
    let busy_timeout_ms: u64 = env_or_dotenv(
        "CONFLUA_DATABASE__SQLITE_BUSY_TIMEOUT_MS",
        &dotenv,
        allow_process_env,
    )
    .and_then(|s| s.parse().ok())
    .unwrap_or(DEFAULT_SQLITE_BUSY_TIMEOUT_MS);

    let current_exe = options.current_exe.or_else(|| std::env::current_exe().ok());
    let static_dir = resolve_static_dir_with_exe(
        &dotenv,
        &path_root,
        current_exe.as_deref(),
        allow_process_env,
    );
    let tray_icon_path = resolve_bundled_tray_icon_path(current_exe.as_deref());

    let (pool, sqlite_db_path) =
        match init_database_pool(&db_url_raw, &path_root, &pg_schema, busy_timeout_ms).await {
            Ok(p) => p,
            Err(msg) => {
                tracing::error!(error = %msg, "embedded desktop database initialization failed");
                return Err(DesktopLaunchError::Failed {
                    code: "startup_failed".into(),
                    message: msg,
                    log_path: Some(log_path_str),
                });
            }
        };

    let (listener, bound_port) = match bind_local_listener(port, port_fallback_span).await {
        Ok(bound) => bound,
        Err((failed_port, err)) => {
            tracing::error!(
                port = failed_port,
                error = %err,
                "embedded desktop failed to bind local port"
            );
            pool.close().await;
            return Err(DesktopLaunchError::Failed {
                code: "port_bind_failed".into(),
                message: format!("Could not start local service on port {failed_port}: {err}"),
                log_path: Some(log_path_str),
            });
        }
    };

    let url = format!("http://127.0.0.1:{bound_port}");
    let started_at = SystemTime::now();
    let run_id = new_tsid();
    let shutdown = Arc::new(ShutdownSignal::new());
    let notify_offline_on_shutdown = Arc::new(AtomicBool::new(false));
    let event_bus = DesktopEventBus::default();
    let window_state_store = Arc::new(DesktopWindowStateStore::new(&paths.user_root));
    let initial_window_state = window_state_store.load();

    let prefs_path = paths.user_root.join("preferences.json");
    let language_provider = {
        let p = prefs_path.clone();
        Arc::new(move || resolve_language_from_prefs(&p))
    };
    let background_color_provider = {
        let p = prefs_path.clone();
        Arc::new(move || resolve_background_color_from_prefs(&p))
    };
    let (initial_language, background_color) = resolve_initial_ui_prefs(&prefs_path);

    let shutdown_cb = Arc::clone(&shutdown);
    let notify_flag_cb = Arc::clone(&notify_offline_on_shutdown);
    let event_bus_activate = event_bus.clone();
    let ui_event_sink: Arc<dyn DesktopUiEventSink> = Arc::new(ForwardingUiEventSink {
        event_bus: event_bus.clone(),
        callback: options.on_ui_event.clone(),
    });
    let ui_event_sink_remote = Arc::clone(&ui_event_sink);
    let on_activate_cb = options.on_activate.clone();

    let remote_auto_enable =
        env_or_dotenv("CONFLUA_REMOTE_ACCESS__ENABLED", &dotenv, allow_process_env)
            .map(|s| matches!(s.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false);
    let plugin_sync_enabled =
        env_or_dotenv("CONFLUA_PLUGIN_SYNC__ENABLED", &dotenv, allow_process_env)
            .map(|s| {
                !matches!(
                    s.to_ascii_lowercase().as_str(),
                    "0" | "false" | "no" | "off"
                )
            })
            .unwrap_or(true);
    let plugin_sync_host_timeout = env_or_dotenv(
        "CONFLUA_PLUGIN_SYNC__HOST_TIMEOUT_SECONDS",
        &dotenv,
        allow_process_env,
    )
    .and_then(|s| s.parse::<f64>().ok())
    .filter(|v| v.is_finite() && *v > 0.0)
    .map(Duration::from_secs_f64)
    .unwrap_or(Duration::from_secs(45));
    let plugin_sync_command_timeout = env_or_dotenv(
        "CONFLUA_PLUGIN_SYNC__COMMAND_TIMEOUT_SECONDS",
        &dotenv,
        allow_process_env,
    )
    .and_then(|s| s.parse::<f64>().ok())
    .filter(|v| v.is_finite() && *v > 0.0)
    .map(Duration::from_secs_f64)
    .unwrap_or(Duration::from_secs(8));

    let mut app_config = AppConfig::new(paths.user_root.clone(), static_dir);
    app_config.remote_access_visible = true;
    let images_root = env_or_dotenv(
        "CONFLUA_IMAGES__LOCAL__DIRECTORY",
        &dotenv,
        allow_process_env,
    )
    .map(|images_dir| resolve_path(Path::new(&images_dir), &path_root));
    app_config.images_root = images_root.clone();

    let storage = Storage::new(pool.clone());
    if let Err(err) = storage.ensure_default_direct_room(&paths.chats_dir).await {
        tracing::error!(
            error = %err,
            chats_dir = %paths.chats_dir.display(),
            "embedded desktop failed to initialize default direct room"
        );
        pool.close().await;
        return Err(DesktopLaunchError::Failed {
            code: "startup_failed".into(),
            message: format!("failed to initialize default direct room: {err}"),
            log_path: Some(log_path_str),
        });
    }
    let (
        app_state,
        desktop_service,
        runtime_bg_handle,
        remote_handle,
        update_manager,
        rt_adapter_shutdown,
    ) = match AppState::new(app_config, storage.clone()) {
        Ok(s) => {
            let remote_handle = match prepare_remote_access(
                &paths.user_root,
                s.preferences.clone(),
                remote_auto_enable,
            )
            .await
            {
                Ok(h) => h,
                Err(err) => {
                    pool.close().await;
                    return Err(DesktopLaunchError::Failed {
                        code: "startup_failed".into(),
                        message: err.to_string(),
                        log_path: Some(log_path_str),
                    });
                }
            };
            remote_handle
                .manager()
                .set_on_state_changed(Some(Arc::new(move || {
                    ui_event_sink_remote
                        .publish(REMOTE_ACCESS_UPDATED_EVENT_NAME, serde_json::json!({}));
                })));
            let (rt_adapter, rt_handle) = start_live_runtimes_with_schema_images_and_exe(
                &url,
                paths.user_root.clone(),
                storage.clone(),
                s.preferences.clone(),
                Some(pg_schema.clone()),
                images_root,
                sqlite_db_path,
                current_exe.as_deref(),
            );
            if options.enable_plugin_sync && plugin_sync_enabled {
                rt_handle.start_plugin_sync_with_timeouts(
                    plugin_sync_host_timeout,
                    plugin_sync_command_timeout,
                );
            }

            let workspace_resolver = Arc::new(StorageWorkspaceDirectoryResolver::new(
                storage.clone(),
                s.preferences.clone(),
                runtime_handle.clone(),
            ));
            let exit_sessions = Arc::new(LiveExitSessionPort::new(
                storage.clone(),
                rt_adapter.clone(),
                runtime_handle.clone(),
            ));
            let packaged = is_packaged_desktop_executable(current_exe.as_deref(), None);
            let update_manager = if options.updater_mode == UpdaterMode::Bridge {
                build_bridge_update_manager(
                    &paths.user_root,
                    Some(std::process::id()),
                    Arc::clone(&ui_event_sink),
                    Arc::clone(&shutdown),
                    Arc::clone(&notify_offline_on_shutdown),
                    options.on_update_exit.clone(),
                    runtime_handle.clone(),
                    current_exe.as_deref(),
                )
            } else {
                None
            };

            let notify_storage = storage.clone();
            let notify_rt = rt_adapter.clone();
            let notify_run_id = run_id.clone();
            let notify_shutdown = Arc::clone(&shutdown);
            let notify_handle = runtime_handle.clone();
            let notify_offline_cb: Arc<dyn Fn(ResolvedLanguage) + Send + Sync> =
                Arc::new(move |language| {
                    let st = notify_storage.clone();
                    let rt = notify_rt.clone();
                    let rid = notify_run_id.clone();
                    let sig = Arc::clone(&notify_shutdown);
                    ports::run_async_blocking(&notify_handle, async move {
                        let stop_check = move || sig.requested.get().is_some();
                        let _ = notify_desktop_offline(
                            &st,
                            rt.as_ref(),
                            started_at,
                            &rid,
                            language,
                            Some(&stop_check),
                        )
                        .await;
                    });
                });

            let mut desktop_builder = DesktopHostService::builder()
                .current_version(VERSION)
                .window_state_store(Arc::clone(&window_state_store))
                .event_bus(event_bus.clone())
                .workspace_resolver(workspace_resolver)
                .exit_sessions(exit_sessions)
                .language(language_provider)
                .background_color(background_color_provider)
                .notify_offline(notify_offline_cb)
                .tray_icon_path(tray_icon_path)
                .tray_available(options.tray_available.or(Some(true)))
                .updater_mode(options.updater_mode)
                .user_root(paths.user_root.clone())
                .current_install_dir(detect_current_install_dir(packaged, current_exe.as_deref()))
                .on_shutdown(Arc::new(move |notify_offline| {
                    if notify_offline {
                        notify_flag_cb.store(true, Ordering::SeqCst);
                    }
                    shutdown_cb.request();
                }))
                .on_activate(Arc::new(move || {
                    if let Some(ref cb) = on_activate_cb {
                        cb();
                    }
                    event_bus_activate.publish_event("conflua-activate", serde_json::json!({}));
                }));
            if let Some(ref mgr) = update_manager {
                desktop_builder = desktop_builder.update_manager(mgr.clone());
            }
            let desktop_service = Arc::new(desktop_builder.build());
            // Re-attach the forwarding UI event sink after `DesktopHostServiceBuilder::build()`,
            // which otherwise binds only `DesktopEventBus`.
            if let Some(ref mgr) = update_manager {
                mgr.attach_event_sink(Some(Arc::clone(&ui_event_sink)));
            }

            (
                s.with_remote_access(remote_handle.port())
                    .with_remote_manager(remote_handle.manager().clone())
                    .with_runtime_adapter(rt_adapter.clone()),
                desktop_service,
                rt_handle,
                remote_handle,
                update_manager,
                rt_adapter,
            )
        }
        Err(err) => {
            pool.close().await;
            return Err(DesktopLaunchError::Failed {
                code: "startup_failed".into(),
                message: err.to_string(),
                log_path: Some(log_path_str),
            });
        }
    };

    clear_desktop_exited_marker(&paths.user_root);
    let _ = write_runtime_endpoint(&paths.user_root, &url, Some(std::process::id()), None);

    let router = build_app(app_state);
    if let Err(err) = remote_handle
        .attach_and_start_with_local_url(router.clone(), Some(url.clone()))
        .await
    {
        tracing::warn!(error = %err, "failed to start remote access manager");
    }
    let app = router.into_make_service_with_connect_info::<SocketAddr>();

    // Defer stale update archive cleanup so cold-start first paint is never delayed.
    if let Some(ref mgr) = update_manager {
        let mgr_cleanup = mgr.clone();
        let _ = std::thread::Builder::new()
            .name("conflua-update-cleanup".into())
            .spawn(move || {
                mgr_cleanup.cleanup_stale_downloads();
            });
    }

    let lang_str = match initial_language {
        ResolvedLanguage::ZhCn => DEFAULT_LANGUAGE,
        ResolvedLanguage::En => "en",
    };
    let window_geometry = WindowGeometry {
        width: u32::try_from(initial_window_state.width).unwrap_or(WindowGeometry::default().width),
        height: u32::try_from(initial_window_state.height)
            .unwrap_or(WindowGeometry::default().height),
        x: initial_window_state.x.and_then(|v| i32::try_from(v).ok()),
        y: initial_window_state.y.and_then(|v| i32::try_from(v).ok()),
        maximized: initial_window_state.maximized,
        min_width: WindowGeometry::default().min_width,
        min_height: WindowGeometry::default().min_height,
    };

    tracing::info!(
        url = %url,
        backend = pool.backend().as_str(),
        updater_mode = options.updater_mode.as_str(),
        "embedded desktop runtime ready"
    );

    let launch_info = DesktopLaunchInfo {
        url,
        user_root: paths.user_root.clone(),
        webview_data_dir: paths.webview_data_dir.clone(),
        background_color,
        window: window_geometry,
        close_behavior: initial_window_state.close_behavior,
        language: initial_language,
        reveal_timeout_seconds: DEFAULT_WINDOW_REVEAL_TIMEOUT_SECONDS,
        messages: shell_messages(lang_str),
        service: desktop_service,
    };

    let (stopped_tx, stopped_rx) = watch::channel(false);
    let server_shutdown = Arc::clone(&shutdown);
    let drain_shutdown = Arc::clone(&shutdown);
    let server_notify_offline = Arc::clone(&notify_offline_on_shutdown);
    let cleanup_user_root = paths.user_root.clone();

    runtime_handle.spawn(async move {
        let event_bus_for_graceful = event_bus.clone();
        let mut serve_fut = std::pin::pin!(std::future::IntoFuture::into_future(
            axum::serve(listener, app).with_graceful_shutdown(async move {
                server_shutdown.wait().await;
                event_bus_for_graceful.close();
            }),
        ));

        let serve_result = tokio::select! {
            res = &mut serve_fut => Some(res),
            _ = drain_shutdown.wait() => {
                event_bus.close();
                match tokio::time::timeout(HTTP_SHUTDOWN_DRAIN_GRACE, &mut serve_fut).await {
                    Ok(res) => Some(res),
                    Err(_) => {
                        tracing::warn!(
                            "embedded desktop HTTP server drain timed out; continuing cleanup"
                        );
                        None
                    }
                }
            }
        };

        if let Some(Err(err)) = serve_result {
            tracing::error!(error = %err, "embedded desktop HTTP server error");
        }

        if server_notify_offline.load(Ordering::SeqCst) {
            let language = resolve_language_from_prefs(&prefs_path);
            let _ = notify_desktop_offline(
                &storage,
                rt_adapter_shutdown.as_ref(),
                started_at,
                &run_id,
                language,
                None,
            )
            .await;
        }

        if let Some(ref mgr) = update_manager {
            mgr.close();
        }
        event_bus.close();
        remote_handle.shutdown().await;
        runtime_bg_handle.shutdown().await;
        pool.close().await;
        clear_runtime_endpoint(&cleanup_user_root, Some(std::process::id()));
        let _ = write_desktop_exited_marker(&cleanup_user_root);
        lock.release();

        tracing::info!("embedded desktop runtime stopped");
        let _ = stopped_tx.send(true);
    });

    Ok(EmbeddedDesktopHandle {
        launch_info,
        shutdown,
        notify_offline_on_shutdown,
        runtime_handle,
        stopped_rx,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use conflua_desktop_host::{
        is_desktop_exited, is_desktop_lock_held, read_runtime_endpoint_info, APP_UPDATE_EVENT_NAME,
        RUNTIME_FILENAME,
    };
    use std::sync::Mutex;
    use tempfile::tempdir;

    #[test]
    fn resolve_port_and_fallback_span_validate_bounds_and_candidates() {
        let empty = HashMap::new();
        assert_eq!(resolve_port(Some(0), &empty, false).unwrap(), 0);
        assert_eq!(resolve_port(Some(9123), &empty, false).unwrap(), 9123);
        assert_eq!(
            resolve_port(None, &empty, false).unwrap(),
            DEFAULT_DESKTOP_PORT
        );

        let mut dotenv = HashMap::new();
        dotenv.insert("CONFLUA_SERVER__PORT".into(), "9200".into());
        assert_eq!(resolve_port(None, &dotenv, false).unwrap(), 9200);
        assert_eq!(resolve_port(Some(9300), &dotenv, false).unwrap(), 9300);

        dotenv.insert("CONFLUA_SERVER__PORT".into(), "not-a-port".into());
        assert!(resolve_port(None, &dotenv, false).is_err());

        assert_eq!(
            resolve_port_fallback_span(&empty, false).unwrap(),
            DEFAULT_PORT_FALLBACK_SPAN
        );
        let mut span_env = HashMap::new();
        span_env.insert("CONFLUA_DESKTOP__PORT_FALLBACK_SPAN".into(), "5".into());
        assert_eq!(resolve_port_fallback_span(&span_env, false).unwrap(), 5);
        span_env.insert("CONFLUA_DESKTOP__PORT_FALLBACK_SPAN".into(), "1001".into());
        assert!(resolve_port_fallback_span(&span_env, false).is_err());

        assert_eq!(build_port_candidates(0, 20), vec![0]);
        assert_eq!(build_port_candidates(9081, 2), vec![9081, 9082, 9083, 0]);
        assert_eq!(build_port_candidates(65534, 5), vec![65534, 65535, 0]);
    }

    #[tokio::test]
    async fn bind_local_listener_falls_back_when_preferred_port_occupied() {
        let occupied = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .unwrap();
        let busy_port = occupied.local_addr().unwrap().port();

        let (fallback_listener, fallback_port) = bind_local_listener(busy_port, 20).await.unwrap();
        assert_ne!(fallback_port, busy_port);
        assert!(fallback_port > 0);
        drop(fallback_listener);

        let (ephemeral_listener, ephemeral_port) = bind_local_listener(busy_port, 0).await.unwrap();
        assert_ne!(ephemeral_port, busy_port);
        assert!(ephemeral_port > 0);
        drop(ephemeral_listener);
        drop(occupied);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn embedded_desktop_lifecycle_health_lock_ui_events_and_graceful_cleanup() {
        let dir = tempdir().unwrap();
        let user_root = dir.path().join("conflua-home");
        let ui_events: Arc<Mutex<Vec<(String, serde_json::Value)>>> =
            Arc::new(Mutex::new(Vec::new()));
        let ui_events_cb = Arc::clone(&ui_events);

        let handle = start_embedded_desktop(
            DesktopRuntimeOptions {
                updater_mode: UpdaterMode::Bridge,
                cli_port: Some(0),
                current_exe: None,
                tray_available: Some(true),
                on_activate: None,
                on_update_exit: None,
                on_ui_event: Some(Arc::new(move |name, detail| {
                    ui_events_cb
                        .lock()
                        .unwrap()
                        .push((name.to_string(), detail));
                })),
                user_root_override: Some(user_root.clone()),
                init_logging: false,
                ignore_process_env: true,
                enable_plugin_sync: false,
            },
            tokio::runtime::Handle::current(),
        )
        .expect("embedded desktop should start cleanly");

        let info = handle.launch_info();
        assert!(info.url.starts_with("http://127.0.0.1:"));
        assert!(info.app_url().ends_with("/static/"));

        // Single-instance lock and runtime.json must be active with current PID and no activation token.
        assert!(is_desktop_lock_held(&user_root));
        let endpoint = read_runtime_endpoint_info(&user_root).expect("runtime.json must exist");
        assert_eq!(endpoint.pid, std::process::id());
        assert_eq!(endpoint.url, info.url);
        assert!(endpoint.activation_token.is_none());

        // Live HTTP health & /local/remote-access/state work.
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let health = client
            .get(format!("{}/healthz", info.url))
            .send()
            .await
            .expect("GET /healthz");
        assert_eq!(health.status().as_u16(), 200);

        let remote_resp = client
            .get(format!("{}/local/remote-access/state", info.url))
            .send()
            .await
            .expect("GET /local/remote-access/state");
        assert_eq!(remote_resp.status().as_u16(), 200);

        // Mutating LAN config triggers on_ui_event("conflua-remote-access-updated").
        let lan_resp = client
            .put(format!("{}/local/remote-access/lan/config", info.url))
            .json(&serde_json::json!({ "enabled": false, "port": 19081 }))
            .send()
            .await
            .expect("PUT /local/remote-access/lan/config");
        assert_eq!(lan_resp.status().as_u16(), 200);
        assert!(
            ui_events
                .lock()
                .unwrap()
                .iter()
                .any(|(name, _)| name == REMOTE_ACCESS_UPDATED_EVENT_NAME),
            "expected on_ui_event to receive {REMOTE_ACCESS_UPDATED_EVENT_NAME}"
        );

        // In-process service calls work directly with zero HTTP.
        assert_eq!(handle.service().get_shell_info().close_behavior, "ask");
        assert_eq!(handle.service().get_active_exit_sessions().count, 0);
        assert!(!handle.service().render_tray_icon(false).unwrap().is_empty());
        assert!(!handle.service().render_tray_icon(true).unwrap().is_empty());

        // Second start on the same user_root fails with code="already_running".
        let duplicate = start_embedded_desktop(
            DesktopRuntimeOptions {
                updater_mode: UpdaterMode::Bridge,
                cli_port: Some(0),
                current_exe: None,
                tray_available: Some(true),
                on_activate: None,
                on_update_exit: None,
                on_ui_event: None,
                user_root_override: Some(user_root.clone()),
                init_logging: false,
                ignore_process_env: true,
                enable_plugin_sync: false,
            },
            tokio::runtime::Handle::current(),
        );
        match duplicate {
            Err(DesktopLaunchError::Failed { code, .. }) => assert_eq!(code, "already_running"),
            other => panic!(
                "expected Failed(already_running), got {}",
                other.err().map(|e| e.to_string()).unwrap_or_default()
            ),
        }

        // Graceful shutdown cleans runtime.json, writes desktop-exited, and releases desktop.lock.
        assert!(handle.shutdown_blocking(false, Duration::from_secs(5)));
        // Idempotent second call returns immediately.
        assert!(handle.shutdown_blocking(false, Duration::from_secs(1)));

        assert!(!user_root.join(RUNTIME_FILENAME).exists());
        assert!(!is_desktop_lock_held(&user_root));
        assert!(is_desktop_exited(&user_root));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn embedded_desktop_ports_and_bridge_updater_wire_cleanly() {
        use conflua_desktop_host::{ExitSessionPort, WorkspaceDirectoryResolver};
        use conflua_domain::models::{
            Channel, ChannelStatus, Member, MemberKind, Presence, Room, Session, WorkspaceKind,
        };
        use conflua_http::ports::NoopRuntimeAdapterPort;
        use conflua_storage::PreferencesStore;

        let dir = tempdir().unwrap();
        let db_path = dir.path().join("ports.db");
        let ws_root = dir.path().join("ws_main");
        std::fs::create_dir_all(&ws_root).unwrap();

        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "Room 1".into(),
                workspace_path: ws_root.to_string_lossy().to_string(),
                raw_workspace_path: ws_root.to_string_lossy().to_string(),
                description: String::new(),
                created_at: None,
                archived_at: None,
                repository_key: None,
                room_kind: conflua_domain::models::RoomKind::Project,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "默认".into(),
                description: String::new(),
                working_path: String::new(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: None,
                archived_at: None,
            })
            .await
            .unwrap();
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: "sess-1".into(),
                    name: "sess-1".into(),
                    provider: "codex".into(),
                    runtime: "codex".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: None,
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
                    id: "m1".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-1".into()),
                    group_id: None,
                    name: "Bot1".into(),
                    initials: "B1".into(),
                    presence: Presence::Available,
                    activity: "idle".into(),
                    activity_source: "codex".into(),
                    observed_at: None,
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        let handle = tokio::runtime::Handle::current();
        let prefs = Arc::new(PreferencesStore::new(dir.path().join("preferences.json")));
        let resolver =
            StorageWorkspaceDirectoryResolver::new(storage.clone(), prefs, handle.clone());
        assert_eq!(
            resolver
                .resolve_workspace_directory("r1", Some("c1"))
                .unwrap(),
            ws_root
        );

        let exit_port = LiveExitSessionPort::new(
            storage.clone(),
            Arc::new(NoopRuntimeAdapterPort),
            handle.clone(),
        );
        assert_eq!(exit_port.active_session_ids(), vec!["sess-1".to_string()]);

        // Offline managed sessions and external sessions must be excluded from active exit counts.
        for (sid, presence) in [
            ("sess-busy", Presence::Busy),
            ("sess-offline", Presence::Offline),
            ("sess-ext", Presence::Available),
        ] {
            storage
                .upsert_session(
                    "r1",
                    &Session {
                        id: sid.into(),
                        name: sid.into(),
                        provider: "codex".into(),
                        runtime: "codex".into(),
                        model: None,
                        reasoning_effort: None,
                        presence,
                        observed_at: None,
                        can_rename: true,
                    },
                )
                .await
                .unwrap();
        }
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "m_busy".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-busy".into()),
                    group_id: None,
                    name: "BotBusy".into(),
                    initials: "BB".into(),
                    presence: Presence::Busy,
                    activity: "running".into(),
                    activity_source: "codex".into(),
                    observed_at: None,
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "m_offline".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-offline".into()),
                    group_id: None,
                    name: "BotOffline".into(),
                    initials: "BO".into(),
                    presence: Presence::Offline,
                    activity: "idle".into(),
                    activity_source: "codex".into(),
                    observed_at: None,
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "m_ext".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-ext".into()),
                    group_id: None,
                    name: "BotExt".into(),
                    initials: "BE".into(),
                    presence: Presence::Available,
                    activity: "idle".into(),
                    activity_source: "codex".into(),
                    observed_at: None,
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::External,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(
            exit_port.active_session_ids(),
            vec!["sess-1".to_string(), "sess-busy".to_string()]
        );
        assert!(exit_port.close_active_sessions().unwrap().is_empty());
        assert!(exit_port.active_session_ids().is_empty());

        let event_bus = DesktopEventBus::default();
        let captured_events: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let captured_cb = Arc::clone(&captured_events);
        let sink: Arc<dyn DesktopUiEventSink> = Arc::new(ForwardingUiEventSink {
            event_bus,
            callback: Some(Arc::new(move |name, _| {
                captured_cb.lock().unwrap().push(name.to_string());
            })),
        });
        let shutdown = Arc::new(ShutdownSignal::new());
        let notify_flag = Arc::new(AtomicBool::new(false));
        let mgr = build_bridge_update_manager(
            dir.path(),
            Some(std::process::id()),
            Arc::clone(&sink),
            shutdown,
            notify_flag,
            None,
            handle,
            None,
        )
        .expect("bridge update manager should initialize");
        assert_eq!(mgr.get_state().current_version, VERSION);
        sink.publish(APP_UPDATE_EVENT_NAME, serde_json::json!({"status": "idle"}));
        assert_eq!(
            captured_events.lock().unwrap().as_slice(),
            &[APP_UPDATE_EVENT_NAME.to_string()]
        );
        mgr.close();

        storage.pool().close().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn embedded_desktop_forwards_custom_sqlite_dispatch_lock_and_images_root() {
        let dir = tempdir().unwrap();
        let user_root = dir.path().join("conflua-custom-home");
        std::fs::create_dir_all(&user_root).unwrap();
        std::fs::write(
            user_root.join(".env"),
            "CONFLUA_DATABASE__URL=sqlite+pysqlite:///./custom-db/dev.db\n\
             CONFLUA_IMAGES__LOCAL__DIRECTORY=./custom-images\n",
        )
        .unwrap();

        let handle = start_embedded_desktop(
            DesktopRuntimeOptions {
                updater_mode: UpdaterMode::Bridge,
                cli_port: Some(0),
                current_exe: None,
                tray_available: Some(true),
                on_activate: None,
                on_update_exit: None,
                on_ui_event: None,
                user_root_override: Some(user_root.clone()),
                init_logging: false,
                ignore_process_env: true,
                enable_plugin_sync: false,
            },
            tokio::runtime::Handle::current(),
        )
        .expect("embedded desktop with custom db and images root should start");

        // Wait briefly for the delivery runner to acquire the SQLite dispatch lock.
        let custom_db = user_root.join("custom-db").join("dev.db");
        let custom_lock = user_root.join("custom-db").join("dev.db.dispatch.lock");
        let default_lock = user_root.join("data").join("conflua.db.dispatch.lock");
        for _ in 0..30 {
            if custom_lock.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(custom_db.is_file(), "custom sqlite db must be created");
        assert!(
            custom_lock.exists(),
            "dispatch lock must align with custom sqlite db path ({})",
            custom_lock.display()
        );
        assert!(
            !default_lock.exists(),
            "dispatch lock must not fall back to default data/conflua.db.dispatch.lock"
        );

        assert!(handle.shutdown_blocking(false, Duration::from_secs(5)));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn embedded_desktop_startup_automatically_syncs_bundled_plugin_to_configured_host() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempdir().unwrap();
        let install_dir = dir.path().join("install");
        let resources = install_dir.join("_internal").join("resources");
        let plugin = resources.join("plugins").join("conflua");
        std::fs::create_dir_all(resources.join("web").join("dist")).unwrap();
        std::fs::write(
            resources.join("web").join("dist").join("index.html"),
            "<!doctype html><html><body>ok</body></html>",
        )
        .unwrap();

        let fake_desktop_exe = install_dir.join("conflua");
        let fake_cli_exe = install_dir.join("conflua-cli");
        std::fs::write(&fake_desktop_exe, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::write(&fake_cli_exe, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&fake_desktop_exe, std::fs::Permissions::from_mode(0o755))
            .unwrap();
        std::fs::set_permissions(&fake_cli_exe, std::fs::Permissions::from_mode(0o755)).unwrap();

        for rel in [
            ".antigravity-plugin/plugin.json",
            ".codex-plugin/plugin.json",
            ".claude-plugin/plugin.json",
        ] {
            let p = plugin.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(
                &p,
                serde_json::json!({"name": "conflua", "version": "0.280.1"}).to_string(),
            )
            .unwrap();
        }
        for rel in [".claude-plugin/mcp.json", ".codex-plugin/mcp.json"] {
            let p = plugin.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(
                &p,
                serde_json::json!({
                    "mcpServers": { "conflua": { "command": "conflua", "args": ["mcp"] } }
                })
                .to_string(),
            )
            .unwrap();
        }
        let skill_dir = plugin.join("skills").join("lead");
        std::fs::create_dir_all(&skill_dir).unwrap();
        std::fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: lead\ndescription: Lead\n---\n0.280.1 lead\n",
        )
        .unwrap();
        std::fs::create_dir_all(resources.join(".agents").join("plugins")).unwrap();
        std::fs::write(
            resources
                .join(".agents")
                .join("plugins")
                .join("marketplace.json"),
            serde_json::json!({
                "name": "conflua-local",
                "plugins": [{
                    "name": "conflua",
                    "source": { "source": "local", "path": "./plugins/conflua" }
                }]
            })
            .to_string(),
        )
        .unwrap();
        std::fs::create_dir_all(resources.join(".claude-plugin")).unwrap();
        std::fs::write(
            resources.join(".claude-plugin").join("marketplace.json"),
            serde_json::json!({
                "name": "conflua-local",
                "owner": { "name": "Conflua" },
                "plugins": [{ "name": "conflua", "source": "./plugins/conflua" }]
            })
            .to_string(),
        )
        .unwrap();

        let state_file = dir.path().join("agy-startup-state.json");
        let agy_dest = dir.path().join("agy-installed").join("conflua");
        std::fs::write(
            &state_file,
            serde_json::json!({ "version": "0.247.3", "enabled": true }).to_string(),
        )
        .unwrap();
        let fake_agy = dir.path().join("fake-agy");
        std::fs::write(
            &fake_agy,
            format!(
                r#"#!/usr/bin/env python3
import json, shutil, sys
from pathlib import Path
state_path = Path({state:?})
dest = Path({dest:?})
state = json.loads(state_path.read_text())
args = sys.argv[1:]
if args == ["plugin", "list", "--json"]:
    print(json.dumps([{{"name": "conflua", "version": state["version"], "enabled": state["enabled"], "path": str(dest)}}]))
elif args[:2] == ["plugin", "validate"]:
    assert Path(args[2]).is_dir()
elif args[:2] == ["plugin", "install"]:
    src = Path(args[2])
    if dest.exists():
        shutil.rmtree(dest)
    shutil.copytree(src, dest)
    state["version"] = json.loads((src / ".antigravity-plugin/plugin.json").read_text())["version"]
    state_path.write_text(json.dumps(state))
else:
    sys.exit(2)
"#,
                state = state_file,
                dest = agy_dest
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake_agy, std::fs::Permissions::from_mode(0o755)).unwrap();

        // Point all other 3 hosts to a local failing stub so host-failure isolation is exercised
        // without ever falling back to real host CLIs on the developer's machine.
        let failing_stub = dir.path().join("fake-failing-host");
        std::fs::write(&failing_stub, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&failing_stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        let user_root = dir.path().join("conflua-startup-sync");
        std::fs::create_dir_all(&user_root).unwrap();
        std::fs::write(
            user_root.join("preferences.json"),
            serde_json::json!({
                "agents": {
                    "antigravity": { "path": fake_agy },
                    "codex": { "path": failing_stub },
                    "claude": { "path": failing_stub },
                    "grok": { "path": failing_stub }
                }
            })
            .to_string(),
        )
        .unwrap();

        let handle = start_embedded_desktop(
            DesktopRuntimeOptions {
                updater_mode: UpdaterMode::Bridge,
                cli_port: Some(0),
                current_exe: Some(fake_desktop_exe),
                tray_available: Some(true),
                on_activate: None,
                on_update_exit: None,
                on_ui_event: None,
                user_root_override: Some(user_root.clone()),
                init_logging: false,
                ignore_process_env: true,
                enable_plugin_sync: true,
            },
            tokio::runtime::Handle::current(),
        )
        .expect("embedded desktop with startup plugin sync should start");

        // Wait for the background plugin sync thread to upgrade agy from 0.247.3 -> 0.280.1.
        let mut upgraded = false;
        for _ in 0..80 {
            if let Ok(raw) = std::fs::read_to_string(&state_file) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                    if val["version"] == "0.280.1" {
                        upgraded = true;
                        break;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(
            upgraded,
            "desktop startup must automatically upgrade bundled plugin from 0.247.3 to 0.280.1"
        );
        let installed_mcp: serde_json::Value = serde_json::from_slice(
            &std::fs::read(agy_dest.join(".claude-plugin").join("mcp.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            installed_mcp["mcpServers"]["conflua"]["command"],
            fake_cli_exe.to_string_lossy().as_ref()
        );
        assert!(
            user_root.join("plugin-stage").is_dir(),
            "plugin-stage must be populated under user_root"
        );

        assert!(handle.shutdown_blocking(false, Duration::from_secs(5)));
    }
}
