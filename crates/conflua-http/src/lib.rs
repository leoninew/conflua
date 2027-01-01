pub mod compression;
pub mod desktop_routes;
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
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use tempfile::tempdir;

    #[tokio::test]
    async fn static_files_fallback_and_cache_control_match_python_contract() {
        let dir = tempdir().unwrap();
        let static_dir = dir.path().join("static");
        std::fs::create_dir_all(static_dir.join("assets")).unwrap();
        std::fs::write(static_dir.join("index.html"), "<html>spa</html>").unwrap();
        std::fs::write(
            static_dir.join("sw.js"),
            "self.addEventListener('fetch',()=>{})",
        )
        .unwrap();
        std::fs::write(static_dir.join("manifest.webmanifest"), "{}").unwrap();
        std::fs::write(static_dir.join("about.html"), "<html>about</html>").unwrap();
        std::fs::write(static_dir.join("assets/app.123.js"), "console.log(1)").unwrap();
        std::fs::write(static_dir.join("favicon.ico"), "ico").unwrap();

        let db = dir.path().join("static.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            AppConfig::new(dir.path().to_path_buf(), static_dir),
            storage,
        )
        .unwrap();
        let app = build_app(state);

        // Root redirects to /static/
        let resp = app
            .clone()
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(resp.headers().get(header::LOCATION).unwrap(), "/static/");

        // Revalidate files -> no-cache
        for path in [
            "/sw.js",
            "/static/",
            "/static/index.html",
            "/static/sw.js",
            "/static/manifest.webmanifest",
            "/static/about.html",
            "/static/room/123",
            "/static/room/v1.0/channel",
        ] {
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "expected 200 for {path}");
            assert_eq!(
                resp.headers()
                    .get(header::CACHE_CONTROL)
                    .and_then(|v| v.to_str().ok()),
                Some("no-cache"),
                "expected no-cache for {path}"
            );
        }

        // Root /sw.js serves JavaScript on GET and HEAD with no-cache
        let sw_get = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/sw.js")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sw_get.status(), StatusCode::OK);
        assert_eq!(
            sw_get
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-cache")
        );
        let sw_ct = sw_get
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        assert!(
            sw_ct.contains("javascript"),
            "expected JavaScript content-type for /sw.js, got {sw_ct:?}"
        );
        let sw_body = axum::body::to_bytes(sw_get.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(sw_body.as_ref(), b"self.addEventListener('fetch',()=>{})");

        let sw_head = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(axum::http::Method::HEAD)
                    .uri("/sw.js")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sw_head.status(), StatusCode::OK);
        assert_eq!(
            sw_head
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-cache")
        );
        let sw_head_body = axum::body::to_bytes(sw_head.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(sw_head_body.is_empty());

        // Assets -> immutable 1 year
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/static/assets/app.123.js")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("public, max-age=31536000, immutable")
        );

        // Other static file -> 1 hour
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/static/favicon.ico")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("public, max-age=3600")
        );

        // Missing files WITH extension -> 404 (no SPA fallback)
        for missing in ["/static/assets/missing.js", "/static/missing.css"] {
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(missing).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(
                resp.status(),
                StatusCode::NOT_FOUND,
                "expected 404 for {missing}"
            );
        }
    }

    #[tokio::test]
    async fn root_service_worker_returns_404_when_missing() {
        let dir = tempdir().unwrap();
        let static_dir = dir.path().join("static");
        std::fs::create_dir_all(&static_dir).unwrap();
        std::fs::write(static_dir.join("index.html"), "<html>spa</html>").unwrap();

        let db = dir.path().join("missing-sw.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            AppConfig::new(dir.path().to_path_buf(), static_dir),
            storage,
        )
        .unwrap();
        let app = build_app(state);

        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/sw.js")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn legacy_local_desktop_routes_are_not_mounted() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("no-desktop-http.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();
        let app = build_app(state);

        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/local/desktop/shell")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn api_rejects_nul_bytes_and_non_json_content_type_with_422() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("nul-ct.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();
        let app = build_app(state);

        // NUL in path and query keys/values all fail with 422 before hitting DB.
        for req in [
            Request::builder()
                .uri("/api/room/bad%00id/channel")
                .header("x-request-id", "req_api_nul")
                .body(Body::empty())
                .unwrap(),
            Request::builder()
                .uri("/api/app?probe=bad%00val")
                .header("x-request-id", "req_api_nul")
                .body(Body::empty())
                .unwrap(),
            Request::builder()
                .uri("/api/app?bad%00key=1")
                .header("x-request-id", "req_api_nul")
                .body(Body::empty())
                .unwrap(),
        ] {
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(
                resp.headers()
                    .get("x-request-id")
                    .and_then(|v| v.to_str().ok()),
                Some("req_api_nul")
            );
            let bytes = axum::body::to_bytes(resp.into_body(), 4096).await.unwrap();
            let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(payload["code"], "validation_error");
            assert_eq!(payload["error"], "Validation error");
            assert_eq!(payload["requestId"], "req_api_nul");
        }

        // text/plain Content-Type on JSON route fails with 422 validation_error.
        let resp = app
            .oneshot(
                Request::builder()
                    .method(axum::http::Method::POST)
                    .uri("/api/room")
                    .header(header::CONTENT_TYPE, "text/plain")
                    .header("x-request-id", "req_api_ct")
                    .body(Body::from(
                        json!({"name": "r", "workspacePath": dir.path().to_string_lossy()})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = axum::body::to_bytes(resp.into_body(), 4096).await.unwrap();
        let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["code"], "validation_error");
        assert_eq!(payload["error"], "Validation error");
        assert_eq!(payload["requestId"], "req_api_ct");
    }

    #[tokio::test]
    async fn spa_index_injects_access_mode_meta_and_supports_etag_304() {
        let dir = tempdir().unwrap();
        let static_dir = dir.path().join("static");
        std::fs::create_dir_all(&static_dir).unwrap();
        std::fs::write(
            static_dir.join("index.html"),
            "<!doctype html><html><head><title>Conflua</title></head><body>ok</body></html>",
        )
        .unwrap();

        let db = dir.path().join("access-mode.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            AppConfig::new(dir.path().to_path_buf(), static_dir),
            storage,
        )
        .unwrap();
        let app = build_app(state);

        // 1. Direct local request -> content="local", ETag matches 304, HEAD returns empty body with matching Content-Length.
        let local_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/static/")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(local_resp.status(), StatusCode::OK);
        let local_etag = local_resp
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let local_body = axum::body::to_bytes(local_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let local_html = std::str::from_utf8(&local_body).unwrap();
        assert!(
            local_html.contains(r#"<meta name="conflua-access-mode" content="local" /></head>"#)
        );

        let head_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::HEAD)
                    .uri("/static/room/r-1")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(head_resp.status(), StatusCode::OK);
        assert_eq!(
            head_resp
                .headers()
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()),
            Some(local_body.len().to_string().as_str())
        );
        let head_bytes = axum::body::to_bytes(head_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(head_bytes.is_empty());

        let not_mod = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/static/index.html")
                    .header(header::IF_NONE_MATCH, &local_etag)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(not_mod.status(), StatusCode::NOT_MODIFIED);

        // 2. LAN proxied request with RemoteRequestContext -> content="lan" and distinct ETag.
        let mut lan_req = Request::builder()
            .uri("/static/room/r-1")
            .body(Body::empty())
            .unwrap();
        lan_req
            .extensions_mut()
            .insert(conflua_remote::RemoteRequestContext {
                access_mode: conflua_remote::AccessMode::Lan,
            });
        let lan_resp = app.oneshot(lan_req).await.unwrap();
        assert_eq!(lan_resp.status(), StatusCode::OK);
        let lan_etag = lan_resp
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert_ne!(lan_etag, local_etag);
        let lan_body = axum::body::to_bytes(lan_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let lan_html = std::str::from_utf8(&lan_body).unwrap();
        assert!(lan_html.contains(r#"<meta name="conflua-access-mode" content="lan" /></head>"#));
    }
}
