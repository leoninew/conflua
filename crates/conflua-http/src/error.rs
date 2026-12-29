use std::time::Instant;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message as WsMessage, WebSocketUpgrade};
use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use conflua_domain::domain_error::DomainError;
use conflua_workspace::WorkspaceFilesError;
use serde::de::DeserializeOwned;
use serde_json::json;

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

    pub fn from_workspace(err: WorkspaceFilesError, request_id: impl Into<String>) -> Self {
        let domain = match err.status_code {
            403 => DomainError::forbidden(err.code, err.message),
            404 => DomainError::not_found(err.code, err.message),
            409 => DomainError::conflict(err.code, err.message),
            415 => DomainError::new(
                conflua_domain::domain_error::DomainErrorKind::InvalidInput,
                err.code,
                err.message,
            ),
            422 => DomainError::invalid_input(err.code, err.message),
            503 => DomainError::unavailable(err.code, err.message),
            _ => DomainError::invalid_input(err.code, err.message),
        };
        Self {
            domain,
            request_id: request_id.into(),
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
        let status = StatusCode::from_u16(self.domain.http_status())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let body = self.domain.to_http_body(&self.request_id);
        let mut resp = (status, Json(body)).into_response();
        if let Ok(val) = HeaderValue::from_str(&self.request_id) {
            resp.headers_mut().insert("x-request-id", val);
        }
        resp
    }
}

/// Convert `WorkspaceFilesError` directly preserving exact status code (including 415).
pub fn workspace_error_response(err: WorkspaceFilesError, request_id: &str) -> Response {
    let status = StatusCode::from_u16(err.status_code).unwrap_or(StatusCode::BAD_REQUEST);
    let body = json!({
        "code": err.code,
        "error": err.message,
        "requestId": request_id,
    });
    let mut resp = (status, Json(body)).into_response();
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
            classify_http_log_level(&Method::POST, "/local/desktop/shutdown", 503),
            HttpLogLevel::Error
        );
        assert_eq!(
            classify_http_log_level(&Method::POST, "/api/channel/c1/member/add", 409),
            HttpLogLevel::Warn
        );
        assert_eq!(
            classify_http_log_level(&Method::GET, "/local/desktop/update/state", 403),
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
}
