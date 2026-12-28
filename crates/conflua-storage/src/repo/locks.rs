//! Ordered PostgreSQL row/workspace lock primitives and write-transaction timeout guardrails.
//!
//! Strict lock acquisition order across the workspace (never inverted):
//! 0. Workspace advisory transaction lock (`lock_workspace_pg`)
//! 1. Room row lock (`lock_room_pg`, `FOR NO KEY UPDATE`)
//! 2. Channel row lock(s) sorted ascending by `(room_id, channel_id)` (`lock_channel_pg`,
//!    `lock_channels_pg`, `lock_room_channels_pg`, `FOR NO KEY UPDATE`)
//! 3. Child tables (`messages`, `deliveries`, `tasks`, `members`, `member_groups`, `room_events`, ...)

use conflua_domain::domain_error::DomainError;
use sqlx::{PgPool, Postgres, Sqlite, SqlitePool, Transaction};

use super::map_sqlx_error;

pub const PG_WRITE_LOCK_TIMEOUT_SQL: &str = "SET LOCAL lock_timeout = '30s'";
pub const PG_WRITE_STATEMENT_TIMEOUT_SQL: &str = "SET LOCAL statement_timeout = '60s'";
pub const PG_LEASE_LOCK_TIMEOUT_SQL: &str = "SET LOCAL lock_timeout = '5s'";
pub const PG_LEASE_STATEMENT_TIMEOUT_SQL: &str = "SET LOCAL statement_timeout = '10s'";

pub const PG_LOCK_WORKSPACE_SQL: &str = "SELECT pg_advisory_xact_lock(\
    hashtextextended('conflua:workspace:' || current_schema() || ':' || $1, 0)\
)";

pub const PG_LOCK_ROOM_SQL: &str = "SELECT id FROM rooms WHERE id = $1 FOR NO KEY UPDATE";

pub const PG_LOCK_CHANNEL_SQL: &str =
    "SELECT id FROM channels WHERE room_id = $1 AND id = $2 FOR NO KEY UPDATE";

pub const PG_LOCK_CHANNELS_SQL: &str = "SELECT room_id, id FROM channels \
    WHERE (room_id, id) IN (SELECT * FROM UNNEST($1::text[], $2::text[])) \
    ORDER BY room_id ASC, id ASC \
    FOR NO KEY UPDATE";

pub const PG_LOCK_ROOM_CHANNELS_SQL: &str = "SELECT id FROM channels \
    WHERE room_id = $1 AND NOT is_deleted \
    ORDER BY room_id ASC, id ASC \
    FOR NO KEY UPDATE";

/// Begin a short SQLite write transaction (`BEGIN IMMEDIATE`).
pub async fn begin_sqlite_write(pool: &SqlitePool) -> Result<Transaction<'_, Sqlite>, DomainError> {
    crate::pool::begin_sqlite_write(pool)
        .await
        .map_err(map_sqlx_error)
}

/// Apply standard PostgreSQL write transaction timeout guardrails (`lock_timeout = 30s`,
/// `statement_timeout = 60s`).
pub async fn configure_pg_write_tx(tx: &mut Transaction<'_, Postgres>) -> Result<(), DomainError> {
    sqlx::query(PG_WRITE_LOCK_TIMEOUT_SQL)
        .execute(&mut **tx)
        .await
        .map_err(map_sqlx_error)?;
    sqlx::query(PG_WRITE_STATEMENT_TIMEOUT_SQL)
        .execute(&mut **tx)
        .await
        .map_err(map_sqlx_error)?;
    Ok(())
}

/// Begin a PostgreSQL write transaction with standard timeout guardrails applied.
pub async fn begin_pg_write(pool: &PgPool) -> Result<Transaction<'_, Postgres>, DomainError> {
    let mut tx = pool.begin().await.map_err(map_sqlx_error)?;
    configure_pg_write_tx(&mut tx).await?;
    Ok(tx)
}

/// Apply short PostgreSQL lease transaction timeout guardrails (`lock_timeout = 5s`,
/// `statement_timeout = 10s`).
pub async fn configure_pg_lease_tx(tx: &mut Transaction<'_, Postgres>) -> Result<(), DomainError> {
    sqlx::query(PG_LEASE_LOCK_TIMEOUT_SQL)
        .execute(&mut **tx)
        .await
        .map_err(map_sqlx_error)?;
    sqlx::query(PG_LEASE_STATEMENT_TIMEOUT_SQL)
        .execute(&mut **tx)
        .await
        .map_err(map_sqlx_error)?;
    Ok(())
}

/// Begin a short PostgreSQL lease transaction with tight timeout guardrails applied.
pub async fn begin_pg_lease(pool: &PgPool) -> Result<Transaction<'_, Postgres>, DomainError> {
    let mut tx = pool.begin().await.map_err(map_sqlx_error)?;
    configure_pg_lease_tx(&mut tx).await?;
    Ok(tx)
}

/// Level 0 lock: serialize workspace creation/mutation in the active schema.
pub async fn lock_workspace_pg(
    tx: &mut Transaction<'_, Postgres>,
    workspace_identity: &str,
) -> Result<(), DomainError> {
    sqlx::query(PG_LOCK_WORKSPACE_SQL)
        .bind(workspace_identity)
        .execute(&mut **tx)
        .await
        .map_err(map_sqlx_error)?;
    Ok(())
}

/// Level 1 lock: acquire a `FOR NO KEY UPDATE` row lock on a room.
pub async fn lock_room_pg(
    tx: &mut Transaction<'_, Postgres>,
    room_id: &str,
) -> Result<(), DomainError> {
    sqlx::query(PG_LOCK_ROOM_SQL)
        .bind(room_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(map_sqlx_error)?;
    Ok(())
}

/// Level 2 lock: acquire a `FOR NO KEY UPDATE` row lock on a single channel.
pub async fn lock_channel_pg(
    tx: &mut Transaction<'_, Postgres>,
    room_id: &str,
    channel_id: &str,
) -> Result<(), DomainError> {
    sqlx::query(PG_LOCK_CHANNEL_SQL)
        .bind(room_id)
        .bind(channel_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(map_sqlx_error)?;
    Ok(())
}

/// Sort and deduplicate `(room_id, channel_id)` lock targets into canonical ascending order.
pub fn sort_dedup_channel_targets(targets: &[(String, String)]) -> Vec<(String, String)> {
    let mut ordered: Vec<(String, String)> = targets.to_vec();
    ordered.sort();
    ordered.dedup();
    ordered
}

/// Level 2 lock: acquire `FOR NO KEY UPDATE` locks on multiple channels in ascending
/// `(room_id, channel_id)` order to prevent cross-channel deadlocks.
pub async fn lock_channels_pg(
    tx: &mut Transaction<'_, Postgres>,
    targets: &[(String, String)],
) -> Result<(), DomainError> {
    let ordered = sort_dedup_channel_targets(targets);
    if ordered.is_empty() {
        return Ok(());
    }
    let room_ids: Vec<&str> = ordered.iter().map(|(r, _)| r.as_str()).collect();
    let channel_ids: Vec<&str> = ordered.iter().map(|(_, c)| c.as_str()).collect();
    sqlx::query(PG_LOCK_CHANNELS_SQL)
        .bind(&room_ids)
        .bind(&channel_ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(map_sqlx_error)?;
    Ok(())
}

/// Level 2 lock: acquire `FOR NO KEY UPDATE` locks on all non-deleted channels of a room
/// in ascending `(room_id, id)` order.
pub async fn lock_room_channels_pg(
    tx: &mut Transaction<'_, Postgres>,
    room_id: &str,
) -> Result<(), DomainError> {
    sqlx::query(PG_LOCK_ROOM_CHANNELS_SQL)
        .bind(room_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(map_sqlx_error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_lock_targets_are_sorted_and_deduplicated() {
        let targets = vec![
            ("r2".to_string(), "c2".to_string()),
            ("r1".to_string(), "c9".to_string()),
            ("r1".to_string(), "c1".to_string()),
            ("r2".to_string(), "c2".to_string()),
            ("r1".to_string(), "c1".to_string()),
        ];
        let ordered = sort_dedup_channel_targets(&targets);
        assert_eq!(
            ordered,
            vec![
                ("r1".to_string(), "c1".to_string()),
                ("r1".to_string(), "c9".to_string()),
                ("r2".to_string(), "c2".to_string()),
            ]
        );
    }

    #[test]
    fn pg_lock_and_timeout_sql_match_expected_contracts() {
        assert_eq!(PG_WRITE_LOCK_TIMEOUT_SQL, "SET LOCAL lock_timeout = '30s'");
        assert_eq!(
            PG_WRITE_STATEMENT_TIMEOUT_SQL,
            "SET LOCAL statement_timeout = '60s'"
        );
        assert_eq!(PG_LEASE_LOCK_TIMEOUT_SQL, "SET LOCAL lock_timeout = '5s'");
        assert_eq!(
            PG_LEASE_STATEMENT_TIMEOUT_SQL,
            "SET LOCAL statement_timeout = '10s'"
        );
        assert!(PG_LOCK_WORKSPACE_SQL.contains("pg_advisory_xact_lock"));
        assert!(PG_LOCK_WORKSPACE_SQL.contains("hashtextextended"));
        assert!(PG_LOCK_WORKSPACE_SQL.contains("current_schema()"));
        assert!(PG_LOCK_ROOM_SQL.contains("FOR NO KEY UPDATE"));
        assert!(PG_LOCK_CHANNEL_SQL.contains("FOR NO KEY UPDATE"));
        assert!(PG_LOCK_CHANNELS_SQL.contains("ORDER BY room_id ASC, id ASC"));
        assert!(PG_LOCK_CHANNELS_SQL.contains("FOR NO KEY UPDATE"));
        assert!(PG_LOCK_ROOM_CHANNELS_SQL.contains("ORDER BY room_id ASC, id ASC"));
        assert!(PG_LOCK_ROOM_CHANNELS_SQL.contains("FOR NO KEY UPDATE"));
    }
}
