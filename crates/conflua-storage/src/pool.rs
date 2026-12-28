use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{PgPool, SqlitePool};
use std::str::FromStr;

use crate::StorageError;

pub const DEFAULT_SQLITE_BUSY_TIMEOUT_MS: u64 = 5000;
pub const DEFAULT_SQLITE_MAX_CONNECTIONS: u32 = 8;
pub const DEFAULT_POSTGRES_MAX_CONNECTIONS: u32 = 10;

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
        .foreign_keys(true)
        .busy_timeout(Duration::from_millis(busy_timeout_ms));

    SqlitePoolOptions::new()
        .max_connections(max_connections.max(1))
        .connect_with(opts)
        .await
        .map_err(|err| StorageError::Database(err.to_string()))
}

/// Open a PostgreSQL connection pool with connect timeout.
pub async fn open_postgres_pool(
    url: &str,
    connect_timeout_secs: u64,
    max_connections: u32,
) -> Result<PgPool, StorageError> {
    let opts = PgConnectOptions::from_str(url)
        .map_err(|_| StorageError::InvalidConfig("Invalid PostgreSQL database.url".into()))?;

    PgPoolOptions::new()
        .max_connections(max_connections.max(1))
        .acquire_timeout(Duration::from_secs(connect_timeout_secs.max(1)))
        .connect_with(opts)
        .await
        .map_err(|err| StorageError::Database(err.to_string()))
}
