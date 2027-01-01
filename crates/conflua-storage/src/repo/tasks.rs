use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    dedup_preserve_order, normalize_blank_text, validate_task_graph, Task, TaskStatus,
};
use sqlx::{postgres::PgRow, sqlite::SqliteRow, PgConnection, Row, SqliteConnection};

use super::locks::{begin_pg_write, begin_sqlite_write, lock_channel_pg};
use super::{format_ts, map_sqlx_error, parse_ts, PoolRef, Storage};
use crate::pool::DbPool;

/// SQL-pushed filter criteria for listing channel tasks without loading full channel state.
#[derive(Debug, Clone)]
pub struct TaskFilter {
    pub status: Option<TaskStatus>,
    pub assignee_member_id: Option<String>,
    pub parent_task_id: Option<String>,
    /// When `false` (and `status` is `None`), excludes `done` and `cancelled` tasks in SQL.
    pub include_closed: bool,
}

impl Default for TaskFilter {
    fn default() -> Self {
        Self {
            status: None,
            assignee_member_id: None,
            parent_task_id: None,
            include_closed: true,
        }
    }
}

const TASK_DEP_BATCH_CHUNK_SIZE: usize = 500;

fn task_sqlite_placeholders(n: usize) -> String {
    let mut out = String::with_capacity(n.saturating_mul(2));
    for i in 0..n {
        if i > 0 {
            out.push(',');
        }
        out.push('?');
    }
    out
}

/// Partial patch applied atomically inside [`Storage::update_task_atomic`].
#[derive(Debug, Clone, Default)]
pub struct TaskPatch {
    pub title: Option<String>,
    pub description: Option<Option<String>>,
    pub status: Option<TaskStatus>,
    pub parent_task_id: Option<Option<String>>,
    pub clear_parent: bool,
    pub depends_on_task_ids: Option<Vec<String>>,
    pub assignee_member_id: Option<Option<String>>,
    pub clear_assignee: bool,
    pub note: Option<Option<String>>,
    pub source_message_seq: Option<Option<i64>>,
}

async fn require_active_channel_sqlite_conn(
    conn: &mut SqliteConnection,
    room_id: &str,
    channel_id: &str,
) -> Result<(), DomainError> {
    let row = sqlx::query(
        "SELECT c.status, c.is_deleted, r.is_deleted AS room_deleted
         FROM channels c
         LEFT JOIN rooms r ON r.id = c.room_id
         WHERE c.room_id = ? AND c.id = ?",
    )
    .bind(room_id)
    .bind(channel_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    let Some(row) = row else {
        return Err(DomainError::not_found("channel_not_found", "频道不存在"));
    };
    let room_deleted: Option<i64> = row.get("room_deleted");
    if room_deleted != Some(0) {
        return Err(DomainError::not_found("room_not_found", "聊天室不存在"));
    }
    let ch_deleted: i64 = row.get("is_deleted");
    if ch_deleted != 0 {
        return Err(DomainError::conflict("channel_unavailable", "频道已删除"));
    }
    let status: String = row.get("status");
    if status == "archived" {
        return Err(DomainError::conflict(
            "channel_archived",
            "频道已归档，当前为只读",
        ));
    }
    Ok(())
}

async fn require_active_channel_pg_conn(
    conn: &mut PgConnection,
    room_id: &str,
    channel_id: &str,
) -> Result<(), DomainError> {
    let row = sqlx::query(
        "SELECT c.status, c.is_deleted, r.is_deleted AS room_deleted
         FROM channels c
         LEFT JOIN rooms r ON r.id = c.room_id
         WHERE c.room_id = $1 AND c.id = $2",
    )
    .bind(room_id)
    .bind(channel_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    let Some(row) = row else {
        return Err(DomainError::not_found("channel_not_found", "频道不存在"));
    };
    let room_deleted: Option<bool> = row.get("room_deleted");
    if room_deleted != Some(false) {
        return Err(DomainError::not_found("room_not_found", "聊天室不存在"));
    }
    let ch_deleted: bool = row.get("is_deleted");
    if ch_deleted {
        return Err(DomainError::conflict("channel_unavailable", "频道已删除"));
    }
    let status: String = row.get("status");
    if status == "archived" {
        return Err(DomainError::conflict(
            "channel_archived",
            "频道已归档，当前为只读",
        ));
    }
    Ok(())
}

async fn require_active_member_sqlite_conn(
    conn: &mut SqliteConnection,
    room_id: &str,
    channel_id: &str,
    member_id: Option<&str>,
) -> Result<(), DomainError> {
    let Some(mid) = member_id else {
        return Ok(());
    };
    let exists: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM members WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0 LIMIT 1",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(mid)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    if exists.is_none() {
        return Err(DomainError::not_found("member_not_found", "频道成员不存在"));
    }
    Ok(())
}

async fn require_active_member_pg_conn(
    conn: &mut PgConnection,
    room_id: &str,
    channel_id: &str,
    member_id: Option<&str>,
) -> Result<(), DomainError> {
    let Some(mid) = member_id else {
        return Ok(());
    };
    let exists: Option<i64> = sqlx::query_scalar(
        "SELECT 1::bigint FROM members WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted LIMIT 1",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(mid)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    if exists.is_none() {
        return Err(DomainError::not_found("member_not_found", "频道成员不存在"));
    }
    Ok(())
}

fn apply_task_patch(original: &Task, patch: &TaskPatch, now: DateTime<Utc>) -> Task {
    let mut task = original.clone();
    if let Some(ref title) = patch.title {
        task.title = title.trim().to_string();
    }
    if let Some(ref desc) = patch.description {
        task.description = normalize_blank_text(desc.clone());
    }
    if patch.clear_parent {
        task.parent_task_id = None;
    } else if let Some(ref parent) = patch.parent_task_id {
        task.parent_task_id = parent.clone();
    }
    if let Some(ref deps) = patch.depends_on_task_ids {
        task.depends_on_task_ids = dedup_preserve_order(deps.clone());
    }
    if patch.clear_assignee {
        task.assignee_member_id = None;
    } else if let Some(ref assignee) = patch.assignee_member_id {
        task.assignee_member_id = assignee.clone();
    }
    if let Some(ref note) = patch.note {
        task.note = normalize_blank_text(note.clone());
    }
    if let Some(src_seq) = patch.source_message_seq {
        task.source_message_seq = src_seq;
    }
    if let Some(next_status) = patch.status {
        if next_status != original.status {
            task.apply_status_timing(next_status, now);
        }
    }
    task
}

fn task_from_sqlite(row: &SqliteRow, deps: Vec<String>) -> Task {
    let status_raw: String = row.get("status");
    let created_raw: String = row.get("created_at");
    let updated_raw: Option<String> = row.get("updated_at");
    Task {
        id: row.get("id"),
        room_id: row.get("room_id"),
        channel_id: row.get("channel_id"),
        seq: row.get("seq"),
        parent_task_id: row.get("parent_task_id"),
        depends_on_task_ids: deps,
        title: row.get("title"),
        description: row.get("description"),
        status: TaskStatus::parse(&status_raw).unwrap_or(TaskStatus::Todo),
        assignee_member_id: row.get("assignee_member_id"),
        created_by_member_id: row.get("created_by_member_id"),
        note: row.get("note"),
        source_message_seq: row.get("source_message_seq"),
        created_at: parse_ts(&created_raw),
        updated_at: updated_raw
            .map(|s| parse_ts(&s))
            .unwrap_or_else(|| parse_ts(&created_raw)),
        started_at: row
            .get::<Option<String>, _>("started_at")
            .map(|s| parse_ts(&s)),
        finished_at: row
            .get::<Option<String>, _>("finished_at")
            .map(|s| parse_ts(&s)),
    }
}

fn task_from_pg(row: &PgRow, deps: Vec<String>) -> Task {
    let status_raw: String = row.get("status");
    let created_at: DateTime<Utc> = row.get("created_at");
    let updated_at: Option<DateTime<Utc>> = row.get("updated_at");
    Task {
        id: row.get("id"),
        room_id: row.get("room_id"),
        channel_id: row.get("channel_id"),
        seq: row.get("seq"),
        parent_task_id: row.get("parent_task_id"),
        depends_on_task_ids: deps,
        title: row.get("title"),
        description: row.get("description"),
        status: TaskStatus::parse(&status_raw).unwrap_or(TaskStatus::Todo),
        assignee_member_id: row.get("assignee_member_id"),
        created_by_member_id: row.get("created_by_member_id"),
        note: row.get("note"),
        source_message_seq: row.get("source_message_seq"),
        created_at,
        updated_at: updated_at.unwrap_or(created_at),
        started_at: row.get("started_at"),
        finished_at: row.get("finished_at"),
    }
}

async fn list_tasks_sqlite_conn(
    conn: &mut SqliteConnection,
    room_id: &str,
    channel_id: &str,
) -> Result<Vec<Task>, DomainError> {
    let rows = sqlx::query(
        "SELECT id, room_id, channel_id, seq, parent_task_id, title, description, status, assignee_member_id, created_by_member_id, note, source_message_seq, created_at, updated_at, started_at, finished_at
         FROM tasks WHERE room_id = ? AND channel_id = ? AND is_deleted = 0
         ORDER BY seq ASC",
    )
    .bind(room_id)
    .bind(channel_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let dep_rows = sqlx::query(
        "SELECT task_id, depends_on_task_id FROM task_dependencies
         WHERE room_id = ? AND channel_id = ? ORDER BY position ASC",
    )
    .bind(room_id)
    .bind(channel_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    let mut deps_map: HashMap<String, Vec<String>> = HashMap::new();
    for r in dep_rows {
        deps_map
            .entry(r.get::<String, _>("task_id"))
            .or_default()
            .push(r.get::<String, _>("depends_on_task_id"));
    }

    Ok(rows
        .iter()
        .map(|r| {
            let tid: String = r.get("id");
            let deps = deps_map.remove(&tid).unwrap_or_default();
            task_from_sqlite(r, deps)
        })
        .collect())
}

async fn list_tasks_pg_conn(
    conn: &mut PgConnection,
    room_id: &str,
    channel_id: &str,
) -> Result<Vec<Task>, DomainError> {
    let rows = sqlx::query(
        "SELECT id, room_id, channel_id, seq, parent_task_id, title, description, status, assignee_member_id, created_by_member_id, note, source_message_seq, created_at, updated_at, started_at, finished_at
         FROM tasks WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted
         ORDER BY seq ASC",
    )
    .bind(room_id)
    .bind(channel_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let dep_rows = sqlx::query(
        "SELECT task_id, depends_on_task_id FROM task_dependencies
         WHERE room_id = $1 AND channel_id = $2 ORDER BY position ASC",
    )
    .bind(room_id)
    .bind(channel_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    let mut deps_map: HashMap<String, Vec<String>> = HashMap::new();
    for r in dep_rows {
        deps_map
            .entry(r.get::<String, _>("task_id"))
            .or_default()
            .push(r.get::<String, _>("depends_on_task_id"));
    }

    Ok(rows
        .iter()
        .map(|r| {
            let tid: String = r.get("id");
            let deps = deps_map.remove(&tid).unwrap_or_default();
            task_from_pg(r, deps)
        })
        .collect())
}

async fn upsert_task_sqlite_conn(
    conn: &mut SqliteConnection,
    task: &Task,
) -> Result<(), DomainError> {
    sqlx::query(
        "INSERT INTO tasks (id, room_id, channel_id, seq, parent_task_id, title, description, status, assignee_member_id, created_by_member_id, note, source_message_seq, created_at, updated_at, started_at, finished_at, is_deleted)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)
         ON CONFLICT(room_id, id, channel_id) DO UPDATE SET
           parent_task_id = excluded.parent_task_id,
           title = excluded.title,
           description = excluded.description,
           status = excluded.status,
           assignee_member_id = excluded.assignee_member_id,
           note = excluded.note,
           source_message_seq = excluded.source_message_seq,
           updated_at = excluded.updated_at,
           started_at = excluded.started_at,
           finished_at = excluded.finished_at",
    )
    .bind(&task.id)
    .bind(&task.room_id)
    .bind(&task.channel_id)
    .bind(task.seq)
    .bind(&task.parent_task_id)
    .bind(&task.title)
    .bind(&task.description)
    .bind(task.status.as_str())
    .bind(&task.assignee_member_id)
    .bind(&task.created_by_member_id)
    .bind(&task.note)
    .bind(task.source_message_seq)
    .bind(format_ts(task.created_at))
    .bind(format_ts(task.updated_at))
    .bind(task.started_at.map(format_ts))
    .bind(task.finished_at.map(format_ts))
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    sqlx::query(
        "DELETE FROM task_dependencies WHERE room_id = ? AND channel_id = ? AND task_id = ?",
    )
    .bind(&task.room_id)
    .bind(&task.channel_id)
    .bind(&task.id)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    let now_str = format_ts(task.updated_at);
    for (pos, dep_id) in task.depends_on_task_ids.iter().enumerate() {
        sqlx::query(
            "INSERT INTO task_dependencies (room_id, channel_id, task_id, depends_on_task_id, position, created_at)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&task.room_id)
        .bind(&task.channel_id)
        .bind(&task.id)
        .bind(dep_id)
        .bind(pos as i64)
        .bind(&now_str)
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_error)?;
    }
    Ok(())
}

async fn upsert_task_pg_conn(conn: &mut PgConnection, task: &Task) -> Result<(), DomainError> {
    sqlx::query(
        "INSERT INTO tasks (id, room_id, channel_id, seq, parent_task_id, title, description, status, assignee_member_id, created_by_member_id, note, source_message_seq, created_at, updated_at, started_at, finished_at, is_deleted)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, false)
         ON CONFLICT(room_id, id, channel_id) DO UPDATE SET
           parent_task_id = excluded.parent_task_id,
           title = excluded.title,
           description = excluded.description,
           status = excluded.status,
           assignee_member_id = excluded.assignee_member_id,
           note = excluded.note,
           source_message_seq = excluded.source_message_seq,
           updated_at = excluded.updated_at,
           started_at = excluded.started_at,
           finished_at = excluded.finished_at",
    )
    .bind(&task.id)
    .bind(&task.room_id)
    .bind(&task.channel_id)
    .bind(task.seq)
    .bind(&task.parent_task_id)
    .bind(&task.title)
    .bind(&task.description)
    .bind(task.status.as_str())
    .bind(&task.assignee_member_id)
    .bind(&task.created_by_member_id)
    .bind(&task.note)
    .bind(task.source_message_seq)
    .bind(task.created_at)
    .bind(task.updated_at)
    .bind(task.started_at)
    .bind(task.finished_at)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    sqlx::query(
        "DELETE FROM task_dependencies WHERE room_id = $1 AND channel_id = $2 AND task_id = $3",
    )
    .bind(&task.room_id)
    .bind(&task.channel_id)
    .bind(&task.id)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    for (pos, dep_id) in task.depends_on_task_ids.iter().enumerate() {
        sqlx::query(
            "INSERT INTO task_dependencies (room_id, channel_id, task_id, depends_on_task_id, position, created_at)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&task.room_id)
        .bind(&task.channel_id)
        .bind(&task.id)
        .bind(dep_id)
        .bind(pos as i32)
        .bind(task.updated_at)
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_error)?;
    }
    Ok(())
}

async fn soft_delete_task_sqlite_conn(
    conn: &mut SqliteConnection,
    room_id: &str,
    channel_id: &str,
    task_id: &str,
    replacement_parent: Option<&str>,
    at: DateTime<Utc>,
) -> Result<(), DomainError> {
    let at_str = format_ts(at);
    sqlx::query(
        "UPDATE tasks SET parent_task_id = ?, updated_at = ?
         WHERE room_id = ? AND channel_id = ? AND parent_task_id = ? AND is_deleted = 0",
    )
    .bind(replacement_parent)
    .bind(&at_str)
    .bind(room_id)
    .bind(channel_id)
    .bind(task_id)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    let affected_owners: Vec<String> = sqlx::query_scalar(
        "DELETE FROM task_dependencies
         WHERE room_id = ? AND channel_id = ? AND (task_id = ? OR depends_on_task_id = ?)
         RETURNING task_id",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(task_id)
    .bind(task_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    let mut seen_owners = HashSet::new();
    for owner_id in affected_owners {
        if owner_id != task_id && seen_owners.insert(owner_id.clone()) {
            sqlx::query(
                "UPDATE tasks SET updated_at = ?
                 WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
            )
            .bind(&at_str)
            .bind(room_id)
            .bind(channel_id)
            .bind(&owner_id)
            .execute(&mut *conn)
            .await
            .map_err(map_sqlx_error)?;
        }
    }

    sqlx::query(
        "UPDATE tasks SET is_deleted = 1, deleted_at = ?, updated_at = ?
         WHERE room_id = ? AND channel_id = ? AND id = ?",
    )
    .bind(&at_str)
    .bind(&at_str)
    .bind(room_id)
    .bind(channel_id)
    .bind(task_id)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    Ok(())
}

async fn soft_delete_task_pg_conn(
    conn: &mut PgConnection,
    room_id: &str,
    channel_id: &str,
    task_id: &str,
    replacement_parent: Option<&str>,
    at: DateTime<Utc>,
) -> Result<(), DomainError> {
    sqlx::query(
        "UPDATE tasks SET parent_task_id = $1, updated_at = $2
         WHERE room_id = $3 AND channel_id = $4 AND parent_task_id = $5 AND NOT is_deleted",
    )
    .bind(replacement_parent)
    .bind(at)
    .bind(room_id)
    .bind(channel_id)
    .bind(task_id)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    let affected_owners: Vec<String> = sqlx::query_scalar(
        "DELETE FROM task_dependencies
         WHERE room_id = $1 AND channel_id = $2 AND (task_id = $3 OR depends_on_task_id = $3)
         RETURNING task_id",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(task_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    let mut seen_owners = HashSet::new();
    for owner_id in affected_owners {
        if owner_id != task_id && seen_owners.insert(owner_id.clone()) {
            sqlx::query(
                "UPDATE tasks SET updated_at = $1
                 WHERE room_id = $2 AND channel_id = $3 AND id = $4 AND NOT is_deleted",
            )
            .bind(at)
            .bind(room_id)
            .bind(channel_id)
            .bind(&owner_id)
            .execute(&mut *conn)
            .await
            .map_err(map_sqlx_error)?;
        }
    }

    sqlx::query(
        "UPDATE tasks SET is_deleted = true, deleted_at = $1, updated_at = $1
         WHERE room_id = $2 AND channel_id = $3 AND id = $4",
    )
    .bind(at)
    .bind(room_id)
    .bind(channel_id)
    .bind(task_id)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    Ok(())
}

async fn append_task_event_sqlite_conn(
    conn: &mut SqliteConnection,
    room_id: &str,
    channel_id: &str,
    entity_id: &str,
    at: DateTime<Utc>,
) -> Result<(), DomainError> {
    sqlx::query(
        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
         VALUES (?, ?, 'task', ?, NULL, ?)",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(entity_id)
    .bind(format_ts(at))
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    Ok(())
}

async fn append_task_event_pg_conn(
    conn: &mut PgConnection,
    room_id: &str,
    channel_id: &str,
    entity_id: &str,
    at: DateTime<Utc>,
) -> Result<(), DomainError> {
    sqlx::query(
        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
         VALUES ($1, $2, 'task', $3, NULL, $4)",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(entity_id)
    .bind(at)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    Ok(())
}

async fn hydrate_tasks_deps_sqlite_conn(
    conn: &mut SqliteConnection,
    room_id: &str,
    channel_id: &str,
    rows: &[SqliteRow],
) -> Result<Vec<Task>, DomainError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let task_ids: Vec<String> = rows.iter().map(|r| r.get::<String, _>("id")).collect();
    let mut deps_map: HashMap<String, Vec<String>> = HashMap::with_capacity(task_ids.len());
    for chunk in task_ids.chunks(TASK_DEP_BATCH_CHUNK_SIZE) {
        let sql = format!(
            "SELECT task_id, depends_on_task_id FROM task_dependencies
             WHERE room_id = ? AND channel_id = ? AND task_id IN ({})
             ORDER BY position ASC",
            task_sqlite_placeholders(chunk.len())
        );
        let mut q = sqlx::query(&sql).bind(room_id).bind(channel_id);
        for tid in chunk {
            q = q.bind(tid);
        }
        let dep_rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
        for r in dep_rows {
            deps_map
                .entry(r.get::<String, _>("task_id"))
                .or_default()
                .push(r.get::<String, _>("depends_on_task_id"));
        }
    }
    Ok(rows
        .iter()
        .map(|r| {
            let tid: String = r.get("id");
            let deps = deps_map.remove(&tid).unwrap_or_default();
            task_from_sqlite(r, deps)
        })
        .collect())
}

async fn hydrate_tasks_deps_pg_conn(
    conn: &mut PgConnection,
    room_id: &str,
    channel_id: &str,
    rows: &[PgRow],
) -> Result<Vec<Task>, DomainError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let task_ids: Vec<String> = rows.iter().map(|r| r.get::<String, _>("id")).collect();
    let dep_rows = sqlx::query(
        "SELECT task_id, depends_on_task_id FROM task_dependencies
         WHERE room_id = $1 AND channel_id = $2 AND task_id = ANY($3)
         ORDER BY position ASC",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(&task_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    let mut deps_map: HashMap<String, Vec<String>> = HashMap::with_capacity(task_ids.len());
    for r in dep_rows {
        deps_map
            .entry(r.get::<String, _>("task_id"))
            .or_default()
            .push(r.get::<String, _>("depends_on_task_id"));
    }
    Ok(rows
        .iter()
        .map(|r| {
            let tid: String = r.get("id");
            let deps = deps_map.remove(&tid).unwrap_or_default();
            task_from_pg(r, deps)
        })
        .collect())
}

impl Storage {
    pub async fn next_task_seq(&self, room_id: &str, channel_id: &str) -> Result<i64, DomainError> {
        let max_seq: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT MAX(seq) FROM tasks WHERE room_id = ? AND channel_id = ?",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT MAX(seq) FROM tasks WHERE room_id = $1 AND channel_id = $2",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        Ok(max_seq.unwrap_or(0) + 1)
    }

    /// Direct SQL point lookup of a single non-deleted task by ID (fetching only its dependencies).
    pub async fn get_task(
        &self,
        room_id: &str,
        channel_id: &str,
        task_id: &str,
    ) -> Result<Option<Task>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, room_id, channel_id, seq, parent_task_id, title, description, status, assignee_member_id, created_by_member_id, note, source_message_seq, created_at, updated_at, started_at, finished_at
                     FROM tasks
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(task_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                let Some(row) = row else {
                    return Ok(None);
                };
                let deps: Vec<String> = sqlx::query_scalar(
                    "SELECT depends_on_task_id FROM task_dependencies
                     WHERE room_id = ? AND channel_id = ? AND task_id = ?
                     ORDER BY position ASC",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(task_id)
                .fetch_all(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                Ok(Some(task_from_sqlite(&row, deps)))
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, room_id, channel_id, seq, parent_task_id, title, description, status, assignee_member_id, created_by_member_id, note, source_message_seq, created_at, updated_at, started_at, finished_at
                     FROM tasks
                     WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(task_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                let Some(row) = row else {
                    return Ok(None);
                };
                let deps: Vec<String> = sqlx::query_scalar(
                    "SELECT depends_on_task_id FROM task_dependencies
                     WHERE room_id = $1 AND channel_id = $2 AND task_id = $3
                     ORDER BY position ASC",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(task_id)
                .fetch_all(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                Ok(Some(task_from_pg(&row, deps)))
            }
        }
    }

    /// Direct SQL point lookup of a single non-deleted task by channel-local sequence number
    /// (fetching only its dependencies).
    pub async fn get_task_by_seq(
        &self,
        room_id: &str,
        channel_id: &str,
        seq: i64,
    ) -> Result<Option<Task>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, room_id, channel_id, seq, parent_task_id, title, description, status, assignee_member_id, created_by_member_id, note, source_message_seq, created_at, updated_at, started_at, finished_at
                     FROM tasks
                     WHERE room_id = ? AND channel_id = ? AND seq = ? AND is_deleted = 0
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(seq)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                let Some(row) = row else {
                    return Ok(None);
                };
                let task_id: String = row.get("id");
                let deps: Vec<String> = sqlx::query_scalar(
                    "SELECT depends_on_task_id FROM task_dependencies
                     WHERE room_id = ? AND channel_id = ? AND task_id = ?
                     ORDER BY position ASC",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&task_id)
                .fetch_all(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                Ok(Some(task_from_sqlite(&row, deps)))
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, room_id, channel_id, seq, parent_task_id, title, description, status, assignee_member_id, created_by_member_id, note, source_message_seq, created_at, updated_at, started_at, finished_at
                     FROM tasks
                     WHERE room_id = $1 AND channel_id = $2 AND seq = $3 AND NOT is_deleted
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(seq)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                let Some(row) = row else {
                    return Ok(None);
                };
                let task_id: String = row.get("id");
                let deps: Vec<String> = sqlx::query_scalar(
                    "SELECT depends_on_task_id FROM task_dependencies
                     WHERE room_id = $1 AND channel_id = $2 AND task_id = $3
                     ORDER BY position ASC",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&task_id)
                .fetch_all(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                Ok(Some(task_from_pg(&row, deps)))
            }
        }
    }

    pub async fn list_tasks(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<Vec<Task>, DomainError> {
        self.list_tasks_filtered(room_id, channel_id, &TaskFilter::default())
            .await
    }

    /// SQL-pushed filtered task listing that fetches only matching tasks and their dependencies.
    pub async fn list_tasks_filtered(
        &self,
        room_id: &str,
        channel_id: &str,
        filter: &TaskFilter,
    ) -> Result<Vec<Task>, DomainError> {
        if !filter.include_closed && filter.status.is_some_and(TaskStatus::is_closed) {
            return Ok(Vec::new());
        }
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut clauses = vec![
                    "room_id = ?".to_string(),
                    "channel_id = ?".to_string(),
                    "is_deleted = 0".to_string(),
                ];
                let mut binds: Vec<String> = vec![room_id.to_string(), channel_id.to_string()];
                if let Some(st) = filter.status {
                    clauses.push("status = ?".to_string());
                    binds.push(st.as_str().to_string());
                } else if !filter.include_closed {
                    clauses.push("status NOT IN ('done', 'cancelled')".to_string());
                }
                if let Some(ref aid) = filter.assignee_member_id {
                    clauses.push("assignee_member_id = ?".to_string());
                    binds.push(aid.clone());
                }
                if let Some(ref pid) = filter.parent_task_id {
                    clauses.push("parent_task_id = ?".to_string());
                    binds.push(pid.clone());
                }
                let sql = format!(
                    "SELECT id, room_id, channel_id, seq, parent_task_id, title, description, status, assignee_member_id, created_by_member_id, note, source_message_seq, created_at, updated_at, started_at, finished_at
                     FROM tasks WHERE {} ORDER BY seq ASC",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = q.bind(b);
                }
                let rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
                hydrate_tasks_deps_sqlite_conn(&mut conn, room_id, channel_id, &rows).await
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut idx = 1usize;
                let mut next_param = || {
                    let s = format!("${idx}");
                    idx += 1;
                    s
                };
                let mut clauses = vec![
                    format!("room_id = {}", next_param()),
                    format!("channel_id = {}", next_param()),
                    "NOT is_deleted".to_string(),
                ];
                let mut binds: Vec<String> = vec![room_id.to_string(), channel_id.to_string()];
                if let Some(st) = filter.status {
                    clauses.push(format!("status = {}", next_param()));
                    binds.push(st.as_str().to_string());
                } else if !filter.include_closed {
                    clauses.push("status NOT IN ('done', 'cancelled')".to_string());
                }
                if let Some(ref aid) = filter.assignee_member_id {
                    clauses.push(format!("assignee_member_id = {}", next_param()));
                    binds.push(aid.clone());
                }
                if let Some(ref pid) = filter.parent_task_id {
                    clauses.push(format!("parent_task_id = {}", next_param()));
                    binds.push(pid.clone());
                }
                let sql = format!(
                    "SELECT id, room_id, channel_id, seq, parent_task_id, title, description, status, assignee_member_id, created_by_member_id, note, source_message_seq, created_at, updated_at, started_at, finished_at
                     FROM tasks WHERE {} ORDER BY seq ASC",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = q.bind(b);
                }
                let rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
                hydrate_tasks_deps_pg_conn(&mut conn, room_id, channel_id, &rows).await
            }
        }
    }

    /// Atomically lock the channel, verify it is active, allocate `MAX(seq) + 1`,
    /// validate assignee & parent/dependency DAG, and insert the task + dependencies + event
    /// inside a single transaction.
    pub async fn create_task_atomic(&self, task: &mut Task) -> Result<Task, DomainError> {
        task.description = normalize_blank_text(task.description.take());
        task.note = normalize_blank_text(task.note.take());
        task.depends_on_task_ids =
            dedup_preserve_order(std::mem::take(&mut task.depends_on_task_ids));
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                require_active_channel_sqlite_conn(&mut tx, &task.room_id, &task.channel_id)
                    .await?;
                let max_seq: Option<i64> = sqlx::query_scalar(
                    "SELECT MAX(seq) FROM tasks WHERE room_id = ? AND channel_id = ?",
                )
                .bind(&task.room_id)
                .bind(&task.channel_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                task.seq = max_seq.unwrap_or(0) + 1;

                task.validate_fields()?;
                require_active_member_sqlite_conn(
                    &mut tx,
                    &task.room_id,
                    &task.channel_id,
                    task.assignee_member_id.as_deref(),
                )
                .await?;
                let existing =
                    list_tasks_sqlite_conn(&mut tx, &task.room_id, &task.channel_id).await?;
                validate_task_graph(&existing, task)?;

                upsert_task_sqlite_conn(&mut tx, task).await?;
                append_task_event_sqlite_conn(
                    &mut tx,
                    &task.room_id,
                    &task.channel_id,
                    &task.id,
                    task.updated_at,
                )
                .await?;
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(&task.channel_id);
                Ok(task.clone())
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, &task.room_id, &task.channel_id).await?;
                require_active_channel_pg_conn(&mut tx, &task.room_id, &task.channel_id).await?;
                let max_seq: Option<i64> = sqlx::query_scalar(
                    "SELECT MAX(seq) FROM tasks WHERE room_id = $1 AND channel_id = $2",
                )
                .bind(&task.room_id)
                .bind(&task.channel_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                task.seq = max_seq.unwrap_or(0) + 1;

                task.validate_fields()?;
                require_active_member_pg_conn(
                    &mut tx,
                    &task.room_id,
                    &task.channel_id,
                    task.assignee_member_id.as_deref(),
                )
                .await?;
                let existing = list_tasks_pg_conn(&mut tx, &task.room_id, &task.channel_id).await?;
                validate_task_graph(&existing, task)?;

                upsert_task_pg_conn(&mut tx, task).await?;
                append_task_event_pg_conn(
                    &mut tx,
                    &task.room_id,
                    &task.channel_id,
                    &task.id,
                    task.updated_at,
                )
                .await?;
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(&task.channel_id);
                Ok(task.clone())
            }
        }
    }

    /// Atomically lock the channel, verify it is active and the task is non-deleted,
    /// read the latest row, apply `patch`, validate assignee & DAG, and persist + emit event
    /// only when the task actually changed (eliminating concurrent PATCH lost updates).
    pub async fn update_task_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        task_id: &str,
        patch: &TaskPatch,
        now: DateTime<Utc>,
    ) -> Result<Task, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                require_active_channel_sqlite_conn(&mut tx, room_id, channel_id).await?;
                let existing = list_tasks_sqlite_conn(&mut tx, room_id, channel_id).await?;
                let original = existing
                    .iter()
                    .find(|t| t.id == task_id)
                    .cloned()
                    .ok_or_else(|| DomainError::not_found("task_not_found", "任务不存在"))?;

                let mut task = apply_task_patch(&original, patch, now);
                if !patch.clear_assignee {
                    if let Some(ref assignee) = patch.assignee_member_id {
                        require_active_member_sqlite_conn(
                            &mut tx,
                            room_id,
                            channel_id,
                            assignee.as_deref(),
                        )
                        .await?;
                    }
                }
                let changed = task != original;
                if changed {
                    task.updated_at = now;
                    validate_task_graph(&existing, &task)?;
                    upsert_task_sqlite_conn(&mut tx, &task).await?;
                    append_task_event_sqlite_conn(&mut tx, room_id, channel_id, task_id, now)
                        .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if changed {
                    self.notify_channel_event(channel_id);
                }
                Ok(task)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                require_active_channel_pg_conn(&mut tx, room_id, channel_id).await?;
                let existing = list_tasks_pg_conn(&mut tx, room_id, channel_id).await?;
                let original = existing
                    .iter()
                    .find(|t| t.id == task_id)
                    .cloned()
                    .ok_or_else(|| DomainError::not_found("task_not_found", "任务不存在"))?;

                let mut task = apply_task_patch(&original, patch, now);
                if !patch.clear_assignee {
                    if let Some(ref assignee) = patch.assignee_member_id {
                        require_active_member_pg_conn(
                            &mut tx,
                            room_id,
                            channel_id,
                            assignee.as_deref(),
                        )
                        .await?;
                    }
                }
                let changed = task != original;
                if changed {
                    task.updated_at = now;
                    validate_task_graph(&existing, &task)?;
                    upsert_task_pg_conn(&mut tx, &task).await?;
                    append_task_event_pg_conn(&mut tx, room_id, channel_id, task_id, now).await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if changed {
                    self.notify_channel_event(channel_id);
                }
                Ok(task)
            }
        }
    }

    async fn save_task_inner(&self, task: &Task, emit_event: bool) -> Result<(), DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let existing =
                    list_tasks_sqlite_conn(&mut tx, &task.room_id, &task.channel_id).await?;
                validate_task_graph(&existing, task)?;
                upsert_task_sqlite_conn(&mut tx, task).await?;
                if emit_event {
                    append_task_event_sqlite_conn(
                        &mut tx,
                        &task.room_id,
                        &task.channel_id,
                        &task.id,
                        task.updated_at,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if emit_event {
                    self.notify_channel_event(&task.channel_id);
                }
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, &task.room_id, &task.channel_id).await?;
                let existing = list_tasks_pg_conn(&mut tx, &task.room_id, &task.channel_id).await?;
                validate_task_graph(&existing, task)?;
                upsert_task_pg_conn(&mut tx, task).await?;
                if emit_event {
                    append_task_event_pg_conn(
                        &mut tx,
                        &task.room_id,
                        &task.channel_id,
                        &task.id,
                        task.updated_at,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if emit_event {
                    self.notify_channel_event(&task.channel_id);
                }
            }
        }
        Ok(())
    }

    /// Save (insert or update) a task while locking the channel and enforcing parent/dependency
    /// DAG acyclicity inside a single transaction (without appending a room event).
    pub async fn save_task(&self, task: &Task) -> Result<(), DomainError> {
        self.save_task_inner(task, false).await
    }

    /// Atomically save a task and append a `'task'` room event inside the same transaction.
    pub async fn save_task_atomic(&self, task: &Task) -> Result<(), DomainError> {
        self.save_task_inner(task, true).await
    }

    async fn delete_task_inner(
        &self,
        room_id: &str,
        channel_id: &str,
        task_id: &str,
        at: DateTime<Utc>,
        emit_event: bool,
    ) -> Result<(), DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                require_active_channel_sqlite_conn(&mut tx, room_id, channel_id).await?;
                let row = sqlx::query(
                    "SELECT parent_task_id FROM tasks
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(task_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("task_not_found", "任务不存在"))?;
                let replacement_parent: Option<String> = row.get("parent_task_id");
                soft_delete_task_sqlite_conn(
                    &mut tx,
                    room_id,
                    channel_id,
                    task_id,
                    replacement_parent.as_deref(),
                    at,
                )
                .await?;
                if emit_event {
                    append_task_event_sqlite_conn(&mut tx, room_id, channel_id, task_id, at)
                        .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if emit_event {
                    self.notify_channel_event(channel_id);
                }
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                require_active_channel_pg_conn(&mut tx, room_id, channel_id).await?;
                let row = sqlx::query(
                    "SELECT parent_task_id FROM tasks
                     WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(task_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("task_not_found", "任务不存在"))?;
                let replacement_parent: Option<String> = row.get("parent_task_id");
                soft_delete_task_pg_conn(
                    &mut tx,
                    room_id,
                    channel_id,
                    task_id,
                    replacement_parent.as_deref(),
                    at,
                )
                .await?;
                if emit_event {
                    append_task_event_pg_conn(&mut tx, room_id, channel_id, task_id, at).await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if emit_event {
                    self.notify_channel_event(channel_id);
                }
            }
        }
        Ok(())
    }

    /// Soft-delete a task, reparent its direct children to its parent, and remove incident edges
    /// inside a single channel-locked transaction (without appending a room event).
    pub async fn delete_task(
        &self,
        room_id: &str,
        channel_id: &str,
        task_id: &str,
        at: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        self.delete_task_inner(room_id, channel_id, task_id, at, false)
            .await
    }

    /// Atomically soft-delete a task and append a `'task'` room event inside the same transaction.
    pub async fn delete_task_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        task_id: &str,
        at: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        self.delete_task_inner(room_id, channel_id, task_id, at, true)
            .await
    }

    /// Soft-delete all tasks in `channel_id` matching any status in `statuses` inside a single
    /// channel-locked transaction, reparenting surviving children cleanly.
    pub async fn clear_tasks_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        statuses: &[String],
        at: DateTime<Utc>,
    ) -> Result<usize, DomainError> {
        if statuses.is_empty() {
            return Ok(0);
        }
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                require_active_channel_sqlite_conn(&mut tx, room_id, channel_id).await?;
                let tasks = list_tasks_sqlite_conn(&mut tx, room_id, channel_id).await?;
                let mut parents: HashMap<String, Option<String>> = tasks
                    .iter()
                    .map(|t| (t.id.clone(), t.parent_task_id.clone()))
                    .collect();
                let mut deleted = 0usize;
                for task in &tasks {
                    if !statuses.iter().any(|s| s == task.status.as_str()) {
                        continue;
                    }
                    let replacement = parents.get(&task.id).cloned().flatten();
                    for parent_slot in parents.values_mut() {
                        if parent_slot.as_deref() == Some(task.id.as_str()) {
                            *parent_slot = replacement.clone();
                        }
                    }
                    soft_delete_task_sqlite_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        &task.id,
                        replacement.as_deref(),
                        at,
                    )
                    .await?;
                    deleted += 1;
                }
                if deleted > 0 {
                    append_task_event_sqlite_conn(&mut tx, room_id, channel_id, channel_id, at)
                        .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if deleted > 0 {
                    self.notify_channel_event(channel_id);
                }
                Ok(deleted)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                require_active_channel_pg_conn(&mut tx, room_id, channel_id).await?;
                let tasks = list_tasks_pg_conn(&mut tx, room_id, channel_id).await?;
                let mut parents: HashMap<String, Option<String>> = tasks
                    .iter()
                    .map(|t| (t.id.clone(), t.parent_task_id.clone()))
                    .collect();
                let mut deleted = 0usize;
                for task in &tasks {
                    if !statuses.iter().any(|s| s == task.status.as_str()) {
                        continue;
                    }
                    let replacement = parents.get(&task.id).cloned().flatten();
                    for parent_slot in parents.values_mut() {
                        if parent_slot.as_deref() == Some(task.id.as_str()) {
                            *parent_slot = replacement.clone();
                        }
                    }
                    soft_delete_task_pg_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        &task.id,
                        replacement.as_deref(),
                        at,
                    )
                    .await?;
                    deleted += 1;
                }
                if deleted > 0 {
                    append_task_event_pg_conn(&mut tx, room_id, channel_id, channel_id, at).await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if deleted > 0 {
                    self.notify_channel_event(channel_id);
                }
                Ok(deleted)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{migrate_sqlite, open_sqlite_pool};
    use conflua_domain::models::{Channel, ChannelStatus, Room, WorkspaceKind};
    use tempfile::tempdir;

    #[tokio::test]
    async fn update_task_atomic_prevents_lost_updates_rejects_deleted_and_refreshes_dep_owners() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("tasks_atomic.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 8).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let t0 = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(t0),
                archived_at: None,
                repository_key: None,
                room_kind: conflua_domain::models::RoomKind::Project,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "general".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(t0),
                archived_at: None,
            })
            .await
            .unwrap();

        let mut dep = Task {
            id: "t-dep".into(),
            room_id: "r1".into(),
            channel_id: "c1".into(),
            seq: 0,
            parent_task_id: None,
            depends_on_task_ids: vec![],
            title: "Dep".into(),
            description: Some("   ".into()),
            status: TaskStatus::Todo,
            assignee_member_id: None,
            created_by_member_id: None,
            note: Some("".into()),
            source_message_seq: None,
            created_at: t0,
            updated_at: t0,
            started_at: None,
            finished_at: None,
        };
        let dep = storage.create_task_atomic(&mut dep).await.unwrap();
        assert_eq!(dep.description, None);
        assert_eq!(dep.note, None);

        let mut owner = Task {
            id: "t-owner".into(),
            room_id: "r1".into(),
            channel_id: "c1".into(),
            seq: 0,
            parent_task_id: None,
            depends_on_task_ids: vec!["t-dep".into(), "t-dep".into()],
            title: "Owner".into(),
            description: None,
            status: TaskStatus::Todo,
            assignee_member_id: None,
            created_by_member_id: None,
            note: None,
            source_message_seq: None,
            created_at: t0,
            updated_at: t0,
            started_at: None,
            finished_at: None,
        };
        let owner = storage.create_task_atomic(&mut owner).await.unwrap();
        assert_eq!(owner.depends_on_task_ids, vec!["t-dep".to_string()]);

        // Concurrent disjoint field patches must both survive (no lost update).
        let s1 = storage.clone();
        let s2 = storage.clone();
        let h1 = tokio::spawn(async move {
            s1.update_task_atomic(
                "r1",
                "c1",
                "t-owner",
                &TaskPatch {
                    status: Some(TaskStatus::InProgress),
                    ..Default::default()
                },
                Utc::now(),
            )
            .await
            .unwrap()
        });
        let h2 = tokio::spawn(async move {
            s2.update_task_atomic(
                "r1",
                "c1",
                "t-owner",
                &TaskPatch {
                    note: Some(Some("progress note".into())),
                    ..Default::default()
                },
                Utc::now(),
            )
            .await
            .unwrap()
        });
        h1.await.unwrap();
        h2.await.unwrap();

        let latest = storage
            .list_tasks("r1", "c1")
            .await
            .unwrap()
            .into_iter()
            .find(|t| t.id == "t-owner")
            .unwrap();
        assert_eq!(latest.status, TaskStatus::InProgress);
        assert_eq!(latest.note.as_deref(), Some("progress note"));

        // Deleting `t-dep` refreshes `t-owner.updated_at` and removes its dependency.
        let t_del = latest.updated_at + chrono::Duration::seconds(5);
        storage
            .delete_task_atomic("r1", "c1", "t-dep", t_del)
            .await
            .unwrap();
        let after_del = storage
            .list_tasks("r1", "c1")
            .await
            .unwrap()
            .into_iter()
            .find(|t| t.id == "t-owner")
            .unwrap();
        assert!(after_del.depends_on_task_ids.is_empty());
        assert_eq!(after_del.updated_at, t_del);

        // Updating deleted `t-dep` must return 404 task_not_found, not silently upsert.
        let err = storage
            .update_task_atomic(
                "r1",
                "c1",
                "t-dep",
                &TaskPatch {
                    title: Some("Ghost".into()),
                    ..Default::default()
                },
                Utc::now(),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, "task_not_found");
    }
}
