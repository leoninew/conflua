//! Standard Gate HTTP error and JSON response helpers aligned with `conflua-protocol`.

use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use conflua_protocol::{ErrorBody, ErrorCode, CONTENT_TYPE_JSON, REQUEST_ID_HEADER};
use serde::Serialize;

/// Generate a fresh `req-<24hex>` request identifier matching Go `v1.NewRequestID`.
pub fn new_request_id() -> String {
    let mut raw = [0u8; 12];
    if getrandom::getrandom(&mut raw).is_err() {
        return "req-fallback".to_string();
    }
    format!("req-{}", hex::encode(raw))
}

/// Reuse incoming non-empty `X-Request-Id` header or allocate a fresh one.
pub fn request_id_for(headers: &HeaderMap) -> String {
    if let Some(existing) = headers
        .get(REQUEST_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return existing.to_string();
    }
    new_request_id()
}

/// Build a standard Gate JSON error response with `Content-Type`, `X-Request-Id`, `Cache-Control: no-store`,
/// and any extra headers (such as `Retry-After: 30`).
pub fn write_error(
    req_headers: &HeaderMap,
    code: ErrorCode,
    extra_headers: &[(&str, &str)],
) -> Response {
    let request_id = request_id_for(req_headers);
    let spec = code.spec();
    let status = StatusCode::from_u16(spec.http_status).unwrap_or(StatusCode::GATEWAY_TIMEOUT);
    let body = ErrorBody::for_code(code, request_id.clone());
    let mut raw = serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec());
    raw.push(b'\n');

    let mut resp = (status, raw).into_response();
    let hdrs = resp.headers_mut();
    hdrs.insert(CONTENT_TYPE, HeaderValue::from_static(CONTENT_TYPE_JSON));
    if let Ok(val) = HeaderValue::from_str(&request_id) {
        hdrs.insert(HeaderName::from_static("x-request-id"), val);
    }
    hdrs.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    for &(name, value) in extra_headers {
        if !name.is_empty() {
            if let (Ok(hn), Ok(hv)) = (
                HeaderName::from_bytes(name.as_bytes()),
                HeaderValue::from_str(value),
            ) {
                hdrs.insert(hn, hv);
            }
        }
    }
    resp
}

/// Serialize `payload` as `application/json; charset=utf-8` with `status`.
pub fn write_json<T: Serialize>(status: StatusCode, payload: &T) -> Response {
    let mut raw = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    raw.push(b'\n');
    let mut resp = (status, raw).into_response();
    resp.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(CONTENT_TYPE_JSON));
    resp
}
