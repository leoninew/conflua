use std::collections::BTreeMap;
use std::panic::AssertUnwindSafe;
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message as WsMessage, WebSocketUpgrade};
use axum::extract::{FromRequest, FromRequestParts, Query, Request};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use conflua_domain::domain_error::DomainError;
use conflua_domain::markdown::{inline_images, rewrite_managed_images};
use conflua_domain::models::Message;
use conflua_workspace::WorkspaceFilesError;
use futures_util::FutureExt;
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::state::AppState;

/// Per-request correlation ID (`X-Request-Id`).
#[derive(Debug, Clone)]
pub struct RequestId(pub String);

impl RequestId {
    pub fn generate() -> Self {
        Self(format!("req_{}", conflua_domain::tsid::new_tsid()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HttpLogLevel {
    Error,
    Warn,
    Info,
    Debug,
}

fn classify_http_log_level(method: &Method, path: &str, status: u16) -> HttpLogLevel {
    if status >= 500 {
        return HttpLogLevel::Error;
    }
    if status >= 400 {
        let is_api_or_local = path == "/api"
            || path.starts_with("/api/")
            || path == "/local"
            || path.starts_with("/local/");
        let is_probe_404 = status == 404
            && matches!(
                path,
                "/gate/access"
                    | "/lan/access"
                    | "/favicon.ico"
                    | "/robots.txt"
                    | "/sw.js"
                    | "/service-worker.js"
            );
        if is_api_or_local && !is_probe_404 {
            return HttpLogLevel::Warn;
        }
        return HttpLogLevel::Debug;
    }
    if matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        return HttpLogLevel::Info;
    }
    HttpLogLevel::Debug
}

pub async fn request_id_middleware(mut request: Request, next: Next) -> Response {
    let incoming = request
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 128 && s.is_ascii())
        .map(|s| RequestId(s.to_string()));
    let rid = incoming.unwrap_or_else(RequestId::generate);
    request.extensions_mut().insert(rid.clone());

    let method = request.method().clone();
    // Only capture the normalized path component; never log query strings, headers, or bodies.
    let path = request.uri().path().to_string();
    let started = Instant::now();

    let mut response = next.run(request).await;
    if let Ok(val) = HeaderValue::from_str(&rid.0) {
        response.headers_mut().insert("x-request-id", val);
    }

    let status = response.status().as_u16();
    let duration_ms = started.elapsed().as_millis() as u64;
    match classify_http_log_level(&method, &path, status) {
        HttpLogLevel::Error => tracing::error!(
            request_id = %rid.0,
            method = %method,
            path = %path,
            status,
            duration_ms,
            "http request failed"
        ),
        HttpLogLevel::Warn => tracing::warn!(
            request_id = %rid.0,
            method = %method,
            path = %path,
            status,
            duration_ms,
            "http request client error"
        ),
        HttpLogLevel::Info => tracing::info!(
            request_id = %rid.0,
            method = %method,
            path = %path,
            status,
            duration_ms,
            "http request completed"
        ),
        HttpLogLevel::Debug => tracing::debug!(
            request_id = %rid.0,
            method = %method,
            path = %path,
            status,
            duration_ms,
            "http request completed"
        ),
    }

    response
}

/// HTTP error wrapper producing Python-identical JSON error envelopes:
/// `{"code": "...", "error": "...", "requestId": "...", ...extra}`.
#[derive(Debug)]
pub struct AppError {
    pub domain: DomainError,
    pub request_id: String,
}

impl AppError {
    pub fn new(domain: DomainError, request_id: impl Into<String>) -> Self {
        Self {
            domain,
            request_id: request_id.into(),
        }
    }

    pub fn from_domain(domain: DomainError) -> Self {
        Self {
            domain,
            request_id: RequestId::generate().0,
        }
    }
}

impl From<DomainError> for AppError {
    fn from(domain: DomainError) -> Self {
        Self::from_domain(domain)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status_u16 = self.domain.http_status();
        let status = StatusCode::from_u16(status_u16).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        if status_u16 >= 500 {
            tracing::error!(
                request_id = %self.request_id,
                code = %self.domain.code,
                detail = %self.domain.message,
                status = status_u16,
                "server error response"
            );
        }
        let body = self.domain.to_public_http_body(&self.request_id);
        let mut resp = (status, Json(body)).into_response();
        if let Ok(val) = HeaderValue::from_str(&self.request_id) {
            resp.headers_mut().insert("x-request-id", val);
        }
        resp
    }
}

/// Convert `WorkspaceFilesError` directly preserving exact status code (including 413/415/502/503).
pub fn workspace_error_response(err: WorkspaceFilesError, request_id: &str) -> Response {
    let status = StatusCode::from_u16(err.status_code).unwrap_or(StatusCode::BAD_REQUEST);
    let public_message = if err.status_code >= 500 {
        tracing::error!(
            request_id = %request_id,
            code = %err.code,
            detail = %err.message,
            status = err.status_code,
            "workspace server error"
        );
        status
            .canonical_reason()
            .unwrap_or("Internal Server Error")
            .to_string()
    } else {
        err.message
    };
    let mut body = json!({
        "code": err.code,
        "error": public_message,
        "requestId": request_id,
    });
    if err.status_code < 500 {
        if let Some(details) = err.details {
            body["details"] = details;
        }
    }
    let mut resp = (status, Json(body)).into_response();
    if let Ok(val) = HeaderValue::from_str(request_id) {
        resp.headers_mut().insert("x-request-id", val);
    }
    resp
}

/// Catch uncaught handler panics and return the unified `500 internal_error` JSON envelope
/// with `X-Request-Id` (mirrors Python `RequestLoggingMiddleware` unhandled exception fallback).
pub async fn catch_panic_middleware(request: Request, next: Next) -> Response {
    let rid = extract_request_id(&request);
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    match AssertUnwindSafe(next.run(request)).catch_unwind().await {
        Ok(resp) => resp,
        Err(panic_payload) => {
            let panic_msg = if let Some(s) = panic_payload.downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                s.clone()
            } else {
                "unknown panic".to_string()
            };
            tracing::error!(
                request_id = %rid,
                method = %method,
                path = %path,
                panic = %panic_msg,
                "unhandled panic in http handler"
            );
            let mut resp = (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({
                    "code": "internal_error",
                    "error": "Internal Server Error",
                    "requestId": rid,
                })),
            )
                .into_response();
            if let Ok(val) = HeaderValue::from_str(&rid) {
                resp.headers_mut().insert("x-request-id", val);
            }
            resp
        }
    }
}

/// Build a uniform JSON error response for HTTP-level errors (404/405/etc.).
pub fn http_error_json(status: StatusCode, code: &str, request_id: &str) -> Response {
    let phrase = status.canonical_reason().unwrap_or("Error");
    let mut resp = (
        status,
        Json(json!({
            "code": code,
            "error": phrase,
            "requestId": request_id,
        })),
    )
        .into_response();
    if let Ok(val) = HeaderValue::from_str(request_id) {
        resp.headers_mut().insert("x-request-id", val);
    }
    resp
}

pub fn extract_request_id(request: &Request) -> String {
    request
        .extensions()
        .get::<RequestId>()
        .map(|r| r.0.clone())
        .unwrap_or_else(|| RequestId::generate().0)
}

/// Return `true` if a single-pass RFC 3986 percent-decoding of `raw` contains a NUL byte (`0x00`).
///
/// Double-encoded `%2500` decodes to the literal characters `"%00"` (no NUL byte) and returns
/// `false`, matching Starlette/FastAPI parameter decoding semantics.
pub fn percent_decoded_contains_nul(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0 {
            return true;
        }
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
        {
            if bytes[i + 1] == b'0' && bytes[i + 2] == b'0' {
                return true;
            }
            i += 3;
            continue;
        }
        i += 1;
    }
    false
}

fn header_bytes_contain_nul(raw: &[u8]) -> bool {
    raw.contains(&0)
}

fn request_contains_nul(request: &Request) -> bool {
    if percent_decoded_contains_nul(request.uri().path()) {
        return true;
    }
    if let Some(query) = request.uri().query() {
        if percent_decoded_contains_nul(query)
            || url::form_urlencoded::parse(query.as_bytes())
                .any(|(k, v)| k.as_bytes().contains(&0) || v.as_bytes().contains(&0))
        {
            return true;
        }
    }
    request
        .headers()
        .get_all("x-conflua-session-id")
        .iter()
        .any(|val| header_bytes_contain_nul(val.as_bytes()))
}

/// Reject NUL bytes (`\x00` / `%00`) in API path, query parameters, or `X-Conflua-Session-Id`
/// before any handler or SQL query executes (prevents PostgreSQL UTF-8 0x00 500 errors).
///
/// Mirrors Python `reject_nul_in_connection_parameters`:
/// - HTTP requests receive `422 {"code":"validation_error","error":"Validation error","requestId":"..."}`.
/// - Valid WebSocket upgrade requests close with `1008` (`Validation error`).
pub async fn reject_nul_in_connection_parameters(request: Request, next: Next) -> Response {
    if !request_contains_nul(&request) {
        return next.run(request).await;
    }

    let rid = extract_request_id(&request);
    let (mut parts, _body) = request.into_parts();
    if let Ok(ws) = WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
        return ws.on_upgrade(|mut socket| async move {
            let _ = socket
                .send(WsMessage::Close(Some(CloseFrame {
                    code: 1008,
                    reason: "Validation error".into(),
                })))
                .await;
        });
    }

    AppError::new(
        DomainError::invalid_input("validation_error", "Validation error"),
        rid,
    )
    .into_response()
}

fn is_json_content_type(raw: &str) -> bool {
    let media_type = raw
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if media_type == "application/json" {
        return true;
    }
    if let Some((type_part, subtype)) = media_type.split_once('/') {
        return !type_part.is_empty()
            && !subtype.contains('/')
            && subtype.ends_with("+json")
            && subtype.len() > "+json".len();
    }
    false
}

/// Strict JSON body extractor mapping ANY parse/validation/content-type failure to
/// `422 {"code":"validation_error","error":"Validation error","requestId":"..."}`.
pub struct JsonBody<T>(pub T);

impl<S, T> FromRequest<S> for JsonBody<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let rid = extract_request_id(&req);
        let content_type_ok = req
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|val| val.to_str().ok())
            .is_some_and(is_json_content_type);
        if !content_type_ok {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
        let bytes = Bytes::from_request(req, state).await.map_err(|_| {
            AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid.clone(),
            )
        })?;
        let value = serde_json::from_slice::<T>(&bytes).map_err(|_| {
            AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            )
        })?;
        Ok(Self(value))
    }
}

/// Strict query parameter extractor mapping ANY deserialization rejection to
/// `422 {"code":"validation_error","error":"Validation error","requestId":"..."}`.
pub struct QueryParams<T>(pub T);

impl<S, T> FromRequestParts<S> for QueryParams<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let rid = parts
            .extensions
            .get::<RequestId>()
            .map(|r| r.0.clone())
            .unwrap_or_else(|| RequestId::generate().0);
        match Query::<T>::from_request_parts(parts, state).await {
            Ok(Query(val)) => Ok(Self(val)),
            Err(_) => Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            )),
        }
    }
}

/// Optional JSON body extractor: accepts an empty body or JSON `null` as `Ok(None)`;
/// non-empty bodies require a JSON `Content-Type` and valid `T`, otherwise `422 validation_error`.
pub struct OptionalJsonBody<T>(pub Option<T>);

impl<S, T> FromRequest<S> for OptionalJsonBody<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let rid = extract_request_id(&req);
        let content_type_ok = req
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|val| val.to_str().ok())
            .is_some_and(is_json_content_type);
        let bytes = Bytes::from_request(req, state).await.map_err(|_| {
            AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid.clone(),
            )
        })?;
        if bytes.iter().all(|b| b.is_ascii_whitespace()) {
            return Ok(Self(None));
        }
        if !content_type_ok {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
        let parsed = serde_json::from_slice::<Option<T>>(&bytes).map_err(|_| {
            AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            )
        })?;
        Ok(Self(parsed))
    }
}

/// Output mode controlled by the `X-Conflua-Image-Paths` header (`url` | `local`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImagePathMode {
    #[default]
    Url,
    Local,
}

impl ImagePathMode {
    pub fn from_headers(headers: &HeaderMap) -> Result<Self, DomainError> {
        let Some(raw) = headers.get("x-conflua-image-paths") else {
            return Ok(Self::Url);
        };
        let Ok(val) = raw.to_str() else {
            return Err(DomainError::invalid_input(
                "validation_error",
                "Validation error",
            ));
        };
        let trimmed = val.trim();
        if trimmed.is_empty() || trimmed == "url" {
            Ok(Self::Url)
        } else if trimmed == "local" {
            Ok(Self::Local)
        } else {
            Err(DomainError::invalid_input(
                "validation_error",
                "Validation error",
            ))
        }
    }
}

/// Rewrite managed Conflua image links in Markdown content to local POSIX file paths when
/// `mode == ImagePathMode::Local`, leaving missing images untouched.
pub fn project_content_images(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
    content: &str,
    mode: ImagePathMode,
) -> String {
    if mode != ImagePathMode::Local {
        return content.to_string();
    }
    let refs = inline_images(content, channel_id);
    if refs.is_empty() {
        return content.to_string();
    }
    let Ok(store) = state.images.for_channel(channel_id) else {
        return content.to_string();
    };
    let mut local_paths = BTreeMap::new();
    for r in refs {
        if local_paths.contains_key(&r.id) {
            continue;
        }
        if let Ok(stored) = store.read(room_id, &r.id) {
            local_paths.insert(r.id, stored.path.replace('\\', "/"));
        }
    }
    if local_paths.is_empty() {
        return content.to_string();
    }
    rewrite_managed_images(content, channel_id, &local_paths)
}

/// Rewrite managed Conflua image links across a slice of Markdown contents to local POSIX paths
/// when `mode == ImagePathMode::Local`, leaving missing images untouched.
///
/// Fast zero-I/O short-circuit: returns immediately when `mode != Local` or when no content
/// contains managed Conflua image references. Otherwise batches all unique image lookups into a
/// single `tokio::task::spawn_blocking` call so Tokio async worker threads never block on disk.
pub async fn project_contents_images(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
    contents: &mut [&mut String],
    mode: ImagePathMode,
) {
    if mode != ImagePathMode::Local || contents.is_empty() {
        return;
    }

    let mut matched_indices = Vec::new();
    let mut unique_ids = std::collections::BTreeSet::new();
    for (idx, content) in contents.iter().enumerate() {
        let refs = inline_images(content, channel_id);
        if !refs.is_empty() {
            matched_indices.push(idx);
            for r in refs {
                unique_ids.insert(r.id);
            }
        }
    }
    if unique_ids.is_empty() {
        return;
    }

    let images = state.images.clone();
    let room_id_owned = room_id.to_string();
    let channel_id_owned = channel_id.to_string();
    let local_paths = tokio::task::spawn_blocking(move || {
        let mut map = BTreeMap::new();
        let Ok(store) = images.for_channel(&channel_id_owned) else {
            return map;
        };
        for image_id in unique_ids {
            if let Ok(stored) = store.read(&room_id_owned, &image_id) {
                map.insert(image_id, stored.path.replace('\\', "/"));
            }
        }
        map
    })
    .await
    .unwrap_or_default();

    if local_paths.is_empty() {
        return;
    }
    for idx in matched_indices {
        let rewritten = rewrite_managed_images(contents[idx], channel_id, &local_paths);
        *contents[idx] = rewritten;
    }
}

/// Apply managed image local-path projection in place to a single `Message`.
pub async fn project_message_images(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
    message: &mut Message,
    mode: ImagePathMode,
) {
    if mode == ImagePathMode::Local {
        project_contents_images(
            state,
            room_id,
            channel_id,
            &mut [&mut message.content],
            mode,
        )
        .await;
    }
}

/// Apply managed image local-path projection in place to a slice of `Message`s.
pub async fn project_messages_images(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
    messages: &mut [Message],
    mode: ImagePathMode,
) {
    if mode == ImagePathMode::Local && !messages.is_empty() {
        let mut refs: Vec<&mut String> = messages.iter_mut().map(|m| &mut m.content).collect();
        project_contents_images(state, room_id, channel_id, &mut refs, mode).await;
    }
}

fn extract_caller_session_id(headers: &HeaderMap) -> Result<Option<&str>, DomainError> {
    let Some(raw) = headers.get("x-conflua-session-id") else {
        return Ok(None);
    };
    let Ok(val) = raw.to_str() else {
        return Err(DomainError::not_found(
            "session_not_joined",
            "当前会话尚未加入此频道",
        ));
    };
    let sid = val.trim();
    if sid.is_empty() {
        return Ok(None);
    }
    Ok(Some(sid))
}

async fn mark_caller_external_seen(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
    member_id: &str,
    sid: &str,
) {
    let managed_ids = state
        .runtime_adapter
        .active_managed_session_ids()
        .await
        .unwrap_or_default();
    let is_managed_live = managed_ids
        .iter()
        .any(|active| active.eq_ignore_ascii_case(sid));
    if !is_managed_live {
        state.external_sessions.mark_seen(sid);
        let throttle_key = format!("{room_id}:{channel_id}:{member_id}");
        if state
            .external_sessions
            .should_persist_member_seen(&throttle_key)
        {
            let _ = state
                .storage
                .touch_member_external_seen(room_id, channel_id, member_id, chrono::Utc::now())
                .await;
        }
    }
}

/// Parse optional `source_channel_id` / `sourceChannelId`, rejecting NUL bytes or blank strings.
pub fn normalize_source_channel_id(raw: Option<&str>) -> Result<Option<String>, DomainError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.contains('\0') {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }
    Ok(Some(trimmed.to_string()))
}

async fn source_channel_mismatch_error(
    state: &AppState,
    room_id: &str,
    explicit_source: Option<&str>,
) -> DomainError {
    if let Some(src) = explicit_source {
        if let Ok(Some(src_ch)) = state.storage.find_channel(src).await {
            if src_ch.room_id == room_id
                && src_ch.status == conflua_domain::models::ChannelStatus::Archived
            {
                return DomainError::conflict("channel_archived", "来源频道已归档，当前为只读");
            }
        }
        return DomainError::not_found("session_not_joined", "当前会话尚未加入指定的来源频道");
    }
    DomainError::not_found("session_not_joined", "当前会话尚未加入此聊天室")
}

/// Validate `X-Conflua-Session-Id` caller membership against `(room_id, channel_id)`.
///
/// Mirrors Python `validate_caller`: if the header is absent or blank, returns `Ok(None)`;
/// if present, verifies an active (non-deleted) member in `(room_id, channel_id)` is bound
/// to that session and returns `Ok(Some(member_id))`, otherwise `404 session_not_joined`.
pub async fn validate_caller_session(
    state: &AppState,
    headers: &HeaderMap,
    room_id: &str,
    channel_id: &str,
) -> Result<Option<String>, DomainError> {
    let Some(sid) = extract_caller_session_id(headers)? else {
        return Ok(None);
    };
    let members = state
        .storage
        .list_members(room_id, channel_id, false)
        .await?;
    if let Some(member) = members
        .into_iter()
        .find(|m| m.session_id.as_deref() == Some(sid))
    {
        mark_caller_external_seen(state, room_id, channel_id, &member.id, sid).await;
        Ok(Some(member.id))
    } else {
        Err(DomainError::not_found(
            "session_not_joined",
            "当前会话尚未加入此频道",
        ))
    }
}

/// Validate `X-Conflua-Session-Id` for cross-project management endpoints (e.g. tasks).
///
/// - When the header is absent or blank, returns `Ok(None)` (Web human caller path).
/// - When present, validates non-control, non-whitespace UTF-8 format (`<= 128` chars),
///   returning `422 session_id_invalid` if malformed.
/// - If the session belongs to an active member of `(room_id, channel_id)`, records external
///   heartbeat and returns `Ok(Some(member_id))`.
/// - Otherwise verifies the session is known globally (registered in any non-deleted room or
///   active in a managed runtime) and returns `Ok(None)` for cross-project management access;
///   unregistered sessions are rejected with `404 session_not_found`.
pub async fn validate_cross_project_caller_session(
    state: &AppState,
    headers: &HeaderMap,
    room_id: &str,
    channel_id: &str,
) -> Result<Option<String>, DomainError> {
    let Some(raw) = headers.get("x-conflua-session-id") else {
        return Ok(None);
    };
    let Ok(val) = raw.to_str() else {
        return Err(DomainError::invalid_input(
            "session_id_invalid",
            "会话 ID 格式无效",
        ));
    };
    let sid = val.trim();
    if sid.is_empty() {
        return Ok(None);
    }
    if sid.chars().count() > 128 || sid.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(DomainError::invalid_input(
            "session_id_invalid",
            "会话 ID 格式无效",
        ));
    }

    let members = state
        .storage
        .list_members(room_id, channel_id, false)
        .await?;
    if let Some(member) = members.into_iter().find(|m| {
        m.session_id
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case(sid))
    }) {
        mark_caller_external_seen(state, room_id, channel_id, &member.id, sid).await;
        return Ok(Some(member.id));
    }

    if state.storage.find_session_globally(sid).await?.is_some() {
        return Ok(None);
    }
    let managed_ids = state
        .runtime_adapter
        .active_managed_session_ids()
        .await
        .unwrap_or_default();
    if managed_ids
        .iter()
        .any(|active| active.eq_ignore_ascii_case(sid))
    {
        return Ok(None);
    }

    Err(DomainError::not_found(
        "session_not_found",
        "未找到对应的会话",
    ))
}

async fn find_target_channel_session_member(
    state: &AppState,
    room_id: &str,
    target_channel_id: &str,
    sid: &str,
) -> Result<Option<conflua_storage::RoomSessionMember>, DomainError> {
    let members = state
        .storage
        .list_members(room_id, target_channel_id, false)
        .await?;
    let Some(member) = members.into_iter().find(|m| {
        m.session_id
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case(sid))
    }) else {
        return Ok(None);
    };
    let ch = state.storage.find_channel(target_channel_id).await?;
    let (channel_name, is_default) = ch
        .map(|c| (c.name, c.is_default))
        .unwrap_or_else(|| (String::new(), false));
    Ok(Some(conflua_storage::RoomSessionMember {
        channel_id: target_channel_id.to_string(),
        channel_name,
        is_default,
        member,
    }))
}

/// Validate `X-Conflua-Session-Id` caller membership across active channels in `room_id`.
///
/// - When the header is absent/blank, validates `source_channel_id` (if provided) and returns `Ok(None)`.
/// - When `source_channel_id` is provided, requires the caller session to belong to that exact
///   active channel in `room_id` (or `target_channel_id` itself, so archived-channel read-only
///   lookups keep working and write endpoints surface `409 channel_archived` consistently).
/// - Otherwise prefers `target_channel_id`, falls back to the unique active channel membership
///   in `room_id`, returns `404 session_not_joined` for zero matches, and returns
///   `409 ambiguous_source_channel` (with `details.candidates`) for multiple matches.
pub async fn validate_caller_room_session(
    state: &AppState,
    headers: &HeaderMap,
    room_id: &str,
    target_channel_id: &str,
    source_channel_id: Option<&str>,
) -> Result<Option<conflua_storage::RoomSessionMember>, DomainError> {
    let explicit_source = normalize_source_channel_id(source_channel_id)?;
    let Some(sid) = extract_caller_session_id(headers)? else {
        return Ok(None);
    };
    let mut matches = state
        .storage
        .list_room_active_members_by_session_id(room_id, sid)
        .await?;

    let resolved = if let Some(ref src) = explicit_source {
        if let Some(found) = matches.into_iter().find(|m| m.channel_id == *src) {
            found
        } else if src == target_channel_id {
            if let Some(found) =
                find_target_channel_session_member(state, room_id, target_channel_id, sid).await?
            {
                found
            } else {
                return Err(source_channel_mismatch_error(
                    state,
                    room_id,
                    explicit_source.as_deref(),
                )
                .await);
            }
        } else {
            return Err(
                source_channel_mismatch_error(state, room_id, explicit_source.as_deref()).await,
            );
        }
    } else if let Some(pos) = matches
        .iter()
        .position(|m| m.channel_id == target_channel_id)
    {
        matches.swap_remove(pos)
    } else if let Some(found) =
        find_target_channel_session_member(state, room_id, target_channel_id, sid).await?
    {
        found
    } else {
        match matches.len() {
            0 => {
                return Err(source_channel_mismatch_error(state, room_id, None).await);
            }
            1 => matches.remove(0),
            _ => {
                let candidates: Vec<serde_json::Value> = matches
                    .iter()
                    .map(|m| {
                        json!({
                            "channelId": m.channel_id,
                            "channelName": m.channel_name,
                            "memberId": m.member.id,
                        })
                    })
                    .collect();
                return Err(DomainError::conflict(
                    "ambiguous_source_channel",
                    "当前会话加入了同一聊天室的多个活跃频道，请显式指定 source_channel_id",
                )
                .with_extra("details", json!({ "candidates": candidates })));
            }
        }
    };

    mark_caller_external_seen(
        state,
        room_id,
        &resolved.channel_id,
        &resolved.member.id,
        sid,
    )
    .await;
    Ok(Some(resolved))
}

/// Validate `X-Conflua-Session-Id` caller membership in any active channel of `room_id`
/// (never rejects with `ambiguous_source_channel`, used by `upload_image`).
pub async fn validate_caller_room_session_any(
    state: &AppState,
    headers: &HeaderMap,
    room_id: &str,
    target_channel_id: &str,
) -> Result<Option<conflua_storage::RoomSessionMember>, DomainError> {
    let Some(sid) = extract_caller_session_id(headers)? else {
        return Ok(None);
    };
    let mut matches = state
        .storage
        .list_room_active_members_by_session_id(room_id, sid)
        .await?;
    let resolved = if let Some(pos) = matches
        .iter()
        .position(|m| m.channel_id == target_channel_id)
    {
        matches.swap_remove(pos)
    } else if let Some(found) =
        find_target_channel_session_member(state, room_id, target_channel_id, sid).await?
    {
        found
    } else if !matches.is_empty() {
        matches.remove(0)
    } else {
        return Err(source_channel_mismatch_error(state, room_id, None).await);
    };
    mark_caller_external_seen(
        state,
        room_id,
        &resolved.channel_id,
        &resolved.member.id,
        sid,
    )
    .await;
    Ok(Some(resolved))
}

/// Validate an explicit `member_id` against `X-Conflua-Session-Id` across active channels in
/// `room_id` (and `target_channel_id` itself for archived-channel read-only compatibility).
/// Because `member_id` uniquely identifies both the member and its channel, this never
/// returns `ambiguous_source_channel`.
pub async fn resolve_caller_room_session_member(
    state: &AppState,
    headers: &HeaderMap,
    room_id: &str,
    target_channel_id: &str,
    member_id: &str,
    source_channel_id: Option<&str>,
) -> Result<Option<conflua_storage::RoomSessionMember>, DomainError> {
    let explicit_source = normalize_source_channel_id(source_channel_id)?;
    let Some(sid) = extract_caller_session_id(headers)? else {
        return Ok(None);
    };
    let matches = state
        .storage
        .list_room_active_members_by_session_id(room_id, sid)
        .await?;
    if let Some(found) = matches.iter().find(|m| {
        m.member.id == member_id
            && explicit_source
                .as_deref()
                .is_none_or(|src| m.channel_id == src)
    }) {
        mark_caller_external_seen(state, room_id, &found.channel_id, &found.member.id, sid).await;
        return Ok(Some(found.clone()));
    }
    let target_match = if explicit_source
        .as_deref()
        .is_none_or(|src| src == target_channel_id)
    {
        find_target_channel_session_member(state, room_id, target_channel_id, sid).await?
    } else {
        None
    };
    if let Some(found) = target_match.as_ref().filter(|m| m.member.id == member_id) {
        mark_caller_external_seen(state, room_id, &found.channel_id, &found.member.id, sid).await;
        return Ok(Some(found.clone()));
    }
    if let Some(src) = explicit_source.as_deref() {
        let joined_src = matches.iter().any(|m| m.channel_id == src)
            || target_match.as_ref().is_some_and(|m| m.channel_id == src);
        if !joined_src {
            return Err(source_channel_mismatch_error(state, room_id, Some(src)).await);
        }
        if state
            .storage
            .find_member(room_id, src, member_id)
            .await?
            .is_some()
        {
            return Err(DomainError::forbidden(
                "member_session_mismatch",
                "指定的发送成员不属于当前会话",
            ));
        }
        return Err(DomainError::not_found(
            "member_not_found",
            "聊天室成员不存在",
        ));
    }
    if matches.is_empty() && target_match.is_none() {
        return Err(source_channel_mismatch_error(state, room_id, None).await);
    }
    let active_channels = state.storage.list_channels(room_id, Some("active")).await?;
    for ch in active_channels {
        if state
            .storage
            .find_member(room_id, &ch.id, member_id)
            .await?
            .is_some()
        {
            return Err(DomainError::forbidden(
                "member_session_mismatch",
                "指定的发送成员不属于当前会话",
            ));
        }
    }
    if target_match.is_some()
        && state
            .storage
            .find_member(room_id, target_channel_id, member_id)
            .await?
            .is_some()
    {
        return Err(DomainError::forbidden(
            "member_session_mismatch",
            "指定的发送成员不属于当前会话",
        ));
    }
    Err(DomainError::not_found(
        "member_not_found",
        "聊天室成员不存在",
    ))
}

pub type AppResult<T = Response> = Result<T, AppError>;

pub fn get_req_id(ext: Option<&axum::Extension<RequestId>>) -> String {
    ext.map(|e| e.0 .0.clone())
        .unwrap_or_else(|| RequestId::generate().0)
}

/// Serde helper so explicit JSON `null` deserializes as `Some(None)` while an
/// absent field stays `None` (with `#[serde(default)]`).
pub fn deserialize_some<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    serde::Deserialize::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::extract::Extension;
    use axum::middleware;
    use axum::routing::{get, post};
    use axum::Router;
    use tower::ServiceExt;

    #[test]
    fn http_log_level_classification_prevents_noise_while_capturing_writes_and_errors() {
        assert_eq!(
            classify_http_log_level(&Method::GET, "/api/rooms", 500),
            HttpLogLevel::Error
        );
        assert_eq!(
            classify_http_log_level(&Method::POST, "/local/remote-access/enabled", 503),
            HttpLogLevel::Error
        );
        assert_eq!(
            classify_http_log_level(&Method::POST, "/api/channel/c1/member/add", 409),
            HttpLogLevel::Warn
        );
        assert_eq!(
            classify_http_log_level(&Method::GET, "/local/remote-access/state", 403),
            HttpLogLevel::Warn
        );
        assert_eq!(
            classify_http_log_level(&Method::GET, "/gate/access", 404),
            HttpLogLevel::Debug
        );
        assert_eq!(
            classify_http_log_level(&Method::GET, "/lan/access", 404),
            HttpLogLevel::Debug
        );
        assert_eq!(
            classify_http_log_level(&Method::GET, "/static/missing.js", 404),
            HttpLogLevel::Debug
        );
        assert_eq!(
            classify_http_log_level(&Method::POST, "/api/channel/c1/member/add", 201),
            HttpLogLevel::Info
        );
        assert_eq!(
            classify_http_log_level(&Method::PATCH, "/api/room/r1", 200),
            HttpLogLevel::Info
        );
        assert_eq!(
            classify_http_log_level(&Method::DELETE, "/api/room/r1", 204),
            HttpLogLevel::Info
        );
        assert_eq!(
            classify_http_log_level(&Method::GET, "/api/channel/message-heads", 200),
            HttpLogLevel::Debug
        );
        assert_eq!(
            classify_http_log_level(&Method::GET, "/local/remote-access/state", 200),
            HttpLogLevel::Debug
        );
        assert_eq!(
            classify_http_log_level(&Method::HEAD, "/static/index.html", 200),
            HttpLogLevel::Debug
        );
    }

    #[test]
    fn workspace_error_response_includes_details_only_for_4xx() {
        let err_409 = WorkspaceFilesError::git_conflict("merge conflict").with_details(json!({
            "gitStderr": "CONFLICT (content)",
            "conflictedFiles": ["a.txt"],
        }));
        let resp_409 = workspace_error_response(err_409, "req_409");
        assert_eq!(resp_409.status(), StatusCode::CONFLICT);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let val_409: serde_json::Value = rt.block_on(async {
            let bytes = axum::body::to_bytes(resp_409.into_body(), usize::MAX)
                .await
                .unwrap();
            serde_json::from_slice(&bytes).unwrap()
        });
        assert_eq!(val_409["code"], "workspace_git_conflict");
        assert_eq!(val_409["details"]["gitStderr"], "CONFLICT (content)");
        assert_eq!(val_409["details"]["conflictedFiles"], json!(["a.txt"]));

        let err_502 = WorkspaceFilesError::git_failed("internal secret stderr")
            .with_details(json!({"gitStderr": "secret"}));
        let resp_502 = workspace_error_response(err_502, "req_502");
        assert_eq!(resp_502.status(), StatusCode::BAD_GATEWAY);
        let val_502: serde_json::Value = rt.block_on(async {
            let bytes = axum::body::to_bytes(resp_502.into_body(), usize::MAX)
                .await
                .unwrap();
            serde_json::from_slice(&bytes).unwrap()
        });
        assert_eq!(val_502["code"], "workspace_git_failed");
        assert_eq!(val_502["error"], "Bad Gateway");
        assert!(val_502.get("details").is_none());
    }

    #[tokio::test]
    async fn request_id_middleware_preserves_and_generates_request_id_across_statuses() {
        let app = Router::new()
            .route(
                "/api/ping",
                get(|Extension(rid): Extension<RequestId>| async move { (StatusCode::OK, rid.0) }),
            )
            .route(
                "/api/write",
                post(|Extension(rid): Extension<RequestId>| async move {
                    (StatusCode::CREATED, rid.0)
                }),
            )
            .route(
                "/api/conflict",
                post(|| async { StatusCode::CONFLICT }),
            )
            .route("/api/boom", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }))
            .route("/gate/access", get(|| async { StatusCode::NOT_FOUND }))
            .layer(middleware::from_fn(request_id_middleware));

        // Preserves valid caller-supplied x-request-id (trimmed) and injects extension.
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/ping?secret=should_not_leak")
                    .header("x-request-id", "  req_custom_123  ")
                    .header("authorization", "Bearer super-secret")
                    .header("x-conflua-desktop-token", "desktop-secret")
                    .header("cookie", "sid=cookie-secret")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok()),
            Some("req_custom_123")
        );
        let body = axum::body::to_bytes(resp.into_body(), 1024).await.unwrap();
        assert_eq!(body.as_ref(), b"req_custom_123");

        // Generates a fresh `req_` ID when header is missing or invalid (>128 chars).
        for req in [
            Request::builder()
                .method(Method::POST)
                .uri("/api/write")
                .body(Body::empty())
                .unwrap(),
            Request::builder()
                .method(Method::POST)
                .uri("/api/conflict")
                .header("x-request-id", "x".repeat(200))
                .body(Body::empty())
                .unwrap(),
            Request::builder()
                .method(Method::GET)
                .uri("/api/boom")
                .body(Body::empty())
                .unwrap(),
            Request::builder()
                .method(Method::GET)
                .uri("/gate/access")
                .body(Body::empty())
                .unwrap(),
        ] {
            let resp = app.clone().oneshot(req).await.unwrap();
            let header_rid = resp
                .headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok())
                .expect("x-request-id header must be present");
            assert!(
                header_rid.starts_with("req_"),
                "expected generated req_ prefix, got {header_rid:?}"
            );
        }
    }

    #[test]
    fn percent_decoded_nul_detection_distinguishes_encoded_nul_from_double_encoding() {
        assert!(percent_decoded_contains_nul("/room/bad%00id/channel"));
        assert!(percent_decoded_contains_nul("keyword=foo%00bar"));
        assert!(percent_decoded_contains_nul("bad%00key=1"));
        assert!(percent_decoded_contains_nul("/room/%2F%00"));
        assert!(percent_decoded_contains_nul("%%00"));
        assert!(percent_decoded_contains_nul("raw\0nul"));
        assert!(!percent_decoded_contains_nul("/room/ok%2500id/channel"));
        assert!(!percent_decoded_contains_nul("keyword=%2500&limit=10"));
        assert!(!percent_decoded_contains_nul("/room/abc-123/channel"));
    }

    #[tokio::test]
    async fn reject_nul_middleware_blocks_path_query_and_session_header_with_422() {
        // Transport-level http::HeaderValue already forbids raw NUL bytes, and our byte guard
        // provides defense-in-depth for any raw header buffer.
        assert!(HeaderValue::from_bytes(b"sess\x00bad").is_err());
        assert!(header_bytes_contain_nul(b"sess\x00bad"));
        assert!(!header_bytes_contain_nul(b"sess-ok-1"));

        let app = Router::new()
            .route("/room/{id}/channel", get(|| async { StatusCode::OK }))
            .layer(middleware::from_fn(reject_nul_in_connection_parameters))
            .layer(middleware::from_fn(request_id_middleware));

        for uri in [
            "/room/bad%00id/channel",
            "/room/ok/channel?keyword=bad%00val",
            "/room/ok/channel?bad%00key=val",
            "/room/ok/channel?a=1&b=%00",
        ] {
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(uri)
                        .header("x-request-id", "req_nul_1")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY, "uri={uri}");
            assert_eq!(
                resp.headers()
                    .get("x-request-id")
                    .and_then(|v| v.to_str().ok()),
                Some("req_nul_1")
            );
            let bytes = axum::body::to_bytes(resp.into_body(), 4096).await.unwrap();
            let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(payload["code"], "validation_error");
            assert_eq!(payload["error"], "Validation error");
            assert_eq!(payload["requestId"], "req_nul_1");
        }

        // Double-encoded %2500 decodes to literal "%00" (no NUL) and passes through.
        let ok_resp = app
            .oneshot(
                Request::builder()
                    .uri("/room/ok%2500id/channel?keyword=%2500")
                    .header("x-conflua-session-id", "sess-ok-1")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn json_body_rejects_non_json_or_missing_content_type_and_accepts_json_media_types() {
        #[derive(serde::Deserialize)]
        struct Payload {
            name: String,
        }

        let app = Router::new()
            .route(
                "/submit",
                post(
                    |JsonBody(body): JsonBody<Payload>| async move { (StatusCode::OK, body.name) },
                ),
            )
            .layer(middleware::from_fn(request_id_middleware));

        for bad_ct in [
            None,
            Some(""),
            Some("text/plain"),
            Some("text/plain; charset=utf-8"),
            Some("application/x-www-form-urlencoded"),
            Some("application/+json"),
        ] {
            let mut builder = Request::builder()
                .method(Method::POST)
                .uri("/submit")
                .header("x-request-id", "req_ct_bad");
            if let Some(ct) = bad_ct {
                builder = builder.header(header::CONTENT_TYPE, ct);
            }
            let resp = app
                .clone()
                .oneshot(builder.body(Body::from(r#"{"name":"ok"}"#)).unwrap())
                .await
                .unwrap();
            assert_eq!(
                resp.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "content-type={bad_ct:?}"
            );
            let bytes = axum::body::to_bytes(resp.into_body(), 4096).await.unwrap();
            let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(payload["code"], "validation_error");
            assert_eq!(payload["error"], "Validation error");
            assert_eq!(payload["requestId"], "req_ct_bad");
        }

        for good_ct in [
            "application/json",
            "APPLICATION/JSON; charset=utf-8",
            "application/problem+json",
            "application/vnd.conflua+json; charset=utf-8",
        ] {
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/submit")
                        .header(header::CONTENT_TYPE, good_ct)
                        .body(Body::from(r#"{"name":"alice"}"#))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "content-type={good_ct}");
            let bytes = axum::body::to_bytes(resp.into_body(), 4096).await.unwrap();
            assert_eq!(bytes.as_ref(), b"alice");
        }
    }

    #[tokio::test]
    async fn validate_caller_session_tracks_unmanaged_external_sessions_and_skips_managed() {
        use std::sync::Arc;

        use axum::http::HeaderMap;
        use chrono::Utc;
        use conflua_domain::models::{
            Channel, ChannelStatus, HostingMode, Member, MemberKind, Presence, Room, Session,
            WorkspaceKind,
        };
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use serde_json::{json, Value};

        use crate::ports::{BoxFuture, RuntimeAdapterPort};
        use crate::state::AppConfig;

        struct ManagedOnlyStub {
            managed_id: String,
        }

        impl RuntimeAdapterPort for ManagedOnlyStub {
            fn active_managed_session_ids<'a>(
                &'a self,
            ) -> BoxFuture<'a, Result<Vec<String>, DomainError>> {
                let id = self.managed_id.clone();
                Box::pin(async move { Ok(vec![id]) })
            }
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
                Box::pin(async { Ok(json!({ "skills": [] })) })
            }
            fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
                Box::pin(async { Ok(()) })
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("caller-ext.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "Room".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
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
                id: "c1".into(),
                room_id: "r1".into(),
                name: "general".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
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

        let ext_sid = "0194f1c1-1111-7000-8000-000000000011";
        let mgr_sid = "0194f1c1-1111-7000-8000-000000000022";
        for (sid, mid, mode) in [
            (ext_sid, "m-ext", HostingMode::External),
            (mgr_sid, "m-mgr", HostingMode::Managed),
        ] {
            storage
                .upsert_session(
                    "r1",
                    &Session {
                        id: sid.into(),
                        name: mid.into(),
                        provider: "antigravity".into(),
                        runtime: "antigravity".into(),
                        model: None,
                        reasoning_effort: None,
                        presence: Presence::Available,
                        observed_at: Some(now),
                        can_rename: false,
                    },
                )
                .await
                .unwrap();
            storage
                .insert_member(
                    "r1",
                    "c1",
                    &Member {
                        id: mid.into(),
                        kind: MemberKind::Agent,
                        session_id: Some(sid.into()),
                        group_id: None,
                        name: mid.into(),
                        initials: "AG".into(),
                        presence: Presence::Available,
                        activity: String::new(),
                        activity_source: "antigravity".into(),
                        observed_at: Some(now),
                        deleted_at: None,
                        hosting_mode: mode,
                        last_external_seen_at: None,
                    },
                )
                .await
                .unwrap();
        }

        let state = AppState::new(
            AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap()
        .with_runtime_adapter(Arc::new(ManagedOnlyStub {
            managed_id: mgr_sid.to_string(),
        }));

        // Unmanaged external session is recorded in ExternalSessionTracker and persisted.
        let mut ext_headers = HeaderMap::new();
        ext_headers.insert("x-conflua-session-id", HeaderValue::from_static(ext_sid));
        let resolved_ext = validate_caller_session(&state, &ext_headers, "r1", "c1")
            .await
            .unwrap();
        assert_eq!(resolved_ext.as_deref(), Some("m-ext"));
        assert!(state.external_sessions.is_recently_active(ext_sid));
        let ext_member = storage
            .find_member("r1", "c1", "m-ext")
            .await
            .unwrap()
            .unwrap();
        assert!(ext_member.last_external_seen_at.is_some());

        // Managed active session is NOT recorded as external.
        let mut mgr_headers = HeaderMap::new();
        mgr_headers.insert("x-conflua-session-id", HeaderValue::from_static(mgr_sid));
        let resolved_mgr = validate_caller_session(&state, &mgr_headers, "r1", "c1")
            .await
            .unwrap();
        assert_eq!(resolved_mgr.as_deref(), Some("m-mgr"));
        assert!(!state.external_sessions.is_recently_active(mgr_sid));
        let mgr_member = storage
            .find_member("r1", "c1", "m-mgr")
            .await
            .unwrap()
            .unwrap();
        assert!(mgr_member.last_external_seen_at.is_none());
    }

    #[tokio::test]
    async fn project_messages_images_short_circuits_and_batches_local_rewrites() {
        use crate::state::AppConfig;
        use chrono::Utc;
        use conflua_domain::models::Message;
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use tempfile::tempdir;

        let dir = tempdir().unwrap();
        let db = dir.path().join("img-proj.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();

        // Save one valid 1x1 PNG in a valid TSID channel
        let room_id = conflua_domain::tsid::new_tsid();
        let ch_id = conflua_domain::tsid::new_tsid();
        let png_bytes: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let stored = state
            .images
            .for_channel(&ch_id)
            .unwrap()
            .save(&room_id, png_bytes)
            .unwrap();
        let expected_posix = stored.path.replace('\\', "/");

        let make_msg = |id: &str, seq: i64, content: String| Message {
            id: id.into(),
            publication_id: None,
            seq,
            sender_id: "m1".into(),
            sender_name: "User".into(),
            sender_channel_id: None,
            sender_channel_name: None,
            content,
            capabilities: Vec::new(),
            mentioned_member_ids: Vec::new(),
            mentioned_group_ids: Vec::new(),
            group_mentions: Vec::new(),
            recipient_ids: Vec::new(),
            reply_to_message_id: None,
            created_at: Utc::now(),
            deliveries: Vec::new(),
            message_kind: conflua_domain::models::MessageKind::Chat,
            direct_meta: None,
        };

        let mut msgs = vec![
            make_msg("m1", 1, "plain text without images".into()),
            make_msg(
                "m2",
                2,
                format!(
                    "look ![a](/api/channel/{ch_id}/image/{}) and ![missing](/api/channel/{ch_id}/image/nope)",
                    stored.id
                ),
            ),
            make_msg(
                "m3",
                3,
                format!("duplicate ![b](/api/channel/{ch_id}/image/{})", stored.id),
            ),
        ];

        // Mode::Url leaves everything untouched
        let original: Vec<String> = msgs.iter().map(|m| m.content.clone()).collect();
        project_messages_images(&state, &room_id, &ch_id, &mut msgs, ImagePathMode::Url).await;
        assert_eq!(
            msgs.iter().map(|m| m.content.clone()).collect::<Vec<_>>(),
            original
        );

        // Mode::Local rewrites existing managed images across the batch and preserves missing/plain
        project_messages_images(&state, &room_id, &ch_id, &mut msgs, ImagePathMode::Local).await;
        assert_eq!(msgs[0].content, "plain text without images");
        assert!(msgs[1].content.contains(&expected_posix));
        assert!(msgs[1]
            .content
            .contains(&format!("/api/channel/{ch_id}/image/nope")));
        assert!(msgs[2].content.contains(&expected_posix));

        // Batch with zero managed images short-circuits cleanly even on non-existent channel
        let mut plain_only = vec![make_msg("m4", 4, "hello world".into())];
        project_messages_images(
            &state,
            &room_id,
            "nonexistent-ch",
            &mut plain_only,
            ImagePathMode::Local,
        )
        .await;
        assert_eq!(plain_only[0].content, "hello world");
    }
}
