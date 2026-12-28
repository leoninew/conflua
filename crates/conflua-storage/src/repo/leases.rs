//! Short-transaction `dispatch_leases` table operations aligned with `develop` `lock.py`.

use chrono::{Duration, Utc};
use conflua_domain::domain_error::DomainError;

use super::locks::{begin_pg_lease, begin_sqlite_write};
use super::{format_ts, map_sqlx_error, Storage};
use crate::pool::DbPool;

pub const PG_ACQUIRE_LEASE_SQL: &str = "\
INSERT INTO dispatch_leases (scope, owner_id, acquired_at, renewed_at, expires_at) \
VALUES (\
    $1, \
    $2, \
    statement_timestamp(), \
    statement_timestamp(), \
    statement_timestamp() + make_interval(secs => $3)\
) \
ON CONFLICT (scope) DO UPDATE \
SET owner_id = EXCLUDED.owner_id, \
    acquired_at = EXCLUDED.acquired_at, \
    renewed_at = EXCLUDED.renewed_at, \
    expires_at = EXCLUDED.expires_at, \
    updated_at = statement_timestamp() \
WHERE dispatch_leases.owner_id = EXCLUDED.owner_id \
   OR dispatch_leases.expires_at <= statement_timestamp() \
RETURNING owner_id";

pub const PG_RENEW_LEASE_SQL: &str = "\
UPDATE dispatch_leases \
SET renewed_at = statement_timestamp(), \
    expires_at = statement_timestamp() + make_interval(secs => $3), \
    updated_at = statement_timestamp() \
WHERE scope = $1 \
  AND owner_id = $2 \
  AND expires_at > statement_timestamp() \
RETURNING owner_id";

pub const PG_RELEASE_LEASE_SQL: &str = "\
DELETE FROM dispatch_leases \
WHERE scope = $1 \
  AND owner_id = $2";

fn validate_lease_args<'a>(
    scope: &'a str,
    owner_id: &'a str,
    ttl_secs: Option<f64>,
) -> Result<(&'a str, &'a str), DomainError> {
    let normalized_scope = scope.trim();
    if normalized_scope.is_empty() {
        return Err(DomainError::invalid_input(
            "invalid_lease_scope",
            "Dispatch lease scope must not be empty",
        ));
    }
    let normalized_owner = owner_id.trim();
    if normalized_owner.is_empty() {
        return Err(DomainError::invalid_input(
            "invalid_lease_owner",
            "Dispatch lease owner_id must not be empty",
        ));
    }
    if let Some(ttl) = ttl_secs {
        if !ttl.is_finite() || ttl <= 0.0 {
            return Err(DomainError::invalid_input(
                "invalid_lease_ttl",
                "Dispatch lease ttl_secs must be positive",
            ));
        }
    }
    Ok((normalized_scope, normalized_owner))
}

fn sqlite_lease_timestamps(ttl_secs: f64) -> (String, String) {
    let now = Utc::now();
    let micros = (ttl_secs * 1_000_000.0).round() as i64;
    let expires_at = now + Duration::microseconds(micros.max(1));
    (format_ts(now), format_ts(expires_at))
}

impl Storage {
    /// Atomically acquire (or take over an expired) dispatch lease inside a short transaction.
    pub async fn acquire_dispatch_lease(
        &self,
        scope: &str,
        owner_id: &str,
        ttl_secs: f64,
    ) -> Result<bool, DomainError> {
        let (scope, owner_id) = validate_lease_args(scope, owner_id, Some(ttl_secs))?;
        match &self.pool {
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_lease(p).await?;
                let acquired: Option<String> = sqlx::query_scalar(PG_ACQUIRE_LEASE_SQL)
                    .bind(scope)
                    .bind(owner_id)
                    .bind(ttl_secs)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
                Ok(acquired.is_some())
            }
            DbPool::Sqlite(p) => {
                let (now_str, expires_str) = sqlite_lease_timestamps(ttl_secs);
                let mut tx = begin_sqlite_write(p).await?;
                let acquired: Option<String> = sqlx::query_scalar(
                    "INSERT INTO dispatch_leases (scope, owner_id, acquired_at, renewed_at, expires_at)
                     VALUES (?, ?, ?, ?, ?)
                     ON CONFLICT (scope) DO UPDATE
                     SET owner_id = excluded.owner_id,
                         acquired_at = excluded.acquired_at,
                         renewed_at = excluded.renewed_at,
                         expires_at = excluded.expires_at,
                         updated_at = ?
                     WHERE dispatch_leases.owner_id = excluded.owner_id
                        OR dispatch_leases.expires_at <= ?
                     RETURNING owner_id",
                )
                .bind(scope)
                .bind(owner_id)
                .bind(&now_str)
                .bind(&now_str)
                .bind(&expires_str)
                .bind(&now_str)
                .bind(&now_str)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
                Ok(acquired.is_some())
            }
        }
    }

    /// Renew an unexpired dispatch lease currently held by `owner_id` inside a short transaction.
    pub async fn renew_dispatch_lease(
        &self,
        scope: &str,
        owner_id: &str,
        ttl_secs: f64,
    ) -> Result<bool, DomainError> {
        let (scope, owner_id) = validate_lease_args(scope, owner_id, Some(ttl_secs))?;
        match &self.pool {
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_lease(p).await?;
                let renewed: Option<String> = sqlx::query_scalar(PG_RENEW_LEASE_SQL)
                    .bind(scope)
                    .bind(owner_id)
                    .bind(ttl_secs)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
                Ok(renewed.is_some())
            }
            DbPool::Sqlite(p) => {
                let (now_str, expires_str) = sqlite_lease_timestamps(ttl_secs);
                let mut tx = begin_sqlite_write(p).await?;
                let renewed: Option<String> = sqlx::query_scalar(
                    "UPDATE dispatch_leases
                     SET renewed_at = ?,
                         expires_at = ?,
                         updated_at = ?
                     WHERE scope = ?
                       AND owner_id = ?
                       AND expires_at > ?
                     RETURNING owner_id",
                )
                .bind(&now_str)
                .bind(&expires_str)
                .bind(&now_str)
                .bind(scope)
                .bind(owner_id)
                .bind(&now_str)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
                Ok(renewed.is_some())
            }
        }
    }

    /// Release a dispatch lease if currently owned by `owner_id` (idempotent no-op otherwise).
    pub async fn release_dispatch_lease(
        &self,
        scope: &str,
        owner_id: &str,
    ) -> Result<(), DomainError> {
        let (scope, owner_id) = validate_lease_args(scope, owner_id, None)?;
        match &self.pool {
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_lease(p).await?;
                sqlx::query(PG_RELEASE_LEASE_SQL)
                    .bind(scope)
                    .bind(owner_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
                Ok(())
            }
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                sqlx::query("DELETE FROM dispatch_leases WHERE scope = ? AND owner_id = ?")
                    .bind(scope)
                    .bind(owner_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pg_lease_sql_matches_develop_semantics() {
        assert!(PG_ACQUIRE_LEASE_SQL.contains("statement_timestamp()"));
        assert!(PG_ACQUIRE_LEASE_SQL.contains("make_interval(secs => $3)"));
        assert!(PG_ACQUIRE_LEASE_SQL.contains("ON CONFLICT (scope) DO UPDATE"));
        assert!(PG_ACQUIRE_LEASE_SQL.contains("dispatch_leases.owner_id = EXCLUDED.owner_id"));
        assert!(
            PG_ACQUIRE_LEASE_SQL.contains("dispatch_leases.expires_at <= statement_timestamp()")
        );
        assert!(PG_ACQUIRE_LEASE_SQL.contains("RETURNING owner_id"));

        assert!(PG_RENEW_LEASE_SQL.contains("statement_timestamp()"));
        assert!(PG_RENEW_LEASE_SQL.contains("make_interval(secs => $3)"));
        assert!(PG_RENEW_LEASE_SQL.contains("expires_at > statement_timestamp()"));
        assert!(PG_RENEW_LEASE_SQL.contains("RETURNING owner_id"));

        assert!(PG_RELEASE_LEASE_SQL.contains("DELETE FROM dispatch_leases"));
        assert!(PG_RELEASE_LEASE_SQL.contains("scope = $1"));
        assert!(PG_RELEASE_LEASE_SQL.contains("owner_id = $2"));
    }
}
