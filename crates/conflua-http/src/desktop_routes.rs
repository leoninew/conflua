use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, Query, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use conflua_desktop_host::{
    is_loopback_host, verify_desktop_api_request, CloseBehaviorRequest, DesktopEventSubscription,
    DesktopHostService, DesktopServiceError, InitialDirectoryRequest, ShutdownRequest,
    UpdateCheckRequest, WindowGeometryRequest, WorkspaceActionRequest, WorkspaceEditorRequest,
};
use futures_util::stream;
use serde::Deserialize;
use serde_json::json;

#[derive(Clone)]
struct DesktopRouteState {
    service: Arc<DesktopHostService>,
    desktop_token: Arc<str>,
}

fn map_desktop_error(err: DesktopServiceError) -> Response {
    let status = match err {
        DesktopServiceError::BadRequest(_) => StatusCode::BAD_REQUEST,
        DesktopServiceError::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
    };
    (status, Json(json!({ "detail": err.to_string() }))).into_response()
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
/// 1. loopback client IP
/// 2. loopback Host header
/// 3. loopback Origin header(s)
/// 4. constant-time X-Conflua-Desktop-Token match
async fn desktop_guard(
    State(state): State<DesktopRouteState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    if let Err(detail) = validate_host_header(request.headers()) {
        return (StatusCode::FORBIDDEN, Json(json!({ "detail": detail }))).into_response();
    }
    let headers = request.headers();
    let origins: Vec<&str> = headers
        .get_all("origin")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect();
    if origins.len() != headers.get_all("origin").iter().count() {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "detail": "Cross-origin desktop administration is forbidden." })),
        )
            .into_response();
    }
    let provided_token = headers
        .get("x-conflua-desktop-token")
        .and_then(|v| v.to_str().ok());
    let peer_ip = peer.ip().to_string();
    if let Err(err) = verify_desktop_api_request(
        &state.desktop_token,
        false,
        Some(&peer_ip),
        &origins,
        provided_token,
    ) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "detail": err.to_string() })),
        )
            .into_response();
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
    Json(body): Json<CloseBehaviorRequest>,
) -> Response {
    match state.service.set_close_behavior(&body.behavior) {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err),
    }
}

async fn put_window_geometry(
    State(state): State<DesktopRouteState>,
    Json(body): Json<WindowGeometryRequest>,
) -> Response {
    match state.service.update_window_geometry(&body) {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err),
    }
}

async fn get_active_sessions(State(state): State<DesktopRouteState>) -> Response {
    Json(state.service.get_active_exit_sessions()).into_response()
}

async fn post_close_sessions(State(state): State<DesktopRouteState>) -> Response {
    match state.service.close_exit_sessions() {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err),
    }
}

async fn post_notify_offline(State(state): State<DesktopRouteState>) -> Response {
    Json(state.service.notify_offline()).into_response()
}

async fn post_shutdown(
    State(state): State<DesktopRouteState>,
    body: Option<Json<ShutdownRequest>>,
) -> Response {
    let notify_offline = body.is_some_and(|b| b.notify_offline);
    match state.service.request_shutdown(notify_offline) {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err),
    }
}

async fn get_update_state(State(state): State<DesktopRouteState>) -> Response {
    match state.service.update_state() {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err),
    }
}

async fn post_update_check(
    State(state): State<DesktopRouteState>,
    body: Option<Json<UpdateCheckRequest>>,
) -> Response {
    let manual = body.is_none_or(|b| b.manual);
    match state.service.update_check(manual) {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err),
    }
}

async fn post_update_download(State(state): State<DesktopRouteState>) -> Response {
    match state.service.update_download() {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err),
    }
}

async fn post_update_cancel(State(state): State<DesktopRouteState>) -> Response {
    match state.service.update_cancel() {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err),
    }
}

async fn post_update_install(State(state): State<DesktopRouteState>) -> Response {
    match state.service.update_install() {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err),
    }
}

async fn post_update_open_download(State(state): State<DesktopRouteState>) -> Response {
    match state.service.update_open_download() {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => map_desktop_error(err),
    }
}

async fn post_workspace_explorer(
    State(state): State<DesktopRouteState>,
    Json(body): Json<WorkspaceActionRequest>,
) -> Response {
    Json(state.service.open_workspace_in_explorer(&body)).into_response()
}

async fn post_workspace_terminal(
    State(state): State<DesktopRouteState>,
    Json(body): Json<WorkspaceActionRequest>,
) -> Response {
    Json(state.service.open_workspace_in_terminal(&body)).into_response()
}

async fn post_workspace_editor(
    State(state): State<DesktopRouteState>,
    Json(body): Json<WorkspaceEditorRequest>,
) -> Response {
    Json(state.service.open_workspace_in_editor(&body)).into_response()
}

async fn post_initial_directory(
    State(state): State<DesktopRouteState>,
    Json(body): Json<InitialDirectoryRequest>,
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
    Query(query): Query<TrayIconQuery>,
) -> Response {
    match state.service.render_tray_icon(query.unread == "1") {
        Ok(bytes) => (
            StatusCode::OK,
            [("content-type", "image/png"), ("cache-control", "no-store")],
            bytes,
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "detail": err.to_string() })),
        )
            .into_response(),
    }
}

async fn post_activate(State(state): State<DesktopRouteState>) -> Response {
    Json(state.service.activate()).into_response()
}

async fn get_events(State(state): State<DesktopRouteState>) -> Response {
    let sub = state.service.event_bus().subscribe();
    let initial = stream::once(async move {
        Ok::<Bytes, Infallible>(Bytes::from_static(
            DesktopEventSubscription::connected_frame().as_bytes(),
        ))
    });
    let rest = stream::unfold(sub, |maybe_sub| async move {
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

/// Mount all 21 `/local/desktop/*` routes protected by the 4-layer security guard.
pub fn desktop_router(service: Arc<DesktopHostService>, desktop_token: Arc<str>) -> Router {
    let state = DesktopRouteState {
        service,
        desktop_token,
    };
    Router::new()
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
        .route("/activate", post(post_activate))
        .route_layer(middleware::from_fn_with_state(state.clone(), desktop_guard))
        .with_state(state)
}
