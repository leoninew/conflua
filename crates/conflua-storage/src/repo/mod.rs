pub mod messages;
pub mod rooms;
pub mod tasks;

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use sqlx::{Postgres, Sqlite, Transaction};

use crate::pool::DbPool;

/// Dual-backend storage handle exposing all 16-table repositories and single-transaction UoW.
#[derive(Debug, Clone)]
pub struct Storage {
    pool: DbPool,
}

impl Storage {
    pub fn new(pool: DbPool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &DbPool {
        &self.pool
    }

    /// Begin a minimal atomic unit-of-work transaction on the active database backend.
    pub async fn begin_uow(&self) -> Result<UnitOfWork<'_>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let tx = p.begin().await.map_err(map_sqlx_error)?;
                Ok(UnitOfWork::Sqlite(tx))
            }
            DbPool::Postgres(p) => {
                let tx = p.begin().await.map_err(map_sqlx_error)?;
                Ok(UnitOfWork::Postgres(tx))
            }
        }
    }
}

/// Typed dual-backend transaction wrapper (zero trait-object overhead).
pub enum UnitOfWork<'a> {
    Sqlite(Transaction<'a, Sqlite>),
    Postgres(Transaction<'a, Postgres>),
}

impl UnitOfWork<'_> {
    pub async fn commit(self) -> Result<(), DomainError> {
        match self {
            Self::Sqlite(tx) => tx.commit().await.map_err(map_sqlx_error),
            Self::Postgres(tx) => tx.commit().await.map_err(map_sqlx_error),
        }
    }

    pub async fn rollback(self) -> Result<(), DomainError> {
        match self {
            Self::Sqlite(tx) => tx.rollback().await.map_err(map_sqlx_error),
            Self::Postgres(tx) => tx.rollback().await.map_err(map_sqlx_error),
        }
    }
}

/// Advanced message filter criteria aligned with `repositories/messages.py`.
#[derive(Debug, Clone, Default)]
pub struct MessageFilter {
    pub member_id: Option<String>,
    pub keyword: Option<String>,
    pub before_seq: Option<i64>,
    pub after_seq: Option<i64>,
    pub since: Option<DateTime<Utc>>,
    pub until: Option<DateTime<Utc>>,
    pub limit: i64,
}

impl MessageFilter {
    pub fn normalized_limit(&self) -> i64 {
        self.limit.clamp(1, 200)
    }
}

/// Map SQLx database errors (SQLite constraint/busy & PG SQLSTATE codes) to `DomainError`.
pub fn map_sqlx_error(err: sqlx::Error) -> DomainError {
    if let sqlx::Error::Database(db_err) = &err {
        let code = db_err.code().unwrap_or_default();
        let msg = db_err.message().to_ascii_lowercase();
        if code == "55P03"
            || msg.contains("database is locked")
            || msg.contains("database is busy")
            || msg.contains("lock timeout")
        {
            return DomainError::database_busy();
        }
        if code == "23505"
            || code == "1555"
            || code == "2067"
            || msg.contains("unique constraint")
            || msg.contains("duplicate key")
        {
            return DomainError::conflict("resource_conflict", db_err.message().to_string());
        }
        if code == "23503" || code == "787" || msg.contains("foreign key constraint") {
            return DomainError::conflict("foreign_key_violation", db_err.message().to_string());
        }
    }
    let msg_lower = err.to_string().to_ascii_lowercase();
    if msg_lower.contains("database is locked") || msg_lower.contains("lock timeout") {
        return DomainError::database_busy();
    }
    DomainError::internal("database_error", err.to_string())
}

pub(crate) fn format_ts(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
}

pub(crate) fn parse_ts(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&Utc))
        .or_else(|_| {
            chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S%.f").map(|n| n.and_utc())
        })
        .unwrap_or_else(|_| Utc::now())
}

pub(crate) fn escape_like(literal: &str) -> String {
    literal
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}
