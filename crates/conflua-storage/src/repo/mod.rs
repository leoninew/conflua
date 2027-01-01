pub mod direct;
pub mod leases;
pub mod locks;
pub mod member_ops;
pub mod messages;
pub mod rooms;
pub mod tasks;

pub use direct::{DirectAgentSwitchOutcome, DirectAgentSwitchRequest};

pub use member_ops::{RoomAgentChannelBinding, RoomSessionMember};
pub use messages::{
    validate_publication_replay, ClaimedDeliveryRow, MessageWindowPage, PublicationRecord,
    PublishOutcome, QueueMessagePage, QueuedActivationCandidate, QUEUED_NOTE,
};
pub use rooms::{ChannelListFilter, ChannelListPage};
pub use tasks::TaskFilter;

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use sqlx::{PgPool, Postgres, Sqlite, SqlitePool, Transaction};
use std::collections::HashSet;
use tokio::sync::broadcast;

use crate::pool::{
    build_sqlite_read_pool_lazy, DbPool, SqliteReadWritePools, DEFAULT_SQLITE_READ_MAX_CONNECTIONS,
};
use locks::{
    begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_channels_pg, lock_room_channels_pg,
    lock_room_pg, lock_workspace_pg,
};

/// Default broadcast channel buffer capacity for per-channel `room_events` wakeup notifications.
pub const CHANNEL_EVENT_BROADCAST_CAPACITY: usize = 1024;

/// Borrowed database pool routed to either the read-only pool or write pool.
#[derive(Debug, Clone, Copy)]
pub(crate) enum PoolRef<'a> {
    Sqlite(&'a SqlitePool),
    Postgres(&'a PgPool),
}

/// Dual-backend storage handle exposing all 16-table repositories and single-transaction UoW.
///
/// For file-backed SQLite databases, read queries automatically route through a concurrent
/// read-only pool (`max_connections = 8`) while write transactions serialize on the write pool,
/// preventing write queueing from starving concurrent reads. In-memory SQLite databases always
/// share a single pool.
#[derive(Debug, Clone)]
pub struct Storage {
    pool: DbPool,
    sqlite_read_pool: Option<SqlitePool>,
    channel_events_tx: broadcast::Sender<String>,
}

impl Storage {
    pub fn new(pool: DbPool) -> Self {
        let sqlite_read_pool = match &pool {
            DbPool::Sqlite(write_pool) => {
                build_sqlite_read_pool_lazy(write_pool, DEFAULT_SQLITE_READ_MAX_CONNECTIONS)
            }
            DbPool::Postgres(_) => None,
        };
        Self::with_sqlite_read_pool(pool, sqlite_read_pool)
    }

    pub fn from_sqlite_rw_pools(pools: SqliteReadWritePools) -> Self {
        let read = if pools.is_split {
            Some(pools.read)
        } else {
            None
        };
        Self::with_sqlite_read_pool(DbPool::Sqlite(pools.write), read)
    }

    pub fn with_sqlite_read_pool(pool: DbPool, sqlite_read_pool: Option<SqlitePool>) -> Self {
        let (channel_events_tx, _) = broadcast::channel(CHANNEL_EVENT_BROADCAST_CAPACITY);
        let sqlite_read_pool = match &pool {
            DbPool::Sqlite(_) => sqlite_read_pool,
            DbPool::Postgres(_) => None,
        };
        Self {
            pool,
            sqlite_read_pool,
            channel_events_tx,
        }
    }

    pub fn pool(&self) -> &DbPool {
        &self.pool
    }

    /// Return the dedicated SQLite read-only pool when running against a file-backed SQLite DB.
    pub fn sqlite_read_pool(&self) -> Option<&SqlitePool> {
        self.sqlite_read_pool.as_ref()
    }

    /// Return `true` when file-backed SQLite reads are routed to a separate read-only pool.
    pub fn has_split_sqlite_read_pool(&self) -> bool {
        self.sqlite_read_pool.is_some()
    }

    /// Close both the read-only pool (if split) and the primary write pool.
    pub async fn close(&self) {
        if let Some(ref read_pool) = self.sqlite_read_pool {
            read_pool.close().await;
        }
        self.pool.close().await;
    }

    /// Route read-only queries (`SELECT`) to the concurrent SQLite read-only pool when split,
    /// falling back to the primary pool for `:memory:` SQLite and PostgreSQL.
    pub(crate) fn read_pool(&self) -> PoolRef<'_> {
        match &self.pool {
            DbPool::Sqlite(write_pool) => {
                PoolRef::Sqlite(self.sqlite_read_pool.as_ref().unwrap_or(write_pool))
            }
            DbPool::Postgres(pg) => PoolRef::Postgres(pg),
        }
    }

    /// Return `true` when backed by SQLite (single-process writer), `false` for PostgreSQL.
    pub fn is_sqlite(&self) -> bool {
        matches!(self.pool, DbPool::Sqlite(_))
    }

    /// Subscribe to post-commit channel event wakeups (payload is the affected `channel_id`).
    pub fn subscribe_channel_events(&self) -> broadcast::Receiver<String> {
        self.channel_events_tx.subscribe()
    }

    /// Broadcast a post-commit wakeup notification for `channel_id`.
    /// Must only be called AFTER the database transaction inserting into `room_events` has committed.
    pub fn notify_channel_event(&self, channel_id: &str) {
        if !channel_id.is_empty() {
            let _ = self.channel_events_tx.send(channel_id.to_string());
        }
    }

    pub(crate) fn notify_channel_events<'a>(&self, channel_ids: impl IntoIterator<Item = &'a str>) {
        let mut seen = HashSet::new();
        for channel_id in channel_ids {
            if !channel_id.is_empty() && seen.insert(channel_id) {
                let _ = self.channel_events_tx.send(channel_id.to_string());
            }
        }
    }

    /// Begin a minimal atomic unit-of-work write transaction on the active database backend.
    ///
    /// On SQLite this uses `BEGIN IMMEDIATE`; on PostgreSQL it applies the standard
    /// `lock_timeout = '30s'` and `statement_timeout = '60s'` guardrails.
    pub async fn begin_uow(&self) -> Result<UnitOfWork<'_>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let tx = begin_sqlite_write(p).await?;
                Ok(UnitOfWork::Sqlite(tx))
            }
            DbPool::Postgres(p) => {
                let tx = begin_pg_write(p).await?;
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
    /// Level 0 lock: serialize workspace writes in PostgreSQL (no-op on SQLite).
    pub async fn lock_workspace(&mut self, workspace_identity: &str) -> Result<(), DomainError> {
        match self {
            Self::Sqlite(_) => Ok(()),
            Self::Postgres(tx) => lock_workspace_pg(tx, workspace_identity).await,
        }
    }

    /// Level 1 lock: acquire `FOR NO KEY UPDATE` on a room row in PostgreSQL (no-op on SQLite).
    pub async fn lock_room(&mut self, room_id: &str) -> Result<(), DomainError> {
        match self {
            Self::Sqlite(_) => Ok(()),
            Self::Postgres(tx) => lock_room_pg(tx, room_id).await,
        }
    }

    /// Level 2 lock: acquire `FOR NO KEY UPDATE` on a channel row in PostgreSQL (no-op on SQLite).
    pub async fn lock_channel(
        &mut self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<(), DomainError> {
        match self {
            Self::Sqlite(_) => Ok(()),
            Self::Postgres(tx) => lock_channel_pg(tx, room_id, channel_id).await,
        }
    }

    /// Level 2 lock: acquire `FOR NO KEY UPDATE` on channels in ascending `(room_id, channel_id)`
    /// order in PostgreSQL (no-op on SQLite).
    pub async fn lock_channels(&mut self, targets: &[(String, String)]) -> Result<(), DomainError> {
        match self {
            Self::Sqlite(_) => Ok(()),
            Self::Postgres(tx) => lock_channels_pg(tx, targets).await,
        }
    }

    /// Level 2 lock: acquire `FOR NO KEY UPDATE` on all non-deleted channels of a room in
    /// ascending `(room_id, id)` order in PostgreSQL (no-op on SQLite).
    pub async fn lock_room_channels(&mut self, room_id: &str) -> Result<(), DomainError> {
        match self {
            Self::Sqlite(_) => Ok(()),
            Self::Postgres(tx) => lock_room_channels_pg(tx, room_id).await,
        }
    }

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

pub const MAX_SEARCH_FILTER_ITEMS: usize = 20;
pub const MAX_SEARCH_FILTER_ITEM_LENGTH: usize = 200;

/// Structured 17-field message search filter aligned with `application/dto/messages.py`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessageSearchFilter {
    pub sender_ids: Vec<String>,
    pub exclude_sender_ids: Vec<String>,
    pub recipient_ids: Vec<String>,
    pub exclude_recipient_ids: Vec<String>,
    pub group_ids: Vec<String>,
    pub exclude_group_ids: Vec<String>,
    pub group_names: Vec<String>,
    pub exclude_group_names: Vec<String>,
    pub terms: Vec<String>,
    pub exclude_terms: Vec<String>,
    pub created_after: Option<DateTime<Utc>>,
    pub created_before: Option<DateTime<Utc>>,
    pub seq_min: Option<i64>,
    pub seq_max: Option<i64>,
    pub has_reply: Option<bool>,
    pub has_code: Option<bool>,
    pub has_image: Option<bool>,
}

fn normalize_filter_list(
    values: Vec<String>,
    field_name: &str,
) -> Result<Vec<String>, DomainError> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in values {
        if raw.contains('\0') {
            return Err(DomainError::invalid_input(
                "validation_error",
                "Validation error",
            ));
        }
        let cleaned = raw.trim();
        if cleaned.is_empty() {
            continue;
        }
        if cleaned.chars().count() > MAX_SEARCH_FILTER_ITEM_LENGTH {
            return Err(DomainError::invalid_input(
                "validation_error",
                format!("{field_name} 单项最多 {MAX_SEARCH_FILTER_ITEM_LENGTH} 字符"),
            ));
        }
        if seen.insert(cleaned.to_string()) {
            out.push(cleaned.to_string());
        }
    }
    if out.len() > MAX_SEARCH_FILTER_ITEMS {
        return Err(DomainError::invalid_input(
            "validation_error",
            format!("{field_name} 最多指定 {MAX_SEARCH_FILTER_ITEMS} 项"),
        ));
    }
    Ok(out)
}

impl MessageSearchFilter {
    pub fn is_empty(&self) -> bool {
        self.sender_ids.is_empty()
            && self.exclude_sender_ids.is_empty()
            && self.recipient_ids.is_empty()
            && self.exclude_recipient_ids.is_empty()
            && self.group_ids.is_empty()
            && self.exclude_group_ids.is_empty()
            && self.group_names.is_empty()
            && self.exclude_group_names.is_empty()
            && self.terms.is_empty()
            && self.exclude_terms.is_empty()
            && self.created_after.is_none()
            && self.created_before.is_none()
            && self.seq_min.is_none()
            && self.seq_max.is_none()
            && self.has_reply.is_none()
            && self.has_code.is_none()
            && self.has_image.is_none()
    }

    pub fn validate_and_normalize(self) -> Result<Self, DomainError> {
        let normalized = Self {
            sender_ids: normalize_filter_list(self.sender_ids, "sender_id")?,
            exclude_sender_ids: normalize_filter_list(
                self.exclude_sender_ids,
                "exclude_sender_id",
            )?,
            recipient_ids: normalize_filter_list(self.recipient_ids, "recipient_id")?,
            exclude_recipient_ids: normalize_filter_list(
                self.exclude_recipient_ids,
                "exclude_recipient_id",
            )?,
            group_ids: normalize_filter_list(self.group_ids, "group_id")?,
            exclude_group_ids: normalize_filter_list(self.exclude_group_ids, "exclude_group_id")?,
            group_names: normalize_filter_list(self.group_names, "group_name")?,
            exclude_group_names: normalize_filter_list(
                self.exclude_group_names,
                "exclude_group_name",
            )?,
            terms: normalize_filter_list(self.terms, "term")?,
            exclude_terms: normalize_filter_list(self.exclude_terms, "exclude_term")?,
            created_after: self.created_after,
            created_before: self.created_before,
            seq_min: self.seq_min,
            seq_max: self.seq_max,
            has_reply: self.has_reply,
            has_code: self.has_code,
            has_image: self.has_image,
        };
        if normalized.seq_min.is_some_and(|v| v < 1) {
            return Err(DomainError::invalid_input(
                "validation_error",
                "seq_min 必须大于等于 1",
            ));
        }
        if normalized.seq_max.is_some_and(|v| v < 1) {
            return Err(DomainError::invalid_input(
                "validation_error",
                "seq_max 必须大于等于 1",
            ));
        }
        if let (Some(min_s), Some(max_s)) = (normalized.seq_min, normalized.seq_max) {
            if min_s > max_s {
                return Err(DomainError::invalid_input(
                    "validation_error",
                    "seq_min 不能大于 seq_max",
                ));
            }
        }
        if let (Some(after), Some(before)) = (normalized.created_after, normalized.created_before) {
            if after >= before {
                return Err(DomainError::invalid_input(
                    "validation_error",
                    "after 必须早于 before",
                ));
            }
        }
        Ok(normalized)
    }
}

/// Advanced message filter criteria aligned with `repositories/messages.py`.
#[derive(Debug, Clone, Default)]
pub struct MessageFilter {
    pub member_id: Option<String>,
    pub keyword: Option<String>,
    pub search_filter: Option<MessageSearchFilter>,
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
