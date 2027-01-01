use serde::{Deserialize, Serialize};
use sqlx::{Connection, PgPool, Row, SqlitePool};
use tracing::info;

use crate::pool::{
    open_postgres_pool, open_sqlite_pool, DbBackend, DEFAULT_POSTGRES_MAX_CONNECTIONS,
    DEFAULT_SQLITE_BUSY_TIMEOUT_MS, DEFAULT_SQLITE_MAX_CONNECTIONS,
};
use crate::sql_split::split_sql_statements;
use crate::url::{validate_postgresql_schema, ParsedDatabaseUrl};
use crate::StorageError;

#[derive(Debug, Clone, Copy)]
pub struct MigrationStep {
    pub revision: &'static str,
    pub down_revision: Option<&'static str>,
    pub sql: &'static str,
}

/// SQLite migrations matching `migrations/sqlite/versions/*.py` revision IDs verbatim.
pub const SQLITE_MIGRATIONS: &[MigrationStep] = &[
    MigrationStep {
        revision: "relax_session_runtime_20261129",
        down_revision: None,
        sql: include_str!("../../../migrations/sqlite/sql/0001_baseline/01_schema.up.sql"),
    },
    MigrationStep {
        revision: "sqlite_channel_tasks_20261202",
        down_revision: Some("relax_session_runtime_20261129"),
        sql: include_str!("../../../migrations/sqlite/sql/0002_channel_tasks/01_tasks.up.sql"),
    },
    MigrationStep {
        revision: "sqlite_task_timing_20261203",
        down_revision: Some("sqlite_channel_tasks_20261202"),
        sql: include_str!("../../../migrations/sqlite/sql/0003_task_timing/01_task_timing.up.sql"),
    },
    MigrationStep {
        revision: "sqlite_channel_base_branch_20261215",
        down_revision: Some("sqlite_task_timing_20261203"),
        sql: include_str!(
            "../../../migrations/sqlite/sql/0004_channel_base_branch/01_channel_base_branch.up.sql"
        ),
    },
    MigrationStep {
        revision: "sqlite_dispatch_leases_20261228",
        down_revision: Some("sqlite_channel_base_branch_20261215"),
        sql: include_str!(
            "../../../migrations/sqlite/sql/0005_dispatch_leases/01_dispatch_leases.up.sql"
        ),
    },
    MigrationStep {
        revision: "sqlite_external_session_inbox_20261230",
        down_revision: Some("sqlite_dispatch_leases_20261228"),
        sql: include_str!(
            "../../../migrations/sqlite/sql/0006_external_session_inbox/01_external_session_inbox.up.sql"
        ),
    },
    MigrationStep {
        revision: "sqlite_perf_indexes_20261231",
        down_revision: Some("sqlite_external_session_inbox_20261230"),
        sql: include_str!(
            "../../../migrations/sqlite/sql/0007_perf_indexes/01_perf_indexes.up.sql"
        ),
    },
    MigrationStep {
        revision: "sqlite_session_reasoning_effort_20261231",
        down_revision: Some("sqlite_perf_indexes_20261231"),
        sql: include_str!(
            "../../../migrations/sqlite/sql/0008_session_reasoning_effort/01_session_reasoning_effort.up.sql"
        ),
    },
    MigrationStep {
        revision: "sqlite_cross_channel_message_sender_20270101",
        down_revision: Some("sqlite_session_reasoning_effort_20261231"),
        sql: include_str!(
            "../../../migrations/sqlite/sql/0009_cross_channel_message_sender/01_cross_channel_message_sender.up.sql"
        ),
    },
    MigrationStep {
        revision: "sqlite_room_kind_and_direct_chat_20270102",
        down_revision: Some("sqlite_cross_channel_message_sender_20270101"),
        sql: include_str!(
            "../../../migrations/sqlite/sql/0010_room_kind_and_direct_chat/01_room_kind.up.sql"
        ),
    },
    MigrationStep {
        revision: "sqlite_direct_chat_channel_state_20270102",
        down_revision: Some("sqlite_room_kind_and_direct_chat_20270102"),
        sql: include_str!(
            "../../../migrations/sqlite/sql/0011_direct_chat_channel_state/01_direct_chat_channel_state.up.sql"
        ),
    },
];

/// PostgreSQL migrations matching `migrations/postgresql/versions/*.py` revision IDs verbatim.
pub const POSTGRESQL_MIGRATIONS: &[MigrationStep] = &[
    MigrationStep {
        revision: "postgresql_baseline_20261201",
        down_revision: None,
        sql: include_str!("../../../migrations/postgresql/sql/0001_baseline/01_schema.up.sql"),
    },
    MigrationStep {
        revision: "postgresql_tasks_20261202",
        down_revision: Some("postgresql_baseline_20261201"),
        sql: include_str!("../../../migrations/postgresql/sql/0002_channel_tasks/01_tasks.up.sql"),
    },
    MigrationStep {
        revision: "postgresql_task_timing_20261203",
        down_revision: Some("postgresql_tasks_20261202"),
        sql: include_str!(
            "../../../migrations/postgresql/sql/0003_task_timing/01_task_timing.up.sql"
        ),
    },
    MigrationStep {
        revision: "postgresql_channel_base_branch_20261215",
        down_revision: Some("postgresql_task_timing_20261203"),
        sql: include_str!(
            "../../../migrations/postgresql/sql/0004_channel_base_branch/01_channel_base_branch.up.sql"
        ),
    },
    MigrationStep {
        revision: "postgresql_dispatch_leases_20261228",
        down_revision: Some("postgresql_channel_base_branch_20261215"),
        sql: include_str!(
            "../../../migrations/postgresql/sql/0005_dispatch_leases/01_dispatch_leases.up.sql"
        ),
    },
    MigrationStep {
        revision: "postgresql_external_session_inbox_20261230",
        down_revision: Some("postgresql_dispatch_leases_20261228"),
        sql: include_str!(
            "../../../migrations/postgresql/sql/0006_external_session_inbox/01_external_session_inbox.up.sql"
        ),
    },
    MigrationStep {
        revision: "postgresql_perf_indexes_20261231",
        down_revision: Some("postgresql_external_session_inbox_20261230"),
        sql: include_str!(
            "../../../migrations/postgresql/sql/0007_perf_indexes/01_perf_indexes.up.sql"
        ),
    },
    MigrationStep {
        revision: "postgresql_session_reasoning_effort_20261231",
        down_revision: Some("postgresql_perf_indexes_20261231"),
        sql: include_str!(
            "../../../migrations/postgresql/sql/0008_session_reasoning_effort/01_session_reasoning_effort.up.sql"
        ),
    },
    MigrationStep {
        revision: "postgresql_cross_channel_message_sender_20270101",
        down_revision: Some("postgresql_session_reasoning_effort_20261231"),
        sql: include_str!(
            "../../../migrations/postgresql/sql/0009_cross_channel_message_sender/01_cross_channel_message_sender.up.sql"
        ),
    },
    MigrationStep {
        revision: "postgresql_room_kind_and_direct_chat_20270102",
        down_revision: Some("postgresql_cross_channel_message_sender_20270101"),
        sql: include_str!(
            "../../../migrations/postgresql/sql/0010_room_kind_and_direct_chat/01_room_kind.up.sql"
        ),
    },
    MigrationStep {
        revision: "postgresql_direct_chat_channel_state_20270102",
        down_revision: Some("postgresql_room_kind_and_direct_chat_20270102"),
        sql: include_str!(
            "../../../migrations/postgresql/sql/0011_direct_chat_channel_state/01_direct_chat_channel_state.up.sql"
        ),
    },
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationResult {
    pub backend: String,
    pub status: String,
}

impl MigrationResult {
    pub fn migrated(backend: DbBackend) -> Self {
        Self {
            backend: backend.as_str().to_string(),
            status: "migrated".to_string(),
        }
    }
}

fn pending_steps<'a>(
    all: &'a [MigrationStep],
    current_revision: Option<&str>,
) -> Result<&'a [MigrationStep], StorageError> {
    match current_revision {
        None => Ok(all),
        Some(rev) => {
            let idx = all
                .iter()
                .position(|step| step.revision == rev)
                .ok_or_else(|| {
                    StorageError::MigrationFailed(format!(
                        "Unknown database migration revision: {rev}"
                    ))
                })?;
            Ok(&all[idx + 1..])
        }
    }
}

/// Apply pending SQLite migrations while maintaining `alembic_version`.
///
/// When pending steps exist, `PRAGMA foreign_keys = OFF` is applied on a dedicated connection
/// outside the migration transaction (so table rebuilds such as `0009` can drop and rename
/// referenced tables), `PRAGMA foreign_key_check` asserts zero violations before commit, and
/// `PRAGMA foreign_keys = ON` is always restored afterwards regardless of outcome.
pub async fn migrate_sqlite(pool: &SqlitePool) -> Result<MigrationResult, StorageError> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;

    let has_alembic: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name='alembic_version' LIMIT 1",
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;

    let precheck_rev: Option<String> = if has_alembic.is_some() {
        let rows = sqlx::query("SELECT version_num FROM alembic_version")
            .fetch_all(&mut *conn)
            .await
            .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;
        if rows.len() > 1 {
            return Err(StorageError::MigrationFailed(
                "Multiple rows found in alembic_version table".into(),
            ));
        }
        rows.first()
            .map(|row| {
                row.try_get::<String, _>("version_num")
                    .map_err(|err| StorageError::MigrationFailed(err.to_string()))
            })
            .transpose()?
    } else {
        None
    };

    if pending_steps(SQLITE_MIGRATIONS, precheck_rev.as_deref())?.is_empty() {
        return Ok(MigrationResult::migrated(DbBackend::Sqlite));
    }

    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&mut *conn)
        .await
        .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;

    let mig_result: Result<(), StorageError> = async {
        let mut tx = conn
            .begin()
            .await
            .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;

        let tx_result: Result<(), StorageError> = async {
            sqlx::query(
                "CREATE TABLE IF NOT EXISTS alembic_version (
                    version_num VARCHAR(255) NOT NULL,
                    CONSTRAINT alembic_version_pkc PRIMARY KEY (version_num)
                )",
            )
            .execute(&mut *tx)
            .await
            .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;

            let rows = sqlx::query("SELECT version_num FROM alembic_version")
                .fetch_all(&mut *tx)
                .await
                .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;

            if rows.len() > 1 {
                return Err(StorageError::MigrationFailed(
                    "Multiple rows found in alembic_version table".into(),
                ));
            }

            let current_rev: Option<String> = rows
                .first()
                .map(|row| {
                    row.try_get::<String, _>("version_num")
                        .map_err(|err| StorageError::MigrationFailed(err.to_string()))
                })
                .transpose()?;

            let steps = pending_steps(SQLITE_MIGRATIONS, current_rev.as_deref())?;
            for step in steps {
                info!(
                    revision = step.revision,
                    backend = "sqlite",
                    "applying migration"
                );
                for statement in split_sql_statements(step.sql) {
                    sqlx::query(&statement)
                        .execute(&mut *tx)
                        .await
                        .map_err(|err| {
                            StorageError::MigrationFailed(format!(
                                "SQLite migration {} failed: {err}",
                                step.revision
                            ))
                        })?;
                }
                sqlx::query("DELETE FROM alembic_version")
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;
                sqlx::query("INSERT INTO alembic_version (version_num) VALUES (?)")
                    .bind(step.revision)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;
            }

            if !steps.is_empty() {
                let fk_rows = sqlx::query("PRAGMA foreign_key_check")
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;
                if !fk_rows.is_empty() {
                    let details: Vec<String> = fk_rows
                        .iter()
                        .map(|r| {
                            let table: String = r.try_get("table").unwrap_or_default();
                            let rowid: Option<i64> = r.try_get("rowid").ok();
                            let parent: String = r.try_get("parent").unwrap_or_default();
                            let fkid: Option<i64> = r.try_get("fkid").ok();
                            format!("{table}(rowid={rowid:?}) -> {parent}(fkid={fkid:?})")
                        })
                        .collect();
                    return Err(StorageError::MigrationFailed(format!(
                        "SQLite foreign_key_check failed with {} violation(s): {}",
                        fk_rows.len(),
                        details.join(", ")
                    )));
                }
            }

            Ok(())
        }
        .await;

        match tx_result {
            Ok(()) => tx
                .commit()
                .await
                .map_err(|err| StorageError::MigrationFailed(err.to_string())),
            Err(err) => {
                let _ = tx.rollback().await;
                Err(err)
            }
        }
    }
    .await;

    let restore_result = sqlx::query("PRAGMA foreign_keys = ON")
        .execute(&mut *conn)
        .await
        .map_err(|err| StorageError::MigrationFailed(err.to_string()));

    mig_result?;
    restore_result?;

    Ok(MigrationResult::migrated(DbBackend::Sqlite))
}

/// Apply pending PostgreSQL migrations while maintaining `<schema>.alembic_version`.
pub async fn migrate_postgres(
    pool: &PgPool,
    schema: &str,
) -> Result<MigrationResult, StorageError> {
    let valid_schema = validate_postgresql_schema(schema)?;
    let mut tx = pool
        .begin()
        .await
        .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;

    sqlx::query(&format!("SET LOCAL search_path TO \"{valid_schema}\""))
        .execute(&mut *tx)
        .await
        .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;

    sqlx::query(&format!(
        "CREATE TABLE IF NOT EXISTS \"{valid_schema}\".alembic_version (
            version_num VARCHAR(255) NOT NULL,
            CONSTRAINT alembic_version_pkc PRIMARY KEY (version_num)
        )"
    ))
    .execute(&mut *tx)
    .await
    .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;

    let rows = sqlx::query(&format!(
        "SELECT version_num FROM \"{valid_schema}\".alembic_version"
    ))
    .fetch_all(&mut *tx)
    .await
    .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;

    if rows.len() > 1 {
        return Err(StorageError::MigrationFailed(
            "Multiple rows found in alembic_version table".into(),
        ));
    }

    let current_rev: Option<String> = rows
        .first()
        .map(|row| {
            row.try_get::<String, _>("version_num")
                .map_err(|err| StorageError::MigrationFailed(err.to_string()))
        })
        .transpose()?;

    let steps = pending_steps(POSTGRESQL_MIGRATIONS, current_rev.as_deref())?;
    if !steps.is_empty() {
        // Alembic creates version_num as varchar(32); revision 0004 is 39 chars long.
        sqlx::query(&format!(
            "ALTER TABLE \"{valid_schema}\".alembic_version ALTER COLUMN version_num TYPE varchar(255)"
        ))
        .execute(&mut *tx)
        .await
        .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;
    }

    for step in steps {
        info!(
            revision = step.revision,
            backend = "postgresql",
            "applying migration"
        );
        for statement in split_sql_statements(step.sql) {
            sqlx::query(&statement)
                .execute(&mut *tx)
                .await
                .map_err(|err| {
                    StorageError::MigrationFailed(format!(
                        "PostgreSQL migration {} failed: {err}",
                        step.revision
                    ))
                })?;
        }
        sqlx::query(&format!("DELETE FROM \"{valid_schema}\".alembic_version"))
            .execute(&mut *tx)
            .await
            .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;
        sqlx::query(&format!(
            "INSERT INTO \"{valid_schema}\".alembic_version (version_num) VALUES ($1)"
        ))
        .bind(step.revision)
        .execute(&mut *tx)
        .await
        .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;
    }

    tx.commit()
        .await
        .map_err(|err| StorageError::MigrationFailed(err.to_string()))?;

    Ok(MigrationResult::migrated(DbBackend::Postgres))
}

/// Connect to the configured database URL and apply all pending SQL-first migrations.
pub async fn migrate_database_from_url(
    parsed: &ParsedDatabaseUrl,
    sqlite_busy_timeout_ms: Option<u64>,
    postgresql_schema: &str,
    connect_timeout_secs: u64,
) -> Result<MigrationResult, StorageError> {
    let busy_timeout = sqlite_busy_timeout_ms.unwrap_or(DEFAULT_SQLITE_BUSY_TIMEOUT_MS);
    match parsed {
        ParsedDatabaseUrl::Sqlite { file_path, .. } => {
            let pool = open_sqlite_pool(
                file_path.as_deref(),
                busy_timeout,
                DEFAULT_SQLITE_MAX_CONNECTIONS,
            )
            .await
            .map_err(|err| StorageError::MigrationFailed(parsed.redact(&err.to_string())))?;
            let result = migrate_sqlite(&pool)
                .await
                .map_err(|err| StorageError::MigrationFailed(parsed.redact(&err.to_string())));
            pool.close().await;
            result
        }
        ParsedDatabaseUrl::Postgres { url, .. } => {
            let pool =
                open_postgres_pool(url, connect_timeout_secs, DEFAULT_POSTGRES_MAX_CONNECTIONS)
                    .await
                    .map_err(|err| {
                        StorageError::MigrationFailed(parsed.redact(&err.to_string()))
                    })?;
            let result = migrate_postgres(&pool, postgresql_schema)
                .await
                .map_err(|err| StorageError::MigrationFailed(parsed.redact(&err.to_string())));
            pool.close().await;
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn sqlite_fresh_migrate_and_idempotent_rerun() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("conflua.db");
        let pool = open_sqlite_pool(Some(&db_path), DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 4)
            .await
            .unwrap();

        // First run: creates schema from scratch
        let first = migrate_sqlite(&pool).await.unwrap();
        assert_eq!(first.backend, "sqlite");
        assert_eq!(first.status, "migrated");

        // Verify exact Alembic head revision
        let rev: String = sqlx::query_scalar("SELECT version_num FROM alembic_version")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rev, "sqlite_direct_chat_channel_state_20270102");

        // Verify PRAGMAs
        let journal_mode: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
        let synchronous: i64 = sqlx::query_scalar("PRAGMA synchronous")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(synchronous, 1);
        let temp_store: i64 = sqlx::query_scalar("PRAGMA temp_store")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(temp_store, 2);
        let cache_size: i64 = sqlx::query_scalar("PRAGMA cache_size")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(cache_size, -16000);
        let foreign_keys: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(foreign_keys, 1);
        let busy_timeout: i64 = sqlx::query_scalar("PRAGMA busy_timeout")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(busy_timeout, DEFAULT_SQLITE_BUSY_TIMEOUT_MS as i64);

        // Verify expected columns from migrations 0002..0004
        let task_cols: Vec<String> = sqlx::query("PRAGMA table_info(tasks)")
            .fetch_all(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.get::<String, _>("name"))
            .collect();
        assert!(task_cols.contains(&"started_at".to_string()));
        assert!(task_cols.contains(&"finished_at".to_string()));

        let channel_cols: Vec<String> = sqlx::query("PRAGMA table_info(channels)")
            .fetch_all(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.get::<String, _>("name"))
            .collect();
        assert!(channel_cols.contains(&"base_branch".to_string()));

        let lease_cols: Vec<String> = sqlx::query("PRAGMA table_info(dispatch_leases)")
            .fetch_all(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.get::<String, _>("name"))
            .collect();
        assert!(lease_cols.contains(&"scope".to_string()));
        assert!(lease_cols.contains(&"owner_id".to_string()));
        assert!(lease_cols.contains(&"expires_at".to_string()));

        // Verify expected columns & partial index from migration 0006
        let member_cols: Vec<String> = sqlx::query("PRAGMA table_info(members)")
            .fetch_all(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.get::<String, _>("name"))
            .collect();
        assert!(member_cols.contains(&"hosting_mode".to_string()));
        assert!(member_cols.contains(&"last_external_seen_at".to_string()));

        let delivery_cols: Vec<String> = sqlx::query("PRAGMA table_info(deliveries)")
            .fetch_all(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.get::<String, _>("name"))
            .collect();
        assert!(delivery_cols.contains(&"delivery_mode".to_string()));

        let has_pull_idx: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='deliveries_pull_inbox'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(has_pull_idx, 1);

        // Verify performance indexes from migration 0007
        for idx_name in [
            "channels_id",
            "messages_active_channel_seq",
            "deliveries_active_status_message",
            "room_events_channel_clear",
        ] {
            let exists: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name=?",
            )
            .bind(idx_name)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(exists, 1, "missing 0007 index {idx_name}");
        }

        // Second run: idempotent
        let second = migrate_sqlite(&pool).await.unwrap();
        assert_eq!(second.status, "migrated");
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM alembic_version")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 1);

        pool.close().await;
    }

    #[tokio::test]
    async fn sqlite_incremental_upgrade_from_0001_baseline() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("upgrade.db");
        let pool = open_sqlite_pool(Some(&db_path), DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 2)
            .await
            .unwrap();

        // Simulate existing database stamped at 0001_baseline
        sqlx::query("CREATE TABLE alembic_version (version_num VARCHAR(32) NOT NULL PRIMARY KEY)")
            .execute(&pool)
            .await
            .unwrap();
        for stmt in split_sql_statements(SQLITE_MIGRATIONS[0].sql) {
            sqlx::query(&stmt).execute(&pool).await.unwrap();
        }
        sqlx::query("INSERT INTO alembic_version (version_num) VALUES (?)")
            .bind(SQLITE_MIGRATIONS[0].revision)
            .execute(&pool)
            .await
            .unwrap();

        migrate_sqlite(&pool).await.unwrap();

        let rev: String = sqlx::query_scalar("SELECT version_num FROM alembic_version")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rev, "sqlite_direct_chat_channel_state_20270102");

        let has_tasks: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='tasks'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(has_tasks, 1);

        let has_leases: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='dispatch_leases'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(has_leases, 1);

        pool.close().await;
    }

    #[tokio::test]
    async fn sqlite_incremental_upgrade_from_0005_preserves_existing_rows_with_defaults() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("upgrade-0005.db");
        let pool = open_sqlite_pool(Some(&db_path), DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 2)
            .await
            .unwrap();

        // Simulate existing database stamped at 0005_dispatch_leases with pre-existing rows.
        sqlx::query("CREATE TABLE alembic_version (version_num VARCHAR(255) NOT NULL PRIMARY KEY)")
            .execute(&pool)
            .await
            .unwrap();
        for step in &SQLITE_MIGRATIONS[..5] {
            for stmt in split_sql_statements(step.sql) {
                sqlx::query(&stmt).execute(&pool).await.unwrap();
            }
        }
        sqlx::query("INSERT INTO alembic_version (version_num) VALUES (?)")
            .bind("sqlite_dispatch_leases_20261228")
            .execute(&pool)
            .await
            .unwrap();

        sqlx::query(
            "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, is_deleted)
             VALUES ('r1', '/tmp/ws', '/tmp/ws', 'Room 1', '', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO channels (id, room_id, name, description, is_default, status, workspace_kind, is_deleted)
             VALUES ('c1', 'r1', 'general', '', 1, 'active', 'existing', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO sessions (id, room_id, name, provider, runtime, presence)
             VALUES ('s1', 'r1', 'S1', 'codex', 'codex', 'available')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO members (id, room_id, channel_id, session_id, name, kind, initials, presence, activity, activity_source, is_deleted)
             VALUES ('m1', 'r1', 'c1', 's1', 'Agent 1', 'agent', 'A1', 'available', '', 'codex', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO messages (id, room_id, channel_id, publisher_id, seq, content, capabilities, is_deleted)
             VALUES ('msg1', 'r1', 'c1', 'm1', 1, 'hello', '[]', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO deliveries (id, room_id, channel_id, message_id, target_member_id, target_session_id, client_message_id, status, attempt_count, is_deleted)
             VALUES ('d1', 'r1', 'c1', 'msg1', 'm1', 's1', 'cm1', 'pending', 0, 0)",
        )
        .execute(&pool)
        .await
        .unwrap();

        migrate_sqlite(&pool).await.unwrap();

        let rev: String = sqlx::query_scalar("SELECT version_num FROM alembic_version")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rev, "sqlite_direct_chat_channel_state_20270102");

        let (hosting_mode, last_seen): (String, Option<String>) = sqlx::query_as(
            "SELECT hosting_mode, last_external_seen_at FROM members WHERE id = 'm1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(hosting_mode, "managed");
        assert!(last_seen.is_none());

        let delivery_mode: String =
            sqlx::query_scalar("SELECT delivery_mode FROM deliveries WHERE id = 'd1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(delivery_mode, "push");

        pool.close().await;
    }

    #[tokio::test]
    async fn sqlite_incremental_upgrade_from_0006_creates_perf_indexes() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("upgrade-0006.db");
        let pool = open_sqlite_pool(Some(&db_path), DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 2)
            .await
            .unwrap();

        sqlx::query("CREATE TABLE alembic_version (version_num VARCHAR(255) NOT NULL PRIMARY KEY)")
            .execute(&pool)
            .await
            .unwrap();
        for step in &SQLITE_MIGRATIONS[..6] {
            for stmt in split_sql_statements(step.sql) {
                sqlx::query(&stmt).execute(&pool).await.unwrap();
            }
        }
        sqlx::query("INSERT INTO alembic_version (version_num) VALUES (?)")
            .bind("sqlite_external_session_inbox_20261230")
            .execute(&pool)
            .await
            .unwrap();

        migrate_sqlite(&pool).await.unwrap();

        let rev: String = sqlx::query_scalar("SELECT version_num FROM alembic_version")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rev, "sqlite_direct_chat_channel_state_20270102");

        for idx_name in [
            "channels_id",
            "messages_active_channel_seq",
            "deliveries_active_status_message",
            "room_events_channel_clear",
        ] {
            let exists: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name=?",
            )
            .bind(idx_name)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(
                exists, 1,
                "expected index {idx_name} after 0006 -> 0007 upgrade"
            );
        }

        // Idempotent rerun after 0008
        migrate_sqlite(&pool).await.unwrap();
        pool.close().await;
    }

    #[tokio::test]
    async fn sqlite_incremental_upgrade_from_0007_adds_reasoning_effort() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("upgrade-0007.db");
        let pool = open_sqlite_pool(Some(&db_path), DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 2)
            .await
            .unwrap();

        sqlx::query("CREATE TABLE alembic_version (version_num VARCHAR(255) NOT NULL PRIMARY KEY)")
            .execute(&pool)
            .await
            .unwrap();
        for step in &SQLITE_MIGRATIONS[..7] {
            for stmt in split_sql_statements(step.sql) {
                sqlx::query(&stmt).execute(&pool).await.unwrap();
            }
        }
        sqlx::query("INSERT INTO alembic_version (version_num) VALUES (?)")
            .bind("sqlite_perf_indexes_20261231")
            .execute(&pool)
            .await
            .unwrap();

        migrate_sqlite(&pool).await.unwrap();
        let rev: String = sqlx::query_scalar("SELECT version_num FROM alembic_version")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rev, "sqlite_direct_chat_channel_state_20270102");

        let session_cols: Vec<String> = sqlx::query("PRAGMA table_info(sessions)")
            .fetch_all(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.get::<String, _>("name"))
            .collect();
        assert!(session_cols.contains(&"reasoning_effort".to_string()));

        // Idempotent rerun
        migrate_sqlite(&pool).await.unwrap();
        pool.close().await;
    }

    #[tokio::test]
    async fn sqlite_unknown_revision_fails() {
        let pool = open_sqlite_pool(None, DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 1)
            .await
            .unwrap();
        sqlx::query("CREATE TABLE alembic_version (version_num VARCHAR(32) NOT NULL PRIMARY KEY)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO alembic_version (version_num) VALUES ('unknown_rev_999')")
            .execute(&pool)
            .await
            .unwrap();

        let err = migrate_sqlite(&pool).await.unwrap_err();
        assert_eq!(err.code(), "migration_failed");
        assert!(err.to_string().contains("unknown_rev_999"));
        pool.close().await;
    }

    #[tokio::test]
    async fn sqlite_wal_multi_task_concurrent_writes_succeed() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("concurrent.db");
        let pool = open_sqlite_pool(Some(&db_path), DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 8)
            .await
            .unwrap();
        migrate_sqlite(&pool).await.unwrap();

        let tasks_count = 16usize;
        let writes_per_task = 25usize;
        let mut handles = Vec::with_capacity(tasks_count);

        for worker in 0..tasks_count {
            let p = pool.clone();
            handles.push(tokio::spawn(async move {
                for seq in 0..writes_per_task {
                    let id = format!("room-{worker}-{seq}");
                    let ws = format!("/tmp/ws/{worker}/{seq}");
                    sqlx::query(
                        "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description)
                         VALUES (?, ?, ?, ?, ?)",
                    )
                    .bind(&id)
                    .bind(&ws)
                    .bind(&ws)
                    .bind(format!("Room {worker}-{seq}"))
                    .bind("wal concurrency test")
                    .execute(&p)
                    .await
                    .expect("concurrent WAL insert must succeed");
                }
            }));
        }

        for handle in handles {
            handle.await.unwrap();
        }

        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM rooms")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(total, (tasks_count * writes_per_task) as i64);

        pool.close().await;
    }

    #[tokio::test]
    async fn sqlite_incremental_upgrade_from_0008_rebuilds_messages_and_preserves_indexes() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("upgrade-0008.db");
        let pool = open_sqlite_pool(Some(&db_path), DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 2)
            .await
            .unwrap();

        sqlx::query("CREATE TABLE alembic_version (version_num VARCHAR(255) NOT NULL PRIMARY KEY)")
            .execute(&pool)
            .await
            .unwrap();
        for step in &SQLITE_MIGRATIONS[..8] {
            for stmt in split_sql_statements(step.sql) {
                sqlx::query(&stmt).execute(&pool).await.unwrap();
            }
        }
        sqlx::query("INSERT INTO alembic_version (version_num) VALUES (?)")
            .bind("sqlite_session_reasoning_effort_20261231")
            .execute(&pool)
            .await
            .unwrap();

        // Seed room, two channels, sessions, members, message + reply + child FK rows.
        sqlx::query(
            "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, is_deleted)
             VALUES ('r1', '/tmp/ws', '/tmp/ws', 'Room 1', '', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO channels (id, room_id, name, description, is_default, status, workspace_kind, is_deleted)
             VALUES ('c1', 'r1', 'main', '', 1, 'active', 'existing', 0),
                    ('c2', 'r1', 'wt-a', '', 0, 'active', 'worktree', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO sessions (id, room_id, name, provider, runtime, presence)
             VALUES ('s1', 'r1', 'S1', 'codex', 'codex', 'available'),
                    ('s2', 'r1', 'S2', 'codex', 'codex', 'available')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO member_groups (id, room_id, channel_id, name, is_deleted)
             VALUES ('g1', 'r1', 'c1', 'Dev', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, is_deleted)
             VALUES ('m1', 'r1', 'c1', 's1', 'g1', 'Alpha', 'agent', 'A', 'available', '', 'codex', 0),
                    ('m2', 'r1', 'c2', 's2', NULL, 'Beta', 'agent', 'B', 'available', '', 'codex', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO messages (id, room_id, channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, is_deleted)
             VALUES ('msg1', 'r1', 'c1', 'm1', NULL, 1, 'pub-1', 'first', '[]', 0),
                    ('msg2', 'r1', 'c1', 'm1', 'msg1', 2, 'pub-2', 'reply', '[]', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO message_mentions (room_id, message_id, member_id, position, channel_id)
             VALUES ('r1', 'msg1', 'm1', 0, 'c1')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO message_group_mentions (room_id, message_id, group_id, position, group_name, channel_id)
             VALUES ('r1', 'msg1', 'g1', 0, 'Dev', 'c1')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO message_recipients (room_id, message_id, member_id, position, channel_id)
             VALUES ('r1', 'msg1', 'm1', 0, 'c1')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO deliveries (id, room_id, channel_id, message_id, target_member_id, target_session_id, client_message_id, status, attempt_count, is_deleted)
             VALUES ('d1', 'r1', 'c1', 'msg1', 'm1', 's1', 'cm1', 'pending', 0, 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO member_context_queries (id, room_id, channel_id, member_id, message_id, page_limit, provided_at)
             VALUES ('q1', 'r1', 'c1', 'm1', 'msg1', 20, '2027-01-01T00:00:00.000000+00:00')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO member_context_messages (room_id, query_id, message_id, position, channel_id)
             VALUES ('r1', 'q1', 'msg1', 0, 'c1')",
        )
        .execute(&pool)
        .await
        .unwrap();

        migrate_sqlite(&pool).await.unwrap();

        let rev: String = sqlx::query_scalar("SELECT version_num FROM alembic_version")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rev, "sqlite_direct_chat_channel_state_20270102");

        // Foreign keys must be restored to ON and pass foreign_key_check with zero violations.
        let fk_on: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(fk_on, 1);
        let fk_violations = sqlx::query("PRAGMA foreign_key_check")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert!(
            fk_violations.is_empty(),
            "unexpected {} FK violation(s)",
            fk_violations.len()
        );

        // sender_channel_id must be NOT NULL and backfilled from channel_id.
        let msg_cols: Vec<(String, i64)> = sqlx::query("PRAGMA table_info(messages)")
            .fetch_all(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|r| (r.get::<String, _>("name"), r.get::<i64, _>("notnull")))
            .collect();
        assert!(msg_cols.contains(&("sender_channel_id".to_string(), 1)));

        let backfilled: Vec<(String, String, String)> =
            sqlx::query_as("SELECT id, channel_id, sender_channel_id FROM messages ORDER BY seq")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            backfilled,
            vec![
                ("msg1".into(), "c1".into(), "c1".into()),
                ("msg2".into(), "c1".into(), "c1".into()),
            ]
        );

        // Required indexes must all be preserved.
        for idx_name in [
            "messages_publication",
            "messages_sender_page",
            "messages_active_channel_seq",
        ] {
            let exists: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND tbl_name='messages' AND name=?",
            )
            .bind(idx_name)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(exists, 1, "missing rebuilt index {idx_name}");
        }

        // Publisher FK must now accept cross-channel (c1/m1 publishing into c2).
        sqlx::query(
            "INSERT INTO messages (id, room_id, channel_id, sender_channel_id, publisher_id, seq, publication_id, content, capabilities, is_deleted)
             VALUES ('msg3', 'r1', 'c2', 'c1', 'm1', 1, 'pub-cross', 'cross hello', '[]', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();

        // Publisher FK must reject mismatched sender_channel_id (m1 does not belong to c2).
        let bad_fk = sqlx::query(
            "INSERT INTO messages (id, room_id, channel_id, sender_channel_id, publisher_id, seq, publication_id, content, capabilities, is_deleted)
             VALUES ('msg4', 'r1', 'c2', 'c2', 'm1', 2, 'pub-bad', 'bad fk', '[]', 0)",
        )
        .execute(&pool)
        .await;
        assert!(
            bad_fk.is_err(),
            "expected FK violation for wrong sender_channel_id"
        );

        // Idempotent rerun succeeds.
        migrate_sqlite(&pool).await.unwrap();
        pool.close().await;
    }

    #[tokio::test]
    async fn sqlite_failed_0009_foreign_key_check_rolls_back_and_restores_foreign_keys() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("fk-fail.db");
        let pool = open_sqlite_pool(Some(&db_path), DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 1)
            .await
            .unwrap();

        sqlx::query("CREATE TABLE alembic_version (version_num VARCHAR(255) NOT NULL PRIMARY KEY)")
            .execute(&pool)
            .await
            .unwrap();
        for step in &SQLITE_MIGRATIONS[..8] {
            for stmt in split_sql_statements(step.sql) {
                sqlx::query(&stmt).execute(&pool).await.unwrap();
            }
        }
        sqlx::query("INSERT INTO alembic_version (version_num) VALUES (?)")
            .bind("sqlite_session_reasoning_effort_20261231")
            .execute(&pool)
            .await
            .unwrap();

        // Insert a dangling message row with foreign_keys temporarily off so 0009 fails check.
        let mut conn = pool.acquire().await.unwrap();
        sqlx::query("PRAGMA foreign_keys = OFF")
            .execute(&mut *conn)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO messages (id, room_id, channel_id, publisher_id, seq, publication_id, content, capabilities, is_deleted)
             VALUES ('bad', 'missing-room', 'c1', 'missing-member', 1, 'pub-bad', 'orphan', '[]', 0)",
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        sqlx::query("PRAGMA foreign_keys = ON")
            .execute(&mut *conn)
            .await
            .unwrap();
        drop(conn);

        let err = migrate_sqlite(&pool).await.unwrap_err();
        assert_eq!(err.code(), "migration_failed");
        assert!(
            err.to_string().contains("foreign_key_check"),
            "unexpected error: {err}"
        );

        // PRAGMA foreign_keys must be restored to ON even after failure.
        let fk_on: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(fk_on, 1);

        // Revision and schema must be cleanly rolled back.
        let rev: String = sqlx::query_scalar("SELECT version_num FROM alembic_version")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rev, "sqlite_session_reasoning_effort_20261231");

        let cols: Vec<String> = sqlx::query("PRAGMA table_info(messages)")
            .fetch_all(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.get::<String, _>("name"))
            .collect();
        assert!(!cols.contains(&"sender_channel_id".to_string()));

        pool.close().await;
    }

    #[test]
    fn postgres_0009_sql_splits_into_expected_statements() {
        let step = &POSTGRESQL_MIGRATIONS[8];
        assert_eq!(
            step.revision,
            "postgresql_cross_channel_message_sender_20270101"
        );
        let stmts = split_sql_statements(step.sql);
        assert_eq!(stmts.len(), 4);
        assert!(stmts[0].contains("ADD COLUMN IF NOT EXISTS sender_channel_id TEXT"));
        assert!(stmts[1].contains("SET sender_channel_id = channel_id"));
        assert!(stmts[2].contains("SET NOT NULL"));
        assert!(stmts[3].contains("DO $$") && stmts[3].contains("END $$"));
        assert!(stmts[3].contains("messages_sender_member_fkey"));
    }

    #[tokio::test]
    async fn sqlite_incremental_upgrade_from_0009_adds_room_kind_and_unique_direct_index() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("upgrade-0009.db");
        let pool = open_sqlite_pool(Some(&db_path), DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 2)
            .await
            .unwrap();

        sqlx::query("CREATE TABLE alembic_version (version_num VARCHAR(255) NOT NULL PRIMARY KEY)")
            .execute(&pool)
            .await
            .unwrap();
        for step in &SQLITE_MIGRATIONS[..9] {
            for stmt in split_sql_statements(step.sql) {
                sqlx::query(&stmt).execute(&pool).await.unwrap();
            }
        }
        sqlx::query("INSERT INTO alembic_version (version_num) VALUES (?)")
            .bind("sqlite_cross_channel_message_sender_20270101")
            .execute(&pool)
            .await
            .unwrap();

        sqlx::query(
            "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, is_deleted)
             VALUES ('r_existing', '/tmp/existing', '/tmp/existing', 'Existing', '', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();

        migrate_sqlite(&pool).await.unwrap();

        let rev: String = sqlx::query_scalar("SELECT version_num FROM alembic_version")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rev, "sqlite_direct_chat_channel_state_20270102");

        let kind: String =
            sqlx::query_scalar("SELECT room_kind FROM rooms WHERE id = 'r_existing'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(kind, "project");

        // Enforce CHECK constraint
        let bad_kind = sqlx::query(
            "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, room_kind, is_deleted)
             VALUES ('r_bad', '/tmp/bad', '/tmp/bad', 'Bad', '', 'invalid', 0)",
        )
        .execute(&pool)
        .await;
        assert!(bad_kind.is_err());

        // Enforce single active direct room partial unique index
        sqlx::query(
            "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, room_kind, is_deleted)
             VALUES ('r_d1', '/tmp/d1', '/tmp/d1', 'Chats', '', 'direct', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let dup_direct = sqlx::query(
            "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, room_kind, is_deleted)
             VALUES ('r_d2', '/tmp/d2', '/tmp/d2', 'Chats 2', '', 'direct', 0)",
        )
        .execute(&pool)
        .await;
        assert!(dup_direct.is_err());

        // Deleted direct room must not collide with active direct room
        sqlx::query(
            "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, room_kind, is_deleted)
             VALUES ('r_d_del', '/tmp/d_del', '/tmp/d_del', 'Old Chats', '', 'direct', 1)",
        )
        .execute(&pool)
        .await
        .unwrap();

        // Idempotent rerun succeeds
        migrate_sqlite(&pool).await.unwrap();
        pool.close().await;
    }

    #[test]
    fn postgres_0010_sql_splits_into_expected_statements() {
        let step = &POSTGRESQL_MIGRATIONS[9];
        assert_eq!(
            step.revision,
            "postgresql_room_kind_and_direct_chat_20270102"
        );
        assert_eq!(
            step.down_revision,
            Some("postgresql_cross_channel_message_sender_20270101")
        );
        let stmts = split_sql_statements(step.sql);
        assert_eq!(stmts.len(), 3);
        assert!(
            stmts[0].contains("ADD COLUMN IF NOT EXISTS room_kind TEXT NOT NULL DEFAULT 'project'")
        );
        assert!(stmts[1].contains("rooms_room_kind_check"));
        assert!(stmts[2].contains("rooms_single_active_direct"));
        assert!(stmts[2].contains("WHERE room_kind = 'direct' AND NOT is_deleted"));
    }

    #[tokio::test]
    async fn sqlite_incremental_upgrade_from_0010_adds_direct_channel_state_and_message_meta() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("upgrade-0010.db");
        let pool = open_sqlite_pool(Some(&db_path), DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 2)
            .await
            .unwrap();

        sqlx::query("CREATE TABLE alembic_version (version_num VARCHAR(255) NOT NULL PRIMARY KEY)")
            .execute(&pool)
            .await
            .unwrap();
        for step in &SQLITE_MIGRATIONS[..10] {
            for stmt in split_sql_statements(step.sql) {
                sqlx::query(&stmt).execute(&pool).await.unwrap();
            }
        }
        sqlx::query("INSERT INTO alembic_version (version_num) VALUES (?)")
            .bind("sqlite_room_kind_and_direct_chat_20270102")
            .execute(&pool)
            .await
            .unwrap();

        sqlx::query(
            "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, room_kind, is_deleted)
             VALUES ('r1', '/tmp/ws1', '/tmp/ws1', 'Chats', '', 'direct', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO channels (id, room_id, name, description, is_default, status, workspace_kind, is_deleted)
             VALUES ('c1', 'r1', '默认', '', 1, 'active', 'existing', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO members (id, room_id, channel_id, name, kind, initials, presence, activity, activity_source, is_deleted)
             VALUES ('u1', 'r1', 'c1', '用户', 'human', '用户', 'available', '', 'user', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO messages (id, room_id, channel_id, sender_channel_id, publisher_id, seq, content, capabilities, is_deleted)
             VALUES ('msg1', 'r1', 'c1', 'c1', 'u1', 1, 'legacy', '[]', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();

        migrate_sqlite(&pool).await.unwrap();

        let rev: String = sqlx::query_scalar("SELECT version_num FROM alembic_version")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rev, "sqlite_direct_chat_channel_state_20270102");

        // Pre-existing messages default to message_kind = 'chat' and meta_json = NULL
        let (kind, meta): (String, Option<String>) =
            sqlx::query_as("SELECT message_kind, meta_json FROM messages WHERE id = 'msg1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(kind, "chat");
        assert!(meta.is_none());

        // Enforce message_kind CHECK constraint
        let bad_kind = sqlx::query(
            "INSERT INTO messages (id, room_id, channel_id, sender_channel_id, publisher_id, seq, content, capabilities, message_kind, is_deleted)
             VALUES ('msg_bad', 'r1', 'c1', 'c1', 'u1', 2, 'bad', '[]', 'invalid', 0)",
        )
        .execute(&pool)
        .await;
        assert!(bad_kind.is_err());

        // Insert valid direct_channel_state and verify FK rejects missing channel
        sqlx::query(
            "INSERT INTO direct_channel_state (room_id, channel_id, runtime, model, reasoning_effort, member_id, session_id, updated_at)
             VALUES ('r1', 'c1', 'codex', 'gpt-5.4', 'high', NULL, NULL, '2027-01-02T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let bad_fk = sqlx::query(
            "INSERT INTO direct_channel_state (room_id, channel_id, runtime, updated_at)
             VALUES ('r1', 'missing_ch', 'codex', '2027-01-02T00:00:00Z')",
        )
        .execute(&pool)
        .await;
        assert!(bad_fk.is_err());

        // Idempotent rerun succeeds
        migrate_sqlite(&pool).await.unwrap();
        pool.close().await;
    }

    #[test]
    fn postgres_0011_sql_splits_into_expected_statements() {
        let step = POSTGRESQL_MIGRATIONS.last().unwrap();
        assert_eq!(
            step.revision,
            "postgresql_direct_chat_channel_state_20270102"
        );
        assert_eq!(
            step.down_revision,
            Some("postgresql_room_kind_and_direct_chat_20270102")
        );
        let stmts = split_sql_statements(step.sql);
        assert_eq!(stmts.len(), 4);
        assert!(stmts[0].contains("CREATE TABLE IF NOT EXISTS direct_channel_state"));
        assert!(stmts[0].contains("updated_at TIMESTAMPTZ NOT NULL"));
        assert!(
            stmts[1].contains("ADD COLUMN IF NOT EXISTS message_kind TEXT NOT NULL DEFAULT 'chat'")
        );
        assert!(stmts[2].contains("ADD COLUMN IF NOT EXISTS meta_json TEXT"));
        assert!(stmts[3].contains("messages_message_kind_check"));
    }
}
