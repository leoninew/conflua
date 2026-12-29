use std::time::Instant;

use axum::body::Bytes;
use axum::extract::{FromRequest, Request};
use axum::http::{HeaderValue, Method, StatusCode};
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

/// Strict JSON body extractor mapping ANY parse/validation failure to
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
}
