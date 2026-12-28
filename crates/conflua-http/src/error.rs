use axum::body::Bytes;
use axum::extract::{FromRequest, Request};
use axum::http::{HeaderValue, StatusCode};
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

    let mut response = next.run(request).await;
    if let Ok(val) = HeaderValue::from_str(&rid.0) {
        response.headers_mut().insert("x-request-id", val);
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
