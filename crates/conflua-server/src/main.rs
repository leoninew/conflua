use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use conflua_domain::config::{default_user_data_root, resolve_path, AppPaths};
use conflua_domain::tsid::configure_tsid_node;
use conflua_http::runtime_adapter::start_live_runtimes_with_schema_and_images_root;
use conflua_http::{build_app, prepare_remote_access, AppConfig, AppState};
use conflua_storage::{
    migrate_postgres, migrate_sqlite, normalize_database_url, open_postgres_pool_with_config,
    open_sqlite_pool, DbPool, ParsedDatabaseUrl, PostgresPoolConfig, Storage,
    DEFAULT_SQLITE_BUSY_TIMEOUT_MS,
};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

const DEFAULT_HOST: &str = "127.0.0.1";
const DEFAULT_PORT: u16 = 9081;
const DEFAULT_DATABASE_URL: &str = "sqlite+pysqlite:///./data/conflua.db";
const DEFAULT_IMAGES_BACKEND: &str = "local";

#[derive(Debug, Clone, PartialEq, Eq)]
struct ServerRuntimeConfig {
    path_root: PathBuf,
    host: String,
    port: u16,
    database_url: String,
    pg_schema: String,
    sqlite_busy_timeout_ms: u64,
    tsid_node: u16,
    auto_migrate: bool,
    data_root: PathBuf,
    images_backend: String,
    images_root: PathBuf,
    static_dir: PathBuf,
    ready_file: Option<PathBuf>,
    remote_auto_enable: bool,
    remote_access_visible: bool,
    plugin_sync_enabled: bool,
    plugin_sync_host_timeout: Duration,
    plugin_sync_command_timeout: Duration,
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

fn lookup_setting(
    key: &str,
    env_map: &HashMap<String, String>,
    dotenv: &HashMap<String, String>,
) -> Option<String> {
    env_map
        .get(key)
        .or_else(|| dotenv.get(key))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn parse_bool_setting(key: &str, raw: &str) -> Result<bool, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        other => Err(format!(
            "invalid boolean value for {key}: {other:?} (expected true/false/1/0/yes/no/on/off)"
        )),
    }
}

fn resolve_profile_paths(
    profile: Option<&str>,
    cwd: &Path,
    default_user_root: &Path,
) -> (PathBuf, PathBuf) {
    if let Some(p) = profile.map(str::trim).filter(|s| !s.is_empty()) {
        (cwd.join(format!(".env.{p}")), cwd.to_path_buf())
    } else {
        (
            default_user_root.join(".env"),
            default_user_root.to_path_buf(),
        )
    }
}

impl ServerRuntimeConfig {
    fn from_env_and_dotenv(
        profile: Option<&str>,
        cwd: &Path,
        default_user_root: &Path,
        env_map: &HashMap<String, String>,
        dotenv: &HashMap<String, String>,
    ) -> Result<Self, String> {
        let normalized_profile = profile.map(str::trim).filter(|s| !s.is_empty());
        let (_, path_root) = resolve_profile_paths(normalized_profile, cwd, default_user_root);

        let host = lookup_setting("CONFLUA_SERVER__HOST", env_map, dotenv)
            .unwrap_or_else(|| DEFAULT_HOST.to_string());
        let port: u16 = lookup_setting("CONFLUA_SERVER__PORT", env_map, dotenv)
            .and_then(|s| s.parse().ok())
            .unwrap_or(DEFAULT_PORT);
        let database_url = lookup_setting("CONFLUA_DATABASE__URL", env_map, dotenv)
            .unwrap_or_else(|| DEFAULT_DATABASE_URL.to_string());
        let pg_schema = lookup_setting("CONFLUA_DATABASE__POSTGRESQL_SCHEMA", env_map, dotenv)
            .unwrap_or_else(|| "public".to_string());
        let sqlite_busy_timeout_ms: u64 =
            lookup_setting("CONFLUA_DATABASE__SQLITE_BUSY_TIMEOUT_MS", env_map, dotenv)
                .and_then(|s| s.parse().ok())
                .unwrap_or(DEFAULT_SQLITE_BUSY_TIMEOUT_MS);
        let tsid_node: u16 = lookup_setting("CONFLUA_DATABASE__TSID_NODE", env_map, dotenv)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);

        let auto_migrate = match lookup_setting("CONFLUA_DATABASE__AUTO_MIGRATE", env_map, dotenv) {
            Some(raw) => parse_bool_setting("CONFLUA_DATABASE__AUTO_MIGRATE", &raw)?,
            None => true,
        };

        let (data_root, uses_custom_data_root) =
            match lookup_setting("CONFLUA_DATA__DIRECTORY", env_map, dotenv) {
                Some(raw) => (resolve_path(Path::new(&raw), &path_root), true),
                None if normalized_profile.is_some() => (path_root.join("data"), true),
                None => (default_user_root.to_path_buf(), false),
            };

        let images_backend = lookup_setting("CONFLUA_IMAGES__BACKEND", env_map, dotenv)
            .unwrap_or_else(|| DEFAULT_IMAGES_BACKEND.to_string())
            .to_ascii_lowercase();
        if images_backend != DEFAULT_IMAGES_BACKEND {
            return Err(format!(
                "unsupported CONFLUA_IMAGES__BACKEND: {images_backend:?} (only \"local\" is supported)"
            ));
        }

        let images_root = match lookup_setting("CONFLUA_IMAGES__LOCAL__DIRECTORY", env_map, dotenv)
        {
            Some(raw) => resolve_path(Path::new(&raw), &path_root),
            None if uses_custom_data_root => data_root.join("rooms"),
            None => data_root.join("data").join("rooms"),
        };

        let static_dir = match lookup_setting("CONFLUA_STATIC__DIRECTORY", env_map, dotenv) {
            Some(raw) => resolve_path(Path::new(&raw), cwd),
            None => path_root.join("web").join("dist"),
        };

        let ready_file = lookup_setting("CONFLUA_SERVER__READY_FILE", env_map, dotenv)
            .map(|raw| resolve_path(Path::new(&raw), cwd));

        let remote_auto_enable = lookup_setting("CONFLUA_REMOTE_ACCESS__ENABLED", env_map, dotenv)
            .map(|s| matches!(s.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false);

        let remote_access_visible =
            match lookup_setting("CONFLUA_REMOTE_ACCESS__VISIBLE", env_map, dotenv) {
                Some(raw) => parse_bool_setting("CONFLUA_REMOTE_ACCESS__VISIBLE", &raw)?,
                None => true,
            };

        let plugin_sync_enabled =
            match lookup_setting("CONFLUA_PLUGIN_SYNC__ENABLED", env_map, dotenv) {
                Some(raw) => parse_bool_setting("CONFLUA_PLUGIN_SYNC__ENABLED", &raw)?,
                None => true,
            };
        let plugin_sync_host_timeout =
            lookup_setting("CONFLUA_PLUGIN_SYNC__HOST_TIMEOUT_SECONDS", env_map, dotenv)
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(Duration::from_secs_f64)
                .unwrap_or(Duration::from_secs(45));
        let plugin_sync_command_timeout = lookup_setting(
            "CONFLUA_PLUGIN_SYNC__COMMAND_TIMEOUT_SECONDS",
            env_map,
            dotenv,
        )
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(Duration::from_secs_f64)
        .unwrap_or(Duration::from_secs(8));

        Ok(Self {
            path_root,
            host,
            port,
            database_url,
            pg_schema,
            sqlite_busy_timeout_ms,
            tsid_node,
            auto_migrate,
            data_root,
            images_backend,
            images_root,
            static_dir,
            ready_file,
            remote_auto_enable,
            remote_access_visible,
            plugin_sync_enabled,
            plugin_sync_host_timeout,
            plugin_sync_command_timeout,
        })
    }
}

fn write_ready_file(path: &Path, url: &str, pid: u32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| {
                format!(
                    "failed to create parent directory for ready file {}: {err}",
                    path.display()
                )
            })?;
        }
    }
    let payload = serde_json::json!({
        "url": url,
        "pid": pid,
    })
    .to_string();
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("ready.json");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{pid}"));
    std::fs::write(&tmp_path, format!("{payload}\n")).map_err(|err| {
        format!(
            "failed to write temporary ready file {}: {err}",
            tmp_path.display()
        )
    })?;
    if let Err(first_err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(path);
        if let Err(second_err) = std::fs::rename(&tmp_path, path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!(
                "failed to atomically replace ready file {}: {first_err}; retry failed: {second_err}",
                path.display()
            ));
        }
    }
    Ok(())
}

fn init_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

#[tokio::main]
async fn main() {
    init_logging();

    let default_user_root = default_user_data_root().unwrap_or_else(|| PathBuf::from(".conflua"));
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let env_map: HashMap<String, String> = std::env::vars().collect();
    let profile = env_map
        .get("CONFLUA_PROFILE")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let (dotenv_path, _) = resolve_profile_paths(profile.as_deref(), &cwd, &default_user_root);
    let dotenv = load_dotenv(&dotenv_path);
    let runtime_cfg = match ServerRuntimeConfig::from_env_and_dotenv(
        profile.as_deref(),
        &cwd,
        &default_user_root,
        &env_map,
        &dotenv,
    ) {
        Ok(cfg) => cfg,
        Err(err) => {
            tracing::error!(error = %err, "invalid server configuration");
            std::process::exit(2);
        }
    };

    if let Err(err) = configure_tsid_node(runtime_cfg.tsid_node) {
        tracing::error!(error = err, "invalid TSID node configuration");
        std::process::exit(2);
    }

    let parsed = match normalize_database_url(&runtime_cfg.database_url, &runtime_cfg.path_root) {
        Ok(p) => p,
        Err(err) => {
            tracing::error!(error = %err, "invalid database URL");
            std::process::exit(2);
        }
    };

    let sqlite_db_path = match &parsed {
        ParsedDatabaseUrl::Sqlite { file_path, .. } => file_path.clone(),
        ParsedDatabaseUrl::Postgres { .. } => None,
    };

    let pool = match &parsed {
        ParsedDatabaseUrl::Sqlite { file_path, .. } => {
            let sqlite_pool =
                match open_sqlite_pool(file_path.as_deref(), runtime_cfg.sqlite_busy_timeout_ms, 8)
                    .await
                {
                    Ok(p) => p,
                    Err(err) => {
                        tracing::error!(error = %err, "failed to open SQLite pool");
                        std::process::exit(5);
                    }
                };
            if runtime_cfg.auto_migrate {
                if let Err(err) = migrate_sqlite(&sqlite_pool).await {
                    tracing::error!(error = %err, "failed to migrate SQLite database");
                    std::process::exit(5);
                }
            } else {
                tracing::info!(
                    "skipping SQLite auto-migration (CONFLUA_DATABASE__AUTO_MIGRATE=false)"
                );
            }
            DbPool::Sqlite(sqlite_pool)
        }
        ParsedDatabaseUrl::Postgres { url, .. } => {
            let mut cfg = PostgresPoolConfig::new(url);
            cfg.schema = runtime_cfg.pg_schema.clone();
            let pg_pool = match open_postgres_pool_with_config(&cfg).await {
                Ok(p) => p,
                Err(err) => {
                    tracing::error!(error = %parsed.redact(&err.to_string()), "failed to open PostgreSQL pool");
                    std::process::exit(5);
                }
            };
            if runtime_cfg.auto_migrate {
                if let Err(err) = migrate_postgres(&pg_pool, &runtime_cfg.pg_schema).await {
                    tracing::error!(error = %parsed.redact(&err.to_string()), "failed to migrate PostgreSQL database");
                    std::process::exit(5);
                }
            } else {
                tracing::info!(
                    "skipping PostgreSQL auto-migration (CONFLUA_DATABASE__AUTO_MIGRATE=false)"
                );
            }
            DbPool::Postgres(pg_pool)
        }
    };

    let mut config = AppConfig::new(
        runtime_cfg.data_root.clone(),
        runtime_cfg.static_dir.clone(),
    );
    config.images_root = Some(runtime_cfg.images_root.clone());
    config.remote_access_visible = runtime_cfg.remote_access_visible;
    let storage = Storage::new(pool.clone());
    let chats_dir = AppPaths::from_user_root(runtime_cfg.data_root.clone()).chats_dir;
    if let Err(err) = storage.ensure_default_direct_room(&chats_dir).await {
        tracing::error!(
            error = %err,
            chats_dir = %chats_dir.display(),
            "failed to initialize default direct room"
        );
        pool.close().await;
        std::process::exit(5);
    }
    let state = match AppState::new(config, storage.clone()) {
        Ok(s) => s,
        Err(err) => {
            tracing::error!(error = %err, "failed to initialize application state");
            std::process::exit(1);
        }
    };
    let remote_handle = match prepare_remote_access(
        &runtime_cfg.data_root,
        state.preferences.clone(),
        runtime_cfg.remote_auto_enable,
    )
    .await
    {
        Ok(h) => h,
        Err(err) => {
            tracing::error!(error = %err, "failed to initialize remote access");
            pool.close().await;
            std::process::exit(1);
        }
    };
    let state = state
        .with_remote_access(remote_handle.port())
        .with_remote_manager(remote_handle.manager().clone());

    let bind_addr: SocketAddr = match format!("{}:{}", runtime_cfg.host, runtime_cfg.port).parse() {
        Ok(addr) => addr,
        Err(err) => {
            tracing::error!(host = %runtime_cfg.host, port = runtime_cfg.port, error = %err, "invalid bind address");
            std::process::exit(2);
        }
    };
    let listener = match TcpListener::bind(bind_addr).await {
        Ok(l) => l,
        Err(err) => {
            tracing::error!(addr = %bind_addr, error = %err, "failed to bind server socket");
            std::process::exit(1);
        }
    };
    let local_addr = listener.local_addr().unwrap_or(bind_addr);
    let url = format!("http://{local_addr}");
    let (runtime_adapter, runtime_handle) = start_live_runtimes_with_schema_and_images_root(
        &url,
        runtime_cfg.data_root.clone(),
        storage,
        state.preferences.clone(),
        Some(runtime_cfg.pg_schema.clone()),
        Some(runtime_cfg.images_root.clone()),
        sqlite_db_path,
    );
    if runtime_cfg.plugin_sync_enabled {
        runtime_handle.start_plugin_sync_with_timeouts(
            runtime_cfg.plugin_sync_host_timeout,
            runtime_cfg.plugin_sync_command_timeout,
        );
    }
    let state = state.with_runtime_adapter(runtime_adapter);

    tracing::info!(
        url = %url,
        backend = pool.backend().as_str(),
        data_root = %runtime_cfg.data_root.display(),
        images_backend = %runtime_cfg.images_backend,
        images_root = %runtime_cfg.images_root.display(),
        auto_migrate = runtime_cfg.auto_migrate,
        "conflua-server started"
    );

    let router = build_app(state);
    if let Err(err) = remote_handle
        .attach_and_start_with_local_url(router.clone(), Some(url.clone()))
        .await
    {
        tracing::warn!(error = %err, "failed to start remote access manager");
    }
    if let Some(ref ready_file) = runtime_cfg.ready_file {
        if let Err(err) = write_ready_file(ready_file, &url, std::process::id()) {
            tracing::error!(error = %err, "failed to write server ready file");
            remote_handle.shutdown().await;
            runtime_handle.shutdown().await;
            pool.close().await;
            std::process::exit(1);
        }
    }
    let app = router.into_make_service_with_connect_info::<SocketAddr>();
    let serve_res = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await;
    if let Some(ref ready_file) = runtime_cfg.ready_file {
        let _ = std::fs::remove_file(ready_file);
    }
    remote_handle.shutdown().await;
    runtime_handle.shutdown().await;
    pool.close().await;

    if let Err(err) = serve_res {
        tracing::error!(error = %err, "server exited with error");
        std::process::exit(1);
    }
    tracing::info!("conflua-server stopped");
}

async fn shutdown_signal() {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map_of(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    }

    #[test]
    fn profile_defaults_isolate_data_and_images_from_user_home() {
        let cwd = Path::new("/workspace/conflua");
        let home_root = Path::new("/home/dev/.conflua");
        let (dotenv_path, path_root) = resolve_profile_paths(Some("debug"), cwd, home_root);
        assert_eq!(dotenv_path, cwd.join(".env.debug"));
        assert_eq!(path_root, cwd);

        let cfg = ServerRuntimeConfig::from_env_and_dotenv(
            Some("debug"),
            cwd,
            home_root,
            &HashMap::new(),
            &HashMap::new(),
        )
        .unwrap();
        assert_eq!(cfg.data_root, cwd.join("data"));
        assert_eq!(cfg.images_root, cwd.join("data").join("rooms"));
        assert_eq!(cfg.static_dir, cwd.join("web").join("dist"));
        assert_eq!(cfg.images_backend, "local");
        assert!(cfg.auto_migrate);
        assert!(cfg.remote_access_visible);
        assert!(cfg.plugin_sync_enabled);
        assert_eq!(cfg.plugin_sync_host_timeout, Duration::from_secs(45));
        assert_eq!(cfg.plugin_sync_command_timeout, Duration::from_secs(8));
    }

    #[test]
    fn no_profile_keeps_default_user_root_layout() {
        let cwd = Path::new("/srv/app");
        let home_root = Path::new("/home/app/.conflua");
        let (dotenv_path, path_root) = resolve_profile_paths(None, cwd, home_root);
        assert_eq!(dotenv_path, home_root.join(".env"));
        assert_eq!(path_root, home_root);

        let cfg = ServerRuntimeConfig::from_env_and_dotenv(
            None,
            cwd,
            home_root,
            &HashMap::new(),
            &HashMap::new(),
        )
        .unwrap();
        assert_eq!(cfg.data_root, home_root);
        assert_eq!(cfg.images_root, home_root.join("data").join("rooms"));
        assert_eq!(cfg.static_dir, home_root.join("web").join("dist"));
    }

    #[test]
    fn resolves_relative_and_absolute_paths_and_env_precedence() {
        let cwd = Path::new("/workspace/conflua");
        let home_root = Path::new("/home/dev/.conflua");
        let dotenv = map_of(&[
            ("CONFLUA_DATA__DIRECTORY", "./dev-data"),
            ("CONFLUA_IMAGES__LOCAL__DIRECTORY", "./dev-images"),
            ("CONFLUA_STATIC__DIRECTORY", "./static"),
            ("CONFLUA_DATABASE__AUTO_MIGRATE", "false"),
            ("CONFLUA_REMOTE_ACCESS__VISIBLE", "false"),
            ("CONFLUA_IMAGES__BACKEND", "local"),
        ]);
        let cfg = ServerRuntimeConfig::from_env_and_dotenv(
            Some("debug"),
            cwd,
            home_root,
            &map_of(&[]),
            &dotenv,
        )
        .unwrap();
        assert_eq!(cfg.data_root, cwd.join("dev-data"));
        assert_eq!(cfg.images_root, cwd.join("dev-images"));
        assert_eq!(cfg.static_dir, cwd.join("static"));
        assert!(!cfg.auto_migrate);
        assert!(!cfg.remote_access_visible);

        let env_overrides = map_of(&[
            ("CONFLUA_DATA__DIRECTORY", "/var/lib/conflua"),
            ("CONFLUA_DATABASE__AUTO_MIGRATE", "1"),
            ("CONFLUA_REMOTE_ACCESS__VISIBLE", "yes"),
        ]);
        let overridden =
            ServerRuntimeConfig::from_env_and_dotenv(None, cwd, home_root, &env_overrides, &dotenv)
                .unwrap();
        assert_eq!(overridden.data_root, PathBuf::from("/var/lib/conflua"));
        assert_eq!(overridden.images_root, home_root.join("dev-images"));
        assert_eq!(overridden.static_dir, cwd.join("static"));
        assert!(overridden.auto_migrate);
        assert!(overridden.remote_access_visible);
    }

    #[test]
    fn no_profile_container_static_dir_resolves_against_cwd() {
        let cwd = Path::new("/app");
        let home_root = Path::new("/home/appuser/.conflua");
        let env_map = map_of(&[("CONFLUA_STATIC__DIRECTORY", "./static")]);
        let cfg = ServerRuntimeConfig::from_env_and_dotenv(
            None,
            cwd,
            home_root,
            &env_map,
            &HashMap::new(),
        )
        .unwrap();
        assert_eq!(cfg.static_dir, PathBuf::from("/app/static"));
        assert_eq!(cfg.data_root, home_root);
        assert_eq!(cfg.images_root, home_root.join("data").join("rooms"));
    }

    #[test]
    fn explicit_data_dir_without_images_dir_defaults_images_under_data_dir() {
        let cwd = Path::new("/srv/app");
        let home_root = Path::new("/home/app/.conflua");
        let dotenv = map_of(&[("CONFLUA_DATA__DIRECTORY", "/var/lib/conflua-data")]);
        let cfg =
            ServerRuntimeConfig::from_env_and_dotenv(None, cwd, home_root, &map_of(&[]), &dotenv)
                .unwrap();
        assert_eq!(cfg.data_root, PathBuf::from("/var/lib/conflua-data"));
        assert_eq!(
            cfg.images_root,
            PathBuf::from("/var/lib/conflua-data/rooms")
        );
    }

    #[test]
    fn rejects_invalid_images_backend_and_boolean_settings() {
        let cwd = Path::new("/workspace");
        let home_root = Path::new("/home/dev/.conflua");

        let bad_backend = map_of(&[("CONFLUA_IMAGES__BACKEND", "s3")]);
        let err = ServerRuntimeConfig::from_env_and_dotenv(
            Some("debug"),
            cwd,
            home_root,
            &bad_backend,
            &map_of(&[]),
        )
        .unwrap_err();
        assert!(err.contains("CONFLUA_IMAGES__BACKEND"));

        let bad_migrate = map_of(&[("CONFLUA_DATABASE__AUTO_MIGRATE", "maybe")]);
        let err = ServerRuntimeConfig::from_env_and_dotenv(
            Some("debug"),
            cwd,
            home_root,
            &bad_migrate,
            &map_of(&[]),
        )
        .unwrap_err();
        assert!(err.contains("CONFLUA_DATABASE__AUTO_MIGRATE"));

        let bad_visible = map_of(&[("CONFLUA_REMOTE_ACCESS__VISIBLE", "nope")]);
        let err = ServerRuntimeConfig::from_env_and_dotenv(
            Some("debug"),
            cwd,
            home_root,
            &bad_visible,
            &map_of(&[]),
        )
        .unwrap_err();
        assert!(err.contains("CONFLUA_REMOTE_ACCESS__VISIBLE"));
    }

    #[test]
    fn ready_file_setting_resolves_paths_and_writes_json_atomically() {
        let cwd = Path::new("/workspace/conflua");
        let home_root = Path::new("/home/dev/.conflua");

        let default_cfg = ServerRuntimeConfig::from_env_and_dotenv(
            None,
            cwd,
            home_root,
            &HashMap::new(),
            &HashMap::new(),
        )
        .unwrap();
        assert!(default_cfg.ready_file.is_none());

        let rel_env = map_of(&[("CONFLUA_SERVER__READY_FILE", "./tmp/ready.json")]);
        let rel_cfg = ServerRuntimeConfig::from_env_and_dotenv(
            None,
            cwd,
            home_root,
            &rel_env,
            &HashMap::new(),
        )
        .unwrap();
        assert_eq!(rel_cfg.ready_file, Some(cwd.join("tmp").join("ready.json")));

        let abs_env = map_of(&[("CONFLUA_SERVER__READY_FILE", "/var/run/conflua-ready.json")]);
        let abs_cfg = ServerRuntimeConfig::from_env_and_dotenv(
            Some("debug"),
            cwd,
            home_root,
            &abs_env,
            &HashMap::new(),
        )
        .unwrap();
        assert_eq!(
            abs_cfg.ready_file,
            Some(PathBuf::from("/var/run/conflua-ready.json"))
        );

        let dir = tempfile::tempdir().unwrap();
        let ready_path = dir.path().join("nested").join("ready.json");
        write_ready_file(&ready_path, "http://127.0.0.1:45678", 4242).unwrap();
        let raw = std::fs::read_to_string(&ready_path).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["url"], "http://127.0.0.1:45678");
        assert_eq!(parsed["pid"], 4242);

        // Overwriting an existing ready file must succeed cleanly.
        write_ready_file(&ready_path, "http://127.0.0.1:56789", 4343).unwrap();
        let overwritten: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&ready_path).unwrap()).unwrap();
        assert_eq!(overwritten["url"], "http://127.0.0.1:56789");
        assert_eq!(overwritten["pid"], 4343);
    }
}
