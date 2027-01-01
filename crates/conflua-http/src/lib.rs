pub mod compression;
pub mod desktop_routes;
pub mod direct_stream;
pub mod error;
pub mod ports;
pub mod remote_routes;
pub mod routes;
pub mod runtime_adapter;
pub mod state;

use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use axum::extract::Request;
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use tower_http::services::ServeDir;

const ASSET_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";
const REVALIDATE_CACHE_CONTROL: &str = "no-cache";
const DEFAULT_CACHE_CONTROL: &str = "public, max-age=3600";
const ACCESS_MODE_META_NAME: &str = "conflua-access-mode";

fn access_mode_for_request(request: &Request) -> &'static str {
    match request
        .extensions()
        .get::<conflua_remote::RemoteRequestContext>()
    {
        None => "local",
        Some(ctx) => ctx.access_mode.as_str(),
    }
}

fn inject_access_mode_meta(html: &[u8], mode: &str) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(html) else {
        return html.to_vec();
    };
    if text.contains(r#"name="conflua-access-mode""#) || text.contains("name='conflua-access-mode'")
    {
        return html.to_vec();
    }
    let tag = format!(r#"<meta name="{ACCESS_MODE_META_NAME}" content="{mode}" />"#);
    let lower = text.to_ascii_lowercase();
    if let Some(pos) = lower.find("</head>") {
        let mut out = String::with_capacity(text.len() + tag.len());
        out.push_str(&text[..pos]);
        out.push_str(&tag);
        out.push_str(&text[pos..]);
        return out.into_bytes();
    }
    if let Some(pos) = lower.find("<head>") {
        let insert_at = pos + "<head>".len();
        let mut out = String::with_capacity(text.len() + tag.len());
        out.push_str(&text[..insert_at]);
        out.push_str(&tag);
        out.push_str(&text[insert_at..]);
        return out.into_bytes();
    }
    html.to_vec()
}

fn etag_matches_if_none_match(inm: &str, etag: &str) -> bool {
    let trimmed = inm.trim();
    if trimmed == "*" {
        return true;
    }
    trimmed.split(',').any(|candidate| {
        let item = candidate.trim();
        item == etag || item.strip_prefix("W/") == Some(etag)
    })
}

async fn serve_spa_index_html(
    static_dir: &Path,
    method: &Method,
    if_none_match: Option<&HeaderValue>,
    access_mode: &str,
) -> Response {
    let index_path = static_dir.join("index.html");
    let Ok(raw) = tokio::fs::read(&index_path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let body_bytes = inject_access_mode_meta(&raw, access_mode);
    let hash = hex::encode(Sha256::digest(&body_bytes));
    let etag = format!("\"{}\"", &hash[..16]);

    if let Some(inm) = if_none_match.and_then(|v| v.to_str().ok()) {
        if etag_matches_if_none_match(inm, &etag) {
            let mut resp = StatusCode::NOT_MODIFIED.into_response();
            if let Ok(v) = HeaderValue::from_str(&etag) {
                resp.headers_mut().insert(header::ETAG, v);
            }
            resp.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static(REVALIDATE_CACHE_CONTROL),
            );
            return resp;
        }
    }

    let content_len = body_bytes.len();
    let body = if *method == Method::HEAD {
        Body::empty()
    } else {
        Body::from(body_bytes)
    };
    let mut resp = Response::new(body);
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(REVALIDATE_CACHE_CONTROL),
    );
    if let Ok(v) = HeaderValue::from_str(&etag) {
        resp.headers_mut().insert(header::ETAG, v);
    }
    if let Ok(v) = HeaderValue::from_str(&content_len.to_string()) {
        resp.headers_mut().insert(header::CONTENT_LENGTH, v);
    }
    resp
}

fn static_path_has_extension(rel_path: &str) -> bool {
    let trimmed = rel_path.trim_matches('/');
    if trimmed.is_empty() {
        return false;
    }
    Path::new(trimmed)
        .extension()
        .is_some_and(|ext| !ext.is_empty())
}

async fn cache_control_for_static_path(static_dir: &Path, rel_path: &str) -> &'static str {
    let trimmed = rel_path.trim_matches('/');
    if trimmed.is_empty() {
        return REVALIDATE_CACHE_CONTROL;
    }
    let mut parts: Vec<String> = Vec::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(seg) => parts.push(seg.to_string_lossy().into_owned()),
            Component::CurDir => continue,
            _ => return REVALIDATE_CACHE_CONTROL,
        }
    }
    if parts.is_empty() {
        return REVALIDATE_CACHE_CONTROL;
    }
    let candidate = parts
        .iter()
        .fold(static_dir.to_path_buf(), |p, s| p.join(s));
    if tokio::fs::metadata(&candidate)
        .await
        .is_ok_and(|meta| meta.is_dir())
    {
        return REVALIDATE_CACHE_CONTROL;
    }
    if parts.len() >= 2 && parts[0] == "assets" {
        return ASSET_CACHE_CONTROL;
    }
    let posix = parts.join("/");
    if matches!(
        posix.as_str(),
        "index.html" | "sw.js" | "manifest.webmanifest"
    ) {
        return REVALIDATE_CACHE_CONTROL;
    }
    if Path::new(&posix)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html"))
    {
        return REVALIDATE_CACHE_CONTROL;
    }
    DEFAULT_CACHE_CONTROL
}

async fn serve_spa_static(static_dir: PathBuf, rel_path: String, request: Request) -> Response {
    let method = request.method().clone();
    let if_none_match = request.headers().get(header::IF_NONE_MATCH).cloned();
    let access_mode = access_mode_for_request(&request);
    let trimmed_rel = rel_path.trim_start_matches('/').to_string();
    if trimmed_rel.is_empty() || trimmed_rel.eq_ignore_ascii_case("index.html") {
        return serve_spa_index_html(&static_dir, &method, if_none_match.as_ref(), access_mode)
            .await;
    }

    let serve_uri = format!("/{trimmed_rel}");
    let (mut parts, body) = request.into_parts();
    if let Ok(parsed_uri) = serve_uri.parse::<axum::http::Uri>() {
        parts.uri = parsed_uri;
    }
    let forwarded = Request::from_parts(parts, body);

    let mut response = match ServeDir::new(&static_dir).oneshot(forwarded).await {
        Ok(resp) => resp.into_response(),
        Err(infallible) => match infallible {},
    };

    if response.status() == StatusCode::NOT_FOUND && !static_path_has_extension(&trimmed_rel) {
        return serve_spa_index_html(&static_dir, &method, if_none_match.as_ref(), access_mode)
            .await;
    }

    if response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED {
        let cc = cache_control_for_static_path(&static_dir, &trimmed_rel).await;
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static(cc));
    }

    response
}

pub use error::{
    catch_panic_middleware, http_error_json, reject_nul_in_connection_parameters,
    request_id_middleware, AppError, ImagePathMode, OptionalJsonBody, QueryParams, RequestId,
};
pub use ports::{
    NoopRemoteAccessPort, NoopRuntimeAdapterPort, RemoteAccessPort, RuntimeAdapterPort,
};
pub use remote_routes::{
    prepare_remote_access, reject_remote_local_access, LiveRemoteAccessPort, RemoteAccessHandle,
};
pub use runtime_adapter::{start_live_runtimes, LiveRuntimeAdapter, RuntimeBackgroundHandle};
pub use state::{AppConfig, AppState};

async fn healthz(
    axum::extract::State(state): axum::extract::State<AppState>,
) -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "version": state.config.version,
    }))
}

async fn diagnostics_exception(
    ext: Option<axum::extract::Extension<RequestId>>,
) -> error::AppResult {
    let rid = error::get_req_id(ext.as_ref());
    Err(AppError::new(
        conflua_domain::domain_error::DomainError::internal(
            "internal_error",
            "Simulated diagnostic internal error",
        ),
        rid,
    ))
}

async fn api_not_found(ext: Option<axum::extract::Extension<RequestId>>) -> Response {
    let rid = error::get_req_id(ext.as_ref());
    http_error_json(StatusCode::NOT_FOUND, "not_found", &rid)
}

async fn api_method_not_allowed(ext: Option<axum::extract::Extension<RequestId>>) -> Response {
    let rid = error::get_req_id(ext.as_ref());
    http_error_json(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", &rid)
}

/// Build the full core Conflua Axum application (REST API + `/local/remote-*` + static `web/dist`).
pub fn build_app(state: AppState) -> Router {
    let api = Router::new()
        .route("/app", get(routes::get_app_info))
        .route("/diagnostics/exception", get(diagnostics_exception))
        .merge(routes::rooms::router())
        .merge(routes::direct::router())
        .merge(routes::members::router())
        .merge(routes::messages::router())
        .merge(routes::tasks::router())
        .merge(routes::misc::router())
        .merge(routes::runtimes::router())
        .fallback(api_not_found)
        .method_not_allowed_fallback(api_method_not_allowed)
        .layer(middleware::from_fn(reject_nul_in_connection_parameters))
        .with_state(state.clone());

    let mut app = Router::new()
        .route("/healthz", get(healthz).with_state(state.clone()))
        .nest("/api", api);

    if let Some(remote_mgr) = &state.remote_manager {
        app = app
            .nest(
                "/local/remote-access",
                remote_routes::local_remote_access_router(remote_mgr.clone()),
            )
            .nest(
                "/local/remote-peers",
                remote_routes::local_remote_peers_router(remote_mgr.clone(), state.clone()),
            )
            .nest(
                "/local/remote-proxy",
                remote_routes::local_remote_proxy_router(remote_mgr.clone()),
            );
    }

    let static_dir = state.config.static_dir.clone();
    let static_root_sw = static_dir.clone();
    let static_root_slash = static_dir.clone();
    let static_root_wild = static_dir;
    app = app
        .route(
            "/",
            get(|| async { axum::response::Redirect::temporary("/static/") }),
        )
        .route(
            "/sw.js",
            get(move |req: Request| {
                serve_spa_static(static_root_sw.clone(), "sw.js".to_string(), req)
            }),
        )
        .route(
            "/static",
            get(|| async { axum::response::Redirect::temporary("/static/") }),
        )
        .route(
            "/static/",
            get(move |req: Request| {
                serve_spa_static(static_root_slash.clone(), String::new(), req)
            }),
        )
        .route(
            "/static/{*path}",
            get(
                move |axum::extract::Path(path): axum::extract::Path<String>, req: Request| {
                    serve_spa_static(static_root_wild.clone(), path, req)
                },
            ),
        );

    app.layer(middleware::from_fn(
        compression::gzip_compression_middleware,
    ))
    .layer(middleware::from_fn(catch_panic_middleware))
    .layer(middleware::from_fn(request_id_middleware))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inject_access_mode_meta_inserts_once_and_preserves_non_utf8() {
        let html =
            b"<!doctype html><html><head><title>Conflua</title></head><body>ok</body></html>";
        let injected = inject_access_mode_meta(html, "lan");
        let text = std::str::from_utf8(&injected).unwrap();
        assert!(text.contains(r#"<meta name="conflua-access-mode" content="lan" /></head>"#));
        // Idempotent when tag is already present.
        assert_eq!(inject_access_mode_meta(&injected, "local"), injected);

        // Falls back to inserting after <head> when </head> is absent.
        let head_only = b"<html><head><title>X</title></html>";
        let after_head = inject_access_mode_meta(head_only, "gate");
        assert!(std::str::from_utf8(&after_head)
            .unwrap()
            .contains(r#"<head><meta name="conflua-access-mode" content="gate" />"#));

        // Invalid UTF-8 passes through unchanged.
        let raw = [0xff, 0xfe, 0x00];
        assert_eq!(inject_access_mode_meta(&raw, "local"), raw);
    }

    #[test]
    fn etag_matches_if_none_match_handles_wildcard_weak_and_list() {
        assert!(etag_matches_if_none_match("*", "\"abc\""));
        assert!(etag_matches_if_none_match("\"abc\"", "\"abc\""));
        assert!(etag_matches_if_none_match("W/\"abc\"", "\"abc\""));
        assert!(etag_matches_if_none_match(
            "\"other\", W/\"abc\", \"tail\"",
            "\"abc\""
        ));
        assert!(!etag_matches_if_none_match("\"other\"", "\"abc\""));
    }

    #[test]
    fn static_path_has_extension_distinguishes_routes_from_assets() {
        assert!(!static_path_has_extension(""));
        assert!(!static_path_has_extension("/"));
        assert!(!static_path_has_extension("room/123"));
        assert!(!static_path_has_extension("room/v1.0/channel"));
        assert!(static_path_has_extension("assets/app.123.js"));
        assert!(static_path_has_extension("missing.css"));
    }
}
