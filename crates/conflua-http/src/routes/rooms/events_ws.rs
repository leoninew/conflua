use axum::extract::ws::{CloseFrame, Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Extension, Path, RawQuery, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{Channel, MemberKind, WorkspaceKind};
use conflua_domain::read_cursors::UpdateReadCursors;
use conflua_runtimes::terminal::{MemberActivityProgress, TerminalHub};
use conflua_storage::MessageFilter;
use serde_json::{json, Value};

use super::*;
use crate::error::{
    get_req_id, project_messages_images, validate_caller_session, AppError, AppResult,
    ImagePathMode, JsonBody, QueryParams, RequestId,
};
use crate::state::AppState;

pub(super) async fn build_activity_fields(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
) -> Result<(serde_json::Value, i64), DomainError> {
    let (statuses, total, event_id) = tokio::try_join!(
        state.storage.delivery_status_counts(room_id, channel_id),
        state.storage.count_messages(room_id, channel_id),
        state.storage.latest_event_id(room_id, channel_id),
    )?;
    let summary = json!({
        "totalMessages": total,
        "queuedCount": statuses.get("queued").copied().unwrap_or(0),
        "receivedCount": statuses.get("received").copied().unwrap_or(0),
        "pendingCount": statuses.get("pending").copied().unwrap_or(0),
        "submittingCount": statuses.get("submitting").copied().unwrap_or(0),
        "rejectedCount": statuses.get("rejected").copied().unwrap_or(0),
        "unknownCount": statuses.get("unknown").copied().unwrap_or(0),
    });
    Ok((summary, event_id))
}

pub(super) async fn build_metadata_object(
    state: &AppState,
    ch: &Channel,
) -> Result<serde_json::Map<String, serde_json::Value>, DomainError> {
    let (mut room, (summary, event_id), mut groups, members, sessions, active_channels) = tokio::try_join!(
        state.storage.get_room(&ch.room_id),
        build_activity_fields(state, &ch.room_id, &ch.id),
        state.storage.list_member_groups(&ch.room_id, &ch.id),
        state.storage.list_members(&ch.room_id, &ch.id, true),
        state.storage.list_channel_sessions(&ch.room_id, &ch.id),
        state.storage.list_channels(&ch.room_id, Some("active")),
    )?;
    state.attach_room_repository_key_async(&mut room).await;
    groups.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    let group_nodes: Vec<serde_json::Value> = groups
        .into_iter()
        .map(|g| {
            json!({
                "id": g.id,
                "name": g.name,
                "parentGroupId": g.parent_group_id,
            })
        })
        .collect();
    let mut joined_by_session: std::collections::HashMap<String, Vec<serde_json::Value>> =
        std::collections::HashMap::new();
    for channel in &active_channels {
        let ch_members = if channel.id == ch.id {
            members
                .iter()
                .filter(|m| m.deleted_at.is_none())
                .cloned()
                .collect()
        } else {
            state
                .storage
                .list_members(&ch.room_id, &channel.id, false)
                .await?
        };
        let mut seen_sessions = std::collections::HashSet::new();
        for member in ch_members {
            if member.kind != MemberKind::Agent {
                continue;
            }
            if let Some(sid) = member.session_id {
                if seen_sessions.insert(sid.clone()) {
                    joined_by_session.entry(sid).or_default().push(json!({
                        "id": channel.id,
                        "name": channel.name,
                        "isDefault": channel.is_default,
                        "workspaceKind": channel.workspace_kind,
                    }));
                }
            }
        }
    }
    let session_values: Vec<serde_json::Value> = sessions
        .into_iter()
        .map(|s| {
            let joined = joined_by_session.remove(&s.id).unwrap_or_default();
            let mut val = serde_json::to_value(&s).unwrap_or_else(|_| json!({}));
            if let Some(obj) = val.as_object_mut() {
                obj.insert("joinedChannels".into(), json!(joined));
            }
            val
        })
        .collect();

    let mut map = serde_json::Map::new();
    map.insert(
        "room".into(),
        serde_json::to_value(room).unwrap_or(json!({})),
    );
    map.insert("groups".into(), json!(group_nodes));
    map.insert(
        "members".into(),
        serde_json::to_value(members).unwrap_or(json!([])),
    );
    map.insert("sessions".into(), json!(session_values));
    map.insert("summary".into(), summary);
    map.insert("eventId".into(), json!(event_id));
    Ok(map)
}

pub(super) async fn channel_snapshot(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    QueryParams(raw_query): QueryParams<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let image_mode =
        ImagePathMode::from_headers(&headers).map_err(|e| AppError::new(e, rid.clone()))?;
    let query = parse_snapshot_query(&raw_query).map_err(|e| AppError::new(e, rid.clone()))?;
    let mut ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    fill_channel_working_path(&state, &mut ch).await;

    if let Some(ref mid) = query.member_id {
        let found = state
            .storage
            .find_member(&ch.room_id, &ch.id, mid)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        if found.is_none() {
            return Err(AppError::new(
                DomainError::not_found("member_not_found", "聊天室成员不存在"),
                rid,
            ));
        }
    }

    let mut map = build_metadata_object(&state, &ch)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let filter = MessageFilter {
        member_id: query.member_id,
        keyword: query.keyword,
        before_seq: query.before_seq,
        after_seq: query.after_seq,
        limit: query.limit,
        ..Default::default()
    };
    let mut page = if let Some(around_seq) = query.around_seq {
        state
            .storage
            .select_around_message_window(&ch.room_id, &ch.id, around_seq, &filter)
            .await
            .map_err(|e| AppError::new(e, rid))?
    } else if query.after_seq.is_some() {
        state
            .storage
            .select_message_window_page(&ch.room_id, &ch.id, &filter, true)
            .await
            .map_err(|e| AppError::new(e, rid))?
    } else {
        state
            .storage
            .select_message_window_page(&ch.room_id, &ch.id, &filter, false)
            .await
            .map_err(|e| AppError::new(e, rid))?
    };

    project_messages_images(&state, &ch.room_id, &ch.id, &mut page.messages, image_mode).await;

    let next_before_seq = if page.has_more {
        page.messages.first().map(|m| m.seq)
    } else {
        None
    };
    let next_after_seq = if page.has_newer {
        page.messages.last().map(|m| m.seq)
    } else {
        None
    };

    map.insert(
        "messages".into(),
        serde_json::to_value(&page.messages).unwrap_or(json!([])),
    );
    map.insert("hasMore".into(), json!(page.has_more));
    map.insert("nextBeforeSeq".into(), json!(next_before_seq));
    map.insert("hasNewer".into(), json!(page.has_newer));
    map.insert("nextAfterSeq".into(), json!(next_after_seq));
    map.insert("channelId".into(), json!(ch.id));
    map.insert("workingPath".into(), json!(ch.working_path));
    map.insert("status".into(), json!(ch.status));
    map.insert("archivedAt".into(), json!(ch.archived_at));

    Ok(Json(serde_json::Value::Object(map)).into_response())
}

pub(super) async fn channel_metadata(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let map = build_metadata_object(&state, &ch)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(serde_json::Value::Object(map)).into_response())
}

pub(super) async fn channel_activity(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let (summary, event_id) = build_activity_fields(&state, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({
        "summary": summary,
        "eventId": event_id,
    }))
    .into_response())
}

async fn fetch_channel_events_page(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
    after_event_id: i64,
    limit: i64,
) -> Result<(serde_json::Value, i64, bool, bool), DomainError> {
    let limit = limit.clamp(1, 200);
    let clear_after = state
        .storage
        .has_clear_event_after(room_id, channel_id, after_event_id)
        .await?;
    let missing_cursor = if after_event_id > 0 {
        !state
            .storage
            .room_event_exists(room_id, after_event_id)
            .await?
    } else {
        false
    };
    if clear_after || missing_cursor {
        let latest = state.storage.latest_event_id(room_id, channel_id).await?;
        let payload = json!({
            "events": [],
            "nextEventId": latest,
            "hasMore": false,
            "resyncRequired": true,
        });
        return Ok((payload, latest, false, true));
    }
    let mut rows = state
        .storage
        .list_room_events_after(room_id, channel_id, after_event_id, limit + 1)
        .await?;
    let has_more = rows.len() > limit as usize;
    if has_more {
        rows.truncate(limit as usize);
    }
    let next_event_id = rows.last().map(|e| e.event_id).unwrap_or(after_event_id);
    let events: Vec<Value> = rows
        .iter()
        .map(|e| {
            json!({
                "eventId": e.event_id,
                "kind": e.kind,
                "entityId": e.entity_id,
                "messageId": e.message_id,
            })
        })
        .collect();
    let payload = json!({
        "events": events,
        "nextEventId": next_event_id,
        "hasMore": has_more,
        "resyncRequired": false,
    });
    Ok((payload, next_event_id, has_more, false))
}

pub(super) async fn channel_events(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    QueryParams(query): QueryParams<EventsQuery>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if query.after_event_id < 0 || !(1..=200).contains(&query.limit) {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let (payload, _, _, _) = fetch_channel_events_page(
        &state,
        &ch.room_id,
        &ch.id,
        query.after_event_id,
        query.limit,
    )
    .await
    .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(payload).into_response())
}

pub(super) async fn channel_event_stream(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    QueryParams(query): QueryParams<EventsQuery>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if query.after_event_id < 0 || !(1..=200).contains(&query.limit) {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    let room_id = ch.room_id;
    let ch_id = ch.id;
    let initial_after = query.after_event_id;
    let limit = query.limit;
    Ok(ws
        .on_upgrade(move |socket| {
            run_channel_event_stream(socket, state, room_id, ch_id, initial_after, limit)
        })
        .into_response())
}

const EVENT_STREAM_KEEPALIVE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(3);

async fn run_channel_event_stream(
    socket: WebSocket,
    state: AppState,
    room_id: String,
    channel_id: String,
    after_event_id: i64,
    limit: i64,
) {
    run_channel_event_stream_with_keepalive(
        socket,
        state,
        room_id,
        channel_id,
        after_event_id,
        limit,
        EVENT_STREAM_KEEPALIVE_INTERVAL,
    )
    .await;
}

async fn load_channel_agent_sessions(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
) -> Result<std::collections::HashSet<String>, DomainError> {
    let members = state
        .storage
        .list_members(room_id, channel_id, false)
        .await?;
    Ok(members
        .into_iter()
        .filter(|member| member.kind == MemberKind::Agent)
        .filter_map(|member| member.session_id)
        .map(|sid| sid.trim().to_ascii_lowercase())
        .filter(|sid| !sid.is_empty())
        .collect())
}

fn format_progress_frame(channel_id: &str, progress: &MemberActivityProgress) -> Option<String> {
    serde_json::to_string(&json!({
        "type": "member_activity_progress",
        "channelId": channel_id,
        "sessionId": progress.session_id,
        "turnId": progress.turn_id,
        "stepCount": progress.step_count,
        "startedAt": progress.started_at,
        "isRunning": progress.is_running,
    }))
    .ok()
}

async fn recv_progress(
    rx: &mut Option<tokio::sync::broadcast::Receiver<MemberActivityProgress>>,
) -> Result<MemberActivityProgress, tokio::sync::broadcast::error::RecvError> {
    match rx.as_mut() {
        Some(receiver) => receiver.recv().await,
        None => std::future::pending().await,
    }
}

pub(super) async fn run_channel_event_stream_with_keepalive(
    mut socket: WebSocket,
    state: AppState,
    room_id: String,
    channel_id: String,
    mut after_event_id: i64,
    limit: i64,
    keepalive_interval: std::time::Duration,
) {
    // Subscribe BEFORE the initial query so events committed during the first fetch are never lost.
    let mut rx = state.storage.subscribe_channel_events();
    let mut direct_rx = state.direct_streams.subscribe();
    let terminal_hub = state.runtime_adapter.terminal_hub();
    let mut progress_rx = terminal_hub.as_ref().map(TerminalHub::subscribe_progress);
    let mut channel_agent_sessions =
        match load_channel_agent_sessions(&state, &room_id, &channel_id).await {
            Ok(sessions) => sessions,
            Err(err) => {
                tracing::warn!(
                    room = %room_id,
                    channel = %channel_id,
                    error = %err,
                    "failed to load initial channel agent sessions for progress stream"
                );
                std::collections::HashSet::new()
            }
        };
    let is_sqlite = state.storage.is_sqlite();
    let mut need_query = true;
    let mut direct_rx_closed = false;
    let mut hydrated_progress = false;

    loop {
        let has_more = if need_query {
            if hydrated_progress {
                match load_channel_agent_sessions(&state, &room_id, &channel_id).await {
                    Ok(sessions) => {
                        channel_agent_sessions = sessions;
                    }
                    Err(err) => {
                        tracing::warn!(
                            room = %room_id,
                            channel = %channel_id,
                            error = %err,
                            "failed to refresh channel agent sessions for progress stream"
                        );
                    }
                }
            }
            let (payload, next_event_id, has_more, resync_required) =
                match fetch_channel_events_page(
                    &state,
                    &room_id,
                    &channel_id,
                    after_event_id,
                    limit,
                )
                .await
                {
                    Ok(page) => page,
                    Err(err) => {
                        tracing::warn!(room = %room_id, channel = %channel_id, error = %err, "room event stream query failed");
                        let _ = socket
                            .send(WsMessage::Close(Some(CloseFrame {
                                code: 1011,
                                reason: "Internal error".into(),
                            })))
                            .await;
                        return;
                    }
                };
            let Ok(text) = serde_json::to_string(&payload) else {
                let _ = socket
                    .send(WsMessage::Close(Some(CloseFrame {
                        code: 1011,
                        reason: "Internal error".into(),
                    })))
                    .await;
                return;
            };
            if socket.send(WsMessage::Text(text.into())).await.is_err() {
                return;
            }
            if resync_required {
                let _ = socket
                    .send(WsMessage::Close(Some(CloseFrame {
                        code: 1000,
                        reason: "".into(),
                    })))
                    .await;
                return;
            }
            after_event_id = next_event_id;
            has_more
        } else {
            // SQLite single-writer idle keepalive: lightweight empty frame with zero DB query.
            let heartbeat = json!({
                "events": [],
                "nextEventId": after_event_id,
                "hasMore": false,
                "resyncRequired": false,
            });
            let Ok(text) = serde_json::to_string(&heartbeat) else {
                return;
            };
            if socket.send(WsMessage::Text(text.into())).await.is_err() {
                return;
            }
            false
        };

        if has_more {
            need_query = true;
            continue;
        }

        if !hydrated_progress {
            hydrated_progress = true;
            if let Some(ref hub) = terminal_hub {
                for sid in &channel_agent_sessions {
                    if let Some(progress) = hub.snapshot_active_turn_progress(sid) {
                        if let Some(text) = format_progress_frame(&channel_id, &progress) {
                            if socket.send(WsMessage::Text(text.into())).await.is_err() {
                                return;
                            }
                        }
                    }
                }
            }
        }

        // Fixed keepalive deadline ensures unrelated channel notifications or pings never starve keepalive.
        let deadline = tokio::time::Instant::now() + keepalive_interval;
        let sleep = tokio::time::sleep_until(deadline);
        tokio::pin!(sleep);
        let mut rx_closed = false;
        need_query = loop {
            tokio::select! {
                recv_res = rx.recv(), if !rx_closed => {
                    match recv_res {
                        Ok(notified_channel) if notified_channel == channel_id => {
                            // Coalesce burst notifications already queued so we fetch once.
                            for _ in 0..64 {
                                match rx.try_recv() {
                                    Ok(_) | Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {}
                                    Err(
                                        tokio::sync::broadcast::error::TryRecvError::Empty
                                        | tokio::sync::broadcast::error::TryRecvError::Closed,
                                    ) => break,
                                }
                            }
                            break true;
                        }
                        Ok(_) => {
                            // Unrelated channel event: ignore without resetting keepalive deadline.
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            break true;
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            rx_closed = true;
                        }
                    }
                }
                recv_res = direct_rx.recv(), if !direct_rx_closed => {
                    match recv_res {
                        Ok(ev) if ev.channel_id == channel_id => {
                            if let Ok(text) = serde_json::to_string(&ev.payload) {
                                if socket.send(WsMessage::Text(text.into())).await.is_err() {
                                    return;
                                }
                            }
                        }
                        Ok(_) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            direct_rx_closed = true;
                        }
                    }
                }
                recv_res = recv_progress(&mut progress_rx), if progress_rx.is_some() => {
                    match recv_res {
                        Ok(progress) => {
                            let sid_lower = progress.session_id.trim().to_ascii_lowercase();
                            if channel_agent_sessions.contains(&sid_lower) {
                                if let Some(text) = format_progress_frame(&channel_id, &progress) {
                                    if socket.send(WsMessage::Text(text.into())).await.is_err() {
                                        return;
                                    }
                                }
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            progress_rx = None;
                        }
                    }
                }
                ws_msg = socket.recv() => {
                    match ws_msg {
                        Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => return,
                        Some(Ok(WsMessage::Ping(bytes))) => {
                            if socket.send(WsMessage::Pong(bytes)).await.is_err() {
                                return;
                            }
                        }
                        Some(Ok(_)) => {}
                    }
                }
                () = &mut sleep => {
                    // 3s keepalive expired:
                    // - SQLite: send empty heartbeat frame (zero DB query)
                    // - PostgreSQL: run fallback DB query to pick up cross-process writes
                    break !is_sqlite;
                }
            }
        };
    }
}

pub(super) async fn channel_message_heads(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let (rows, has_active_agents) = state
        .storage
        .list_channel_message_heads_summary()
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let read_cursors = state.read_cursors.clone();
    let attached = tokio::task::spawn_blocking(move || read_cursors.attach_seen_seqs(&rows))
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal("internal_error", format!("read cursors task failed: {err}")),
                rid.clone(),
            )
        })?
        .map_err(|e| AppError::new(e, rid))?;
    let heads: Vec<serde_json::Value> = attached
        .into_iter()
        .map(|head| {
            json!({
                "roomId": head.room_id,
                "channelId": head.channel_id,
                "latestSeq": head.latest_seq,
                "seenSeq": head.seen_seq,
            })
        })
        .collect();
    let mut resp = Json(heads).into_response();
    resp.headers_mut().insert(
        axum::http::header::HeaderName::from_static("x-conflua-active-agents"),
        axum::http::HeaderValue::from_static(if has_active_agents { "1" } else { "0" }),
    );
    Ok(resp)
}

pub(super) async fn update_read_cursors(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateReadCursors>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let read_cursors = state.read_cursors.clone();
    let updated = tokio::task::spawn_blocking(move || read_cursors.update(body))
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal(
                    "internal_error",
                    format!("read cursors update task failed: {err}"),
                ),
                rid.clone(),
            )
        })?
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(updated).into_response())
}

const VALID_SKILL_RUNTIMES: &[&str] = &["codex", "antigravity", "grok", "claude"];

fn parse_skills_query(raw_qs: Option<&str>) -> Result<(Option<Vec<String>>, bool), DomainError> {
    let mut explicit_runtimes: Option<Vec<String>> = None;
    let mut force_reload = false;
    for (k, v) in url::form_urlencoded::parse(raw_qs.unwrap_or("").as_bytes()) {
        let key = k.as_ref();
        let val = v.into_owned();
        if val.contains('\0') {
            return Err(DomainError::invalid_input(
                "validation_error",
                "Validation error",
            ));
        }
        match key {
            "runtime" => {
                if !VALID_SKILL_RUNTIMES.contains(&val.as_str()) {
                    return Err(DomainError::invalid_input(
                        "validation_error",
                        format!("Unsupported runtime: {val}"),
                    ));
                }
                let list = explicit_runtimes.get_or_insert_with(Vec::new);
                if !list.contains(&val) {
                    list.push(val);
                }
            }
            "force_reload" => {
                force_reload = match val.trim().to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" | "on" => true,
                    "false" | "0" | "no" | "off" => false,
                    _ => {
                        return Err(DomainError::invalid_input(
                            "validation_error",
                            "Validation error",
                        ));
                    }
                };
            }
            _ => {}
        }
    }
    Ok((explicit_runtimes, force_reload))
}

pub(super) async fn channel_skills(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    RawQuery(raw_qs): RawQuery,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let (explicit_runtimes, force_reload) =
        parse_skills_query(raw_qs.as_deref()).map_err(|e| AppError::new(e, rid.clone()))?;
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut cwd = ch.working_path;
    if ch.workspace_kind == WorkspaceKind::Worktree {
        if cwd.trim().is_empty() || !tokio::fs::metadata(&cwd).await.is_ok_and(|m| m.is_dir()) {
            return Err(AppError::new(
                DomainError::conflict("channel_directory_missing", "频道工作目录不存在"),
                rid,
            ));
        }
    } else if cwd.is_empty() {
        if let Ok(room) = state.storage.get_room(&ch.room_id).await {
            cwd = room.workspace_path;
        }
    }

    let target_runtimes = match explicit_runtimes {
        Some(list) => list,
        None => {
            let members = state
                .storage
                .list_members(&ch.room_id, &ch.id, false)
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;
            let bound_sids: Vec<String> = members
                .into_iter()
                .filter(|m| m.kind == MemberKind::Agent)
                .filter_map(|m| m.session_id)
                .collect();
            if bound_sids.is_empty() {
                Vec::new()
            } else {
                let sessions = state
                    .storage
                    .list_channel_sessions(&ch.room_id, &ch.id)
                    .await
                    .map_err(|e| AppError::new(e, rid.clone()))?;
                let by_id: std::collections::HashMap<String, String> =
                    sessions.into_iter().map(|s| (s.id, s.runtime)).collect();
                let mut resolved: std::collections::BTreeSet<String> =
                    std::collections::BTreeSet::new();
                for sid in bound_sids {
                    let candidate = by_id
                        .get(&sid)
                        .filter(|rt| VALID_SKILL_RUNTIMES.contains(&rt.as_str()))
                        .cloned()
                        .or_else(|| {
                            state
                                .runtime_adapter
                                .resolve_session_runtime(&sid)
                                .filter(|rt| VALID_SKILL_RUNTIMES.contains(&rt.as_str()))
                        })
                        .unwrap_or_else(|| "codex".to_string());
                    resolved.insert(candidate);
                }
                resolved.into_iter().collect()
            }
        }
    };

    let payload = state
        .runtime_adapter
        .list_channel_skills_for_runtimes(&cwd, &target_runtimes, force_reload)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    let skills = payload.get("skills").cloned().unwrap_or_else(|| json!([]));
    let errors = payload.get("errors").cloned().unwrap_or_else(|| json!([]));
    Ok(Json(json!({
        "skills": skills,
        "errors": errors,
    }))
    .into_response())
}
