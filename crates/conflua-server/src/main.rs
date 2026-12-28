use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use conflua_domain::config::default_user_data_root;
use conflua_domain::tsid::configure_tsid_node;
use conflua_http::runtime_adapter::start_live_runtimes_with_schema;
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

    let user_root = default_user_data_root().unwrap_or_else(|| PathBuf::from(".conflua"));
    let profile = std::env::var("CONFLUA_PROFILE")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let (dotenv_path, path_root) = if let Some(ref p) = profile {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        (cwd.join(format!(".env.{p}")), cwd)
    } else {
        (user_root.join(".env"), user_root.clone())
    };
    let dotenv = load_dotenv(&dotenv_path);

    let host =
        env_or_dotenv("CONFLUA_SERVER__HOST", &dotenv).unwrap_or_else(|| DEFAULT_HOST.to_string());
    let port: u16 = env_or_dotenv("CONFLUA_SERVER__PORT", &dotenv)
        .and_then(|s| s.parse().ok())
        .unwrap_or(DEFAULT_PORT);
    let db_url_raw = env_or_dotenv("CONFLUA_DATABASE__URL", &dotenv)
        .unwrap_or_else(|| DEFAULT_DATABASE_URL.to_string());
    let pg_schema = env_or_dotenv("CONFLUA_DATABASE__POSTGRESQL_SCHEMA", &dotenv)
        .unwrap_or_else(|| "public".to_string());
    let busy_timeout_ms: u64 = env_or_dotenv("CONFLUA_DATABASE__SQLITE_BUSY_TIMEOUT_MS", &dotenv)
        .and_then(|s| s.parse().ok())
        .unwrap_or(DEFAULT_SQLITE_BUSY_TIMEOUT_MS);
    let tsid_node: u16 = env_or_dotenv("CONFLUA_DATABASE__TSID_NODE", &dotenv)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if let Err(err) = configure_tsid_node(tsid_node) {
        tracing::error!(error = err, "invalid TSID node configuration");
        std::process::exit(2);
    }

    let static_dir = env_or_dotenv("CONFLUA_STATIC__DIRECTORY", &dotenv)
        .map(PathBuf::from)
        .unwrap_or_else(|| path_root.join("web").join("dist"));

    let parsed = match normalize_database_url(&db_url_raw, &path_root) {
        Ok(p) => p,
        Err(err) => {
            tracing::error!(error = %err, "invalid database URL");
            std::process::exit(2);
        }
    };

    let pool = match &parsed {
        ParsedDatabaseUrl::Sqlite { file_path, .. } => {
            let sqlite_pool = match open_sqlite_pool(file_path.as_deref(), busy_timeout_ms, 8).await
            {
                Ok(p) => p,
                Err(err) => {
                    tracing::error!(error = %err, "failed to open SQLite pool");
                    std::process::exit(5);
                }
            };
            if let Err(err) = migrate_sqlite(&sqlite_pool).await {
                tracing::error!(error = %err, "failed to migrate SQLite database");
                std::process::exit(5);
            }
            DbPool::Sqlite(sqlite_pool)
        }
        ParsedDatabaseUrl::Postgres { url, .. } => {
            let mut cfg = PostgresPoolConfig::new(url);
            cfg.schema = pg_schema.clone();
            let pg_pool = match open_postgres_pool_with_config(&cfg).await {
                Ok(p) => p,
                Err(err) => {
                    tracing::error!(error = %parsed.redact(&err.to_string()), "failed to open PostgreSQL pool");
                    std::process::exit(5);
                }
            };
            if let Err(err) = migrate_postgres(&pg_pool, &pg_schema).await {
                tracing::error!(error = %parsed.redact(&err.to_string()), "failed to migrate PostgreSQL database");
                std::process::exit(5);
            }
            DbPool::Postgres(pg_pool)
        }
    };

    let remote_auto_enable = env_or_dotenv("CONFLUA_REMOTE_ACCESS__ENABLED", &dotenv)
        .map(|s| matches!(s.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false);

    let mut config = AppConfig::new(user_root.clone(), static_dir);
    config.remote_access_visible = true;
    let storage = Storage::new(pool.clone());
    let state = match AppState::new(config, storage.clone()) {
        Ok(s) => s,
        Err(err) => {
            tracing::error!(error = %err, "failed to initialize application state");
            std::process::exit(1);
        }
    };
    let remote_handle = match prepare_remote_access(
        &user_root,
        state.preferences.clone(),
        remote_auto_enable,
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

    let bind_addr: SocketAddr = match format!("{host}:{port}").parse() {
        Ok(addr) => addr,
        Err(err) => {
            tracing::error!(host, port, error = %err, "invalid bind address");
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
    let (runtime_adapter, runtime_handle) = start_live_runtimes_with_schema(
        &url,
        user_root,
        storage,
        state.preferences.clone(),
        Some(pg_schema),
    );
    let state = state.with_runtime_adapter(runtime_adapter);

    tracing::info!(
        url = %url,
        backend = pool.backend().as_str(),
        "conflua-server started"
    );

    let router = build_app(state);
    if let Err(err) = remote_handle
        .attach_and_start_with_local_url(router.clone(), Some(url.clone()))
        .await
    {
        tracing::warn!(error = %err, "failed to start remote access manager");
    }
    let app = router.into_make_service_with_connect_info::<SocketAddr>();
    let serve_res = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await;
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
