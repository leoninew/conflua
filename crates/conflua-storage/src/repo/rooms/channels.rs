use std::collections::HashSet;

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{Channel, WorkspaceKind};

use super::{channel_from_pg, channel_from_sqlite, ChannelListFilter, ChannelListPage};
use crate::pool::DbPool;
use crate::repo::locks::{begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_room_pg};
use crate::repo::{escape_like, format_ts, map_sqlx_error, PoolRef, Storage};

impl Storage {
    pub async fn list_channels(
        &self,
        room_id: &str,
        status: Option<&str>,
    ) -> Result<Vec<Channel>, DomainError> {
        let page = self
            .list_channels_filtered(
                room_id,
                &ChannelListFilter {
                    status,
                    keyword: None,
                    limit: None,
                    offset: None,
                },
            )
            .await?;
        Ok(page.channels)
    }

    /// List channels in `room_id` with SQL-pushed `status`, case-insensitive `keyword`,
    /// `limit`, and `offset` filtering, returning both the page and exact matched `total`.
    pub async fn list_channels_filtered(
        &self,
        room_id: &str,
        filter: &ChannelListFilter<'_>,
    ) -> Result<ChannelListPage, DomainError> {
        let filter_status = filter.status.filter(|&s| s != "all");
        let keyword_like = filter
            .keyword
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|kw| format!("%{}%", escape_like(&kw.to_lowercase())));
        let offset = filter.offset.unwrap_or(0).max(0);
        let limit = filter.limit.map(|l| l.max(0));
        let needs_pagination = limit.is_some() || offset > 0;

        let order_by = match filter_status {
            Some("archived") => "archived_at DESC, id DESC",
            Some(_) => "is_default DESC, created_at ASC, id ASC",
            None => {
                "CASE WHEN status = 'active' THEN 0 ELSE 1 END ASC, \
                 is_default DESC, \
                 CASE WHEN status = 'active' THEN created_at ELSE NULL END ASC, \
                 CASE WHEN status = 'archived' THEN archived_at ELSE NULL END DESC, \
                 CASE WHEN status = 'active' THEN id ELSE NULL END ASC, \
                 id DESC"
            }
        };

        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut clauses = vec!["room_id = ?".to_string(), "is_deleted = 0".to_string()];
                let mut text_binds: Vec<String> = vec![room_id.to_string()];
                if let Some(st) = filter_status {
                    clauses.push("status = ?".to_string());
                    text_binds.push(st.to_string());
                }
                if let Some(ref like_pat) = keyword_like {
                    clauses.push("LOWER(name) LIKE ? ESCAPE '\\'".to_string());
                    text_binds.push(like_pat.clone());
                }
                let where_sql = clauses.join(" AND ");

                let total_opt = if needs_pagination {
                    let count_sql = format!("SELECT COUNT(*) FROM channels WHERE {where_sql}");
                    let mut cq = sqlx::query_scalar::<_, i64>(&count_sql);
                    for b in &text_binds {
                        cq = cq.bind(b);
                    }
                    let total = cq.fetch_one(p).await.map_err(map_sqlx_error)? as usize;
                    if total == 0 || offset as usize >= total || limit == Some(0) {
                        return Ok(ChannelListPage {
                            channels: Vec::new(),
                            total,
                        });
                    }
                    Some(total)
                } else {
                    None
                };

                let mut sql = format!(
                    "SELECT id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, archived_at
                     FROM channels WHERE {where_sql} ORDER BY {order_by}"
                );
                if limit.is_some() || offset > 0 {
                    sql.push_str(" LIMIT ? OFFSET ?");
                }
                let mut q = sqlx::query(&sql);
                for b in &text_binds {
                    q = q.bind(b);
                }
                if let Some(lim) = limit {
                    q = q.bind(lim).bind(offset);
                } else if offset > 0 {
                    q = q.bind(-1_i64).bind(offset);
                }
                let rows = q.fetch_all(p).await.map_err(map_sqlx_error)?;
                let channels: Vec<Channel> = rows.iter().map(channel_from_sqlite).collect();
                let total = total_opt.unwrap_or(channels.len());
                Ok(ChannelListPage { channels, total })
            }
            PoolRef::Postgres(p) => {
                let mut idx = 1usize;
                let mut next_param = || {
                    let s = format!("${idx}");
                    idx += 1;
                    s
                };
                let mut clauses = vec![
                    format!("room_id = {}", next_param()),
                    "NOT is_deleted".to_string(),
                ];
                let mut text_binds: Vec<String> = vec![room_id.to_string()];
                if let Some(st) = filter_status {
                    clauses.push(format!("status = {}", next_param()));
                    text_binds.push(st.to_string());
                }
                if let Some(ref like_pat) = keyword_like {
                    clauses.push(format!("LOWER(name) LIKE {} ESCAPE '\\'", next_param()));
                    text_binds.push(like_pat.clone());
                }
                let where_sql = clauses.join(" AND ");

                let total_opt = if needs_pagination {
                    let count_sql =
                        format!("SELECT COUNT(*)::BIGINT FROM channels WHERE {where_sql}");
                    let mut cq = sqlx::query_scalar::<_, i64>(&count_sql);
                    for b in &text_binds {
                        cq = cq.bind(b);
                    }
                    let total = cq.fetch_one(p).await.map_err(map_sqlx_error)? as usize;
                    if total == 0 || offset as usize >= total || limit == Some(0) {
                        return Ok(ChannelListPage {
                            channels: Vec::new(),
                            total,
                        });
                    }
                    Some(total)
                } else {
                    None
                };

                let mut sql = format!(
                    "SELECT id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, archived_at
                     FROM channels WHERE {where_sql} ORDER BY {order_by}"
                );
                if limit.is_some() {
                    sql.push_str(&format!(" LIMIT {}", next_param()));
                }
                if offset > 0 {
                    sql.push_str(&format!(" OFFSET {}", next_param()));
                }
                let mut q = sqlx::query(&sql);
                for b in &text_binds {
                    q = q.bind(b);
                }
                if let Some(lim) = limit {
                    q = q.bind(lim);
                }
                if offset > 0 {
                    q = q.bind(offset);
                }
                let rows = q.fetch_all(p).await.map_err(map_sqlx_error)?;
                let channels: Vec<Channel> = rows.iter().map(channel_from_pg).collect();
                let total = total_opt.unwrap_or(channels.len());
                Ok(ChannelListPage { channels, total })
            }
        }
    }

    pub async fn find_channel(&self, channel_id: &str) -> Result<Option<Channel>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT c.id, c.room_id, c.name, c.description, c.worktree_path, c.is_default, c.status, c.workspace_kind, c.branch, c.base_branch, c.base_commit, c.created_at, c.archived_at
                     FROM channels c
                     INNER JOIN rooms r ON r.id = c.room_id AND r.is_deleted = 0
                     WHERE c.id = ? AND c.is_deleted = 0",
                )
                .bind(channel_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(channel_from_sqlite))
            }
            PoolRef::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT c.id, c.room_id, c.name, c.description, c.worktree_path, c.is_default, c.status, c.workspace_kind, c.branch, c.base_branch, c.base_commit, c.created_at, c.archived_at
                     FROM channels c
                     INNER JOIN rooms r ON r.id = c.room_id AND NOT r.is_deleted
                     WHERE c.id = $1 AND NOT c.is_deleted",
                )
                .bind(channel_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(channel_from_pg))
            }
        }
    }

    pub async fn get_channel(&self, channel_id: &str) -> Result<Channel, DomainError> {
        self.find_channel(channel_id)
            .await?
            .ok_or_else(|| DomainError::not_found("channel_not_found", "频道不存在"))
    }

    pub async fn insert_channel(&self, channel: &Channel) -> Result<(), DomainError> {
        let created_at = channel.created_at.unwrap_or_else(Utc::now);
        let worktree_path = if channel.workspace_kind == WorkspaceKind::Worktree {
            Some(channel.working_path.as_str())
        } else {
            None
        };
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                sqlx::query(
                    "INSERT INTO channels (id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, is_deleted)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
                )
                .bind(&channel.id)
                .bind(&channel.room_id)
                .bind(&channel.name)
                .bind(&channel.description)
                .bind(worktree_path)
                .bind(i64::from(channel.is_default))
                .bind(channel.status.as_str())
                .bind(channel.workspace_kind.as_str())
                .bind(&channel.branch)
                .bind(&channel.base_branch)
                .bind(&channel.base_commit)
                .bind(format_ts(created_at))
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, &channel.room_id).await?;
                sqlx::query(
                    "INSERT INTO channels (id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, is_deleted)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, false)",
                )
                .bind(&channel.id)
                .bind(&channel.room_id)
                .bind(&channel.name)
                .bind(&channel.description)
                .bind(worktree_path)
                .bind(channel.is_default)
                .bind(channel.status.as_str())
                .bind(channel.workspace_kind.as_str())
                .bind(&channel.branch)
                .bind(&channel.base_branch)
                .bind(&channel.base_commit)
                .bind(created_at)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    pub async fn update_channel(&self, channel: &Channel) -> Result<(), DomainError> {
        let now = Utc::now();
        let affected = match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let affected = sqlx::query(
                    "UPDATE channels SET name = ?, description = ?, status = ?, archived_at = ?, updated_at = ?
                     WHERE room_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(&channel.name)
                .bind(&channel.description)
                .bind(channel.status.as_str())
                .bind(channel.archived_at.map(format_ts))
                .bind(format_ts(now))
                .bind(&channel.room_id)
                .bind(&channel.id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, &channel.room_id).await?;
                lock_channel_pg(&mut tx, &channel.room_id, &channel.id).await?;
                let affected = sqlx::query(
                    "UPDATE channels SET name = $1, description = $2, status = $3, archived_at = $4, updated_at = $5
                     WHERE room_id = $6 AND id = $7 AND NOT is_deleted",
                )
                .bind(&channel.name)
                .bind(&channel.description)
                .bind(channel.status.as_str())
                .bind(channel.archived_at)
                .bind(now)
                .bind(&channel.room_id)
                .bind(&channel.id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
        };
        if affected == 0 {
            return Err(DomainError::not_found("channel_not_found", "频道不存在"));
        }
        Ok(())
    }

    pub async fn delete_channel(
        &self,
        room_id: &str,
        channel_id: &str,
        deleted_at: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        let affected = match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let affected = sqlx::query(
                    "UPDATE channels SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(format_ts(deleted_at))
                .bind(format_ts(deleted_at))
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                let affected = sqlx::query(
                    "UPDATE channels SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND id = $3 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
        };
        if affected == 0 {
            return Err(DomainError::not_found("channel_not_found", "频道不存在"));
        }
        Ok(())
    }

    // -------------------- Sessions --------------------

    /// Check if a channel row `(room_id, channel_id)` exists (including soft-deleted rows).
    pub async fn channel_exists_any(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<bool, DomainError> {
        let found: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => {
                sqlx::query_scalar("SELECT 1 FROM channels WHERE room_id = ? AND id = ? LIMIT 1")
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_optional(p)
                    .await
                    .map_err(map_sqlx_error)?
            }
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT 1::bigint FROM channels WHERE room_id = $1 AND id = $2 LIMIT 1",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        Ok(found.is_some())
    }

    /// Return deduplicated session IDs bound to non-deleted agent members in a channel.
    pub async fn list_active_channel_session_ids(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<Vec<String>, DomainError> {
        let rows: Vec<String> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT session_id FROM members
                 WHERE room_id = ? AND channel_id = ? AND kind = 'agent'
                   AND session_id IS NOT NULL AND is_deleted = 0
                 ORDER BY rowid ASC",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_all(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT session_id FROM members
                 WHERE room_id = $1 AND channel_id = $2 AND kind = 'agent'
                   AND session_id IS NOT NULL AND NOT is_deleted
                 ORDER BY insertion_order ASC",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_all(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for sid in rows {
            if !sid.trim().is_empty() && seen.insert(sid.clone()) {
                out.push(sid);
            }
        }
        Ok(out)
    }

    /// Return deduplicated session IDs bound to non-deleted `managed` agent members in a channel
    /// (excluding `external` members whose terminals must never be closed by Conflua).
    pub async fn list_active_managed_channel_session_ids(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<Vec<String>, DomainError> {
        let rows: Vec<String> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT session_id FROM members
                 WHERE room_id = ? AND channel_id = ? AND kind = 'agent'
                   AND hosting_mode = 'managed'
                   AND session_id IS NOT NULL AND is_deleted = 0
                 ORDER BY rowid ASC",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_all(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT session_id FROM members
                 WHERE room_id = $1 AND channel_id = $2 AND kind = 'agent'
                   AND hosting_mode = 'managed'
                   AND session_id IS NOT NULL AND NOT is_deleted
                 ORDER BY insertion_order ASC",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_all(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for sid in rows {
            if !sid.trim().is_empty() && seen.insert(sid.clone()) {
                out.push(sid);
            }
        }
        Ok(out)
    }

    /// Check whether there are active `submitting` deliveries in a room (or specific channel).
    pub async fn has_submitting_deliveries(
        &self,
        room_id: &str,
        channel_id: Option<&str>,
    ) -> Result<bool, DomainError> {
        let found: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => match channel_id {
                Some(ch_id) => sqlx::query_scalar(
                    "SELECT 1 FROM deliveries
                     WHERE room_id = ? AND channel_id = ? AND status = 'submitting' AND is_deleted = 0
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(ch_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?,
                None => sqlx::query_scalar(
                    "SELECT 1 FROM deliveries
                     WHERE room_id = ? AND status = 'submitting' AND is_deleted = 0
                     LIMIT 1",
                )
                .bind(room_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?,
            },
            PoolRef::Postgres(p) => match channel_id {
                Some(ch_id) => sqlx::query_scalar(
                    "SELECT 1::bigint FROM deliveries
                     WHERE room_id = $1 AND channel_id = $2 AND status = 'submitting' AND NOT is_deleted
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(ch_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?,
                None => sqlx::query_scalar(
                    "SELECT 1::bigint FROM deliveries
                     WHERE room_id = $1 AND status = 'submitting' AND NOT is_deleted
                     LIMIT 1",
                )
                .bind(room_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?,
            },
        };
        Ok(found.is_some())
    }

    /// Return true if `session_id` is still actively bound to any non-deleted agent member
    /// in any non-deleted `active` channel of any non-deleted room.
    pub async fn has_active_session_bindings(&self, session_id: &str) -> Result<bool, DomainError> {
        let found: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT 1
                 FROM members m
                 JOIN channels c ON c.room_id = m.room_id AND c.id = m.channel_id
                 JOIN rooms r ON r.id = m.room_id
                 WHERE LOWER(m.session_id) = LOWER(?)
                   AND m.kind = 'agent'
                   AND m.is_deleted = 0
                   AND c.is_deleted = 0
                   AND c.status = 'active'
                   AND r.is_deleted = 0
                 LIMIT 1",
            )
            .bind(session_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT 1::bigint
                 FROM members m
                 JOIN channels c ON c.room_id = m.room_id AND c.id = m.channel_id
                 JOIN rooms r ON r.id = m.room_id
                 WHERE LOWER(m.session_id) = LOWER($1)
                   AND m.kind = 'agent'
                   AND NOT m.is_deleted
                   AND NOT c.is_deleted
                   AND c.status = 'active'
                   AND NOT r.is_deleted
                 LIMIT 1",
            )
            .bind(session_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        Ok(found.is_some())
    }

    /// Look up the stored runtime name for a session across rooms (best-effort helper).
    pub async fn find_session_runtime(
        &self,
        session_id: &str,
    ) -> Result<Option<String>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT runtime FROM sessions WHERE LOWER(id) = LOWER(?) LIMIT 1",
            )
            .bind(session_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error),
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT runtime FROM sessions WHERE LOWER(id) = LOWER($1) LIMIT 1",
            )
            .bind(session_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error),
        }
    }
}
