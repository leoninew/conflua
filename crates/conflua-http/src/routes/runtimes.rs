use std::convert::Infallible;
use std::net::SocketAddr;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Extension, FromRequest, Path, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use conflua_domain::domain_error::{DomainError, DomainErrorKind};
use conflua_domain::models::{AgentRuntime, HostingMode, MemberKind};
use conflua_remote::RemoteRequestContext;
use conflua_runtimes::agent_setup::{AgentSetupError, AgentSetupService};
use conflua_runtimes::terminal::{TerminalActivityEvent, TerminalSubscribeError};
use futures_util::stream;
use serde::Deserialize;
use serde_json::json;

use crate::error::{
    extract_request_id, get_req_id, http_error_json, AppError, AppResult, JsonBody, QueryParams,
    RequestId,
};
use crate::state::AppState;

const MAX_SNAPSHOT_FRAME_BYTES: usize = 256 * 1024;
const SSE_HEARTBEAT_INTERVAL: Duration = Duration::from_secs(15);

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

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct StartAgentInstallBody {
    confirmed: bool,
}

fn default_ansi() -> String {
    "ansi".to_string()
}

fn is_strict_loopback_origin(origin: &str) -> bool {
    let Some((scheme, rest)) = origin.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let (host, port_part) = if let Some(after_v6) = rest.strip_prefix("[::1]") {
        ("[::1]", after_v6)
    } else if let Some(colon_idx) = rest.find(':') {
        (&rest[..colon_idx], &rest[colon_idx..])
    } else {
        (rest, "")
    };
    if host != "[::1]" && host != "127.0.0.1" && !host.eq_ignore_ascii_case("localhost") {
        return false;
    }
    if port_part.is_empty() {
        return true;
    }
    let Some(port_str) = port_part.strip_prefix(':') else {
        return false;
    };
    if port_str.is_empty() || port_str.len() > 5 || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    port_str
        .parse::<u32>()
        .is_ok_and(|port| (1..=65535).contains(&port))
}

fn is_local_agent_setup_request(
    remote_ctx: Option<&RemoteRequestContext>,
    peer: Option<SocketAddr>,
    headers: &HeaderMap,
) -> bool {
    if remote_ctx.is_some() {
        return false;
    }
    let Some(addr) = peer else {
        return false;
    };
    if !addr.ip().is_loopback() {
        return false;
    }
    let mut origins = headers.get_all("origin").iter();
    if let Some(first) = origins.next() {
        if origins.next().is_some() {
            return false;
        }
        let Ok(origin) = first.to_str() else {
            return false;
        };
        if !is_strict_loopback_origin(origin) {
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
            DomainError::invalid_input("validation_error", "Validation error"),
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
        AgentSetupError::Conflict(_) | AgentSetupError::NotInstalled(_) => {
            DomainError::conflict(err.code(), err.to_string())
        }
        AgentSetupError::NotFound(_) => DomainError::not_found(err.code(), err.to_string()),
        AgentSetupError::InstallerUnavailable(_) | AgentSetupError::LoginTerminalUnavailable(_) => {
            DomainError::unavailable(err.code(), err.to_string())
        }
        AgentSetupError::Failed(_) => DomainError::internal(err.code(), err.to_string()),
    };
    AppError::new(status_err, rid)
}

async fn get_all_agent_setup(
    State(state): State<AppState>,
    headers: HeaderMap,
    QueryParams(query): QueryParams<SetupRefreshQuery>,
    ext: Option<Extension<RequestId>>,
    peer_ext: Option<Extension<ConnectInfo<SocketAddr>>>,
    remote_ext: Option<Extension<RemoteRequestContext>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let svc = require_agent_setup(&state, &rid)?;
    let local_access = is_local_agent_setup_request(
        remote_ext.as_ref().map(|r| &r.0),
        peer_ext.map(|p| p.0 .0),
        &headers,
    );
    let snapshot =
        tokio::task::spawn_blocking(move || svc.get_all_setup(query.refresh, local_access))
            .await
            .map_err(|err| {
                AppError::new(
                    DomainError::internal(
                        "internal_error",
                        format!("agent setup task failed: {err}"),
                    ),
                    rid,
                )
            })?;
    Ok(Json(snapshot).into_response())
}

async fn get_agent_setup(
    State(state): State<AppState>,
    Path(runtime_raw): Path<String>,
    headers: HeaderMap,
    QueryParams(query): QueryParams<SetupRefreshQuery>,
    ext: Option<Extension<RequestId>>,
    peer_ext: Option<Extension<ConnectInfo<SocketAddr>>>,
    remote_ext: Option<Extension<RemoteRequestContext>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let runtime = parse_agent_runtime(&runtime_raw, &rid)?;
    let svc = require_agent_setup(&state, &rid)?;
    let local_access = is_local_agent_setup_request(
        remote_ext.as_ref().map(|r| &r.0),
        peer_ext.map(|p| p.0 .0),
        &headers,
    );
    let detail = tokio::task::spawn_blocking(move || {
        svc.get_agent_setup(runtime, query.refresh, local_access)
    })
    .await
    .map_err(|err| {
        AppError::new(
            DomainError::internal("internal_error", format!("agent setup task failed: {err}")),
            rid,
        )
    })?;
    Ok(Json(detail).into_response())
}

async fn start_agent_install(
    State(state): State<AppState>,
    Path(runtime_raw): Path<String>,
    req: Request,
) -> AppResult {
    let rid = extract_request_id(&req);
    let remote_ctx = req.extensions().get::<RemoteRequestContext>();
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0);
    if !is_local_agent_setup_request(remote_ctx, peer, req.headers()) {
        // Drain a small bounded body before returning 403 so HTTP/1.1 clients (notably on
        // Windows loopback under fast release builds) read the JSON error instead of TCP RST.
        let _ = axum::body::to_bytes(req.into_body(), 4096).await;
        return Err(AppError::new(
            DomainError::forbidden(
                "local_only_operation",
                "This operation is only available on the local Conflua host",
            ),
            rid,
        ));
    }
    let runtime = match parse_agent_runtime(&runtime_raw, &rid) {
        Ok(rt) => rt,
        Err(err) => {
            let _ = axum::body::to_bytes(req.into_body(), 4096).await;
            return Err(err);
        }
    };
    let JsonBody(body) = JsonBody::<StartAgentInstallBody>::from_request(req, &state).await?;
    if !body.confirmed {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let svc = require_agent_setup(&state, &rid)?;
    let resp = tokio::task::spawn_blocking(move || svc.start_install(runtime))
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal("internal_error", format!("agent setup task failed: {err}")),
                rid.clone(),
            )
        })?
        .map_err(|e| map_setup_error(e, rid))?;
    Ok((StatusCode::ACCEPTED, Json(resp)).into_response())
}

async fn get_agent_install_status(
    State(state): State<AppState>,
    Path(runtime_raw): Path<String>,
    headers: HeaderMap,
    QueryParams(query): QueryParams<InstallStatusQuery>,
    ext: Option<Extension<RequestId>>,
    peer_ext: Option<Extension<ConnectInfo<SocketAddr>>>,
    remote_ext: Option<Extension<RemoteRequestContext>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let runtime = parse_agent_runtime(&runtime_raw, &rid)?;
    let svc = require_agent_setup(&state, &rid)?;
    let local_access = is_local_agent_setup_request(
        remote_ext.as_ref().map(|r| &r.0),
        peer_ext.map(|p| p.0 .0),
        &headers,
    );
    let resp = tokio::task::spawn_blocking(move || {
        svc.get_install_status(runtime, query.after, local_access)
    })
    .await
    .map_err(|err| {
        AppError::new(
            DomainError::internal("internal_error", format!("agent setup task failed: {err}")),
            rid,
        )
    })?;
    Ok(Json(resp).into_response())
}

async fn cancel_agent_install(
    State(state): State<AppState>,
    Path(runtime_raw): Path<String>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    peer_ext: Option<Extension<ConnectInfo<SocketAddr>>>,
    remote_ext: Option<Extension<RemoteRequestContext>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if !is_local_agent_setup_request(
        remote_ext.as_ref().map(|r| &r.0),
        peer_ext.map(|p| p.0 .0),
        &headers,
    ) {
        return Err(AppError::new(
            DomainError::forbidden(
                "local_only_operation",
                "This operation is only available on the local Conflua host",
            ),
            rid,
        ));
    }
    let runtime = parse_agent_runtime(&runtime_raw, &rid)?;
    let svc = require_agent_setup(&state, &rid)?;
    let resp = tokio::task::spawn_blocking(move || svc.cancel_install(runtime))
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal("internal_error", format!("agent setup task failed: {err}")),
                rid.clone(),
            )
        })?
        .map_err(|e| map_setup_error(e, rid))?;
    Ok(Json(resp).into_response())
}

async fn open_agent_login_terminal(
    State(state): State<AppState>,
    Path(runtime_raw): Path<String>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    peer_ext: Option<Extension<ConnectInfo<SocketAddr>>>,
    remote_ext: Option<Extension<RemoteRequestContext>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if !is_local_agent_setup_request(
        remote_ext.as_ref().map(|r| &r.0),
        peer_ext.map(|p| p.0 .0),
        &headers,
    ) {
        return Err(AppError::new(
            DomainError::forbidden(
                "local_only_operation",
                "This operation is only available on the local Conflua host",
            ),
            rid,
        ));
    }
    let runtime = parse_agent_runtime(&runtime_raw, &rid)?;
    let svc = require_agent_setup(&state, &rid)?;
    let resp = tokio::task::spawn_blocking(move || svc.open_login_terminal(runtime))
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal("internal_error", format!("agent setup task failed: {err}")),
                rid.clone(),
            )
        })?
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

    if member.hosting_mode == HostingMode::External {
        return Err(WsErrorPayload {
            code: "external_member_operation_unsupported".into(),
            message: "外部会话成员由外部终端管理，不支持查看终端输出".into(),
            close_code: 4409,
        });
    }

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

fn map_subscribe_error_to_ws(err: TerminalSubscribeError) -> WsErrorPayload {
    match err {
        TerminalSubscribeError::CapacityExceeded => WsErrorPayload {
            code: "terminal_limit_reached".into(),
            message: "终端连接已达上限".into(),
            close_code: 4429,
        },
        TerminalSubscribeError::Unavailable => WsErrorPayload {
            code: "terminal_unavailable".into(),
            message: "成员终端暂不可用".into(),
            close_code: 4503,
        },
    }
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
                message: "成员终端暂不可用".into(),
                close_code: 4503,
            },
        )
        .await;
        return;
    };

    let reservation = match hub.reserve_subscription(&session_id) {
        Ok(res) => res,
        Err(err) => {
            send_ws_error(&mut socket, &map_subscribe_error_to_ws(err)).await;
            return;
        }
    };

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
        drop(reservation);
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
                message: "成员终端暂不可用".into(),
                close_code: 4503,
            },
        )
        .await;
        return;
    }

    let mut server_closed = false;
    if stream_format == "events" {
        let mut sub = match hub.subscribe_events_with_reservation(&session_id, reservation) {
            Ok(sub) => sub,
            Err(err) => {
                send_ws_error(&mut socket, &map_subscribe_error_to_ws(err)).await;
                return;
            }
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
                    let Some(event) = ev else {
                        server_closed = true;
                        break;
                    };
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
        let mut sub = match hub.subscribe_with_reservation(&session_id, reservation) {
            Ok(sub) => sub,
            Err(err) => {
                send_ws_error(&mut socket, &map_subscribe_error_to_ws(err)).await;
                return;
            }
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
                    let Some(bytes) = chunk else {
                        server_closed = true;
                        break;
                    };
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

    if server_closed {
        let _ = socket
            .send(WsMessage::Close(Some(CloseFrame {
                code: 1000,
                reason: "".into(),
            })))
            .await;
    }
}

async fn ws_member_terminal_stream(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    QueryParams(query): QueryParams<TerminalStreamQuery>,
    ext: Option<Extension<RequestId>>,
    ws: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let resolved = resolve_member_terminal_target(&state, &channel_id, &member_id).await;
    match ws {
        Ok(upgrade) => upgrade.on_upgrade(move |mut socket| async move {
            match resolved {
                Ok((session_id, runtime)) => {
                    handle_terminal_ws(socket, state, session_id, runtime, query.format).await;
                }
                Err(err) => {
                    send_ws_error(&mut socket, &err).await;
                }
            }
        }),
        Err(rejection) => match resolved {
            Err(err) if err.code == "external_member_operation_unsupported" => {
                AppError::new(DomainError::conflict(err.code, err.message), rid).into_response()
            }
            _ => rejection.into_response(),
        },
    }
}

async fn ws_session_terminal_stream(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    QueryParams(query): QueryParams<TerminalStreamQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let runtime = state
        .storage
        .find_session_runtime(&session_id)
        .await
        .ok()
        .flatten()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "codex".to_string());
    ws.on_upgrade(move |socket| {
        handle_terminal_ws(socket, state, session_id, runtime, query.format)
    })
}

async fn sse_session_terminal_events(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let Some(hub) = state.runtime_adapter.terminal_hub() else {
        return AppError::new(
            DomainError::unavailable("terminal_unavailable", "Terminal hub unavailable"),
            rid,
        )
        .into_response();
    };
    let reservation = match hub.reserve_subscription(&session_id) {
        Ok(res) => res,
        Err(TerminalSubscribeError::CapacityExceeded) => {
            return http_error_json(
                StatusCode::TOO_MANY_REQUESTS,
                "terminal_limit_reached",
                &rid,
            );
        }
        Err(TerminalSubscribeError::Unavailable) => {
            return AppError::new(
                DomainError::unavailable("terminal_unavailable", "Terminal hub unavailable"),
                rid,
            )
            .into_response();
        }
    };
    let sub = match hub.subscribe_events_with_reservation(&session_id, reservation) {
        Ok(sub) => sub,
        Err(TerminalSubscribeError::CapacityExceeded) => {
            return http_error_json(
                StatusCode::TOO_MANY_REQUESTS,
                "terminal_limit_reached",
                &rid,
            );
        }
        Err(TerminalSubscribeError::Unavailable) => {
            return AppError::new(
                DomainError::unavailable("terminal_unavailable", "Terminal hub unavailable"),
                rid,
            )
            .into_response();
        }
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
    let mut heartbeat = tokio::time::interval(SSE_HEARTBEAT_INTERVAL);
    heartbeat.tick().await;
    let live = stream::unfold(
        (sub, heartbeat),
        |(mut subscription, mut ticker)| async move {
            tokio::select! {
                ev = subscription.recv() => {
                    let event = ev?;
                    let data = serde_json::to_string(&event).unwrap_or_else(|_| "{}".to_string());
                    let frame = format!("event: terminal\ndata: {data}\n\n");
                    Some((Ok::<Bytes, Infallible>(Bytes::from(frame)), (subscription, ticker)))
                }
                _ = ticker.tick() => {
                    Some((Ok::<Bytes, Infallible>(Bytes::from_static(b": ping\n\n")), (subscription, ticker)))
                }
            }
        },
    );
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
                room_kind: conflua_domain::models::RoomKind::Project,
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
                    reasoning_effort: None,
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
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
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
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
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
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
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
        assert_eq!(err_json["code"], "terminal_limit_reached");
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

    #[tokio::test]
    async fn ws_member_terminal_enforces_global_subscription_limit_and_sends_close_1000_on_hub_close(
    ) {
        let (_dir, mut state, prepared) = setup_ws_state(false, false).await;
        let limited_hub = TerminalHub::with_limits(64 * 1024, 64, 16, 1);
        let rt = Arc::new(MockTerminalRuntime {
            hub: limited_hub.clone(),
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

        // First WS connects and occupies the global max_subscriptions=1 slot.
        let mut ws1 = connect_ws(
            addr,
            "/api/channel/ch1/member/m_agent/terminal/stream?format=events",
        )
        .await;
        let (op_r, ready_raw) = read_ws_frame(&mut ws1).await;
        assert_eq!(op_r, 1);
        assert_eq!(
            serde_json::from_slice::<Value>(&ready_raw).unwrap()["type"],
            "ready"
        );

        // Second WS to the SAME session must still fail with 4429 terminal_limit_reached.
        let mut ws2 = connect_ws(
            addr,
            "/api/channel/ch1/member/m_agent/terminal/stream?format=events",
        )
        .await;
        let (op_e, err_raw) = read_ws_frame(&mut ws2).await;
        assert_eq!(op_e, 1);
        let err_json: Value = serde_json::from_slice(&err_raw).unwrap();
        assert_eq!(err_json["code"], "terminal_limit_reached");
        let (op_c, close_raw) = read_ws_frame(&mut ws2).await;
        assert_eq!(op_c, 8);
        assert_eq!(u16::from_be_bytes([close_raw[0], close_raw[1]]), 4429);

        // Closing the hub sends a normal 1000 Close frame to ws1 and rejects subsequent connections with 4503.
        limited_hub.close_all();
        let (op_close1, close1_raw) = read_ws_frame(&mut ws1).await;
        assert_eq!(op_close1, 8);
        assert_eq!(u16::from_be_bytes([close1_raw[0], close1_raw[1]]), 1000);

        let mut ws3 = connect_ws(
            addr,
            "/api/channel/ch1/member/m_agent/terminal/stream?format=events",
        )
        .await;
        let (_op3, err3_raw) = read_ws_frame(&mut ws3).await;
        assert_eq!(
            serde_json::from_slice::<Value>(&err3_raw).unwrap()["code"],
            "terminal_unavailable"
        );
        let (_op3c, close3_raw) = read_ws_frame(&mut ws3).await;
        assert_eq!(u16::from_be_bytes([close3_raw[0], close3_raw[1]]), 4503);

        server.abort();
    }

    #[tokio::test]
    async fn sse_terminal_events_returns_request_id_and_limit_reached_code() {
        use axum::body::Body;
        use tower::ServiceExt;

        let (_dir, mut state, prepared) = setup_ws_state(false, false).await;
        let limited_hub = TerminalHub::with_limits(64 * 1024, 64, 16, 1);
        let _active = limited_hub.subscribe_events("sess-1").unwrap();
        let rt = Arc::new(MockTerminalRuntime {
            hub: limited_hub,
            prepared,
            fail_prepare: false,
            seed_on_prepare: false,
        });
        state = state.with_runtime_adapter(rt);
        let app = build_app(state);

        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/terminal/sess-1/events")
                    .header("x-request-id", "req_sse_limit")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            resp.headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok()),
            Some("req_sse_limit")
        );
        let body_bytes = axum::body::to_bytes(resp.into_body(), 4096).await.unwrap();
        let body: Value = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(body["code"], "terminal_limit_reached");
        assert_eq!(body["requestId"], "req_sse_limit");
    }

    struct MockSetupRuntime {
        setup: Arc<AgentSetupService>,
    }

    impl RuntimeAdapterPort for MockSetupRuntime {
        fn list_models<'a>(
            &'a self,
            _runtime: &'a str,
            _session_id: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({ "models": [] })) })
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
            Box::pin(async { Ok(json!({ "servers": [] })) })
        }
        fn list_channel_skills<'a>(
            &'a self,
            _cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({ "skills": [], "errors": [] })) })
        }
        fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
            Box::pin(async { Ok(()) })
        }
        fn agent_setup(&self) -> Option<Arc<AgentSetupService>> {
            Some(Arc::clone(&self.setup))
        }
    }

    struct StubPrefs;
    impl conflua_runtimes::agent_setup::AgentSetupPreferencesProvider for StubPrefs {
        fn get_agent_prefs(
            &self,
            runtime: AgentRuntime,
        ) -> conflua_runtimes::agent_setup::AgentPrefEntry {
            conflua_runtimes::agent_setup::AgentPrefEntry {
                path: conflua_runtimes::agent_setup::get_catalog_entry(runtime)
                    .default_command
                    .to_string(),
                https_proxy: String::new(),
            }
        }
    }

    struct StubInspector;
    impl conflua_runtimes::agent_setup::AgentEnvironmentInspector for StubInspector {
        fn platform(&self) -> conflua_runtimes::agent_setup::AgentSetupPlatform {
            conflua_runtimes::agent_setup::AgentSetupPlatform::Macos
        }
        fn can_install(&self) -> bool {
            true
        }
        fn can_open_login_terminal(&self) -> bool {
            true
        }
        fn build_guide(
            &self,
            runtime: AgentRuntime,
        ) -> conflua_runtimes::agent_setup::AgentInstallGuide {
            conflua_runtimes::agent_setup::build_install_guide(runtime, self.platform())
        }
        fn probe(
            &self,
            runtime: AgentRuntime,
            configured_path: &str,
        ) -> conflua_runtimes::agent_setup::ProbeSnapshot {
            conflua_runtimes::agent_setup::ProbeSnapshot {
                runtime,
                status: conflua_runtimes::agent_setup::AgentInstallStatus::Missing,
                configured_path: configured_path.to_string(),
                resolved_path: None,
                detected_default_path: None,
                version: None,
                prerequisites: Vec::new(),
            }
        }
    }

    struct BlockingInstaller {
        release: Arc<std::sync::atomic::AtomicBool>,
    }
    impl conflua_runtimes::agent_setup::AgentInstallerRunner for BlockingInstaller {
        fn ensure_install_available(&self, _runtime: AgentRuntime) -> Result<(), AgentSetupError> {
            Ok(())
        }
        fn run_install(
            &self,
            _runtime: AgentRuntime,
            _https_proxy: &str,
            _timeout_secs: f64,
            on_log: &(dyn Fn(&str) + Send + Sync),
            cancellation: &conflua_runtimes::agent_setup::InstallCancellation,
        ) -> Result<conflua_runtimes::agent_setup::InstallExecutionResult, AgentSetupError>
        {
            on_log("installing...");
            while !self.release.load(std::sync::atomic::Ordering::SeqCst)
                && !cancellation.is_cancelled()
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(conflua_runtimes::agent_setup::InstallExecutionResult {
                exit_code: Some(0),
                cancelled: cancellation.is_cancelled(),
                ..Default::default()
            })
        }
        fn open_login_terminal(
            &self,
            runtime: AgentRuntime,
            _resolved_path: &str,
            _https_proxy: &str,
        ) -> Result<String, AgentSetupError> {
            Ok(conflua_runtimes::agent_setup::get_catalog_entry(runtime)
                .login_command
                .to_string())
        }
    }

    #[tokio::test]
    async fn agent_setup_local_guard_validation_and_error_contracts() {
        use axum::body::Body;
        use axum::http::Method;
        use tower::ServiceExt;

        let dir = tempdir().unwrap();
        let db_path = dir.path().join("setup.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let release = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let setup_svc = Arc::new(AgentSetupService::new(
            Arc::new(StubPrefs),
            Arc::new(StubInspector),
            Arc::new(BlockingInstaller {
                release: Arc::clone(&release),
            }),
        ));
        let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
        let state = AppState::new(cfg, storage)
            .unwrap()
            .with_runtime_adapter(Arc::new(MockSetupRuntime {
                setup: Arc::clone(&setup_svc),
            }));
        let app = build_app(state);
        let loopback = ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 45678)));
        let lan_peer = ConnectInfo(SocketAddr::from(([192, 168, 1, 20], 45678)));

        // Strict origin checks
        assert!(is_strict_loopback_origin("http://127.0.0.1:9081"));
        assert!(is_strict_loopback_origin("https://localhost:5173"));
        assert!(is_strict_loopback_origin("http://[::1]:8080"));
        assert!(!is_strict_loopback_origin("http://127.0.0.1:0"));
        assert!(!is_strict_loopback_origin("http://127.0.0.1:65536"));
        assert!(!is_strict_loopback_origin("http://127.0.0.1/evil"));
        assert!(!is_strict_loopback_origin("http://user@127.0.0.1:9081"));
        assert!(!is_strict_loopback_origin("http://127.0.0.1.evil.example"));

        // 1. Missing ConnectInfo (fail-closed) or RemoteRequestContext -> 403 local_only_operation on writes, downgraded GET
        for (with_peer, with_remote) in [
            (None, false),
            (Some(loopback), true),
            (Some(lan_peer), false),
        ] {
            let mut req_builder = Request::builder()
                .method(Method::POST)
                .uri("/api/preferences/agents/codex/install")
                .header("content-type", "application/json");
            let mut req = req_builder
                .body(Body::from(r#"{"confirmed":true}"#))
                .unwrap();
            if let Some(p) = with_peer {
                req.extensions_mut().insert(p);
            }
            if with_remote {
                req.extensions_mut().insert(RemoteRequestContext {
                    access_mode: conflua_remote::AccessMode::Gate,
                });
            }
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::FORBIDDEN);
            let body: Value = serde_json::from_slice(
                &axum::body::to_bytes(resp.into_body(), 4096).await.unwrap(),
            )
            .unwrap();
            assert_eq!(body["code"], "local_only_operation");

            req_builder = Request::builder()
                .method(Method::GET)
                .uri("/api/preferences/agents/setup");
            let mut get_req = req_builder.body(Body::empty()).unwrap();
            if let Some(p) = with_peer {
                get_req.extensions_mut().insert(p);
            }
            if with_remote {
                get_req.extensions_mut().insert(RemoteRequestContext {
                    access_mode: conflua_remote::AccessMode::Lan,
                });
            }
            let get_resp = app.clone().oneshot(get_req).await.unwrap();
            assert_eq!(get_resp.status(), StatusCode::OK);
            let snap: Value = serde_json::from_slice(
                &axum::body::to_bytes(get_resp.into_body(), 65536)
                    .await
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(snap["canInstall"], false);
            assert_eq!(snap["canOpenLoginTerminal"], false);
        }

        // Duplicate loopback Origin headers must be rejected with 403
        let mut dup_req = Request::builder()
            .method(Method::POST)
            .uri("/api/preferences/agents/codex/install")
            .header("content-type", "application/json")
            .header("origin", "http://127.0.0.1:9081")
            .header("origin", "http://localhost:9081")
            .body(Body::from(r#"{"confirmed":true}"#))
            .unwrap();
        dup_req.extensions_mut().insert(loopback);
        let dup_resp = app.clone().oneshot(dup_req).await.unwrap();
        assert_eq!(dup_resp.status(), StatusCode::FORBIDDEN);

        // 2. Invalid POST /install bodies -> 422 validation_error
        for (ct, raw_body) in [
            (None, ""),
            (Some("text/plain"), r#"{"confirmed":true}"#),
            (Some("application/json"), "{}"),
            (Some("application/json"), r#"{"confirmed":false}"#),
            (Some("application/json"), r#"{"confirmed":1}"#),
            (Some("application/json"), r#"{"confirmed":"true"}"#),
            (Some("application/json"), r#"{"confirmed":true,"extra":1}"#),
        ] {
            let mut builder = Request::builder()
                .method(Method::POST)
                .uri("/api/preferences/agents/codex/install");
            if let Some(c) = ct {
                builder = builder.header("content-type", c);
            }
            let mut req = builder.body(Body::from(raw_body)).unwrap();
            req.extensions_mut().insert(loopback);
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(
                resp.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "ct={ct:?} body={raw_body}"
            );
            let err: Value = serde_json::from_slice(
                &axum::body::to_bytes(resp.into_body(), 4096).await.unwrap(),
            )
            .unwrap();
            assert_eq!(err["code"], "validation_error");
        }

        // 3. Invalid query params & runtime -> 422 validation_error JSON (never 400 text)
        for uri in [
            "/api/preferences/agents/codex/install?after=-1",
            "/api/preferences/agents/codex/install?after=abc",
            "/api/preferences/agents/setup?refresh=notabool",
            "/api/preferences/agents/unknown/setup",
        ] {
            let mut req = Request::builder().uri(uri).body(Body::empty()).unwrap();
            req.extensions_mut().insert(loopback);
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY, "uri={uri}");
            let err: Value = serde_json::from_slice(
                &axum::body::to_bytes(resp.into_body(), 4096).await.unwrap(),
            )
            .unwrap();
            assert_eq!(err["code"], "validation_error");
            assert!(err["requestId"].as_str().is_some_and(|s| !s.is_empty()));
        }

        // 4. Uninstalled login-terminal -> 409 agent_not_installed
        let mut login_req = Request::builder()
            .method(Method::POST)
            .uri("/api/preferences/agents/codex/login-terminal")
            .body(Body::empty())
            .unwrap();
        login_req.extensions_mut().insert(loopback);
        let login_resp = app.clone().oneshot(login_req).await.unwrap();
        assert_eq!(login_resp.status(), StatusCode::CONFLICT);
        let login_err: Value = serde_json::from_slice(
            &axum::body::to_bytes(login_resp.into_body(), 4096)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(login_err["code"], "agent_not_installed");

        // 5. Valid POST /install -> 202 with explicit null fields, concurrent -> 409 agent_install_in_progress
        let mut start_req = Request::builder()
            .method(Method::POST)
            .uri("/api/preferences/agents/codex/install")
            .header("content-type", "application/json")
            .header("origin", "http://127.0.0.1:9081")
            .body(Body::from(r#"{"confirmed":true}"#))
            .unwrap();
        start_req.extensions_mut().insert(loopback);
        let start_resp = app.clone().oneshot(start_req).await.unwrap();
        assert_eq!(start_resp.status(), StatusCode::ACCEPTED);
        let start_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(start_resp.into_body(), 8192)
                .await
                .unwrap(),
        )
        .unwrap();
        let job_obj = start_body["job"].as_object().unwrap();
        for key in ["finishedAt", "exitCode", "errorCode", "errorMessage"] {
            assert!(job_obj.contains_key(key), "missing null key {key}");
            assert!(job_obj[key].is_null());
        }

        let mut conflict_req = Request::builder()
            .method(Method::POST)
            .uri("/api/preferences/agents/codex/install")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"confirmed":true}"#))
            .unwrap();
        conflict_req.extensions_mut().insert(loopback);
        let conflict_resp = app.clone().oneshot(conflict_req).await.unwrap();
        assert_eq!(conflict_resp.status(), StatusCode::CONFLICT);
        let conflict_err: Value = serde_json::from_slice(
            &axum::body::to_bytes(conflict_resp.into_body(), 4096)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(conflict_err["code"], "agent_install_in_progress");

        // Clean up background job via Wave 2A close()
        release.store(true, std::sync::atomic::Ordering::SeqCst);
        setup_svc.close(Duration::from_secs(2));
    }

    #[tokio::test]
    async fn member_terminal_stream_rejects_external_member_over_http_and_ws() {
        use axum::body::Body;
        use tower::ServiceExt as _;

        let (_dir, state, prepared) = setup_ws_state(false, false).await;
        state
            .storage
            .update_member_hosting_mode_atomic(
                "r1",
                "ch1",
                "m_agent",
                HostingMode::External,
                None,
                chrono::Utc::now(),
            )
            .await
            .unwrap();
        let app = build_app(state);

        // Plain HTTP GET returns 409 external_member_operation_unsupported
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/channel/ch1/member/m_agent/terminal/stream")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
        let body: Value =
            serde_json::from_slice(&axum::body::to_bytes(resp.into_body(), 4096).await.unwrap())
                .unwrap();
        assert_eq!(body["code"], "external_member_operation_unsupported");

        // WebSocket upgrade sends error frame + 4409 close without calling prepare_terminal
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
        assert_eq!(err_json["code"], "external_member_operation_unsupported");
        let (op2, close_payload) = read_ws_frame(&mut ws).await;
        assert_eq!(op2, 8);
        assert_eq!(
            u16::from_be_bytes([close_payload[0], close_payload[1]]),
            4409
        );
        assert!(prepared.lock().unwrap().is_empty());
        server.abort();
    }
}
