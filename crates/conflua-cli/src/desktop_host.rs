use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use conflua_desktop_host::{
    clear_desktop_exited_marker, clear_runtime_endpoint, generate_desktop_token, is_process_alive,
    write_desktop_exited_marker, write_runtime_endpoint, DesktopEventBus, DesktopHostService,
    DesktopInstanceLock, DesktopWindowStateStore, ResolvedLanguage, RuntimeError, UpdaterMode,
    WINDOW_STATE_FILENAME,
};
use conflua_domain::config::{default_user_data_root, AppPaths};
use conflua_domain::sidecar::{
    shell_messages, ErrorPayload, ReadyPayload, SidecarEvent, WindowGeometry,
    DEFAULT_BACKGROUND_COLOR, DEFAULT_LANGUAGE, DEFAULT_WINDOW_REVEAL_TIMEOUT_SECONDS,
};
use conflua_domain::tsid::configure_tsid_node;
use conflua_domain::VERSION;
use conflua_http::runtime_adapter::start_live_runtimes_with_schema;
use conflua_http::{build_app, prepare_remote_access, AppConfig, AppState};
use conflua_storage::{
    migrate_postgres, migrate_sqlite, normalize_database_url, open_postgres_pool_with_config,
    open_sqlite_pool, DbPool, ParsedDatabaseUrl, PostgresPoolConfig, Storage,
    DEFAULT_SQLITE_BUSY_TIMEOUT_MS,
};
use tokio::net::TcpListener;
use tokio::sync::Notify;

const EXIT_OK: i32 = 0;
const EXIT_ERROR: i32 = 1;
const EXIT_INVALID_ARGS: i32 = 2;
const WATCHDOG_INTERVAL_MS: u64 = 1000;
const DEFAULT_DATABASE_URL: &str = "sqlite+pysqlite:///./data/conflua.db";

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
        None => Ok(0),
    }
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

fn resolve_language_from_prefs(prefs_path: &Path) -> ResolvedLanguage {
    let Ok(raw) = std::fs::read_to_string(prefs_path) else {
        return ResolvedLanguage::ZhCn;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return ResolvedLanguage::ZhCn;
    };
    val.get("language")
        .and_then(|v| v.as_str())
        .and_then(ResolvedLanguage::parse)
        .unwrap_or(ResolvedLanguage::ZhCn)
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

    let mut lock = DesktopInstanceLock::new(&paths.user_root);
    if let Err(err) = lock.acquire() {
        let code = match err {
            RuntimeError::AlreadyRunning { .. } => "already_running",
            RuntimeError::Io(_) => "startup_failed",
        };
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

    let bind_addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = match TcpListener::bind(bind_addr).await {
        Ok(l) => l,
        Err(err) => {
            pool.close().await;
            emit_event(&SidecarEvent::Error(ErrorPayload {
                code: "port_bind_failed".into(),
                message: format!("Could not start local service on port {port}: {err}"),
                log_path: log_path_str,
            }));
            return EXIT_ERROR;
        }
    };

    let local_addr = match listener.local_addr() {
        Ok(addr) => addr,
        Err(err) => {
            pool.close().await;
            emit_event(&SidecarEvent::Error(ErrorPayload {
                code: "port_bind_failed".into(),
                message: format!("Failed to read bound local address: {err}"),
                log_path: log_path_str,
            }));
            return EXIT_ERROR;
        }
    };

    let url = format!("http://127.0.0.1:{}", local_addr.port());
    let shutdown = Arc::new(ShutdownSignal::new());
    let event_bus = DesktopEventBus::default();
    let window_state_store = Arc::new(DesktopWindowStateStore::new(
        paths.user_root.join(WINDOW_STATE_FILENAME),
    ));
    let initial_window_state = window_state_store.load();

    let prefs_path = paths.user_root.join("preferences.json");
    let language_provider = {
        let p = prefs_path.clone();
        Arc::new(move || resolve_language_from_prefs(&p))
    };
    let initial_language = resolve_language_from_prefs(&prefs_path);
    let background_color = DEFAULT_BACKGROUND_COLOR.to_string();

    let shutdown_cb = Arc::clone(&shutdown);
    let event_bus_activate = event_bus.clone();
    let desktop_service = Arc::new(
        DesktopHostService::builder()
            .current_version(VERSION)
            .window_state_store(Arc::clone(&window_state_store))
            .event_bus(event_bus.clone())
            .language(language_provider)
            .background_color(Arc::new(|| DEFAULT_BACKGROUND_COLOR.to_string()))
            .tray_icon_path(tray_icon_path)
            .tray_available(Some(true))
            .updater_mode(parsed_updater_mode)
            .user_root(paths.user_root.clone())
            .on_shutdown(Arc::new(move |_notify_offline| {
                shutdown_cb.request();
            }))
            .on_activate(Arc::new(move || {
                emit_event(&SidecarEvent::Activate);
                event_bus_activate.publish_event("conflua-activate", serde_json::json!({}));
            }))
            .build(),
    );

    let remote_auto_enable = env_or_dotenv("CONFLUA_REMOTE_ACCESS__ENABLED", &dotenv)
        .map(|s| matches!(s.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false);

    let mut app_config = AppConfig::new(paths.user_root.clone(), static_dir);
    app_config.remote_access_visible = true;
    let storage = Storage::new(pool.clone());
    let (app_state, runtime_handle, remote_handle) =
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
                let (rt_adapter, rt_handle) = start_live_runtimes_with_schema(
                    &url,
                    paths.user_root.clone(),
                    storage,
                    s.preferences.clone(),
                    Some(pg_schema.clone()),
                );
                (
                    s.with_desktop(desktop_service, desktop_token.clone())
                        .with_remote_access(remote_handle.port())
                        .with_remote_manager(remote_handle.manager().clone())
                        .with_runtime_adapter(rt_adapter),
                    rt_handle,
                    remote_handle,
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

    event_bus.close();
    remote_handle.shutdown().await;
    runtime_handle.shutdown().await;
    pool.close().await;
    clear_runtime_endpoint(&paths.user_root, Some(std::process::id()));
    let _ = write_desktop_exited_marker(&paths.user_root);
    lock.release();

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
}
