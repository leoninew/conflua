use conflua_domain::domain_error::DomainError;
use conflua_domain::models::Message;
use sqlx::{postgres::PgRow, sqlite::SqliteRow, Row};

use super::filter::{
    pg_placeholders, push_pg_message_filter_clauses, push_sqlite_message_filter_clauses,
    sqlite_placeholders,
};
use super::helpers::{
    hydrate_message_pg_conn, hydrate_message_sqlite_conn, hydrate_messages_pg_conn,
    hydrate_messages_sqlite_conn,
};
use super::{BindValue, MessageWindowPage, PgBind, PublicationRecord};
use crate::repo::{map_sqlx_error, MessageFilter, PoolRef, Storage};

impl Storage {
    /// Lightweight single-query existence check for a non-deleted message in a channel
    /// (avoids hydrating sender, mentions, recipients, and deliveries when only existence matters).
    pub async fn message_exists_in_channel(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
    ) -> Result<bool, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let exists: Option<i64> = sqlx::query_scalar(
                    "SELECT 1 FROM messages
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(exists.is_some())
            }
            PoolRef::Postgres(p) => {
                let exists: Option<i64> = sqlx::query_scalar(
                    "SELECT 1::BIGINT FROM messages
                     WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(exists.is_some())
            }
        }
    }

    pub async fn find_message(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
    ) -> Result<Option<Message>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, sender_channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, message_kind, meta_json, created_at
                     FROM messages WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        hydrate_message_sqlite_conn(&mut conn, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, sender_channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, message_kind, meta_json, created_at
                     FROM messages WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        hydrate_message_pg_conn(&mut conn, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
        }
    }

    pub async fn find_message_by_seq(
        &self,
        room_id: &str,
        channel_id: &str,
        seq: i64,
    ) -> Result<Option<Message>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, sender_channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, message_kind, meta_json, created_at
                     FROM messages WHERE room_id = ? AND channel_id = ? AND seq = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(seq)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        hydrate_message_sqlite_conn(&mut conn, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, sender_channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, message_kind, meta_json, created_at
                     FROM messages WHERE room_id = $1 AND channel_id = $2 AND seq = $3 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(seq)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        hydrate_message_pg_conn(&mut conn, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
        }
    }

    pub async fn find_publication(
        &self,
        room_id: &str,
        channel_id: &str,
        publisher_id: &str,
        publication_id: &str,
    ) -> Result<Option<Message>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, sender_channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, message_kind, meta_json, created_at
                     FROM messages WHERE room_id = ? AND channel_id = ? AND publisher_id = ? AND publication_id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(publisher_id)
                .bind(publication_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        hydrate_message_sqlite_conn(&mut conn, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, sender_channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, message_kind, meta_json, created_at
                     FROM messages WHERE room_id = $1 AND channel_id = $2 AND publisher_id = $3 AND publication_id = $4 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(publisher_id)
                .bind(publication_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        hydrate_message_pg_conn(&mut conn, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
        }
    }

    /// Look up a publication record including soft-deleted rows so callers can distinguish
    /// active replay (`PublicationRecord::Active`) from cleared/deleted (`PublicationRecord::Cleared`).
    pub async fn find_publication_state(
        &self,
        room_id: &str,
        channel_id: &str,
        publisher_id: &str,
        publication_id: &str,
    ) -> Result<Option<PublicationRecord>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, sender_channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, message_kind, meta_json, created_at, is_deleted
                     FROM messages
                     WHERE room_id = ? AND channel_id = ? AND publisher_id = ? AND publication_id = ?
                     ORDER BY is_deleted ASC, seq DESC LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(publisher_id)
                .bind(publication_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    None => Ok(None),
                    Some(r) if r.get::<i64, _>("is_deleted") != 0 => {
                        Ok(Some(PublicationRecord::Cleared))
                    }
                    Some(r) => Ok(Some(PublicationRecord::Active(Box::new(
                        hydrate_message_sqlite_conn(&mut conn, room_id, channel_id, &r).await?,
                    )))),
                }
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, sender_channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, message_kind, meta_json, created_at, is_deleted
                     FROM messages
                     WHERE room_id = $1 AND channel_id = $2 AND publisher_id = $3 AND publication_id = $4
                     ORDER BY is_deleted ASC, seq DESC LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(publisher_id)
                .bind(publication_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    None => Ok(None),
                    Some(r) if r.get::<bool, _>("is_deleted") => {
                        Ok(Some(PublicationRecord::Cleared))
                    }
                    Some(r) => Ok(Some(PublicationRecord::Active(Box::new(
                        hydrate_message_pg_conn(&mut conn, room_id, channel_id, &r).await?,
                    )))),
                }
            }
        }
    }

    /// Fetch hydrated message updates filtered by visibility, literal keyword, and `retained_ids`,
    /// ordered by `seq ASC`, aligned with `repositories/messages.py::list_updates`.
    pub async fn list_message_updates(
        &self,
        room_id: &str,
        channel_id: &str,
        message_ids: &[String],
        retained_ids: &[String],
        member_id: Option<&str>,
        keyword: Option<&str>,
    ) -> Result<Vec<Message>, DomainError> {
        if message_ids.is_empty() {
            return Ok(Vec::new());
        }
        let kw_trimmed = keyword.map(str::trim).filter(|s| !s.is_empty());
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut clauses = vec![
                    "m.room_id = ?".to_string(),
                    "m.channel_id = ?".to_string(),
                    "m.is_deleted = 0".to_string(),
                    format!("m.id IN ({})", sqlite_placeholders(message_ids.len())),
                ];
                let mut binds: Vec<BindValue> = vec![
                    BindValue::Text(room_id.to_string()),
                    BindValue::Text(channel_id.to_string()),
                ];
                for id in message_ids {
                    binds.push(BindValue::Text(id.clone()));
                }

                let mut match_criteria = Vec::new();
                if let Some(mid) = member_id {
                    match_criteria.push(
                        "(m.publisher_id = ? OR EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id = ?))"
                            .to_string(),
                    );
                    binds.push(BindValue::Text(mid.to_string()));
                    binds.push(BindValue::Text(mid.to_string()));
                }
                if let Some(kw) = kw_trimmed {
                    match_criteria.push("instr(m.content, ?) > 0".to_string());
                    binds.push(BindValue::Text(kw.to_string()));
                }
                if !match_criteria.is_empty() {
                    let matched = format!("({})", match_criteria.join(" AND "));
                    if retained_ids.is_empty() {
                        clauses.push(matched);
                    } else {
                        clauses.push(format!(
                            "({matched} OR m.id IN ({}))",
                            sqlite_placeholders(retained_ids.len())
                        ));
                        for id in retained_ids {
                            binds.push(BindValue::Text(id.clone()));
                        }
                    }
                }

                let sql = format!(
                    "SELECT m.id, m.sender_channel_id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.message_kind, m.meta_json, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq ASC",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = match b {
                        BindValue::Text(s) => q.bind(s),
                        BindValue::I64(n) => q.bind(*n),
                    };
                }
                let rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
                let row_refs: Vec<&SqliteRow> = rows.iter().collect();
                hydrate_messages_sqlite_conn(&mut conn, room_id, channel_id, &row_refs).await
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
                    format!("m.room_id = {}", next_param()),
                    format!("m.channel_id = {}", next_param()),
                    "NOT m.is_deleted".to_string(),
                    format!(
                        "m.id IN ({})",
                        pg_placeholders(message_ids.len(), &mut next_param)
                    ),
                ];
                let mut binds: Vec<PgBind> = vec![
                    PgBind::Text(room_id.to_string()),
                    PgBind::Text(channel_id.to_string()),
                ];
                for id in message_ids {
                    binds.push(PgBind::Text(id.clone()));
                }

                let mut match_criteria = Vec::new();
                if let Some(mid) = member_id {
                    let p1 = next_param();
                    let p2 = next_param();
                    match_criteria.push(format!(
                        "(m.publisher_id = {p1} OR EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id = {p2}))"
                    ));
                    binds.push(PgBind::Text(mid.to_string()));
                    binds.push(PgBind::Text(mid.to_string()));
                }
                if let Some(kw) = kw_trimmed {
                    let p1 = next_param();
                    match_criteria.push(format!("strpos(m.content, {p1}) > 0"));
                    binds.push(PgBind::Text(kw.to_string()));
                }
                if !match_criteria.is_empty() {
                    let matched = format!("({})", match_criteria.join(" AND "));
                    if retained_ids.is_empty() {
                        clauses.push(matched);
                    } else {
                        clauses.push(format!(
                            "({matched} OR m.id IN ({}))",
                            pg_placeholders(retained_ids.len(), &mut next_param)
                        ));
                        for id in retained_ids {
                            binds.push(PgBind::Text(id.clone()));
                        }
                    }
                }

                let sql = format!(
                    "SELECT m.id, m.sender_channel_id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.message_kind, m.meta_json, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq ASC",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = match b {
                        PgBind::Text(s) => q.bind(s),
                        PgBind::I64(n) => q.bind(*n),
                        PgBind::Ts(dt) => q.bind(*dt),
                    };
                }
                let rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
                let row_refs: Vec<&PgRow> = rows.iter().collect();
                hydrate_messages_pg_conn(&mut conn, room_id, channel_id, &row_refs).await
            }
        }
    }

    /// Advanced message window query supporting `member_id`, literal `keyword`,
    /// 17-field `search_filter`, `before_seq`, `after_seq`, `since`, `until`, and bounded `limit`.
    pub async fn select_message_window(
        &self,
        room_id: &str,
        channel_id: &str,
        filter: &MessageFilter,
    ) -> Result<Vec<Message>, DomainError> {
        let limit = filter.normalized_limit();
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut clauses = vec![
                    "m.room_id = ?".to_string(),
                    "m.channel_id = ?".to_string(),
                    "m.is_deleted = 0".to_string(),
                ];
                let mut binds: Vec<BindValue> = vec![
                    BindValue::Text(room_id.to_string()),
                    BindValue::Text(channel_id.to_string()),
                ];
                push_sqlite_message_filter_clauses(filter, &mut clauses, &mut binds);
                if let Some(bseq) = filter.before_seq {
                    clauses.push("m.seq < ?".to_string());
                    binds.push(BindValue::I64(bseq));
                }
                if let Some(aseq) = filter.after_seq {
                    clauses.push("m.seq > ?".to_string());
                    binds.push(BindValue::I64(aseq));
                }
                let sql = format!(
                    "SELECT m.id, m.sender_channel_id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.message_kind, m.meta_json, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq DESC LIMIT ?",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = match b {
                        BindValue::Text(s) => q.bind(s),
                        BindValue::I64(n) => q.bind(*n),
                    };
                }
                q = q.bind(limit);
                let rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
                let row_refs: Vec<&SqliteRow> = rows.iter().rev().collect();
                hydrate_messages_sqlite_conn(&mut conn, room_id, channel_id, &row_refs).await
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
                    format!("m.room_id = {}", next_param()),
                    format!("m.channel_id = {}", next_param()),
                    "NOT m.is_deleted".to_string(),
                ];
                let mut binds: Vec<PgBind> = vec![
                    PgBind::Text(room_id.to_string()),
                    PgBind::Text(channel_id.to_string()),
                ];
                push_pg_message_filter_clauses(filter, &mut clauses, &mut binds, &mut next_param);
                if let Some(bseq) = filter.before_seq {
                    let p1 = next_param();
                    clauses.push(format!("m.seq < {p1}"));
                    binds.push(PgBind::I64(bseq));
                }
                if let Some(aseq) = filter.after_seq {
                    let p1 = next_param();
                    clauses.push(format!("m.seq > {p1}"));
                    binds.push(PgBind::I64(aseq));
                }
                let limit_p = next_param();
                let sql = format!(
                    "SELECT m.id, m.sender_channel_id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.message_kind, m.meta_json, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq DESC LIMIT {limit_p}",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = match b {
                        PgBind::Text(s) => q.bind(s),
                        PgBind::I64(n) => q.bind(*n),
                        PgBind::Ts(dt) => q.bind(*dt),
                    };
                }
                q = q.bind(limit);
                let rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
                let row_refs: Vec<&PgRow> = rows.iter().rev().collect();
                hydrate_messages_pg_conn(&mut conn, room_id, channel_id, &row_refs).await
            }
        }
    }

    /// Paginated message window query returning exact `has_more` and `has_newer` flags
    /// matching `src/conflua/infrastructure/persistence/repositories/messages.py::select_window`.
    pub async fn select_message_window_page(
        &self,
        room_id: &str,
        channel_id: &str,
        filter: &MessageFilter,
        forward: bool,
    ) -> Result<MessageWindowPage, DomainError> {
        let limit = filter.normalized_limit();
        let limit_usize = limit as usize;
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut base_clauses = vec![
                    "m.room_id = ?".to_string(),
                    "m.channel_id = ?".to_string(),
                    "m.is_deleted = 0".to_string(),
                ];
                let mut base_binds: Vec<BindValue> = vec![
                    BindValue::Text(room_id.to_string()),
                    BindValue::Text(channel_id.to_string()),
                ];
                push_sqlite_message_filter_clauses(filter, &mut base_clauses, &mut base_binds);

                let mut clauses = base_clauses.clone();
                let mut binds = base_binds.clone();
                if let Some(bseq) = filter.before_seq {
                    clauses.push("m.seq < ?".to_string());
                    binds.push(BindValue::I64(bseq));
                }
                if let Some(aseq) = filter.after_seq {
                    clauses.push("m.seq > ?".to_string());
                    binds.push(BindValue::I64(aseq));
                }
                let order = if forward { "ASC" } else { "DESC" };
                let sql = format!(
                    "SELECT m.id, m.sender_channel_id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.message_kind, m.meta_json, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq {order} LIMIT ?",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = match b {
                        BindValue::Text(s) => q.bind(s),
                        BindValue::I64(n) => q.bind(*n),
                    };
                }
                q = q.bind(limit + 1);
                let rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;

                let (has_more, has_newer) = if let (Some(aseq), true) = (filter.after_seq, forward)
                {
                    let has_newer = rows.len() > limit_usize;
                    let exists_sql = format!(
                        "SELECT 1 FROM messages m WHERE {} AND m.seq <= ? LIMIT 1",
                        base_clauses.join(" AND ")
                    );
                    let mut eq = sqlx::query_scalar::<_, i64>(&exists_sql);
                    for b in &base_binds {
                        eq = match b {
                            BindValue::Text(s) => eq.bind(s),
                            BindValue::I64(n) => eq.bind(*n),
                        };
                    }
                    let has_more = eq
                        .bind(aseq)
                        .fetch_optional(&mut *conn)
                        .await
                        .map_err(map_sqlx_error)?
                        .is_some();
                    (has_more, has_newer)
                } else {
                    let has_more = rows.len() > limit_usize;
                    let has_newer = if let Some(bseq) = filter.before_seq {
                        let exists_sql = format!(
                            "SELECT 1 FROM messages m WHERE {} AND m.seq >= ? LIMIT 1",
                            base_clauses.join(" AND ")
                        );
                        let mut eq = sqlx::query_scalar::<_, i64>(&exists_sql);
                        for b in &base_binds {
                            eq = match b {
                                BindValue::Text(s) => eq.bind(s),
                                BindValue::I64(n) => eq.bind(*n),
                            };
                        }
                        eq.bind(bseq)
                            .fetch_optional(&mut *conn)
                            .await
                            .map_err(map_sqlx_error)?
                            .is_some()
                    } else {
                        false
                    };
                    (has_more, has_newer)
                };

                let take_len = rows.len().min(limit_usize);
                let row_refs: Vec<&SqliteRow> = if forward {
                    rows[..take_len].iter().collect()
                } else {
                    rows[..take_len].iter().rev().collect()
                };
                let out =
                    hydrate_messages_sqlite_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                Ok(MessageWindowPage {
                    messages: out,
                    has_more,
                    has_newer,
                })
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut idx = 1usize;
                let mut next_param = || {
                    let s = format!("${idx}");
                    idx += 1;
                    s
                };
                let mut base_clauses = vec![
                    format!("m.room_id = {}", next_param()),
                    format!("m.channel_id = {}", next_param()),
                    "NOT m.is_deleted".to_string(),
                ];
                let mut base_binds: Vec<PgBind> = vec![
                    PgBind::Text(room_id.to_string()),
                    PgBind::Text(channel_id.to_string()),
                ];
                push_pg_message_filter_clauses(
                    filter,
                    &mut base_clauses,
                    &mut base_binds,
                    &mut next_param,
                );

                let base_param_count = base_binds.len() + 1;
                let mut clauses = base_clauses.clone();
                let mut binds = base_binds.clone();
                if let Some(bseq) = filter.before_seq {
                    let p1 = next_param();
                    clauses.push(format!("m.seq < {p1}"));
                    binds.push(PgBind::I64(bseq));
                }
                if let Some(aseq) = filter.after_seq {
                    let p1 = next_param();
                    clauses.push(format!("m.seq > {p1}"));
                    binds.push(PgBind::I64(aseq));
                }
                let limit_p = next_param();
                let order = if forward { "ASC" } else { "DESC" };
                let sql = format!(
                    "SELECT m.id, m.sender_channel_id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.message_kind, m.meta_json, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq {order} LIMIT {limit_p}",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = match b {
                        PgBind::Text(s) => q.bind(s),
                        PgBind::I64(n) => q.bind(*n),
                        PgBind::Ts(dt) => q.bind(*dt),
                    };
                }
                q = q.bind(limit + 1);
                let rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;

                let (has_more, has_newer) = if let (Some(aseq), true) = (filter.after_seq, forward)
                {
                    let has_newer = rows.len() > limit_usize;
                    let exists_sql = format!(
                        "SELECT 1::bigint FROM messages m WHERE {} AND m.seq <= ${base_param_count} LIMIT 1",
                        base_clauses.join(" AND ")
                    );
                    let mut eq = sqlx::query_scalar::<_, i64>(&exists_sql);
                    for b in &base_binds {
                        eq = match b {
                            PgBind::Text(s) => eq.bind(s),
                            PgBind::I64(n) => eq.bind(*n),
                            PgBind::Ts(dt) => eq.bind(*dt),
                        };
                    }
                    let has_more = eq
                        .bind(aseq)
                        .fetch_optional(&mut *conn)
                        .await
                        .map_err(map_sqlx_error)?
                        .is_some();
                    (has_more, has_newer)
                } else {
                    let has_more = rows.len() > limit_usize;
                    let has_newer = if let Some(bseq) = filter.before_seq {
                        let exists_sql = format!(
                            "SELECT 1::bigint FROM messages m WHERE {} AND m.seq >= ${base_param_count} LIMIT 1",
                            base_clauses.join(" AND ")
                        );
                        let mut eq = sqlx::query_scalar::<_, i64>(&exists_sql);
                        for b in &base_binds {
                            eq = match b {
                                PgBind::Text(s) => eq.bind(s),
                                PgBind::I64(n) => eq.bind(*n),
                                PgBind::Ts(dt) => eq.bind(*dt),
                            };
                        }
                        eq.bind(bseq)
                            .fetch_optional(&mut *conn)
                            .await
                            .map_err(map_sqlx_error)?
                            .is_some()
                    } else {
                        false
                    };
                    (has_more, has_newer)
                };

                let take_len = rows.len().min(limit_usize);
                let row_refs: Vec<&PgRow> = if forward {
                    rows[..take_len].iter().collect()
                } else {
                    rows[..take_len].iter().rev().collect()
                };
                let out =
                    hydrate_messages_pg_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                Ok(MessageWindowPage {
                    messages: out,
                    has_more,
                    has_newer,
                })
            }
        }
    }

    /// Bidirectional message window centered on `around_seq`, matching
    /// `src/conflua/infrastructure/persistence/repositories/messages.py::select_around_window`.
    pub async fn select_around_message_window(
        &self,
        room_id: &str,
        channel_id: &str,
        around_seq: i64,
        filter: &MessageFilter,
    ) -> Result<MessageWindowPage, DomainError> {
        let limit = filter.normalized_limit();
        let limit_usize = limit as usize;
        if limit_usize == 0 {
            return Ok(MessageWindowPage {
                messages: Vec::new(),
                has_more: false,
                has_newer: false,
            });
        }
        let split_counts = |older_len: usize, newer_len: usize| -> (usize, usize, bool, bool) {
            let older_quota = limit_usize.div_ceil(2);
            let newer_quota = limit_usize - older_quota;
            let mut older_take = older_len.min(older_quota);
            let mut newer_take = newer_len.min(newer_quota);
            let mut remaining = limit_usize - (older_take + newer_take);
            if remaining > 0 && older_len > older_take {
                let extra_older = (older_len - older_take).min(remaining);
                older_take += extra_older;
                remaining -= extra_older;
            }
            if remaining > 0 && newer_len > newer_take {
                let extra_newer = (newer_len - newer_take).min(remaining);
                newer_take += extra_newer;
            }
            (
                older_take,
                newer_take,
                older_len > older_take,
                newer_len > newer_take,
            )
        };

        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut base_clauses = vec![
                    "m.room_id = ?".to_string(),
                    "m.channel_id = ?".to_string(),
                    "m.is_deleted = 0".to_string(),
                ];
                let mut base_binds: Vec<BindValue> = vec![
                    BindValue::Text(room_id.to_string()),
                    BindValue::Text(channel_id.to_string()),
                ];
                push_sqlite_message_filter_clauses(filter, &mut base_clauses, &mut base_binds);

                let base_where = base_clauses.join(" AND ");
                let older_sql = format!(
                    "SELECT m.id, m.sender_channel_id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.message_kind, m.meta_json, m.created_at
                     FROM messages m WHERE {base_where} AND m.seq <= ? ORDER BY m.seq DESC LIMIT ?"
                );
                let newer_sql = format!(
                    "SELECT m.id, m.sender_channel_id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.message_kind, m.meta_json, m.created_at
                     FROM messages m WHERE {base_where} AND m.seq > ? ORDER BY m.seq ASC LIMIT ?"
                );

                let mut oq = sqlx::query(&older_sql);
                for b in &base_binds {
                    oq = match b {
                        BindValue::Text(s) => oq.bind(s),
                        BindValue::I64(n) => oq.bind(*n),
                    };
                }
                let older_rows = oq
                    .bind(around_seq)
                    .bind(limit + 1)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;

                let mut nq = sqlx::query(&newer_sql);
                for b in &base_binds {
                    nq = match b {
                        BindValue::Text(s) => nq.bind(s),
                        BindValue::I64(n) => nq.bind(*n),
                    };
                }
                let newer_rows = nq
                    .bind(around_seq)
                    .bind(limit + 1)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;

                let (older_take, newer_take, has_more, has_newer) =
                    split_counts(older_rows.len(), newer_rows.len());
                let mut row_refs: Vec<&SqliteRow> = Vec::with_capacity(older_take + newer_take);
                row_refs.extend(older_rows[..older_take].iter().rev());
                row_refs.extend(newer_rows[..newer_take].iter());
                let out =
                    hydrate_messages_sqlite_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                Ok(MessageWindowPage {
                    messages: out,
                    has_more,
                    has_newer,
                })
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut idx = 1usize;
                let mut next_param = || {
                    let s = format!("${idx}");
                    idx += 1;
                    s
                };
                let mut base_clauses = vec![
                    format!("m.room_id = {}", next_param()),
                    format!("m.channel_id = {}", next_param()),
                    "NOT m.is_deleted".to_string(),
                ];
                let mut base_binds: Vec<PgBind> = vec![
                    PgBind::Text(room_id.to_string()),
                    PgBind::Text(channel_id.to_string()),
                ];
                push_pg_message_filter_clauses(
                    filter,
                    &mut base_clauses,
                    &mut base_binds,
                    &mut next_param,
                );
                let seq_p = next_param();
                let limit_p = next_param();
                let base_where = base_clauses.join(" AND ");
                let older_sql = format!(
                    "SELECT m.id, m.sender_channel_id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.message_kind, m.meta_json, m.created_at
                     FROM messages m WHERE {base_where} AND m.seq <= {seq_p} ORDER BY m.seq DESC LIMIT {limit_p}"
                );
                let newer_sql = format!(
                    "SELECT m.id, m.sender_channel_id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.message_kind, m.meta_json, m.created_at
                     FROM messages m WHERE {base_where} AND m.seq > {seq_p} ORDER BY m.seq ASC LIMIT {limit_p}"
                );

                let mut oq = sqlx::query(&older_sql);
                for b in &base_binds {
                    oq = match b {
                        PgBind::Text(s) => oq.bind(s),
                        PgBind::I64(n) => oq.bind(*n),
                        PgBind::Ts(dt) => oq.bind(*dt),
                    };
                }
                let older_rows = oq
                    .bind(around_seq)
                    .bind(limit + 1)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;

                let mut nq = sqlx::query(&newer_sql);
                for b in &base_binds {
                    nq = match b {
                        PgBind::Text(s) => nq.bind(s),
                        PgBind::I64(n) => nq.bind(*n),
                        PgBind::Ts(dt) => nq.bind(*dt),
                    };
                }
                let newer_rows = nq
                    .bind(around_seq)
                    .bind(limit + 1)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;

                let (older_take, newer_take, has_more, has_newer) =
                    split_counts(older_rows.len(), newer_rows.len());
                let mut row_refs: Vec<&PgRow> = Vec::with_capacity(older_take + newer_take);
                row_refs.extend(older_rows[..older_take].iter().rev());
                row_refs.extend(newer_rows[..newer_take].iter());
                let out =
                    hydrate_messages_pg_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                Ok(MessageWindowPage {
                    messages: out,
                    has_more,
                    has_newer,
                })
            }
        }
    }

    pub async fn list_channel_message_heads(
        &self,
    ) -> Result<Vec<(String, String, i64)>, DomainError> {
        let (heads, _) = self.list_channel_message_heads_summary().await?;
        Ok(heads)
    }

    pub async fn list_channel_message_heads_summary(
        &self,
    ) -> Result<(Vec<(String, String, i64)>, bool), DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT c.room_id AS room_id,
                            c.id AS channel_id,
                            COALESCE((
                                SELECT m.seq
                                FROM messages m
                                WHERE m.room_id = c.room_id
                                  AND m.channel_id = c.id
                                  AND m.is_deleted = 0
                                  AND NOT EXISTS (
                                      SELECT 1
                                      FROM members hm
                                      WHERE hm.room_id = c.room_id
                                        AND hm.channel_id = m.sender_channel_id
                                        AND hm.kind = 'human'
                                        AND hm.is_deleted = 0
                                        AND hm.id = m.publisher_id
                                  )
                                ORDER BY m.seq DESC
                                LIMIT 1
                            ), 0) AS latest_seq
                     FROM channels c
                     INNER JOIN rooms r ON r.id = c.room_id AND r.is_deleted = 0
                     WHERE c.is_deleted = 0 AND c.status = 'active'
                     ORDER BY c.room_id ASC, c.is_default DESC, c.created_at ASC, c.id ASC",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                let heads: Vec<(String, String, i64)> = rows
                    .into_iter()
                    .map(|r| (r.get("room_id"), r.get("channel_id"), r.get("latest_seq")))
                    .collect();
                if heads.is_empty() {
                    return Ok((heads, false));
                }
                let has_active_agents: i64 = sqlx::query_scalar(
                    "SELECT EXISTS(
                         SELECT 1
                         FROM members m
                         INNER JOIN channels c
                           ON c.room_id = m.room_id
                          AND c.id = m.channel_id
                          AND c.is_deleted = 0
                          AND c.status = 'active'
                         INNER JOIN rooms r
                           ON r.id = c.room_id
                          AND r.is_deleted = 0
                         WHERE m.kind = 'agent'
                           AND m.is_deleted = 0
                           AND m.session_id IS NOT NULL
                           AND m.presence IN ('available', 'busy')
                     )",
                )
                .fetch_one(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok((heads, has_active_agents != 0))
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT c.room_id AS room_id,
                            c.id AS channel_id,
                            COALESCE((
                                SELECT m.seq
                                FROM messages m
                                WHERE m.room_id = c.room_id
                                  AND m.channel_id = c.id
                                  AND NOT m.is_deleted
                                  AND NOT EXISTS (
                                      SELECT 1
                                      FROM members hm
                                      WHERE hm.room_id = c.room_id
                                        AND hm.channel_id = m.sender_channel_id
                                        AND hm.kind = 'human'
                                        AND NOT hm.is_deleted
                                        AND hm.id = m.publisher_id
                                  )
                                ORDER BY m.seq DESC
                                LIMIT 1
                            ), 0::BIGINT) AS latest_seq
                     FROM channels c
                     INNER JOIN rooms r ON r.id = c.room_id AND NOT r.is_deleted
                     WHERE NOT c.is_deleted AND c.status = 'active'
                     ORDER BY c.room_id ASC, c.is_default DESC, c.created_at ASC, c.id ASC",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                let heads: Vec<(String, String, i64)> = rows
                    .into_iter()
                    .map(|r| (r.get("room_id"), r.get("channel_id"), r.get("latest_seq")))
                    .collect();
                if heads.is_empty() {
                    return Ok((heads, false));
                }
                let has_active_agents: bool = sqlx::query_scalar(
                    "SELECT EXISTS(
                         SELECT 1
                         FROM members m
                         INNER JOIN channels c
                           ON c.room_id = m.room_id
                          AND c.id = m.channel_id
                          AND NOT c.is_deleted
                          AND c.status = 'active'
                         INNER JOIN rooms r
                           ON r.id = c.room_id
                          AND NOT r.is_deleted
                         WHERE m.kind = 'agent'
                           AND NOT m.is_deleted
                           AND m.session_id IS NOT NULL
                           AND m.presence IN ('available', 'busy')
                     )",
                )
                .fetch_one(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok((heads, has_active_agents))
            }
        }
    }
}
