use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Executor, PgPool, Sqlite, SqlitePool, Transaction};

use crate::url::validate_postgresql_schema;
use crate::StorageError;

pub const DEFAULT_SQLITE_BUSY_TIMEOUT_MS: u64 = 5000;
pub const DEFAULT_SQLITE_MAX_CONNECTIONS: u32 = 8;
pub const DEFAULT_POSTGRES_MAX_CONNECTIONS: u32 = 10;
pub const DEFAULT_POOL_RECYCLE_SECS: u64 = 1800;
pub const DEFAULT_POOL_IDLE_TIMEOUT_SECS: u64 = 600;
pub const DEFAULT_POSTGRES_IDLE_IN_TRANSACTION_TIMEOUT_SECS: u64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DbBackend {
    Sqlite,
    Postgres,
}

impl DbBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Postgres => "postgresql",
        }
    }
}

/// Configuration for PostgreSQL connection pool with schema-per-tenant and keepalive tuning.
#[derive(Debug, Clone)]
pub struct PostgresPoolConfig {
    pub url: String,
    pub schema: String,
    pub connect_timeout_secs: u64,
    pub max_connections: u32,
    pub max_lifetime_secs: u64,
    pub idle_timeout_secs: u64,
    pub idle_in_transaction_timeout_secs: u64,
}

impl PostgresPoolConfig {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            schema: "public".to_string(),
            connect_timeout_secs: 5,
            max_connections: DEFAULT_POSTGRES_MAX_CONNECTIONS,
            max_lifetime_secs: DEFAULT_POOL_RECYCLE_SECS,
            idle_timeout_secs: DEFAULT_POOL_IDLE_TIMEOUT_SECS,
            idle_in_transaction_timeout_secs: DEFAULT_POSTGRES_IDLE_IN_TRANSACTION_TIMEOUT_SECS,
        }
    }
}

/// Explicit dual-backend pool enum (no dynamic trait boxing overhead).
#[derive(Debug, Clone)]
pub enum DbPool {
    Sqlite(SqlitePool),
    Postgres(PgPool),
}

impl DbPool {
    pub fn backend(&self) -> DbBackend {
        match self {
            Self::Sqlite(_) => DbBackend::Sqlite,
            Self::Postgres(_) => DbBackend::Postgres,
        }
    }

    pub async fn close(&self) {
        match self {
            Self::Sqlite(pool) => pool.close().await,
            Self::Postgres(pool) => pool.close().await,
        }
    }
}

/// Open a SQLite connection pool configured with WAL mode, `foreign_keys = ON`,
/// and `busy_timeout = busy_timeout_ms` (default 5000ms).
pub async fn open_sqlite_pool(
    file_path: Option<&Path>,
    busy_timeout_ms: u64,
    max_connections: u32,
) -> Result<SqlitePool, StorageError> {
    let opts = match file_path {
        Some(path) => {
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(|err| {
                        StorageError::Database(format!(
                            "failed to create SQLite parent directory: {err}"
                        ))
                    })?;
                }
            }
            SqliteConnectOptions::new()
                .filename(path)
                .create_if_missing(true)
        }
        None => SqliteConnectOptions::from_str("sqlite::memory:")
            .map_err(|err| StorageError::InvalidConfig(format!("Invalid SQLite URL: {err}")))?,
    };

    let opts = opts
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_millis(busy_timeout_ms))
        .pragma("temp_store", "MEMORY")
        .pragma("cache_size", "-16000");

    SqlitePoolOptions::new()
        .max_connections(max_connections.max(1))
        .connect_with(opts)
        .await
        .map_err(|err| StorageError::Database(err.to_string()))
}

/// Begin a short SQLite write transaction using `BEGIN IMMEDIATE` so concurrent writers
/// queue on `busy_timeout` instead of failing immediately on deferred lock upgrades.
pub async fn begin_sqlite_write(pool: &SqlitePool) -> Result<Transaction<'_, Sqlite>, sqlx::Error> {
    pool.begin_with("BEGIN IMMEDIATE").await
}

/// Format the session-level `SET` statements applied in `after_connect` for PostgreSQL connections.
pub(crate) fn postgres_after_connect_sql(schema: &str, idle_in_tx_secs: u64) -> (String, String) {
    let bounded_idle = idle_in_tx_secs.max(1);
    (
        format!("SET search_path TO \"{schema}\""),
        format!("SET idle_in_transaction_session_timeout = '{bounded_idle}s'"),
    )
}

/// Open a PostgreSQL connection pool with default schema (`public`) and connect timeout.
pub async fn open_postgres_pool(
    url: &str,
    connect_timeout_secs: u64,
    max_connections: u32,
) -> Result<PgPool, StorageError> {
    let mut cfg = PostgresPoolConfig::new(url);
    cfg.connect_timeout_secs = connect_timeout_secs;
    cfg.max_connections = max_connections;
    open_postgres_pool_with_config(&cfg).await
}

/// Open a PostgreSQL connection pool with schema-per-tenant `search_path`,
/// `idle_in_transaction_session_timeout`, `max_lifetime`, and `idle_timeout` settings.
pub async fn open_postgres_pool_with_config(
    config: &PostgresPoolConfig,
) -> Result<PgPool, StorageError> {
    let schema = validate_postgresql_schema(&config.schema)?.to_string();
    let opts = PgConnectOptions::from_str(&config.url)
        .map_err(|_| StorageError::InvalidConfig("Invalid PostgreSQL database.url".into()))?;

    let (search_path_sql, idle_in_tx_sql) =
        postgres_after_connect_sql(&schema, config.idle_in_transaction_timeout_secs);
    PgPoolOptions::new()
        .max_connections(config.max_connections.max(1))
        .acquire_timeout(Duration::from_secs(config.connect_timeout_secs.max(1)))
        .max_lifetime(Duration::from_secs(config.max_lifetime_secs.max(60)))
        .idle_timeout(Duration::from_secs(config.idle_timeout_secs.max(30)))
        .after_connect(move |conn, _meta| {
            let search_sql = search_path_sql.clone();
            let idle_sql = idle_in_tx_sql.clone();
            Box::pin(async move {
                conn.execute(sqlx::query(&search_sql)).await?;
                conn.execute(sqlx::query(&idle_sql)).await?;
                Ok(())
            })
        })
        .connect_with(opts)
        .await
        .map_err(|err| StorageError::Database(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postgres_pool_config_defaults_idle_in_transaction_timeout_to_60s() {
        let cfg = PostgresPoolConfig::new("postgresql://localhost/conflua");
        assert_eq!(
            cfg.idle_in_transaction_timeout_secs,
            DEFAULT_POSTGRES_IDLE_IN_TRANSACTION_TIMEOUT_SECS
        );
        assert_eq!(cfg.idle_in_transaction_timeout_secs, 60);
        let (search_path, idle_tx) =
            postgres_after_connect_sql(&cfg.schema, cfg.idle_in_transaction_timeout_secs);
        assert_eq!(search_path, "SET search_path TO \"public\"");
        assert_eq!(idle_tx, "SET idle_in_transaction_session_timeout = '60s'");
    }

    #[tokio::test]
    async fn sqlite_pool_applies_wal_normal_sync_temp_store_and_cache_size() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("tuned.db");
        let pool = open_sqlite_pool(Some(&db_path), DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 4)
            .await
            .unwrap();

        let journal_mode: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");

        let synchronous: i64 = sqlx::query_scalar("PRAGMA synchronous")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(synchronous, 1, "expected PRAGMA synchronous = NORMAL (1)");

        let temp_store: i64 = sqlx::query_scalar("PRAGMA temp_store")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(temp_store, 2, "expected PRAGMA temp_store = MEMORY (2)");

        let cache_size: i64 = sqlx::query_scalar("PRAGMA cache_size")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(cache_size, -16000);

        pool.close().await;
    }
}
