use std::convert::Infallible;
use std::net::SocketAddr;

use axum::body::Bytes;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::AgentRuntime;
use conflua_runtimes::agent_setup::{AgentSetupError, AgentSetupService};
use conflua_runtimes::terminal::TerminalActivityEvent;
use futures_util::{stream, SinkExt};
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

async fn handle_terminal_ws(
    mut socket: WebSocket,
    state: AppState,
    session_id: String,
    runtime: String,
    stream_format: String,
) {
    let Some(hub) = state.runtime_adapter.terminal_hub() else {
        let _ = socket
            .send(WsMessage::Text(
                json!({
                    "type": "error",
                    "code": "terminal_unavailable",
                    "message": "Terminal stream unavailable"
                })
                .to_string()
                .into(),
            ))
            .await;
        let _ = socket.close().await;
        return;
    };

    let normalized_runtime = match runtime.trim().to_ascii_lowercase().as_str() {
        "antigravity" | "agy" => "antigravity",
        "grok" => "grok",
        "claude" | "claude-code" => "claude",
        _ => "codex",
    };

    if stream_format == "events" {
        let Ok(mut sub) = hub.subscribe_events(&session_id) else {
            let _ = socket
                .send(WsMessage::Text(
                    json!({
                        "type": "error",
                        "code": "terminal_capacity_exceeded",
                        "message": "Terminal subscriber capacity exceeded"
                    })
                    .to_string()
                    .into(),
                ))
                .await;
            let _ = socket.close().await;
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
            let _ = socket
                .send(WsMessage::Text(
                    json!({
                        "type": "error",
                        "code": "terminal_capacity_exceeded",
                        "message": "Terminal subscriber capacity exceeded"
                    })
                    .to_string()
                    .into(),
                ))
                .await;
            let _ = socket.close().await;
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
    let (session_id, runtime) = match state.storage.get_channel(&channel_id).await {
        Ok(ch) => match state
            .storage
            .find_member(&ch.room_id, &ch.id, &member_id)
            .await
        {
            Ok(Some(m)) => {
                let sid = m.session_id.unwrap_or(member_id);
                let rt = state
                    .storage
                    .find_session(&ch.room_id, &sid)
                    .await
                    .ok()
                    .flatten()
                    .map(|s| s.runtime)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "codex".to_string());
                (sid, rt)
            }
            _ => (member_id, "codex".to_string()),
        },
        Err(_) => (member_id, "codex".to_string()),
    };
    ws.on_upgrade(move |socket| {
        handle_terminal_ws(socket, state, session_id, runtime, query.format)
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
