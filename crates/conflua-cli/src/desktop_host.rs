use std::collections::{BTreeSet, HashMap};
use std::io::{self, BufRead, Write};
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
    clear_desktop_exited_marker, clear_runtime_endpoint, generate_desktop_token, is_process_alive,
    request_existing_instance_activation, write_desktop_exited_marker, write_runtime_endpoint,
    DesktopEventBus, DesktopExitSessionFailure, DesktopHostService, DesktopInstanceLock,
    DesktopWindowStateStore, ExitSessionPort, ExternalEditorPreference, ResolvedLanguage,
    RuntimeError, UpdaterMode, WorkspaceActionResult, WorkspaceDirectoryResolver,
    REMOTE_ACCESS_UPDATED_EVENT_NAME,
};
use conflua_domain::config::{default_user_data_root, AppPaths};
use conflua_domain::domain_error::DomainErrorKind;
use conflua_domain::models::MemberKind;
use conflua_domain::sidecar::{
    shell_messages, ErrorPayload, ReadyPayload, SidecarEvent, WindowGeometry,
    DEFAULT_BACKGROUND_COLOR, DEFAULT_LANGUAGE, DEFAULT_WINDOW_REVEAL_TIMEOUT_SECONDS,
};
use conflua_domain::tsid::{configure_tsid_node, new_tsid};
use conflua_domain::VERSION;
use conflua_http::desktop_routes::{
    notify_desktop_offline, resolve_git_worktree_path_with_channels,
};
use conflua_http::ports::RuntimeAdapterPort;
use conflua_http::runtime_adapter::start_live_runtimes_with_schema;
use conflua_http::{build_app, prepare_remote_access, AppConfig, AppState};
use conflua_storage::{
    migrate_postgres, migrate_sqlite, normalize_database_url, open_postgres_pool_with_config,
    open_sqlite_pool, DbPool, ParsedDatabaseUrl, PostgresPoolConfig, PreferencesStore, Storage,
    DEFAULT_SQLITE_BUSY_TIMEOUT_MS,
};
use tokio::net::TcpListener;
use tokio::sync::Notify;

const EXIT_OK: i32 = 0;
const EXIT_ERROR: i32 = 1;
const EXIT_INVALID_ARGS: i32 = 2;
const EXIT_ALREADY_RUNNING: i32 = 3;
const DARK_BACKGROUND_COLOR: &str = "#101216";
const WATCHDOG_INTERVAL_MS: u64 = 1000;
const DEFAULT_DATABASE_URL: &str = "sqlite+pysqlite:///./data/conflua.db";
const DEFAULT_DESKTOP_PORT: u16 = 9081;
const DEFAULT_PORT_FALLBACK_SPAN: u16 = 20;
const MAX_PORT_FALLBACK_SPAN: u16 = 1000;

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

fn run_async_blocking<F, T>(handle: &tokio::runtime::Handle, fut: F) -> T
where
    F: std::future::Future<Output = T> + Send,
    T: Send,
{
    match tokio::runtime::Handle::try_current() {
        Ok(curr) if curr.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(|| handle.block_on(fut))
        }
        Ok(_) => {
            let h = handle.clone();
            std::thread::scope(|scope| {
                scope
                    .spawn(move || h.block_on(fut))
                    .join()
                    .expect("desktop host blocking bridge thread panicked")
            })
        }
        Err(_) => handle.block_on(fut),
    }
}

struct StorageWorkspaceDirectoryResolver {
    storage: Storage,
    preferences: Arc<PreferencesStore>,
    handle: tokio::runtime::Handle,
}

impl StorageWorkspaceDirectoryResolver {
    fn new(
        storage: Storage,
        preferences: Arc<PreferencesStore>,
        handle: tokio::runtime::Handle,
    ) -> Self {
        Self {
            storage,
            preferences,
            handle,
        }
    }
}

impl WorkspaceDirectoryResolver for StorageWorkspaceDirectoryResolver {
    fn resolve_workspace_directory(
        &self,
        room_id: &str,
        channel_id: Option<&str>,
    ) -> Result<PathBuf, WorkspaceActionResult> {
        let storage = self.storage.clone();
        let room_id = room_id.to_string();
        let channel_id = channel_id.map(ToOwned::to_owned);
        run_async_blocking(&self.handle, async move {
            let room = storage.get_room(&room_id).await.map_err(|err| {
                if err.kind == DomainErrorKind::NotFound {
                    WorkspaceActionResult::err("not_found", "room_not_found")
                } else {
                    WorkspaceActionResult::err("error", "database_unavailable")
                }
            })?;
            if let Some(cid) = channel_id {
                let ch = storage
                    .find_channel(&cid)
                    .await
                    .map_err(|_| WorkspaceActionResult::err("error", "database_unavailable"))?;
                let Some(ch) = ch.filter(|c| c.room_id == room.id) else {
                    return Err(WorkspaceActionResult::err("not_found", "channel_not_found"));
                };
                if !ch.working_path.trim().is_empty() {
                    return Ok(PathBuf::from(ch.working_path));
                }
            }
            Ok(PathBuf::from(room.workspace_path))
        })
    }

    fn resolve_git_worktree_directory(
        &self,
        room_id: &str,
        worktree_root_id: &str,
    ) -> Result<PathBuf, WorkspaceActionResult> {
        let storage = self.storage.clone();
        let room_id = room_id.to_string();
        let worktree_root_id = worktree_root_id.to_string();
        run_async_blocking(&self.handle, async move {
            let room = storage.get_room(&room_id).await.map_err(|err| {
                if err.kind == DomainErrorKind::NotFound {
                    WorkspaceActionResult::err("not_found", "room_not_found")
                } else {
                    WorkspaceActionResult::err("error", "database_unavailable")
                }
            })?;
            let channels = storage
                .list_channels(&room.id, Some("active"))
                .await
                .unwrap_or_default();
            resolve_git_worktree_path_with_channels(
                &room.workspace_path,
                &channels,
                &worktree_root_id,
            )
            .ok_or_else(|| WorkspaceActionResult::err("not_found", "workspace_root_not_found"))
        })
    }

    fn editor_preferences(&self) -> (ExternalEditorPreference, String) {
        let prefs = self.preferences.load().unwrap_or_default();
        let pref = match prefs.external_editor.as_deref() {
            Some("vscode") => ExternalEditorPreference::Vscode,
            Some("cursor") => ExternalEditorPreference::Cursor,
            Some("windsurf") => ExternalEditorPreference::Windsurf,
            Some("custom") => ExternalEditorPreference::Custom,
            _ => ExternalEditorPreference::Auto,
        };
        let custom_cmd = prefs.external_editor_command.unwrap_or_default();
        (pref, custom_cmd)
    }
}

struct LiveExitSessionPort {
    storage: Storage,
    runtime_adapter: Arc<dyn RuntimeAdapterPort>,
    handle: tokio::runtime::Handle,
}

impl LiveExitSessionPort {
    fn new(
        storage: Storage,
        runtime_adapter: Arc<dyn RuntimeAdapterPort>,
        handle: tokio::runtime::Handle,
    ) -> Self {
        Self {
            storage,
            runtime_adapter,
            handle,
        }
    }
}

impl ExitSessionPort for LiveExitSessionPort {
    fn active_session_ids(&self) -> Vec<String> {
        let storage = self.storage.clone();
        let runtime_adapter = Arc::clone(&self.runtime_adapter);
        run_async_blocking(&self.handle, async move {
            let mut active = BTreeSet::new();
            if let Ok(rooms) = storage.list_rooms().await {
                for room in rooms {
                    let Ok(channels) = storage.list_channels(&room.id, Some("active")).await else {
                        continue;
                    };
                    for ch in channels {
                        let Ok(members) = storage.list_members(&room.id, &ch.id, false).await
                        else {
                            continue;
                        };
                        for member in members {
                            if member.kind == MemberKind::Agent && member.deleted_at.is_none() {
                                if let Some(sid) = member.session_id {
                                    let trimmed = sid.trim();
                                    if !trimmed.is_empty() {
                                        active.insert(trimmed.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Ok(managed) = runtime_adapter.active_managed_session_ids().await {
                for sid in managed {
                    let trimmed = sid.trim();
                    if !trimmed.is_empty() {
                        active.insert(trimmed.to_string());
                    }
                }
            }
            active.into_iter().collect()
        })
    }

    fn close_active_sessions(&self) -> Result<Vec<DesktopExitSessionFailure>, String> {
        let session_ids = self.active_session_ids();
        if session_ids.is_empty() {
            return Ok(Vec::new());
        }
        let storage = self.storage.clone();
        let runtime_adapter = Arc::clone(&self.runtime_adapter);
        run_async_blocking(&self.handle, async move {
            // Close all active runtime sessions concurrently so multi-agent exits do not
            // serialize into the Tauri shell's 8-second shutdown deadline.
            let close_futures = session_ids.into_iter().map(|sid| {
                let storage = storage.clone();
                let runtime_adapter = Arc::clone(&runtime_adapter);
                async move {
                    let mut resolved_runtime = "unknown".to_string();
                    if let Ok(Some(runtime)) = storage.find_session_runtime(&sid).await {
                        let trimmed = runtime.trim();
                        if !trimmed.is_empty() {
                            runtime_adapter.remember_session_runtime(&sid, trimmed);
                            resolved_runtime = trimmed.to_string();
                        }
                    }
                    match runtime_adapter.close_session(&sid).await {
                        Ok(_) => Ok((sid, resolved_runtime)),
                        Err(err)
                            if err.code == "session_not_found"
                                || err.kind == DomainErrorKind::NotFound =>
                        {
                            Ok((sid, resolved_runtime))
                        }
                        Err(err) => {
                            let status = if matches!(
                                err.kind,
                                DomainErrorKind::Unavailable | DomainErrorKind::Internal
                            ) || err.code == "session_close_unknown"
                            {
                                "unknown"
                            } else {
                                "rejected"
                            };
                            Err(DesktopExitSessionFailure::new(sid, err.code, status))
                        }
                    }
                }
            });

            let mut failures = Vec::new();
            let mut closed: Vec<(String, String)> = Vec::new();
            for outcome in futures_util::future::join_all(close_futures).await {
                match outcome {
                    Ok(pair) => closed.push(pair),
                    Err(failure) => failures.push(failure),
                }
            }

            let offline_futures = closed.into_iter().map(|(sid, runtime)| {
                let storage = storage.clone();
                async move {
                    if let Err(err) = storage
                        .mark_session_and_members_offline_now(&sid, "会话已关闭", &runtime)
                        .await
                    {
                        tracing::warn!(
                            session_id = %sid,
                            error = %err,
                            "unable to persist desktop exit session as offline"
                        );
                        Some(DesktopExitSessionFailure::new(
                            sid,
                            "session_offline_update_failed",
                            "unknown",
                        ))
                    } else {
                        None
                    }
                }
            });
            failures.extend(
                futures_util::future::join_all(offline_futures)
                    .await
                    .into_iter()
                    .flatten(),
            );
            Ok(failures)
        })
    }
}

fn build_bridge_update_manager(
    user_root: &Path,
    parent_pid: Option<u32>,
    event_bus: &DesktopEventBus,
    shutdown: Arc<ShutdownSignal>,
    notify_offline_on_shutdown: Arc<AtomicBool>,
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
    manager.attach_event_sink(Some(Arc::new(event_bus.clone())));
    manager.set_exit_trigger(Some(Arc::new(move || {
        let signal = Arc::clone(&shutdown);
        let notify_flag = Arc::clone(&notify_offline_on_shutdown);
        let _ = std::thread::Builder::new()
            .name("conflua-update-exit".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                notify_flag.store(true, Ordering::SeqCst);
                signal.request();
            });
    })));
    Some(manager)
}

fn emit_event(event: &SidecarEvent) {
    if let Ok(line) = event.to_json_line() {
        let stdout = io::stdout();
        let mut handle = stdout.lock();
        let _ = handle.write_all(line.as_bytes());
        let _ = handle.flush();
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

fn env_or_dotenv(key: &str, dotenv: &HashMap<String, String>) -> Option<String> {
    std::env::var(key)
        .ok()
        .or_else(|| dotenv.get(key).cloned())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn resolve_static_dir_with_exe(
    dotenv: &HashMap<String, String>,
    path_root: &Path,
    exe_path: Option<&Path>,
) -> PathBuf {
    if let Some(explicit) = env_or_dotenv("CONFLUA_STATIC__DIRECTORY", dotenv) {
        return PathBuf::from(explicit);
    }
    if let Some(exe) = exe_path {
        if let Some(exe_dir) = exe.parent() {
            let packaged = exe_dir
                .join("_internal")
                .join("resources")
                .join("web")
                .join("dist");
            if packaged.join("index.html").is_file() {
                return packaged;
            }
        }
    }
    path_root.join("web").join("dist")
}

fn resolve_bundled_tray_icon_path(exe_path: Option<&Path>) -> Option<PathBuf> {
    let exe_dir = exe_path?.parent()?;
    let assets_dir = exe_dir.join("_internal").join("resources").join("assets");
    if !assets_dir.is_dir() {
        return None;
    }
    let candidates: &[&str] = if cfg!(target_os = "macos") {
        &["conflua-macos.png", "conflua.png"]
    } else if cfg!(target_os = "windows") {
        &["conflua.png", "conflua.ico"]
    } else {
        &["conflua.png", "conflua-macos.png"]
    };
    for name in candidates {
        let p = assets_dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn resolve_port(cli_port: Option<u16>, dotenv: &HashMap<String, String>) -> Result<u16, String> {
    if let Some(port) = cli_port {
        return Ok(port);
    }
    match env_or_dotenv("CONFLUA_SERVER__PORT", dotenv) {
        Some(raw) => raw
            .parse::<u16>()
            .map_err(|_| format!("Invalid CONFLUA_SERVER__PORT: {raw}")),
        None => Ok(DEFAULT_DESKTOP_PORT),
    }
}

fn resolve_port_fallback_span(dotenv: &HashMap<String, String>) -> Result<u16, String> {
    match env_or_dotenv("CONFLUA_DESKTOP__PORT_FALLBACK_SPAN", dotenv) {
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
        // Match Python desktop host handling of WSAEADDRINUSE (10048) and
        // WSAEACCES (10013, e.g. Windows/Hyper-V excluded port ranges).
        err.kind() == io::ErrorKind::AddrInUse || matches!(err.raw_os_error(), Some(10048 | 10013))
    }
    #[cfg(not(windows))]
    {
        err.kind() == io::ErrorKind::AddrInUse
    }
}

fn build_port_candidates(preferred_port: u16, fallback_span: u16) -> Vec<u16> {
    if preferred_port == 0 {
        return vec![0];
    }
    let max_port = preferred_port.saturating_add(fallback_span);
    let mut candidates: Vec<u16> = (preferred_port..=max_port).collect();
    candidates.push(0);
    candidates
}

async fn bind_local_listener(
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

fn spawn_stdin_watcher(shutdown: Arc<ShutdownSignal>) {
    std::thread::Builder::new()
        .name("conflua-stdin-watch".into())
        .spawn(move || {
            let stdin = io::stdin();
            let mut reader = stdin.lock();
            let mut buf = String::new();
            loop {
                buf.clear();
                match reader.read_line(&mut buf) {
                    Ok(0) | Err(_) => {
                        tracing::info!("sidecar stdin closed/EOF; shutting down");
                        shutdown.request();
                        return;
                    }
                    Ok(_) => {}
                }
            }
        })
        .ok();
}

fn spawn_parent_watchdog(parent_pid: u32, shutdown: Arc<ShutdownSignal>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(WATCHDOG_INTERVAL_MS));
        interval.tick().await;
        loop {
            interval.tick().await;
            if shutdown.requested.get().is_some() {
                return;
            }
            if !is_process_alive(parent_pid) {
                tracing::info!(parent_pid, "parent process exited; shutting down");
                shutdown.request();
                return;
            }
        }
    });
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
) -> Result<DbPool, String> {
    let parsed = normalize_database_url(db_url_raw, path_root).map_err(|e| e.to_string())?;
    match &parsed {
        ParsedDatabaseUrl::Sqlite { file_path, .. } => {
            let sqlite_pool = open_sqlite_pool(file_path.as_deref(), busy_timeout_ms, 8)
                .await
                .map_err(|e| format!("failed to open SQLite pool: {e}"))?;
            migrate_sqlite(&sqlite_pool)
                .await
                .map_err(|e| format!("failed to migrate SQLite database: {e}"))?;
            Ok(DbPool::Sqlite(sqlite_pool))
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
            Ok(DbPool::Postgres(pg_pool))
        }
    }
}

pub async fn run(
    shell: &str,
    parent_pid: Option<u32>,
    updater_mode: &str,
    cli_port: Option<u16>,
) -> i32 {
    if shell != "tauri" {
        eprintln!("Unsupported desktop host shell: {shell:?} (expected \"tauri\")");
        return EXIT_INVALID_ARGS;
    }
    let parsed_updater_mode = match updater_mode {
        "bridge" => UpdaterMode::Bridge,
        "tauri" => UpdaterMode::Tauri,
        _ => {
            eprintln!(
                "Unsupported desktop updater mode: {updater_mode:?} (expected \"bridge\" or \"tauri\")"
            );
            return EXIT_INVALID_ARGS;
        }
    };
    if parent_pid == Some(0) {
        eprintln!("Invalid parent PID: must be >= 1");
        return EXIT_INVALID_ARGS;
    }

    let user_root = match default_user_data_root() {
        Some(path) => path,
        None => {
            eprintln!("Unable to determine user data root (~/.conflua)");
            return EXIT_ERROR;
        }
    };
    let paths = AppPaths::from_user_root(user_root);
    let _ = std::fs::create_dir_all(&paths.user_root);
    let _ = std::fs::create_dir_all(&paths.data_dir);
    let _ = std::fs::create_dir_all(&paths.logs_dir);
    let log_path = paths.logs_dir.join("conflua.log");
    let log_path_str = log_path.display().to_string();
    crate::logging::init_desktop_host_logging(&log_path);
    tracing::info!(
        shell,
        ?parent_pid,
        updater_mode,
        version = VERSION,
        log_path = %log_path_str,
        "starting desktop host sidecar"
    );

    let mut lock = DesktopInstanceLock::new(&paths.user_root);
    if let Err(err) = lock.acquire() {
        if matches!(err, RuntimeError::AlreadyRunning { .. })
            && request_existing_instance_activation(&paths.user_root, Duration::from_secs(2)).await
        {
            tracing::info!("activated existing desktop host instance; exiting with code 3");
            return EXIT_ALREADY_RUNNING;
        }
        let code = match err {
            RuntimeError::AlreadyRunning { .. } => "already_running",
            RuntimeError::Io(_) => "startup_failed",
        };
        tracing::warn!(code, error = %err, "desktop host instance lock failed");
        emit_event(&SidecarEvent::Error(ErrorPayload {
            code: code.into(),
            message: err.to_string(),
            log_path: log_path_str,
        }));
        return EXIT_ERROR;
    }

    let profile = std::env::var("CONFLUA_PROFILE")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let (dotenv_path, path_root) = if let Some(ref p) = profile {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        (cwd.join(format!(".env.{p}")), cwd)
    } else {
        (paths.user_root.join(".env"), paths.user_root.clone())
    };
    let dotenv = load_dotenv(&dotenv_path);

    let port = match resolve_port(cli_port, &dotenv) {
        Ok(p) => p,
        Err(msg) => {
            emit_event(&SidecarEvent::Error(ErrorPayload {
                code: "startup_failed".into(),
                message: msg,
                log_path: log_path_str,
            }));
            return EXIT_INVALID_ARGS;
        }
    };
    let port_fallback_span = match resolve_port_fallback_span(&dotenv) {
        Ok(span) => span,
        Err(msg) => {
            emit_event(&SidecarEvent::Error(ErrorPayload {
                code: "startup_failed".into(),
                message: msg,
                log_path: log_path_str,
            }));
            return EXIT_INVALID_ARGS;
        }
    };

    let tsid_node: u16 = env_or_dotenv("CONFLUA_DATABASE__TSID_NODE", &dotenv)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if let Err(err) = configure_tsid_node(tsid_node) {
        emit_event(&SidecarEvent::Error(ErrorPayload {
            code: "startup_failed".into(),
            message: err.to_string(),
            log_path: log_path_str,
        }));
        return EXIT_INVALID_ARGS;
    }

    let db_url_raw = env_or_dotenv("CONFLUA_DATABASE__URL", &dotenv)
        .unwrap_or_else(|| DEFAULT_DATABASE_URL.to_string());
    let pg_schema = env_or_dotenv("CONFLUA_DATABASE__POSTGRESQL_SCHEMA", &dotenv)
        .unwrap_or_else(|| "public".to_string());
    let busy_timeout_ms: u64 = env_or_dotenv("CONFLUA_DATABASE__SQLITE_BUSY_TIMEOUT_MS", &dotenv)
        .and_then(|s| s.parse().ok())
        .unwrap_or(DEFAULT_SQLITE_BUSY_TIMEOUT_MS);
    let current_exe = std::env::current_exe().ok();
    let static_dir = resolve_static_dir_with_exe(&dotenv, &path_root, current_exe.as_deref());
    let tray_icon_path = resolve_bundled_tray_icon_path(current_exe.as_deref());

    let pool = match init_database_pool(&db_url_raw, &path_root, &pg_schema, busy_timeout_ms).await
    {
        Ok(p) => p,
        Err(msg) => {
            tracing::error!(error = %msg, "desktop host database initialization failed");
            emit_event(&SidecarEvent::Error(ErrorPayload {
                code: "startup_failed".into(),
                message: msg,
                log_path: log_path_str,
            }));
            return EXIT_ERROR;
        }
    };

    let desktop_token = match generate_desktop_token() {
        Ok(t) => t,
        Err(err) => {
            pool.close().await;
            emit_event(&SidecarEvent::Error(ErrorPayload {
                code: "startup_failed".into(),
                message: format!("failed to generate desktop token: {err}"),
                log_path: log_path_str,
            }));
            return EXIT_ERROR;
        }
    };
    let activation_token = match generate_desktop_token() {
        Ok(t) => t,
        Err(err) => {
            pool.close().await;
            emit_event(&SidecarEvent::Error(ErrorPayload {
                code: "startup_failed".into(),
                message: format!("failed to generate activation token: {err}"),
                log_path: log_path_str,
            }));
            return EXIT_ERROR;
        }
    };

    let (listener, bound_port) = match bind_local_listener(port, port_fallback_span).await {
        Ok(bound) => bound,
        Err((failed_port, err)) => {
            tracing::error!(
                port = failed_port,
                error = %err,
                "desktop host failed to bind local port"
            );
            pool.close().await;
            emit_event(&SidecarEvent::Error(ErrorPayload {
                code: "port_bind_failed".into(),
                message: format!("Could not start local service on port {failed_port}: {err}"),
                log_path: log_path_str,
            }));
            return EXIT_ERROR;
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
    let event_bus_remote = event_bus.clone();
    let runtime_handle_tokio = tokio::runtime::Handle::current();

    let remote_auto_enable = env_or_dotenv("CONFLUA_REMOTE_ACCESS__ENABLED", &dotenv)
        .map(|s| matches!(s.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false);

    let mut app_config = AppConfig::new(paths.user_root.clone(), static_dir);
    app_config.remote_access_visible = true;
    let storage = Storage::new(pool.clone());
    let (app_state, runtime_handle, remote_handle, update_manager, rt_adapter_shutdown) =
        match AppState::new(app_config, storage.clone()) {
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
                        emit_event(&SidecarEvent::Error(ErrorPayload {
                            code: "startup_failed".into(),
                            message: err.to_string(),
                            log_path: log_path_str,
                        }));
                        return EXIT_ERROR;
                    }
                };
                remote_handle
                    .manager()
                    .set_on_state_changed(Some(Arc::new(move || {
                        event_bus_remote
                            .publish_event(REMOTE_ACCESS_UPDATED_EVENT_NAME, serde_json::json!({}));
                    })));
                let (rt_adapter, rt_handle) = start_live_runtimes_with_schema(
                    &url,
                    paths.user_root.clone(),
                    storage.clone(),
                    s.preferences.clone(),
                    Some(pg_schema.clone()),
                );

                let workspace_resolver = Arc::new(StorageWorkspaceDirectoryResolver::new(
                    storage.clone(),
                    s.preferences.clone(),
                    runtime_handle_tokio.clone(),
                ));
                let exit_sessions = Arc::new(LiveExitSessionPort::new(
                    storage.clone(),
                    rt_adapter.clone(),
                    runtime_handle_tokio.clone(),
                ));
                let packaged = is_packaged_desktop_executable(current_exe.as_deref(), None);
                let update_manager = if parsed_updater_mode == UpdaterMode::Bridge {
                    build_bridge_update_manager(
                        &paths.user_root,
                        parent_pid,
                        &event_bus,
                        Arc::clone(&shutdown),
                        Arc::clone(&notify_offline_on_shutdown),
                        runtime_handle_tokio.clone(),
                        current_exe.as_deref(),
                    )
                } else {
                    None
                };

                let notify_storage = storage.clone();
                let notify_rt = rt_adapter.clone();
                let notify_run_id = run_id.clone();
                let notify_shutdown = Arc::clone(&shutdown);
                let notify_handle = runtime_handle_tokio.clone();
                let notify_offline_cb: Arc<dyn Fn(ResolvedLanguage) + Send + Sync> =
                    Arc::new(move |language| {
                        let st = notify_storage.clone();
                        let rt = notify_rt.clone();
                        let rid = notify_run_id.clone();
                        let sig = Arc::clone(&notify_shutdown);
                        run_async_blocking(&notify_handle, async move {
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
                    .tray_available(Some(true))
                    .updater_mode(parsed_updater_mode)
                    .user_root(paths.user_root.clone())
                    .current_install_dir(detect_current_install_dir(
                        packaged,
                        current_exe.as_deref(),
                    ))
                    .on_shutdown(Arc::new(move |notify_offline| {
                        if notify_offline {
                            notify_flag_cb.store(true, Ordering::SeqCst);
                        }
                        shutdown_cb.request();
                    }))
                    .on_activate(Arc::new(move || {
                        emit_event(&SidecarEvent::Activate);
                        event_bus_activate.publish_event("conflua-activate", serde_json::json!({}));
                    }));
                if let Some(ref mgr) = update_manager {
                    desktop_builder = desktop_builder.update_manager(mgr.clone());
                }
                let desktop_service = Arc::new(desktop_builder.build());

                (
                    s.with_desktop(desktop_service, desktop_token.clone())
                        .with_activation_token(activation_token.clone())
                        .with_remote_access(remote_handle.port())
                        .with_remote_manager(remote_handle.manager().clone())
                        .with_runtime_adapter(rt_adapter.clone()),
                    rt_handle,
                    remote_handle,
                    update_manager,
                    rt_adapter,
                )
            }
            Err(err) => {
                pool.close().await;
                emit_event(&SidecarEvent::Error(ErrorPayload {
                    code: "startup_failed".into(),
                    message: err.to_string(),
                    log_path: log_path_str,
                }));
                return EXIT_ERROR;
            }
        };

    clear_desktop_exited_marker(&paths.user_root);
    let _ = write_runtime_endpoint(
        &paths.user_root,
        &url,
        Some(std::process::id()),
        Some(&activation_token),
    );

    let router = build_app(app_state);
    if let Err(err) = remote_handle
        .attach_and_start_with_local_url(router.clone(), Some(url.clone()))
        .await
    {
        tracing::warn!(error = %err, "failed to start remote access manager");
    }
    let app = router.into_make_service_with_connect_info::<SocketAddr>();

    let lang_str = match initial_language {
        ResolvedLanguage::ZhCn => DEFAULT_LANGUAGE.to_string(),
        ResolvedLanguage::En => "en".to_string(),
    };
    let close_behavior = initial_window_state.close_behavior.as_str().to_string();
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
        updater_mode = parsed_updater_mode.as_str(),
        "desktop host sidecar ready"
    );

    emit_event(&SidecarEvent::Ready(Box::new(ReadyPayload {
        url,
        activation_token,
        desktop_token,
        user_root: paths.user_root.display().to_string(),
        webview_data_dir: paths.webview_data_dir.display().to_string(),
        background_color,
        window: window_geometry,
        close_behavior,
        language: lang_str.clone(),
        window_reveal_timeout_seconds: DEFAULT_WINDOW_REVEAL_TIMEOUT_SECONDS,
        messages: shell_messages(&lang_str),
    })));

    // Defer stale update archive cleanup until after Ready so cold-start first paint is not
    // blocked by disk traversal/deletes.
    if let Some(ref mgr) = update_manager {
        let mgr_cleanup = mgr.clone();
        let _ = std::thread::Builder::new()
            .name("conflua-update-cleanup".into())
            .spawn(move || {
                mgr_cleanup.cleanup_stale_downloads();
            });
    }

    spawn_stdin_watcher(Arc::clone(&shutdown));
    if let Some(pid) = parent_pid {
        spawn_parent_watchdog(pid, Arc::clone(&shutdown));
    }

    let ctrl_c_shutdown = Arc::clone(&shutdown);
    tokio::spawn(async move {
        let ctrl_c = async {
            let _ = tokio::signal::ctrl_c().await;
        };
        #[cfg(unix)]
        let terminate = async {
            if let Ok(mut sig) =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            {
                sig.recv().await;
            }
        };
        #[cfg(not(unix))]
        let terminate = std::future::pending::<()>();
        tokio::select! {
            _ = ctrl_c => {},
            _ = terminate => {},
        }
        ctrl_c_shutdown.request();
    });

    let serve_result = axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown.wait().await;
        })
        .await;

    if notify_offline_on_shutdown.load(Ordering::SeqCst) {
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
    runtime_handle.shutdown().await;
    pool.close().await;
    clear_runtime_endpoint(&paths.user_root, Some(std::process::id()));
    let _ = write_desktop_exited_marker(&paths.user_root);
    lock.release();

    tracing::info!("desktop host sidecar stopped");
    emit_event(&SidecarEvent::Stopped);

    if let Err(err) = serve_result {
        tracing::error!(error = %err, "desktop host HTTP server error");
        return EXIT_ERROR;
    }

    EXIT_OK
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn resolve_static_dir_and_tray_icon_prefer_packaged_resources() {
        let dir = tempdir().unwrap();
        let exe_path = dir.path().join("backend").join("conflua-cli");
        let packaged_web = dir
            .path()
            .join("backend")
            .join("_internal")
            .join("resources")
            .join("web")
            .join("dist");
        let packaged_assets = dir
            .path()
            .join("backend")
            .join("_internal")
            .join("resources")
            .join("assets");
        std::fs::create_dir_all(&packaged_web).unwrap();
        std::fs::create_dir_all(&packaged_assets).unwrap();
        std::fs::write(packaged_web.join("index.html"), "<html></html>").unwrap();
        std::fs::write(packaged_assets.join("conflua.png"), b"png").unwrap();
        std::fs::write(packaged_assets.join("conflua-macos.png"), b"mac").unwrap();

        let empty = HashMap::new();
        assert_eq!(
            resolve_static_dir_with_exe(&empty, dir.path(), Some(&exe_path)),
            packaged_web
        );

        let mut override_env = HashMap::new();
        override_env.insert("CONFLUA_STATIC__DIRECTORY".into(), "/custom/static".into());
        assert_eq!(
            resolve_static_dir_with_exe(&override_env, dir.path(), Some(&exe_path)),
            PathBuf::from("/custom/static")
        );

        let fallback = dir.path().join("fallback_root");
        assert_eq!(
            resolve_static_dir_with_exe(&empty, &fallback, Some(&dir.path().join("no-exe"))),
            fallback.join("web").join("dist")
        );

        let tray = resolve_bundled_tray_icon_path(Some(&exe_path)).expect("must find tray icon");
        assert!(tray.starts_with(&packaged_assets));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn desktop_ports_resolve_workspaces_list_and_close_active_sessions_and_init_updater() {
        use conflua_domain::models::{
            Channel, ChannelStatus, Member, Presence, Room, Session, WorkspaceKind,
        };
        use conflua_http::ports::NoopRuntimeAdapterPort;

        let dir = tempdir().unwrap();
        let db_path = dir.path().join("desktop_ports.db");
        let ws_root = dir.path().join("ws_main");
        let wt_dir = dir.path().join("ws_wt");
        std::fs::create_dir_all(&ws_root).unwrap();
        std::fs::create_dir_all(&wt_dir).unwrap();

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
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c_default".into(),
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
            .insert_channel(&Channel {
                id: "c_wt".into(),
                room_id: "r1".into(),
                name: "WT".into(),
                description: String::new(),
                working_path: wt_dir.to_string_lossy().to_string(),
                is_default: false,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Worktree,
                branch: Some("conflua/wt".into()),
                base_branch: Some("main".into()),
                base_commit: None,
                created_at: None,
                archived_at: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c_arch".into(),
                room_id: "r1".into(),
                name: "Archived".into(),
                description: String::new(),
                working_path: ws_root.to_string_lossy().to_string(),
                is_default: false,
                status: ChannelStatus::Archived,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: None,
                archived_at: None,
            })
            .await
            .unwrap();
        for sid in ["sess-active", "sess-archived"] {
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
                        presence: Presence::Available,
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
                "c_default",
                &Member {
                    id: "m1".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-active".into()),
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
        storage
            .insert_member(
                "r1",
                "c_wt",
                &Member {
                    id: "m2".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-active".into()),
                    group_id: None,
                    name: "Bot1WT".into(),
                    initials: "BW".into(),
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
        storage
            .insert_member(
                "r1",
                "c_arch",
                &Member {
                    id: "m3".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-archived".into()),
                    group_id: None,
                    name: "ArchivedBot".into(),
                    initials: "AB".into(),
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

        // Room fallback, empty channel working_path fallback, explicit worktree path, missing errors
        assert_eq!(
            resolver.resolve_workspace_directory("r1", None).unwrap(),
            ws_root
        );
        assert_eq!(
            resolver
                .resolve_workspace_directory("r1", Some("c_default"))
                .unwrap(),
            ws_root
        );
        assert_eq!(
            resolver
                .resolve_workspace_directory("r1", Some("c_wt"))
                .unwrap(),
            wt_dir
        );
        assert_eq!(
            resolver
                .resolve_workspace_directory("missing", None)
                .unwrap_err()
                .code
                .as_deref(),
            Some("room_not_found")
        );
        assert_eq!(
            resolver
                .resolve_workspace_directory("r1", Some("missing_ch"))
                .unwrap_err()
                .code
                .as_deref(),
            Some("channel_not_found")
        );

        // ExitSessionPort deduplicates active sessions and excludes archived channels,
        // and persists closed sessions + active bound members as offline in DB.
        let exit_port = LiveExitSessionPort::new(
            storage.clone(),
            Arc::new(NoopRuntimeAdapterPort),
            handle.clone(),
        );
        assert_eq!(
            exit_port.active_session_ids(),
            vec!["sess-active".to_string()]
        );
        assert!(exit_port.close_active_sessions().unwrap().is_empty());

        let sess_after = storage
            .find_session("r1", "sess-active")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(sess_after.presence, Presence::Offline);
        let m1_after = storage
            .find_member("r1", "c_default", "m1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(m1_after.presence, Presence::Offline);
        assert_eq!(m1_after.activity, "会话已关闭");
        let m2_after = storage
            .find_member("r1", "c_wt", "m2")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(m2_after.presence, Presence::Offline);
        assert_eq!(m2_after.activity, "会话已关闭");
        let m3_archived = storage
            .find_member("r1", "c_arch", "m3")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(m3_archived.presence, Presence::Available);

        // Bridge update manager initializes cleanly and exposes state
        let event_bus = DesktopEventBus::default();
        let shutdown = Arc::new(ShutdownSignal::new());
        let notify_flag = Arc::new(AtomicBool::new(false));
        let update_mgr = build_bridge_update_manager(
            dir.path(),
            None,
            &event_bus,
            shutdown,
            notify_flag,
            handle,
            None,
        )
        .expect("bridge update manager must initialize");
        let snap = update_mgr.get_state();
        assert_eq!(snap.current_version, VERSION);
        update_mgr.close();

        // P0-2: window state store takes user_root directly (never double-appends desktop-window.json)
        let ws_store = DesktopWindowStateStore::new(dir.path());
        assert_eq!(ws_store.path(), dir.path().join("desktop-window.json"));

        // P2-4: dark/light background color resolution from preferences.json
        let prefs_file = dir.path().join("preferences.json");
        assert_eq!(
            resolve_background_color_from_prefs(&prefs_file),
            DEFAULT_BACKGROUND_COLOR
        );
        std::fs::write(&prefs_file, r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(
            resolve_background_color_from_prefs(&prefs_file),
            DARK_BACKGROUND_COLOR
        );

        storage.pool().close().await;
    }

    #[test]
    fn resolve_port_and_fallback_span_match_python_defaults() {
        let empty = HashMap::new();
        assert_eq!(resolve_port(Some(0), &empty).unwrap(), 0);
        assert_eq!(resolve_port(Some(9123), &empty).unwrap(), 9123);
        if std::env::var_os("CONFLUA_SERVER__PORT").is_none() {
            assert_eq!(resolve_port(None, &empty).unwrap(), DEFAULT_DESKTOP_PORT);

            let mut dotenv = HashMap::new();
            dotenv.insert("CONFLUA_SERVER__PORT".into(), "9200".into());
            assert_eq!(resolve_port(None, &dotenv).unwrap(), 9200);
            assert_eq!(resolve_port(Some(9300), &dotenv).unwrap(), 9300);

            dotenv.insert("CONFLUA_SERVER__PORT".into(), "not-a-port".into());
            assert!(resolve_port(None, &dotenv).is_err());
        }

        if std::env::var_os("CONFLUA_DESKTOP__PORT_FALLBACK_SPAN").is_none() {
            assert_eq!(
                resolve_port_fallback_span(&empty).unwrap(),
                DEFAULT_PORT_FALLBACK_SPAN
            );
            let mut dotenv = HashMap::new();
            dotenv.insert("CONFLUA_DESKTOP__PORT_FALLBACK_SPAN".into(), "5".into());
            assert_eq!(resolve_port_fallback_span(&dotenv).unwrap(), 5);
            dotenv.insert("CONFLUA_DESKTOP__PORT_FALLBACK_SPAN".into(), "1001".into());
            assert!(resolve_port_fallback_span(&dotenv).is_err());
        }

        assert_eq!(build_port_candidates(0, 20), vec![0]);
        assert_eq!(build_port_candidates(9081, 2), vec![9081, 9082, 9083, 0]);
        assert_eq!(build_port_candidates(65534, 5), vec![65534, 65535, 0]);
        assert!(is_port_in_use(&io::Error::new(
            io::ErrorKind::AddrInUse,
            "busy"
        )));
        assert!(!is_port_in_use(&io::Error::new(
            io::ErrorKind::InvalidInput,
            "other"
        )));
    }

    #[tokio::test]
    async fn bind_local_listener_prefers_requested_port_and_falls_back_when_occupied() {
        // Ephemeral port 0 binds directly.
        let (ephemeral_listener, ephemeral_port) = bind_local_listener(0, 20).await.unwrap();
        assert!(ephemeral_port > 0);
        drop(ephemeral_listener);

        // Occupy a known port, then verify fallback binds within span (or ephemeral when span=0).
        let occupied = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .unwrap();
        let busy_port = occupied.local_addr().unwrap().port();

        let (fallback_listener, fallback_port) = bind_local_listener(busy_port, 20).await.unwrap();
        assert_ne!(fallback_port, busy_port);
        assert!(fallback_port > 0);
        drop(fallback_listener);

        let (ephemeral_fallback, ephemeral_fallback_port) =
            bind_local_listener(busy_port, 0).await.unwrap();
        assert_ne!(ephemeral_fallback_port, busy_port);
        assert!(ephemeral_fallback_port > 0);
        drop(ephemeral_fallback);
        drop(occupied);
    }
}
