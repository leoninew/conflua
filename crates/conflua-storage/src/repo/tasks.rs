use std::collections::HashMap;

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{validate_task_graph, Task, TaskStatus};
use sqlx::{postgres::PgRow, sqlite::SqliteRow, PgConnection, Row, SqliteConnection};

use super::locks::{begin_pg_write, begin_sqlite_write, lock_channel_pg};
use super::{format_ts, map_sqlx_error, parse_ts, Storage};
use crate::pool::DbPool;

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

    sqlx::query(
        "DELETE FROM task_dependencies
         WHERE room_id = ? AND channel_id = ? AND (task_id = ? OR depends_on_task_id = ?)",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(task_id)
    .bind(task_id)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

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

    sqlx::query(
        "DELETE FROM task_dependencies
         WHERE room_id = $1 AND channel_id = $2 AND (task_id = $3 OR depends_on_task_id = $3)",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(task_id)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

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

impl Storage {
    pub async fn next_task_seq(&self, room_id: &str, channel_id: &str) -> Result<i64, DomainError> {
        let max_seq: Option<i64> = match &self.pool {
            DbPool::Sqlite(p) => sqlx::query_scalar(
                "SELECT MAX(seq) FROM tasks WHERE room_id = ? AND channel_id = ?",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error)?,
            DbPool::Postgres(p) => sqlx::query_scalar(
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

    pub async fn list_tasks(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<Vec<Task>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                list_tasks_sqlite_conn(&mut conn, room_id, channel_id).await
            }
            DbPool::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                list_tasks_pg_conn(&mut conn, room_id, channel_id).await
            }
        }
    }

    /// Atomically lock the channel, allocate `MAX(seq) + 1`, validate the parent/dependency DAG,
    /// and insert the task and its dependencies inside a single transaction.
    pub async fn create_task_atomic(&self, task: &mut Task) -> Result<Task, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let max_seq: Option<i64> = sqlx::query_scalar(
                    "SELECT MAX(seq) FROM tasks WHERE room_id = ? AND channel_id = ?",
                )
                .bind(&task.room_id)
                .bind(&task.channel_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                task.seq = max_seq.unwrap_or(0) + 1;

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
                Ok(task.clone())
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, &task.room_id, &task.channel_id).await?;
                let max_seq: Option<i64> = sqlx::query_scalar(
                    "SELECT MAX(seq) FROM tasks WHERE room_id = $1 AND channel_id = $2",
                )
                .bind(&task.room_id)
                .bind(&task.channel_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                task.seq = max_seq.unwrap_or(0) + 1;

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
                Ok(task.clone())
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
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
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
                Ok(deleted)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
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
                Ok(deleted)
            }
        }
    }
}
