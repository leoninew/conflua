use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, Extension, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use conflua_desktop_host::{
    is_loopback_host, native_message, verify_activation_request, verify_desktop_api_request,
    CloseBehaviorRequest, DesktopAuthError, DesktopEventSubscription, DesktopHostService,
    DesktopServiceError, InitialDirectoryRequest, ResolvedLanguage, ShutdownRequest,
    UpdateCheckRequest, WindowGeometryRequest, WorkspaceActionRequest, WorkspaceEditorRequest,
    EXIT_NOTIFICATION_SUBMISSION_TIMEOUT_SECONDS,
};
use conflua_domain::models::{Channel, Delivery, DeliveryStatus, MemberKind, Message, Presence};
use conflua_domain::tsid::new_tsid;
use conflua_remote::RemoteRequestContext;
use conflua_storage::{MessageFilter, MessageSearchFilter, PublishOutcome, Storage};
use conflua_workspace::{
    build_workspace_roots, resolve_workspace_root, WorkspaceChannelRef, WorkspaceFilesService,
};
use futures_util::stream;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::error::{
    extract_request_id, get_req_id, http_error_json, JsonBody, OptionalJsonBody, QueryParams,
    RequestId,
};
use crate::ports::RuntimeAdapterPort;

#[derive(Clone)]
struct DesktopRouteState {
    service: Arc<DesktopHostService>,
    desktop_token: Arc<str>,
    activation_token: Option<Arc<str>>,
}

fn attach_request_id(resp: &mut Response, request_id: &str) {
    if let Ok(val) = HeaderValue::from_str(request_id) {
        resp.headers_mut().insert("x-request-id", val);
    }
}

fn desktop_error_json(status: StatusCode, code: &str, message: &str, request_id: &str) -> Response {
    let mut resp = (
        status,
        Json(json!({
            "code": code,
            "error": message,
            "detail": message,
            "requestId": request_id,
        })),
    )
        .into_response();
    attach_request_id(&mut resp, request_id);
    resp
}

fn map_desktop_auth_error(err: DesktopAuthError, request_id: &str) -> Response {
    let code = match err {
        DesktopAuthError::RemoteSessionForbidden | DesktopAuthError::NonLoopbackClient => {
            "local_only"
        }
        DesktopAuthError::CrossOriginForbidden => "cross_origin_forbidden",
        DesktopAuthError::InvalidToken => "invalid_desktop_token",
    };
    desktop_error_json(StatusCode::FORBIDDEN, code, &err.to_string(), request_id)
}

fn map_desktop_error(err: DesktopServiceError, request_id: &str) -> Response {
    let (status, code) = match err {
        DesktopServiceError::BadRequest(_) => (StatusCode::BAD_REQUEST, "bad_request"),
        DesktopServiceError::Unavailable(_) => {
            (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable")
        }
    };
    desktop_error_json(status, code, &err.to_string(), request_id)
}

fn validate_host_header(headers: &HeaderMap) -> Result<(), &'static str> {
    let mut hosts = headers.get_all("host").iter();
    let Some(host_val) = hosts.next() else {
        return Err("Invalid or missing Host header.");
    };
    if hosts.next().is_some() {
        return Err("Invalid or missing Host header.");
    }
    let host_str = host_val
        .to_str()
        .map_err(|_| "Invalid or missing Host header.")?;
    let trimmed = host_str.trim();
    let hostname = if let Some(after_bracket) = trimmed.strip_prefix('[') {
        let (ipv6, rest) = after_bracket
            .split_once(']')
            .ok_or("Invalid or missing Host header.")?;
        if !rest.is_empty() {
            let port = rest
                .strip_prefix(':')
                .ok_or("Invalid or missing Host header.")?;
            if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
                return Err("Invalid or missing Host header.");
            }
        }
        ipv6
    } else if let Some((h, port)) = trimmed.rsplit_once(':') {
        if h.contains(':') || port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
            return Err("Invalid or missing Host header.");
        }
        h
    } else {
        trimmed
    };
    if !is_loopback_host(hostname) {
        return Err("Non-loopback Host header is forbidden.");
    }
    Ok(())
}

/// Four-layer security guard:
/// 1. remote request context + loopback client IP
/// 2. loopback Host header (DNS rebinding defense)
/// 3. loopback Origin header(s)
/// 4. constant-time X-Conflua-Desktop-Token match
async fn desktop_guard(
    State(state): State<DesktopRouteState>,
    request: Request,
    next: Next,
) -> Response {
    let rid = extract_request_id(&request);
    if let Err(detail) = validate_host_header(request.headers()) {
        return desktop_error_json(StatusCode::FORBIDDEN, "invalid_host", detail, &rid);
    }
    let is_remote = request.extensions().get::<RemoteRequestContext>().is_some();
    let peer_ip = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(peer)| peer.ip().to_string());
    let headers = request.headers();
    let origins: Vec<&str> = headers
        .get_all("origin")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect();
    if origins.len() != headers.get_all("origin").iter().count() {
        return desktop_error_json(
            StatusCode::FORBIDDEN,
            "cross_origin_forbidden",
            "Cross-origin desktop administration is forbidden.",
            &rid,
        );
    }
    let provided_token = headers
        .get("x-conflua-desktop-token")
        .and_then(|v| v.to_str().ok());
    if let Err(err) = verify_desktop_api_request(
        &state.desktop_token,
        is_remote,
        peer_ip.as_deref(),
        &origins,
        provided_token,
    ) {
        return map_desktop_auth_error(err, &rid);
    }
    next.run(request).await
}

/// Independent loopback + activation-token guard for `POST /local/desktop/activate`
/// (uses `X-Conflua-Activation-Token` from `runtime.json`, separate from `X-Conflua-Desktop-Token`).
async fn activation_guard(
    State(state): State<DesktopRouteState>,
    request: Request,
    next: Next,
) -> Response {
    let rid = extract_request_id(&request);
    if let Err(detail) = validate_host_header(request.headers()) {
        return desktop_error_json(StatusCode::FORBIDDEN, "invalid_host", detail, &rid);
    }
    let is_remote = request.extensions().get::<RemoteRequestContext>().is_some();
    let peer_ip = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(peer)| peer.ip().to_string());
    let provided_token = request
        .headers()
        .get("x-conflua-activation-token")
        .and_then(|v| v.to_str().ok());
    let expected = state.activation_token.as_deref().unwrap_or("");
    if let Err(err) =
        verify_activation_request(expected, is_remote, peer_ip.as_deref(), provided_token)
    {
        return map_desktop_auth_error(err, &rid);
    }
    next.run(request).await
}

async fn get_shell(State(state): State<DesktopRouteState>) -> Response {
    Json(state.service.get_shell_info()).into_response()
}

async fn delete_portable_migration(State(state): State<DesktopRouteState>) -> Response {
    Json(state.service.dismiss_portable_migration()).into_response()
}

async fn put_close_behavior(
    State(state): State<DesktopRouteState>,
    req_id: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<CloseBehaviorRequest>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match state.service.set_close_behavior(&body.behavior) {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err, &rid),
    }
}

async fn put_window_geometry(
    State(state): State<DesktopRouteState>,
    req_id: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WindowGeometryRequest>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match state.service.update_window_geometry(&body) {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err, &rid),
    }
}

async fn get_active_sessions(State(state): State<DesktopRouteState>) -> Response {
    Json(state.service.get_active_exit_sessions()).into_response()
}

async fn post_close_sessions(
    State(state): State<DesktopRouteState>,
    req_id: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match state.service.close_exit_sessions() {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err, &rid),
    }
}

async fn post_notify_offline(State(state): State<DesktopRouteState>) -> Response {
    Json(state.service.notify_offline()).into_response()
}

async fn post_shutdown(
    State(state): State<DesktopRouteState>,
    req_id: Option<Extension<RequestId>>,
    OptionalJsonBody(body): OptionalJsonBody<ShutdownRequest>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    let notify_offline = body.is_some_and(|b| b.notify_offline);
    match state.service.request_shutdown(notify_offline) {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err, &rid),
    }
}

async fn get_update_state(
    State(state): State<DesktopRouteState>,
    req_id: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match state.service.update_state() {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err, &rid),
    }
}

async fn post_update_check(
    State(state): State<DesktopRouteState>,
    req_id: Option<Extension<RequestId>>,
    OptionalJsonBody(body): OptionalJsonBody<UpdateCheckRequest>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    let manual = body.is_none_or(|b| b.manual);
    match state.service.update_check(manual) {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err, &rid),
    }
}

async fn post_update_download(
    State(state): State<DesktopRouteState>,
    req_id: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match state.service.update_download() {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err, &rid),
    }
}

async fn post_update_cancel(
    State(state): State<DesktopRouteState>,
    req_id: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match state.service.update_cancel() {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err, &rid),
    }
}

async fn post_update_install(
    State(state): State<DesktopRouteState>,
    req_id: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match state.service.update_install() {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err, &rid),
    }
}

async fn post_update_open_download(
    State(state): State<DesktopRouteState>,
    req_id: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match state.service.update_open_download() {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err, &rid),
    }
}

async fn post_workspace_explorer(
    State(state): State<DesktopRouteState>,
    req_id: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceActionRequest>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    if body.room_id.is_empty() {
        return http_error_json(StatusCode::UNPROCESSABLE_ENTITY, "validation_error", &rid);
    }
    Json(state.service.open_workspace_in_explorer(&body)).into_response()
}

async fn post_workspace_terminal(
    State(state): State<DesktopRouteState>,
    req_id: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceActionRequest>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    if body.room_id.is_empty() {
        return http_error_json(StatusCode::UNPROCESSABLE_ENTITY, "validation_error", &rid);
    }
    Json(state.service.open_workspace_in_terminal(&body)).into_response()
}

async fn post_workspace_editor(
    State(state): State<DesktopRouteState>,
    req_id: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceEditorRequest>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    if body.room_id.is_empty()
        || body.line.is_some_and(|v| v < 1)
        || body.column.is_some_and(|v| v < 1)
    {
        return http_error_json(StatusCode::UNPROCESSABLE_ENTITY, "validation_error", &rid);
    }
    Json(state.service.open_workspace_in_editor(&body)).into_response()
}

async fn post_initial_directory(
    State(state): State<DesktopRouteState>,
    JsonBody(body): JsonBody<InitialDirectoryRequest>,
) -> Response {
    Json(state.service.resolve_initial_directory(&body)).into_response()
}

#[derive(Debug, Deserialize)]
struct TrayIconQuery {
    #[serde(default)]
    unread: String,
}

async fn get_tray_icon(
    State(state): State<DesktopRouteState>,
    req_id: Option<Extension<RequestId>>,
    QueryParams(query): QueryParams<TrayIconQuery>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    let unread = match query.unread.as_str() {
        "" | "0" => false,
        "1" => true,
        _ => {
            return http_error_json(StatusCode::UNPROCESSABLE_ENTITY, "validation_error", &rid);
        }
    };
    match state.service.render_tray_icon(unread) {
        Ok(bytes) => (
            StatusCode::OK,
            [("content-type", "image/png"), ("cache-control", "no-store")],
            bytes,
        )
            .into_response(),
        Err(err) => desktop_error_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            &err.to_string(),
            &rid,
        ),
    }
}

async fn post_activate(State(state): State<DesktopRouteState>) -> Response {
    Json(state.service.activate()).into_response()
}

async fn get_events(State(state): State<DesktopRouteState>) -> Response {
    let Some(subscription) = state.service.event_bus().subscribe() else {
        return Response::builder()
            .status(StatusCode::OK)
            .header("content-type", "text/event-stream; charset=utf-8")
            .header("cache-control", "no-cache")
            .header("x-accel-buffering", "no")
            .body(Body::empty())
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    };
    let initial = stream::once(async move {
        Ok::<Bytes, Infallible>(Bytes::from_static(
            DesktopEventSubscription::connected_frame().as_bytes(),
        ))
    });
    let rest = stream::unfold(Some(subscription), |maybe_sub| async move {
        let subscription = maybe_sub?;
        let frame = subscription.next_frame().await?;
        Some((
            Ok::<Bytes, Infallible>(Bytes::from(frame)),
            Some(subscription),
        ))
    });
    let combined = futures_util::StreamExt::chain(initial, rest);
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "text/event-stream; charset=utf-8")
        .header("cache-control", "no-cache")
        .header("x-accel-buffering", "no")
        .body(Body::from_stream(combined))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Resolve a `worktree:<12hex>` workspace root ID under `workspace_path` while accounting for
/// active channel working directories (mirrors Python `DesktopWorkspaceActionService`).
pub fn resolve_git_worktree_path_with_channels(
    workspace_path: &str,
    channels: &[Channel],
    worktree_root_id: &str,
) -> Option<PathBuf> {
    let service = WorkspaceFilesService::default();
    let discovered = service.discover_git_worktrees(workspace_path);
    let channel_refs: Vec<WorkspaceChannelRef> = channels
        .iter()
        .map(|ch| WorkspaceChannelRef {
            id: ch.id.clone(),
            name: ch.name.clone(),
            status: ch.status.as_str().to_string(),
            working_path: ch.working_path.clone(),
            branch: ch.branch.clone(),
        })
        .collect();
    let roots = build_workspace_roots(workspace_path, &channel_refs, &discovered);
    resolve_workspace_root(&roots, worktree_root_id)
        .ok()
        .map(|root| PathBuf::from(&root.path))
}

/// Publish offline notices to active channels that had human messages since `started_at`
/// and currently have busy Agent members, wake the dispatcher, wait up to 5 seconds for
/// pending deliveries to be claimed, and discard/soft-delete any unclaimed pending deliveries.
///
/// Mirrors Python `DesktopExitNotificationReader` + `DesktopExitNotificationService` +
/// `notify_desktop_offline`.
pub async fn notify_desktop_offline(
    storage: &Storage,
    runtime_adapter: &dyn RuntimeAdapterPort,
    started_at: std::time::SystemTime,
    run_id: &str,
    language: ResolvedLanguage,
    stop_requested: Option<&(dyn Fn() -> bool + Send + Sync)>,
) -> usize {
    let started_at_utc: DateTime<Utc> = DateTime::<Utc>::from(started_at);
    let Ok(rooms) = storage.list_rooms().await else {
        return 0;
    };
    let content = native_message(language, "offline").to_string();
    let mut published: Vec<(String, String, String)> = Vec::new();

    for room in rooms {
        let Ok(channels) = storage.list_channels(&room.id, Some("active")).await else {
            continue;
        };
        for ch in channels {
            let Ok(members) = storage.list_members(&room.id, &ch.id, false).await else {
                continue;
            };
            let human_members: Vec<_> = members
                .iter()
                .filter(|m| m.kind == MemberKind::Human && m.deleted_at.is_none())
                .collect();
            let busy_agents: Vec<_> = members
                .iter()
                .filter(|m| {
                    m.kind == MemberKind::Agent
                        && m.deleted_at.is_none()
                        && m.presence == Presence::Busy
                })
                .collect();
            if human_members.is_empty() || busy_agents.is_empty() {
                continue;
            }
            let human_ids: Vec<String> = human_members.iter().map(|m| m.id.clone()).collect();
            let filter = MessageFilter {
                search_filter: Some(MessageSearchFilter {
                    sender_ids: human_ids,
                    created_after: Some(started_at_utc),
                    ..MessageSearchFilter::default()
                }),
                limit: 1,
                ..MessageFilter::default()
            };
            let recent = match storage
                .select_message_window(&room.id, &ch.id, &filter)
                .await
            {
                Ok(msgs) => msgs,
                Err(_) => continue,
            };
            if recent.is_empty() {
                continue;
            }

            let sender = human_members[0];
            let scope = format!("{}:{}", room.id, ch.id);
            let room_key = &hex::encode(Sha256::digest(scope.as_bytes()))[..12];
            let pub_id = format!("desktop-offline-{run_id}-{room_key}");
            let now = Utc::now();
            let mentioned_member_ids: Vec<String> =
                busy_agents.iter().map(|m| m.id.clone()).collect();
            let recipient_ids = mentioned_member_ids.clone();
            let deliveries: Vec<Delivery> = busy_agents
                .iter()
                .filter_map(|target| {
                    let sess_id = target.session_id.as_ref()?;
                    Some(Delivery {
                        id: new_tsid(),
                        target_member_id: target.id.clone(),
                        target_session_id: sess_id.clone(),
                        client_message_id: format!("offline-{}", new_tsid()),
                        status: DeliveryStatus::Pending,
                        updated_at: now,
                        deleted_at: None,
                        queued_at: None,
                        received_at: None,
                        received_item_id: None,
                        received_turn_id: None,
                        activation_attempted_at: None,
                        note: None,
                        queued_submission_id: None,
                        receipt: None,
                        error: None,
                        submission_method: None,
                        steered_turn_id: None,
                        delivery_mode: conflua_domain::models::DeliveryMode::Push,
                    })
                })
                .collect();

            let mut message = Message {
                id: new_tsid(),
                publication_id: Some(pub_id),
                seq: 0,
                sender_id: sender.id.clone(),
                sender_name: sender.name.clone(),
                content: content.clone(),
                capabilities: Vec::new(),
                mentioned_member_ids,
                mentioned_group_ids: Vec::new(),
                group_mentions: Vec::new(),
                recipient_ids,
                reply_to_message_id: None,
                created_at: now,
                deliveries,
            };

            match storage
                .publish_message_active_atomic(&room.id, &ch.id, &mut message)
                .await
            {
                Ok(PublishOutcome::Created(msg)) | Ok(PublishOutcome::Existing(msg)) => {
                    published.push((room.id.clone(), ch.id.clone(), msg.id));
                }
                Err(err) => {
                    tracing::warn!(
                        room_id = %room.id,
                        channel_id = %ch.id,
                        error = %err,
                        "unable to publish desktop offline notification"
                    );
                }
            }
        }
    }

    if published.is_empty() {
        return 0;
    }

    runtime_adapter.wake_dispatcher();

    let deadline =
        Instant::now() + Duration::from_secs(EXIT_NOTIFICATION_SUBMISSION_TIMEOUT_SECONDS);
    while Instant::now() < deadline {
        if stop_requested.is_some_and(|f| f()) {
            break;
        }
        let mut any_pending = false;
        for (room_id, channel_id, message_id) in &published {
            if let Ok(Some(msg)) = storage.find_message(room_id, channel_id, message_id).await {
                if msg
                    .deliveries
                    .iter()
                    .any(|d| d.status == DeliveryStatus::Pending && d.deleted_at.is_none())
                {
                    any_pending = true;
                    break;
                }
            }
        }
        if !any_pending {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // Discard any still-pending deliveries and soft-delete orphaned notifications.
    let now = Utc::now();
    for (room_id, channel_id, message_id) in &published {
        if let Ok(Some(msg)) = storage.find_message(room_id, channel_id, message_id).await {
            let has_pending = msg
                .deliveries
                .iter()
                .any(|d| d.status == DeliveryStatus::Pending && d.deleted_at.is_none());
            if has_pending {
                let _ = storage
                    .cancel_unfinished_deliveries_for_message(room_id, channel_id, message_id, now)
                    .await;
                if let Ok(Some(after)) = storage.find_message(room_id, channel_id, message_id).await
                {
                    let has_any_remaining = after.deliveries.iter().any(|d| d.deleted_at.is_none());
                    if !has_any_remaining {
                        let _ = storage
                            .delete_message_atomic(room_id, channel_id, message_id, now)
                            .await;
                    }
                }
            }
        }
    }

    published.len()
}

/// Mount all 21 `/local/desktop/*` routes protected by the 4-layer security guard.
pub fn desktop_router(service: Arc<DesktopHostService>, desktop_token: Arc<str>) -> Router {
    desktop_router_with_activation(service, desktop_token, None)
}

/// Mount all 21 `/local/desktop/*` routes with an explicit optional `activation_token`
/// (from `runtime.json`) for `POST /local/desktop/activate`.
pub fn desktop_router_with_activation(
    service: Arc<DesktopHostService>,
    desktop_token: Arc<str>,
    activation_token: Option<Arc<str>>,
) -> Router {
    let state = DesktopRouteState {
        service,
        desktop_token,
        activation_token,
    };
    let protected = Router::new()
        .route("/shell", get(get_shell))
        .route(
            "/shell/portable-migration",
            delete(delete_portable_migration),
        )
        .route("/shell/close-behavior", put(put_close_behavior))
        .route("/window/geometry", put(put_window_geometry))
        .route("/exit/active-sessions", get(get_active_sessions))
        .route("/exit/close-sessions", post(post_close_sessions))
        .route("/exit/notify-offline", post(post_notify_offline))
        .route("/shutdown", post(post_shutdown))
        .route("/update/state", get(get_update_state))
        .route("/update/check", post(post_update_check))
        .route("/update/download", post(post_update_download))
        .route("/update/cancel", post(post_update_cancel))
        .route("/update/install", post(post_update_install))
        .route("/update/open-download", post(post_update_open_download))
        .route("/workspace/explorer", post(post_workspace_explorer))
        .route("/workspace/terminal", post(post_workspace_terminal))
        .route("/workspace/editor", post(post_workspace_editor))
        .route("/dialog/initial-directory", post(post_initial_directory))
        .route("/tray/icon", get(get_tray_icon))
        .route("/events", get(get_events))
        .route_layer(middleware::from_fn_with_state(state.clone(), desktop_guard))
        .with_state(state.clone());

    let activate = Router::new()
        .route("/activate", post(post_activate))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            activation_guard,
        ))
        .with_state(state);

    protected.merge(activate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use conflua_desktop_host::DesktopEventBus;
    use conflua_domain::models::{ChannelStatus, Member, Room, Session, WorkspaceKind};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool};
    use tempfile::tempdir;
    use tower::ServiceExt;

    fn loopback_req(method: &str, uri: &str) -> axum::http::request::Builder {
        Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "127.0.0.1:9081")
    }

    fn with_loopback(mut req: Request<Body>) -> Request<Body> {
        req.extensions_mut().insert(ConnectInfo(
            "127.0.0.1:54321".parse::<SocketAddr>().unwrap(),
        ));
        req
    }

    #[tokio::test]
    async fn activation_guard_validation_remote_context_and_closed_events() {
        let bus = DesktopEventBus::default();
        let svc = Arc::new(DesktopHostService::builder().event_bus(bus.clone()).build());
        let router =
            desktop_router_with_activation(svc, Arc::from("desk-tok"), Some(Arc::from("act-tok")));

        // P0-3: /activate rejects desktop token and accepts activation token
        let resp_wrong = router
            .clone()
            .oneshot(with_loopback(
                loopback_req("POST", "/activate")
                    .header("x-conflua-desktop-token", "desk-tok")
                    .body(Body::empty())
                    .unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(resp_wrong.status(), StatusCode::FORBIDDEN);

        let resp_ok = router
            .clone()
            .oneshot(with_loopback(
                loopback_req("POST", "/activate")
                    .header("x-conflua-activation-token", "act-tok")
                    .body(Body::empty())
                    .unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(resp_ok.status(), StatusCode::OK);

        // P2-7: desktop_guard rejects RemoteRequestContext even with valid token & loopback IP
        let mut remote_req = with_loopback(
            loopback_req("GET", "/shell")
                .header("x-conflua-desktop-token", "desk-tok")
                .body(Body::empty())
                .unwrap(),
        );
        remote_req.extensions_mut().insert(RemoteRequestContext {
            access_mode: conflua_remote::AccessMode::Lan,
        });
        let resp_remote = router.clone().oneshot(remote_req).await.unwrap();
        assert_eq!(resp_remote.status(), StatusCode::FORBIDDEN);

        // P2-2: tray/icon invalid unread -> 422; workspace empty roomId / line=0 -> 422
        let resp_tray = router
            .clone()
            .oneshot(with_loopback(
                loopback_req("GET", "/tray/icon?unread=invalid")
                    .header("x-conflua-desktop-token", "desk-tok")
                    .body(Body::empty())
                    .unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(resp_tray.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let resp_ws = router
            .clone()
            .oneshot(with_loopback(
                loopback_req("POST", "/workspace/editor")
                    .header("x-conflua-desktop-token", "desk-tok")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"roomId":"r1","line":0}"#))
                    .unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(resp_ws.status(), StatusCode::UNPROCESSABLE_ENTITY);

        // P2-6: closed event bus returns empty SSE body without `: connected`
        bus.close();
        let resp_ev = router
            .clone()
            .oneshot(with_loopback(
                loopback_req("GET", "/events")
                    .header("x-conflua-desktop-token", "desk-tok")
                    .body(Body::empty())
                    .unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(resp_ev.status(), StatusCode::OK);
        let ev_bytes = axum::body::to_bytes(resp_ev.into_body(), 4096)
            .await
            .unwrap();
        assert!(ev_bytes.is_empty(), "closed bus must not emit : connected");
    }

    #[tokio::test]
    async fn notify_desktop_offline_publishes_to_busy_agent_channels_with_recent_human_msg() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("offline.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));

        let started_at = std::time::SystemTime::now() - Duration::from_secs(60);
        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "R1".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: None,
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "main".into(),
                description: String::new(),
                working_path: String::new(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: None,
                archived_at: None,
            })
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "m_human".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "User".into(),
                    initials: "U".into(),
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: "human".into(),
                    observed_at: None,
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: "sess1".into(),
                    name: "Bot".into(),
                    provider: "codex".into(),
                    runtime: "codex".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Busy,
                    observed_at: None,
                    can_rename: true,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "m_agent".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess1".into()),
                    group_id: None,
                    name: "Bot".into(),
                    initials: "B".into(),
                    presence: Presence::Busy,
                    activity: "working".into(),
                    activity_source: "codex".into(),
                    observed_at: None,
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        // Publish a human message after started_at
        let mut msg = Message {
            id: new_tsid(),
            publication_id: Some("pub-human-1".into()),
            seq: 0,
            sender_id: "m_human".into(),
            sender_name: "User".into(),
            content: "hello".into(),
            capabilities: Vec::new(),
            mentioned_member_ids: vec!["m_agent".into()],
            mentioned_group_ids: Vec::new(),
            group_mentions: Vec::new(),
            recipient_ids: vec!["m_agent".into()],
            reply_to_message_id: None,
            created_at: Utc::now(),
            deliveries: Vec::new(),
        };
        storage
            .publish_message_active_atomic("r1", "c1", &mut msg)
            .await
            .unwrap();

        // Stop immediately so test doesn't wait 5 seconds, and verify 1 notification was published
        let stop = || true;
        let count = notify_desktop_offline(
            &storage,
            &crate::ports::NoopRuntimeAdapterPort,
            started_at,
            "run1",
            ResolvedLanguage::En,
            Some(&stop),
        )
        .await;
        assert_eq!(count, 1);

        storage.pool().close().await;
    }
}
