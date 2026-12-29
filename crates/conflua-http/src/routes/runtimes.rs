use std::convert::Infallible;
use std::net::SocketAddr;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use conflua_domain::domain_error::{DomainError, DomainErrorKind};
use conflua_domain::models::{AgentRuntime, MemberKind};
use conflua_runtimes::agent_setup::{AgentSetupError, AgentSetupService};
use conflua_runtimes::terminal::TerminalActivityEvent;
use futures_util::stream;
use serde::Deserialize;
use serde_json::json;

use crate::error::{get_req_id, AppError, AppResult, RequestId};
use crate::state::AppState;

const MAX_SNAPSHOT_FRAME_BYTES: usize = 256 * 1024;

#[derive(Debug, Deserialize)]
struct SetupRefreshQuery {
    #[serde(default)]
    refresh: bool,
}

#[derive(Debug, Deserialize)]
struct InstallStatusQuery {
    after: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct TerminalStreamQuery {
    #[serde(default = "default_ansi")]
    format: String,
}

fn default_ansi() -> String {
    "ansi".to_string()
}

fn is_local_agent_setup_request(peer: Option<SocketAddr>, headers: &HeaderMap) -> bool {
    if let Some(addr) = peer {
        if !addr.ip().is_loopback() {
            return false;
        }
    }
    for val in headers.get_all("origin") {
        let Ok(origin) = val.to_str() else {
            return false;
        };
        if !conflua_desktop_host::is_loopback_origin(origin) {
            return false;
        }
    }
    true
}

fn parse_agent_runtime(raw: &str, rid: &str) -> Result<AgentRuntime, AppError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "codex" => Ok(AgentRuntime::Codex),
        "antigravity" | "agy" => Ok(AgentRuntime::Antigravity),
        "grok" => Ok(AgentRuntime::Grok),
        "claude" | "claude-code" => Ok(AgentRuntime::Claude),
        _ => Err(AppError::new(
            DomainError::invalid_input("invalid_runtime", format!("Unsupported runtime: {raw}")),
            rid.to_string(),
        )),
    }
}

fn require_agent_setup(
    state: &AppState,
    rid: &str,
) -> Result<std::sync::Arc<AgentSetupService>, AppError> {
    state.runtime_adapter.agent_setup().ok_or_else(|| {
        AppError::new(
            DomainError::unavailable(
                "agent_setup_unavailable",
                "Agent setup service is unavailable",
            ),
            rid.to_string(),
        )
    })
}

fn map_setup_error(err: AgentSetupError, rid: String) -> AppError {
    let status_err = match &err {
        AgentSetupError::Conflict(_) => DomainError::conflict(err.code(), err.to_string()),
        AgentSetupError::NotFound(_) => DomainError::not_found(err.code(), err.to_string()),
        AgentSetupError::NotInstalled(_) => DomainError::invalid_input(err.code(), err.to_string()),
        AgentSetupError::InstallerUnavailable(_)
        | AgentSetupError::LoginTerminalUnavailable(_)
        | AgentSetupError::Failed(_) => DomainError::unavailable(err.code(), err.to_string()),
    };
    AppError::new(status_err, rid)
}

async fn get_all_agent_setup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<SetupRefreshQuery>,
    ext: Option<Extension<RequestId>>,
    peer_ext: Option<Extension<ConnectInfo<SocketAddr>>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let svc = require_agent_setup(&state, &rid)?;
    let local_access = is_local_agent_setup_request(peer_ext.map(|p| p.0 .0), &headers);
    let snapshot = svc.get_all_setup(query.refresh, local_access);
    Ok(Json(snapshot).into_response())
}

async fn get_agent_setup(
    State(state): State<AppState>,
    Path(runtime_raw): Path<String>,
    headers: HeaderMap,
    Query(query): Query<SetupRefreshQuery>,
    ext: Option<Extension<RequestId>>,
    peer_ext: Option<Extension<ConnectInfo<SocketAddr>>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let runtime = parse_agent_runtime(&runtime_raw, &rid)?;
    let svc = require_agent_setup(&state, &rid)?;
    let local_access = is_local_agent_setup_request(peer_ext.map(|p| p.0 .0), &headers);
    let detail = svc.get_agent_setup(runtime, query.refresh, local_access);
    Ok(Json(detail).into_response())
}

async fn start_agent_install(
    State(state): State<AppState>,
    Path(runtime_raw): Path<String>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    peer_ext: Option<Extension<ConnectInfo<SocketAddr>>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if !is_local_agent_setup_request(peer_ext.map(|p| p.0 .0), &headers) {
        return Err(AppError::new(
            DomainError::forbidden("local_only_operation", "Install requires local access"),
            rid,
        ));
    }
    let runtime = parse_agent_runtime(&runtime_raw, &rid)?;
    let svc = require_agent_setup(&state, &rid)?;
    let resp = svc
        .start_install(runtime)
        .map_err(|e| map_setup_error(e, rid))?;
    Ok((StatusCode::ACCEPTED, Json(resp)).into_response())
}

async fn get_agent_install_status(
    State(state): State<AppState>,
    Path(runtime_raw): Path<String>,
    headers: HeaderMap,
    Query(query): Query<InstallStatusQuery>,
    ext: Option<Extension<RequestId>>,
    peer_ext: Option<Extension<ConnectInfo<SocketAddr>>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let runtime = parse_agent_runtime(&runtime_raw, &rid)?;
    let svc = require_agent_setup(&state, &rid)?;
    let local_access = is_local_agent_setup_request(peer_ext.map(|p| p.0 .0), &headers);
    let resp = svc.get_install_status(runtime, query.after, local_access);
    Ok(Json(resp).into_response())
}

async fn cancel_agent_install(
    State(state): State<AppState>,
    Path(runtime_raw): Path<String>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    peer_ext: Option<Extension<ConnectInfo<SocketAddr>>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if !is_local_agent_setup_request(peer_ext.map(|p| p.0 .0), &headers) {
        return Err(AppError::new(
            DomainError::forbidden("local_only_operation", "Cancel requires local access"),
            rid,
        ));
    }
    let runtime = parse_agent_runtime(&runtime_raw, &rid)?;
    let svc = require_agent_setup(&state, &rid)?;
    let resp = svc
        .cancel_install(runtime)
        .map_err(|e| map_setup_error(e, rid))?;
    Ok(Json(resp).into_response())
}

async fn open_agent_login_terminal(
    State(state): State<AppState>,
    Path(runtime_raw): Path<String>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    peer_ext: Option<Extension<ConnectInfo<SocketAddr>>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if !is_local_agent_setup_request(peer_ext.map(|p| p.0 .0), &headers) {
        return Err(AppError::new(
            DomainError::forbidden(
                "local_only_operation",
                "Login terminal requires local access",
            ),
            rid,
        ));
    }
    let runtime = parse_agent_runtime(&runtime_raw, &rid)?;
    let svc = require_agent_setup(&state, &rid)?;
    let resp = svc
        .open_login_terminal(runtime)
        .map_err(|e| map_setup_error(e, rid))?;
    Ok(Json(resp).into_response())
}

// -------------------- Terminal WebSocket & SSE --------------------

fn build_snapshot_frames(events: &[TerminalActivityEvent]) -> Vec<String> {
    if events.is_empty() {
        return Vec::new();
    }
    let prefix = "{\"type\":\"snapshot\",\"events\":[";
    let suffix = "]}";
    let envelope_len = prefix.len() + suffix.len();
    let mut frames = Vec::new();
    let mut batch = Vec::new();
    let mut batch_bytes = envelope_len;
    for ev in events {
        let encoded = serde_json::to_string(ev).unwrap_or_else(|_| "{}".to_string());
        let sep = if batch.is_empty() { 0 } else { 1 };
        if !batch.is_empty() && batch_bytes + sep + encoded.len() > MAX_SNAPSHOT_FRAME_BYTES {
            frames.push(format!("{prefix}{}{suffix}", batch.join(",")));
            batch_bytes = envelope_len + encoded.len();
            batch.clear();
            batch.push(encoded);
        } else {
            batch_bytes += sep + encoded.len();
            batch.push(encoded);
        }
    }
    if !batch.is_empty() {
        frames.push(format!("{prefix}{}{suffix}", batch.join(",")));
    }
    frames
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct WsErrorPayload {
    code: String,
    message: String,
    close_code: u16,
}

async fn send_ws_error(socket: &mut WebSocket, err: &WsErrorPayload) {
    let _ = socket
        .send(WsMessage::Text(
            json!({
                "type": "error",
                "code": err.code,
                "message": err.message,
            })
            .to_string()
            .into(),
        ))
        .await;
    let _ = socket
        .send(WsMessage::Close(Some(CloseFrame {
            code: err.close_code,
            reason: err.code.clone().into(),
        })))
        .await;
}

fn map_domain_error_to_ws(err: DomainError) -> WsErrorPayload {
    let close_code = match err.kind {
        DomainErrorKind::NotFound => 4404,
        DomainErrorKind::Conflict => 4409,
        DomainErrorKind::InvalidInput => 4400,
        _ => 4503,
    };
    WsErrorPayload {
        code: err.code,
        message: err.message,
        close_code,
    }
}

async fn resolve_member_terminal_target(
    state: &AppState,
    channel_id: &str,
    member_id: &str,
) -> Result<(String, String), WsErrorPayload> {
    let ch = state
        .storage
        .get_channel(channel_id)
        .await
        .map_err(map_domain_error_to_ws)?;
    ch.require_active().map_err(map_domain_error_to_ws)?;
    let _room = state
        .storage
        .get_room(&ch.room_id)
        .await
        .map_err(map_domain_error_to_ws)?;

    let member = state
        .storage
        .find_member(&ch.room_id, &ch.id, member_id)
        .await
        .map_err(map_domain_error_to_ws)?
        .filter(|m| m.deleted_at.is_none())
        .ok_or_else(|| WsErrorPayload {
            code: "member_not_found".into(),
            message: "成员不存在或已被移除".into(),
            close_code: 4404,
        })?;

    let session_id = member
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let (MemberKind::Agent, Some(sid)) = (member.kind, session_id) else {
        return Err(WsErrorPayload {
            code: "member_terminal_unsupported".into(),
            message: "该成员暂不支持查看终端输出".into(),
            close_code: 4400,
        });
    };

    let runtime = match state.storage.find_session(&ch.room_id, &sid).await {
        Ok(Some(sess)) if !sess.runtime.trim().is_empty() => Some(sess.runtime),
        _ => state
            .storage
            .find_session_runtime(&sid)
            .await
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty()),
    };
    let Some(rt) = runtime else {
        return Err(WsErrorPayload {
            code: "terminal_unavailable".into(),
            message: "终端输出暂不可用".into(),
            close_code: 4503,
        });
    };

    Ok((sid, rt))
}

async fn handle_terminal_ws(
    mut socket: WebSocket,
    state: AppState,
    session_id: String,
    runtime: String,
    stream_format: String,
) {
    let Some(hub) = state.runtime_adapter.terminal_hub() else {
        send_ws_error(
            &mut socket,
            &WsErrorPayload {
                code: "terminal_unavailable".into(),
                message: "终端输出暂不可用".into(),
                close_code: 4503,
            },
        )
        .await;
        return;
    };

    if !hub.has_subscriber_capacity(&session_id) {
        send_ws_error(
            &mut socket,
            &WsErrorPayload {
                code: "terminal_capacity_exceeded".into(),
                message: "Terminal subscriber capacity exceeded".into(),
                close_code: 4429,
            },
        )
        .await;
        return;
    }

    let normalized_runtime = match runtime.trim().to_ascii_lowercase().as_str() {
        "antigravity" | "agy" => "antigravity",
        "grok" => "grok",
        "claude" | "claude-code" => "claude",
        _ => "codex",
    };

    if let Err(err) = state
        .runtime_adapter
        .prepare_terminal(normalized_runtime, &session_id)
        .await
    {
        tracing::warn!(
            runtime = normalized_runtime,
            session_id = %session_id,
            error = %err,
            "failed to prepare terminal stream"
        );
        send_ws_error(
            &mut socket,
            &WsErrorPayload {
                code: "terminal_unavailable".into(),
                message: "终端输出暂不可用".into(),
                close_code: 4503,
            },
        )
        .await;
        return;
    }

    if stream_format == "events" {
        let Ok(mut sub) = hub.subscribe_events(&session_id) else {
            send_ws_error(
                &mut socket,
                &WsErrorPayload {
                    code: "terminal_capacity_exceeded".into(),
                    message: "Terminal subscriber capacity exceeded".into(),
                    close_code: 4429,
                },
            )
            .await;
            return;
        };
        let ready = json!({
            "type": "ready",
            "protocol": "events",
            "runtime": normalized_runtime,
            "sessionId": session_id,
            "hasHistory": !sub.initial_events.is_empty(),
        })
        .to_string();
        if socket.send(WsMessage::Text(ready.into())).await.is_err() {
            return;
        }
        for frame in build_snapshot_frames(&sub.initial_events) {
            if socket.send(WsMessage::Text(frame.into())).await.is_err() {
                return;
            }
        }
        loop {
            tokio::select! {
                ev = sub.recv() => {
                    let Some(event) = ev else { break; };
                    let payload = json!({ "type": "event", "event": event }).to_string();
                    if socket.send(WsMessage::Text(payload.into())).await.is_err() {
                        break;
                    }
                }
                msg = socket.recv() => {
                    match msg {
                        Some(Ok(WsMessage::Text(text))) => {
                            if let Ok(ctrl) = serde_json::from_str::<serde_json::Value>(&text) {
                                if ctrl.get("type").and_then(|v| v.as_str()) == Some("ping") {
                                    if let Some(nonce) = ctrl.get("nonce").and_then(|v| v.as_str()) {
                                        let pong = json!({ "type": "pong", "nonce": nonce }).to_string();
                                        if socket.send(WsMessage::Text(pong.into())).await.is_err() {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                        Some(Ok(WsMessage::Close(_))) | Some(Err(_)) | None => break,
                        _ => {}
                    }
                }
            }
        }
    } else {
        let Ok(mut sub) = hub.subscribe(&session_id) else {
            send_ws_error(
                &mut socket,
                &WsErrorPayload {
                    code: "terminal_capacity_exceeded".into(),
                    message: "Terminal subscriber capacity exceeded".into(),
                    close_code: 4429,
                },
            )
            .await;
            return;
        };
        let ready = json!({
            "type": "ready",
            "protocol": "ansi",
            "runtime": normalized_runtime,
            "sessionId": session_id,
            "hasHistory": !sub.initial_bytes.is_empty(),
        })
        .to_string();
        if socket.send(WsMessage::Text(ready.into())).await.is_err() {
            return;
        }
        if !sub.initial_bytes.is_empty()
            && socket
                .send(WsMessage::Binary(sub.initial_bytes.clone().into()))
                .await
                .is_err()
        {
            return;
        }
        loop {
            tokio::select! {
                chunk = sub.recv() => {
                    let Some(bytes) = chunk else { break; };
                    if socket.send(WsMessage::Binary(bytes.into())).await.is_err() {
                        break;
                    }
                }
                msg = socket.recv() => {
                    match msg {
                        Some(Ok(WsMessage::Text(text))) => {
                            if let Ok(ctrl) = serde_json::from_str::<serde_json::Value>(&text) {
                                if ctrl.get("type").and_then(|v| v.as_str()) == Some("ping") {
                                    if let Some(nonce) = ctrl.get("nonce").and_then(|v| v.as_str()) {
                                        let pong = json!({ "type": "pong", "nonce": nonce }).to_string();
                                        if socket.send(WsMessage::Text(pong.into())).await.is_err() {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                        Some(Ok(WsMessage::Close(_))) | Some(Err(_)) | None => break,
                        _ => {}
                    }
                }
            }
        }
    }
}

async fn ws_member_terminal_stream(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    Query(query): Query<TerminalStreamQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let resolved = resolve_member_terminal_target(&state, &channel_id, &member_id).await;
    ws.on_upgrade(move |mut socket| async move {
        match resolved {
            Ok((session_id, runtime)) => {
                handle_terminal_ws(socket, state, session_id, runtime, query.format).await;
            }
            Err(err) => {
                send_ws_error(&mut socket, &err).await;
            }
        }
    })
}

async fn ws_session_terminal_stream(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Query(query): Query<TerminalStreamQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let mut runtime = "codex".to_string();
    if let Ok(rooms) = state.storage.list_rooms().await {
        for room in rooms {
            if let Ok(Some(sess)) = state.storage.find_session(&room.id, &session_id).await {
                if !sess.runtime.trim().is_empty() {
                    runtime = sess.runtime;
                    break;
                }
            }
        }
    }
    ws.on_upgrade(move |socket| {
        handle_terminal_ws(socket, state, session_id, runtime, query.format)
    })
}

async fn sse_session_terminal_events(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Response {
    let Some(hub) = state.runtime_adapter.terminal_hub() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "code": "terminal_unavailable", "error": "Terminal hub unavailable" })),
        )
            .into_response();
    };
    let Ok(sub) = hub.subscribe_events(&session_id) else {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "code": "terminal_capacity_exceeded", "error": "Too many terminal subscribers" })),
        )
            .into_response();
    };

    let mut initial_frames = vec![": connected\n\n".to_string()];
    for ev in &sub.initial_events {
        if let Ok(data) = serde_json::to_string(ev) {
            initial_frames.push(format!("event: terminal\ndata: {data}\n\n"));
        }
    }
    let initial = stream::iter(
        initial_frames
            .into_iter()
            .map(|s| Ok::<Bytes, Infallible>(Bytes::from(s))),
    );
    let live = stream::unfold(sub, |mut subscription| async move {
        let ev = subscription.recv().await?;
        let data = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".to_string());
        let frame = format!("event: terminal\ndata: {data}\n\n");
        Some((Ok::<Bytes, Infallible>(Bytes::from(frame)), subscription))
    });
    let combined = futures_util::StreamExt::chain(initial, live);
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "text/event-stream; charset=utf-8")
        .header("cache-control", "no-cache")
        .header("x-accel-buffering", "no")
        .body(axum::body::Body::from_stream(combined))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub fn router() -> Router<AppState> {
    Router::new()
        // Python-exact agent setup routes
        .route("/preferences/agents/setup", get(get_all_agent_setup))
        .route("/preferences/agents/{runtime}/setup", get(get_agent_setup))
        .route(
            "/preferences/agents/{runtime}/install",
            post(start_agent_install).get(get_agent_install_status),
        )
        .route(
            "/preferences/agents/{runtime}/install/cancel",
            post(cancel_agent_install),
        )
        .route(
            "/preferences/agents/{runtime}/login-terminal",
            post(open_agent_login_terminal),
        )
        // Convenience /api/agent-setup/* aliases sharing the same handlers
        .route("/agent-setup/status", get(get_all_agent_setup))
        .route("/agent-setup/{runtime}/setup", get(get_agent_setup))
        .route(
            "/agent-setup/{runtime}/install",
            post(start_agent_install).get(get_agent_install_status),
        )
        .route(
            "/agent-setup/{runtime}/install/cancel",
            post(cancel_agent_install),
        )
        .route(
            "/agent-setup/{runtime}/login-terminal",
            post(open_agent_login_terminal),
        )
        // Terminal WebSocket & SSE routes
        .route(
            "/channel/{channel_id}/member/{member_id}/terminal/stream",
            get(ws_member_terminal_stream),
        )
        .route("/terminal/{session_id}/ws", get(ws_session_terminal_stream))
        .route(
            "/terminal/{session_id}/events",
            get(sse_session_terminal_events),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    use chrono::Utc;
    use conflua_domain::models::{
        Channel, ChannelStatus, Member, Presence, Room, Session, WorkspaceKind,
    };
    use conflua_runtimes::terminal::{TerminalActivityEvent, TerminalHub, TerminalTurnStatus};
    use conflua_runtimes::traits::BoxFuture;
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use serde_json::Value;
    use tempfile::tempdir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    use crate::ports::RuntimeAdapterPort;
    use crate::{build_app, AppConfig};

    struct MockTerminalRuntime {
        hub: TerminalHub,
        prepared: Arc<Mutex<Vec<(String, String)>>>,
        fail_prepare: bool,
        seed_on_prepare: bool,
    }

    impl RuntimeAdapterPort for MockTerminalRuntime {
        fn list_models<'a>(
            &'a self,
            _runtime: &'a str,
            _session_id: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({ "models": [] })) })
        }

        fn list_session_models<'a>(
            &'a self,
            _runtime: &'a str,
            _include_all: bool,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!([])) })
        }

        fn list_sessions<'a>(
            &'a self,
            _runtime: &'a str,
            _cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!([])) })
        }

        fn create_session<'a>(
            &'a self,
            _runtime: &'a str,
            _cwd: &'a str,
            _model: Option<&'a str>,
            _effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }

        fn resume_session<'a>(
            &'a self,
            _session_id: &'a str,
            _cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }

        fn interrupt_session<'a>(
            &'a self,
            _session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }

        fn close_session<'a>(
            &'a self,
            _session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }

        fn update_session_model<'a>(
            &'a self,
            _session_id: &'a str,
            _model: Option<&'a str>,
            _reasoning_effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }

        fn list_member_mcp<'a>(
            &'a self,
            _session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({"servers": []})) })
        }

        fn list_channel_skills<'a>(
            &'a self,
            _cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({"skills": [], "errors": []})) })
        }

        fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
            Box::pin(async { Ok(()) })
        }

        fn terminal_hub(&self) -> Option<TerminalHub> {
            Some(self.hub.clone())
        }

        fn prepare_terminal<'a>(
            &'a self,
            runtime: &'a str,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<(), DomainError>> {
            let rt = runtime.to_string();
            let sid = session_id.to_string();
            let prepared = Arc::clone(&self.prepared);
            let fail = self.fail_prepare;
            let seed = self.seed_on_prepare;
            let hub = self.hub.clone();
            Box::pin(async move {
                prepared.lock().unwrap().push((rt, sid.clone()));
                if fail {
                    return Err(DomainError::unavailable(
                        "terminal_unavailable",
                        "mock prepare failure",
                    ));
                }
                if seed {
                    hub.seed_events_if_empty(
                        &sid,
                        vec![
                            TerminalActivityEvent::TurnStarted {
                                seq: 0,
                                ts: String::new(),
                                turn_id: "seed-turn-1".into(),
                                prompt: Some("seeded".into()),
                                has_images: Some(false),
                            },
                            TerminalActivityEvent::TurnFinished {
                                seq: 0,
                                ts: String::new(),
                                turn_id: "seed-turn-1".into(),
                                status: TerminalTurnStatus::Completed,
                                error: None,
                                duration_ms: Some(12),
                            },
                        ],
                    );
                }
                Ok(())
            })
        }
    }

    async fn read_ws_frame(stream: &mut TcpStream) -> (u8, Vec<u8>) {
        let mut hdr = [0u8; 2];
        stream.read_exact(&mut hdr).await.unwrap();
        let opcode = hdr[0] & 0x0F;
        let len_byte = hdr[1] & 0x7F;
        let payload_len: usize = if len_byte < 126 {
            len_byte as usize
        } else if len_byte == 126 {
            let mut ext = [0u8; 2];
            stream.read_exact(&mut ext).await.unwrap();
            u16::from_be_bytes(ext) as usize
        } else {
            let mut ext = [0u8; 8];
            stream.read_exact(&mut ext).await.unwrap();
            u64::from_be_bytes(ext) as usize
        };
        let mut payload = vec![0u8; payload_len];
        if payload_len > 0 {
            stream.read_exact(&mut payload).await.unwrap();
        }
        (opcode, payload)
    }

    async fn connect_ws(addr: SocketAddr, path: &str) -> TcpStream {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut resp = Vec::new();
        let mut byte = [0u8; 1];
        while !resp.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).await.unwrap();
            resp.push(byte[0]);
        }
        let header_str = String::from_utf8_lossy(&resp);
        assert!(
            header_str.starts_with("HTTP/1.1 101"),
            "expected 101 Switching Protocols, got: {header_str}"
        );
        stream
    }

    async fn setup_ws_state(
        fail_prepare: bool,
        seed_on_prepare: bool,
    ) -> (
        tempfile::TempDir,
        AppState,
        Arc<Mutex<Vec<(String, String)>>>,
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("ws-terminal.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();
        let ws_path = dir.path().to_string_lossy().to_string();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "Room".into(),
                workspace_path: ws_path.clone(),
                raw_workspace_path: ws_path.clone(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "ch1".into(),
                room_id: "r1".into(),
                name: "Main".into(),
                description: String::new(),
                working_path: ws_path.clone(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "ch_arch".into(),
                room_id: "r1".into(),
                name: "Archived".into(),
                description: String::new(),
                working_path: ws_path,
                is_default: false,
                status: ChannelStatus::Archived,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: Some(now),
            })
            .await
            .unwrap();
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: "sess-1".into(),
                    name: "Codex Worker".into(),
                    provider: "openai".into(),
                    can_rename: true,
                    runtime: "codex".into(),
                    presence: Presence::Available,
                    model: Some("gpt-5.4".into()),
                    observed_at: Some(now),
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "ch1",
                &Member {
                    id: "m_human".into(),
                    name: "User".into(),
                    initials: "U".into(),
                    kind: MemberKind::Human,
                    group_id: None,
                    session_id: None,
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: String::new(),
                    observed_at: None,
                    deleted_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "ch1",
                &Member {
                    id: "m_unbound".into(),
                    name: "Unbound".into(),
                    initials: "UN".into(),
                    kind: MemberKind::Agent,
                    group_id: None,
                    session_id: None,
                    presence: Presence::Unknown,
                    activity: String::new(),
                    activity_source: String::new(),
                    observed_at: None,
                    deleted_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "ch1",
                &Member {
                    id: "m_agent".into(),
                    name: "Codex".into(),
                    initials: "CO".into(),
                    kind: MemberKind::Agent,
                    group_id: None,
                    session_id: Some("sess-1".into()),
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: "codex".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                },
            )
            .await
            .unwrap();

        let prepared = Arc::new(Mutex::new(Vec::new()));
        let rt = Arc::new(MockTerminalRuntime {
            hub: TerminalHub::default(),
            prepared: Arc::clone(&prepared),
            fail_prepare,
            seed_on_prepare,
        });
        let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
        let state = AppState::new(cfg, storage)
            .unwrap()
            .with_runtime_adapter(rt);
        (dir, state, prepared)
    }

    #[tokio::test]
    async fn ws_member_terminal_validates_member_calls_prepare_and_streams_seeded_snapshot() {
        let (_dir, state, prepared) = setup_ws_state(false, true).await;

        // Direct validation matrix
        assert_eq!(
            resolve_member_terminal_target(&state, "missing-ch", "m_agent")
                .await
                .unwrap_err()
                .close_code,
            4404
        );
        assert_eq!(
            resolve_member_terminal_target(&state, "ch_arch", "m_agent")
                .await
                .unwrap_err()
                .close_code,
            4409
        );
        assert_eq!(
            resolve_member_terminal_target(&state, "ch1", "missing-m")
                .await
                .unwrap_err(),
            WsErrorPayload {
                code: "member_not_found".into(),
                message: "成员不存在或已被移除".into(),
                close_code: 4404,
            }
        );
        assert_eq!(
            resolve_member_terminal_target(&state, "ch1", "m_human")
                .await
                .unwrap_err()
                .code,
            "member_terminal_unsupported"
        );
        assert_eq!(
            resolve_member_terminal_target(&state, "ch1", "m_unbound")
                .await
                .unwrap_err()
                .close_code,
            4400
        );

        let app = build_app(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        // 1. Invalid member gets structured error + 4404 close frame (no silent codex fallback)
        let mut bad_ws = connect_ws(
            addr,
            "/api/channel/ch1/member/missing-m/terminal/stream?format=events",
        )
        .await;
        let (op1, payload1) = read_ws_frame(&mut bad_ws).await;
        assert_eq!(op1, 1);
        let err_json: Value = serde_json::from_slice(&payload1).unwrap();
        assert_eq!(err_json["type"], "error");
        assert_eq!(err_json["code"], "member_not_found");
        let (op2, close_payload) = read_ws_frame(&mut bad_ws).await;
        assert_eq!(op2, 8);
        assert_eq!(
            u16::from_be_bytes([close_payload[0], close_payload[1]]),
            4404
        );
        assert!(prepared.lock().unwrap().is_empty());

        // 2. Valid agent member invokes prepare_terminal before subscribing and streams seeded snapshot
        let mut ok_ws = connect_ws(
            addr,
            "/api/channel/ch1/member/m_agent/terminal/stream?format=events",
        )
        .await;
        let (op_r, ready_raw) = read_ws_frame(&mut ok_ws).await;
        assert_eq!(op_r, 1);
        let ready: Value = serde_json::from_slice(&ready_raw).unwrap();
        assert_eq!(ready["type"], "ready");
        assert_eq!(ready["protocol"], "events");
        assert_eq!(ready["runtime"], "codex");
        assert_eq!(ready["sessionId"], "sess-1");
        assert_eq!(ready["hasHistory"], true);

        let (op_s, snap_raw) = read_ws_frame(&mut ok_ws).await;
        assert_eq!(op_s, 1);
        let snap: Value = serde_json::from_slice(&snap_raw).unwrap();
        assert_eq!(snap["type"], "snapshot");
        assert_eq!(snap["events"].as_array().unwrap().len(), 2);
        assert_eq!(
            *prepared.lock().unwrap(),
            vec![("codex".to_string(), "sess-1".to_string())]
        );

        server.abort();
    }

    #[tokio::test]
    async fn ws_member_terminal_returns_4503_when_prepare_fails() {
        let (_dir, state, prepared) = setup_ws_state(true, false).await;
        let app = build_app(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let mut ws = connect_ws(
            addr,
            "/api/channel/ch1/member/m_agent/terminal/stream?format=events",
        )
        .await;
        let (op1, payload1) = read_ws_frame(&mut ws).await;
        assert_eq!(op1, 1);
        let err_json: Value = serde_json::from_slice(&payload1).unwrap();
        assert_eq!(err_json["type"], "error");
        assert_eq!(err_json["code"], "terminal_unavailable");
        let (op2, close_payload) = read_ws_frame(&mut ws).await;
        assert_eq!(op2, 8);
        assert_eq!(
            u16::from_be_bytes([close_payload[0], close_payload[1]]),
            4503
        );
        assert_eq!(
            *prepared.lock().unwrap(),
            vec![("codex".to_string(), "sess-1".to_string())]
        );

        server.abort();
    }

    #[tokio::test]
    async fn ws_member_terminal_rejects_4429_before_calling_prepare_when_hub_full() {
        let (_dir, mut state, prepared) = setup_ws_state(false, false).await;
        let full_hub = TerminalHub::new(64 * 1024, 1, 16);
        // Occupy the sole session slot with an active subscriber for another session.
        let _active_sub = full_hub.subscribe_events("occupied-session").unwrap();
        assert!(!full_hub.has_subscriber_capacity("sess-1"));
        assert!(full_hub.has_subscriber_capacity("occupied-session"));

        let rt = Arc::new(MockTerminalRuntime {
            hub: full_hub,
            prepared: Arc::clone(&prepared),
            fail_prepare: false,
            seed_on_prepare: false,
        });
        state = state.with_runtime_adapter(rt);

        let app = build_app(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let mut ws = connect_ws(
            addr,
            "/api/channel/ch1/member/m_agent/terminal/stream?format=events",
        )
        .await;
        let (op1, payload1) = read_ws_frame(&mut ws).await;
        assert_eq!(op1, 1);
        let err_json: Value = serde_json::from_slice(&payload1).unwrap();
        assert_eq!(err_json["type"], "error");
        assert_eq!(err_json["code"], "terminal_capacity_exceeded");
        let (op2, close_payload) = read_ws_frame(&mut ws).await;
        assert_eq!(op2, 8);
        assert_eq!(
            u16::from_be_bytes([close_payload[0], close_payload[1]]),
            4429
        );
        assert!(
            prepared.lock().unwrap().is_empty(),
            "prepare_terminal must NOT be invoked when TerminalHub is already at subscriber capacity"
        );

        server.abort();
    }

    #[tokio::test]
    async fn ws_api_rejects_nul_in_path_with_close_1008_before_handler() {
        let (_dir, state, prepared) = setup_ws_state(false, false).await;
        let app = build_app(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let mut ws = connect_ws(
            addr,
            "/api/channel/bad%00ch/member/m_agent/terminal/stream?format=events",
        )
        .await;
        let (op, close_payload) = read_ws_frame(&mut ws).await;
        assert_eq!(op, 8, "expected WebSocket Close frame");
        assert!(close_payload.len() >= 2);
        assert_eq!(
            u16::from_be_bytes([close_payload[0], close_payload[1]]),
            1008
        );
        assert_eq!(
            std::str::from_utf8(&close_payload[2..]).unwrap(),
            "Validation error"
        );
        assert!(prepared.lock().unwrap().is_empty());

        server.abort();
    }
}
