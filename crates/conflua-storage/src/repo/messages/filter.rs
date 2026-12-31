use super::{BindValue, PgBind};
use crate::repo::{escape_like, format_ts, MessageFilter, MessageSearchFilter};

pub(super) fn sqlite_placeholders(count: usize) -> String {
    vec!["?"; count].join(", ")
}

pub(super) fn pg_placeholders(count: usize, next_param: &mut impl FnMut() -> String) -> String {
    (0..count)
        .map(|_| next_param())
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn push_sqlite_search_filter(
    sf: &MessageSearchFilter,
    clauses: &mut Vec<String>,
    binds: &mut Vec<BindValue>,
) {
    if !sf.sender_ids.is_empty() {
        clauses.push(format!(
            "m.publisher_id IN ({})",
            sqlite_placeholders(sf.sender_ids.len())
        ));
        for id in &sf.sender_ids {
            binds.push(BindValue::Text(id.clone()));
        }
    }
    if !sf.exclude_sender_ids.is_empty() {
        clauses.push(format!(
            "m.publisher_id NOT IN ({})",
            sqlite_placeholders(sf.exclude_sender_ids.len())
        ));
        for id in &sf.exclude_sender_ids {
            binds.push(BindValue::Text(id.clone()));
        }
    }

    let mut positive_targets = Vec::new();
    if !sf.recipient_ids.is_empty() {
        positive_targets.push(format!(
            "EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id IN ({}))",
            sqlite_placeholders(sf.recipient_ids.len())
        ));
        for id in &sf.recipient_ids {
            binds.push(BindValue::Text(id.clone()));
        }
    }
    if !sf.group_ids.is_empty() || !sf.group_names.is_empty() {
        let mut gp = Vec::new();
        if !sf.group_ids.is_empty() {
            gp.push(format!(
                "mgm.group_id IN ({})",
                sqlite_placeholders(sf.group_ids.len())
            ));
            for gid in &sf.group_ids {
                binds.push(BindValue::Text(gid.clone()));
            }
        }
        if !sf.group_names.is_empty() {
            gp.push(format!(
                "LOWER(mgm.group_name) IN ({})",
                sqlite_placeholders(sf.group_names.len())
            ));
            for name in &sf.group_names {
                binds.push(BindValue::Text(name.to_lowercase()));
            }
        }
        positive_targets.push(format!(
            "EXISTS (SELECT 1 FROM message_group_mentions mgm WHERE mgm.room_id = m.room_id AND mgm.channel_id = m.channel_id AND mgm.message_id = m.id AND ({}))",
            gp.join(" OR ")
        ));
    }
    if !positive_targets.is_empty() {
        clauses.push(format!("({})", positive_targets.join(" OR ")));
    }

    if !sf.exclude_recipient_ids.is_empty() {
        clauses.push(format!(
            "NOT EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id IN ({}))",
            sqlite_placeholders(sf.exclude_recipient_ids.len())
        ));
        for id in &sf.exclude_recipient_ids {
            binds.push(BindValue::Text(id.clone()));
        }
    }
    if !sf.exclude_group_ids.is_empty() || !sf.exclude_group_names.is_empty() {
        let mut gp = Vec::new();
        if !sf.exclude_group_ids.is_empty() {
            gp.push(format!(
                "mgm.group_id IN ({})",
                sqlite_placeholders(sf.exclude_group_ids.len())
            ));
            for gid in &sf.exclude_group_ids {
                binds.push(BindValue::Text(gid.clone()));
            }
        }
        if !sf.exclude_group_names.is_empty() {
            gp.push(format!(
                "LOWER(mgm.group_name) IN ({})",
                sqlite_placeholders(sf.exclude_group_names.len())
            ));
            for name in &sf.exclude_group_names {
                binds.push(BindValue::Text(name.to_lowercase()));
            }
        }
        clauses.push(format!(
            "NOT EXISTS (SELECT 1 FROM message_group_mentions mgm WHERE mgm.room_id = m.room_id AND mgm.channel_id = m.channel_id AND mgm.message_id = m.id AND ({}))",
            gp.join(" OR ")
        ));
    }

    for term in &sf.terms {
        clauses.push("instr(LOWER(m.content), LOWER(?)) > 0".to_string());
        binds.push(BindValue::Text(term.clone()));
    }
    for term in &sf.exclude_terms {
        clauses.push("instr(LOWER(m.content), LOWER(?)) = 0".to_string());
        binds.push(BindValue::Text(term.clone()));
    }

    if let Some(after) = sf.created_after {
        clauses.push("julianday(m.created_at) >= julianday(?)".to_string());
        binds.push(BindValue::Text(format_ts(after)));
    }
    if let Some(before) = sf.created_before {
        clauses.push("julianday(m.created_at) < julianday(?)".to_string());
        binds.push(BindValue::Text(format_ts(before)));
    }
    if let Some(seq_min) = sf.seq_min {
        clauses.push("m.seq >= ?".to_string());
        binds.push(BindValue::I64(seq_min));
    }
    if let Some(seq_max) = sf.seq_max {
        clauses.push("m.seq <= ?".to_string());
        binds.push(BindValue::I64(seq_max));
    }
    if let Some(has_reply) = sf.has_reply {
        if has_reply {
            clauses.push("m.reply_to_message_id IS NOT NULL".to_string());
        } else {
            clauses.push("m.reply_to_message_id IS NULL".to_string());
        }
    }
    if let Some(has_code) = sf.has_code {
        if has_code {
            clauses.push("instr(m.content, '```') > 0".to_string());
        } else {
            clauses.push("instr(m.content, '```') = 0".to_string());
        }
    }
    if let Some(has_image) = sf.has_image {
        if has_image {
            clauses.push("(instr(m.content, '![') > 0 AND instr(m.content, '](') > 0)".to_string());
        } else {
            clauses.push(
                "NOT (instr(m.content, '![') > 0 AND instr(m.content, '](') > 0)".to_string(),
            );
        }
    }
}

pub(super) fn push_sqlite_message_filter_clauses(
    filter: &MessageFilter,
    clauses: &mut Vec<String>,
    binds: &mut Vec<BindValue>,
) {
    if let Some(mid) = &filter.member_id {
        clauses.push(
            "(m.publisher_id = ? OR EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id = ?))"
                .to_string(),
        );
        binds.push(BindValue::Text(mid.clone()));
        binds.push(BindValue::Text(mid.clone()));
    }
    if let Some(kw) = filter
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        clauses.push("instr(m.content, ?) > 0".to_string());
        binds.push(BindValue::Text(kw.to_string()));
    }
    if let Some(since) = filter.since {
        clauses.push("julianday(m.created_at) >= julianday(?)".to_string());
        binds.push(BindValue::Text(format_ts(since)));
    }
    if let Some(until) = filter.until {
        clauses.push("julianday(m.created_at) <= julianday(?)".to_string());
        binds.push(BindValue::Text(format_ts(until)));
    }
    if let Some(sf) = filter.search_filter.as_ref().filter(|f| !f.is_empty()) {
        push_sqlite_search_filter(sf, clauses, binds);
    }
}

pub(super) fn push_pg_search_filter(
    sf: &MessageSearchFilter,
    clauses: &mut Vec<String>,
    binds: &mut Vec<PgBind>,
    next_param: &mut impl FnMut() -> String,
) {
    if !sf.sender_ids.is_empty() {
        clauses.push(format!(
            "m.publisher_id IN ({})",
            pg_placeholders(sf.sender_ids.len(), next_param)
        ));
        for id in &sf.sender_ids {
            binds.push(PgBind::Text(id.clone()));
        }
    }
    if !sf.exclude_sender_ids.is_empty() {
        clauses.push(format!(
            "m.publisher_id NOT IN ({})",
            pg_placeholders(sf.exclude_sender_ids.len(), next_param)
        ));
        for id in &sf.exclude_sender_ids {
            binds.push(PgBind::Text(id.clone()));
        }
    }

    let mut positive_targets = Vec::new();
    if !sf.recipient_ids.is_empty() {
        positive_targets.push(format!(
            "EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id IN ({}))",
            pg_placeholders(sf.recipient_ids.len(), next_param)
        ));
        for id in &sf.recipient_ids {
            binds.push(PgBind::Text(id.clone()));
        }
    }
    if !sf.group_ids.is_empty() || !sf.group_names.is_empty() {
        let mut gp = Vec::new();
        if !sf.group_ids.is_empty() {
            gp.push(format!(
                "mgm.group_id IN ({})",
                pg_placeholders(sf.group_ids.len(), next_param)
            ));
            for gid in &sf.group_ids {
                binds.push(PgBind::Text(gid.clone()));
            }
        }
        if !sf.group_names.is_empty() {
            gp.push(format!(
                "LOWER(mgm.group_name) IN ({})",
                pg_placeholders(sf.group_names.len(), next_param)
            ));
            for name in &sf.group_names {
                binds.push(PgBind::Text(name.to_lowercase()));
            }
        }
        positive_targets.push(format!(
            "EXISTS (SELECT 1 FROM message_group_mentions mgm WHERE mgm.room_id = m.room_id AND mgm.channel_id = m.channel_id AND mgm.message_id = m.id AND ({}))",
            gp.join(" OR ")
        ));
    }
    if !positive_targets.is_empty() {
        clauses.push(format!("({})", positive_targets.join(" OR ")));
    }

    if !sf.exclude_recipient_ids.is_empty() {
        clauses.push(format!(
            "NOT EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id IN ({}))",
            pg_placeholders(sf.exclude_recipient_ids.len(), next_param)
        ));
        for id in &sf.exclude_recipient_ids {
            binds.push(PgBind::Text(id.clone()));
        }
    }
    if !sf.exclude_group_ids.is_empty() || !sf.exclude_group_names.is_empty() {
        let mut gp = Vec::new();
        if !sf.exclude_group_ids.is_empty() {
            gp.push(format!(
                "mgm.group_id IN ({})",
                pg_placeholders(sf.exclude_group_ids.len(), next_param)
            ));
            for gid in &sf.exclude_group_ids {
                binds.push(PgBind::Text(gid.clone()));
            }
        }
        if !sf.exclude_group_names.is_empty() {
            gp.push(format!(
                "LOWER(mgm.group_name) IN ({})",
                pg_placeholders(sf.exclude_group_names.len(), next_param)
            ));
            for name in &sf.exclude_group_names {
                binds.push(PgBind::Text(name.to_lowercase()));
            }
        }
        clauses.push(format!(
            "NOT EXISTS (SELECT 1 FROM message_group_mentions mgm WHERE mgm.room_id = m.room_id AND mgm.channel_id = m.channel_id AND mgm.message_id = m.id AND ({}))",
            gp.join(" OR ")
        ));
    }

    for term in &sf.terms {
        let p = next_param();
        clauses.push(format!("LOWER(m.content) LIKE {p} ESCAPE '\\'"));
        binds.push(PgBind::Text(format!(
            "%{}%",
            escape_like(&term.to_lowercase())
        )));
    }
    for term in &sf.exclude_terms {
        let p = next_param();
        clauses.push(format!("NOT (LOWER(m.content) LIKE {p} ESCAPE '\\')"));
        binds.push(PgBind::Text(format!(
            "%{}%",
            escape_like(&term.to_lowercase())
        )));
    }

    if let Some(after) = sf.created_after {
        let p = next_param();
        clauses.push(format!("m.created_at >= {p}"));
        binds.push(PgBind::Ts(after));
    }
    if let Some(before) = sf.created_before {
        let p = next_param();
        clauses.push(format!("m.created_at < {p}"));
        binds.push(PgBind::Ts(before));
    }
    if let Some(seq_min) = sf.seq_min {
        let p = next_param();
        clauses.push(format!("m.seq >= {p}"));
        binds.push(PgBind::I64(seq_min));
    }
    if let Some(seq_max) = sf.seq_max {
        let p = next_param();
        clauses.push(format!("m.seq <= {p}"));
        binds.push(PgBind::I64(seq_max));
    }
    if let Some(has_reply) = sf.has_reply {
        if has_reply {
            clauses.push("m.reply_to_message_id IS NOT NULL".to_string());
        } else {
            clauses.push("m.reply_to_message_id IS NULL".to_string());
        }
    }
    if let Some(has_code) = sf.has_code {
        if has_code {
            clauses.push("strpos(m.content, '```') > 0".to_string());
        } else {
            clauses.push("strpos(m.content, '```') = 0".to_string());
        }
    }
    if let Some(has_image) = sf.has_image {
        if has_image {
            clauses
                .push("(strpos(m.content, '![') > 0 AND strpos(m.content, '](') > 0)".to_string());
        } else {
            clauses.push(
                "NOT (strpos(m.content, '![') > 0 AND strpos(m.content, '](') > 0)".to_string(),
            );
        }
    }
}

pub(super) fn push_pg_message_filter_clauses(
    filter: &MessageFilter,
    clauses: &mut Vec<String>,
    binds: &mut Vec<PgBind>,
    next_param: &mut impl FnMut() -> String,
) {
    if let Some(mid) = &filter.member_id {
        let p1 = next_param();
        let p2 = next_param();
        clauses.push(format!(
            "(m.publisher_id = {p1} OR EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id = {p2}))"
        ));
        binds.push(PgBind::Text(mid.clone()));
        binds.push(PgBind::Text(mid.clone()));
    }
    if let Some(kw) = filter
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let p1 = next_param();
        clauses.push(format!("strpos(m.content, {p1}) > 0"));
        binds.push(PgBind::Text(kw.to_string()));
    }
    if let Some(since) = filter.since {
        let p1 = next_param();
        clauses.push(format!("m.created_at >= {p1}"));
        binds.push(PgBind::Ts(since));
    }
    if let Some(until) = filter.until {
        let p1 = next_param();
        clauses.push(format!("m.created_at <= {p1}"));
        binds.push(PgBind::Ts(until));
    }
    if let Some(sf) = filter.search_filter.as_ref().filter(|f| !f.is_empty()) {
        push_pg_search_filter(sf, clauses, binds, next_param);
    }
}
