use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use conflua_http::{build_app, AppConfig, AppState};
use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
use serde_json::json;
use tempfile::tempdir;
use tower::ServiceExt;

async fn setup_app(static_dir: std::path::PathBuf) -> (tempfile::TempDir, axum::Router) {
    let dir = tempdir().unwrap();
    let db = dir.path().join("http-boundaries.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let state = AppState::new(
        AppConfig::new(dir.path().to_path_buf(), static_dir),
        storage,
    )
    .unwrap();
    (dir, build_app(state))
}

#[tokio::test]
async fn healthz_app_info_diagnostics_and_api_error_envelopes() {
    let static_tmp = tempdir().unwrap();
    let (_dir, app) = setup_app(static_tmp.path().join("static")).await;

    // GET /healthz
    let health = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/healthz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);
    let health_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(health.into_body(), 4096)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(health_json["status"], "ok");
    assert_eq!(health_json["version"], conflua_domain::VERSION);

    // GET /api/app echoes X-Request-Id and returns app metadata
    let app_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/app")
                .header("x-request-id", "req_app_probe")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(app_resp.status(), StatusCode::OK);
    assert_eq!(
        app_resp
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok()),
        Some("req_app_probe")
    );
    let app_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(app_resp.into_body(), 16384)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(app_json["version"], conflua_domain::VERSION);

    // GET /api/diagnostics/exception -> 500 internal_error with X-Request-Id
    let diag = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/diagnostics/exception")
                .header("x-request-id", "req_diag_500")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(diag.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        diag.headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok()),
        Some("req_diag_500")
    );
    let diag_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(diag.into_body(), 4096).await.unwrap())
            .unwrap();
    assert_eq!(diag_json["code"], "internal_error");
    assert_eq!(diag_json["requestId"], "req_diag_500");

    // Unknown /api/... route -> 404 not_found JSON envelope
    let missing = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/does-not-exist")
                .header("x-request-id", "req_404")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let missing_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(missing.into_body(), 4096)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(missing_json["code"], "not_found");
    assert_eq!(missing_json["requestId"], "req_404");

    // Unsupported method on existing /api/... route -> 405 method_not_allowed JSON envelope
    let bad_method = app
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/app")
                .header("x-request-id", "req_405")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_method.status(), StatusCode::METHOD_NOT_ALLOWED);
    let bad_method_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(bad_method.into_body(), 4096)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(bad_method_json["code"], "method_not_allowed");
    assert_eq!(bad_method_json["requestId"], "req_405");
}

#[tokio::test]
async fn static_files_fallback_and_cache_control_contract() {
    let static_tmp = tempdir().unwrap();
    let static_dir = static_tmp.path().join("static");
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

    let (_dir, app) = setup_app(static_dir).await;

    // Root redirects to /static/
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(resp.headers().get(header::LOCATION).unwrap(), "/static/");

    // Revalidate files and SPA routes -> no-cache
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
                .method(Method::HEAD)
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
    let static_tmp = tempdir().unwrap();
    let static_dir = static_tmp.path().join("static");
    std::fs::create_dir_all(&static_dir).unwrap();
    std::fs::write(static_dir.join("index.html"), "<html>spa</html>").unwrap();

    let (_dir, app) = setup_app(static_dir).await;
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
async fn api_rejects_nul_bytes_and_non_json_content_type_with_422() {
    let static_tmp = tempdir().unwrap();
    let (dir, app) = setup_app(static_tmp.path().join("static")).await;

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

    let resp = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/room")
                .header(header::CONTENT_TYPE, "text/plain")
                .header("x-request-id", "req_api_ct")
                .body(Body::from(
                    json!({"name": "r", "workspacePath": dir.path().to_string_lossy()}).to_string(),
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
    let static_tmp = tempdir().unwrap();
    let static_dir = static_tmp.path().join("static");
    std::fs::create_dir_all(&static_dir).unwrap();
    std::fs::write(
        static_dir.join("index.html"),
        "<!doctype html><html><head><title>Conflua</title></head><body>ok</body></html>",
    )
    .unwrap();

    let (_dir, app) = setup_app(static_dir).await;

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
    assert!(local_html.contains(r#"<meta name="conflua-access-mode" content="local" /></head>"#));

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
