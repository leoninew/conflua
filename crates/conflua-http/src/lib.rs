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
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use tower::ServiceExt;
use tower_http::services::{ServeDir, ServeFile};

const ASSET_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";
const REVALIDATE_CACHE_CONTROL: &str = "no-cache";
const DEFAULT_CACHE_CONTROL: &str = "public, max-age=3600";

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
    let if_modified_since = request.headers().get(header::IF_MODIFIED_SINCE).cloned();
    let trimmed_rel = rel_path.trim_start_matches('/').to_string();
    let serve_uri = if trimmed_rel.is_empty() {
        "/index.html".to_string()
    } else {
        format!("/{trimmed_rel}")
    };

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
        let index_path = static_dir.join("index.html");
        let mut builder = axum::http::Request::builder()
            .method(method)
            .uri("/index.html");
        if let Some(val) = if_none_match {
            builder = builder.header(header::IF_NONE_MATCH, val);
        }
        if let Some(val) = if_modified_since {
            builder = builder.header(header::IF_MODIFIED_SINCE, val);
        }
        if let Ok(fallback_req) = builder.body(Body::empty()) {
            response = match ServeFile::new(index_path).oneshot(fallback_req).await {
                Ok(resp) => resp.into_response(),
                Err(infallible) => match infallible {},
            };
            if response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED {
                response.headers_mut().insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static(REVALIDATE_CACHE_CONTROL),
                );
            }
        }
        return response;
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
}
