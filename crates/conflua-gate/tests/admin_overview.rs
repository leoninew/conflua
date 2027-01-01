//! Integration tests for hidden read-only Gate admin overview, auth, rate-limiting,
//! tunnel client metadata reporting, legacy handshake compatibility, and fail-fast config.

use std::sync::Arc;
use std::time::Duration;

use conflua_gate::config::AdminConfig;
use conflua_gate::{AdminOverviewResponse, DeviceStore, GateConfig, GateServer};
use conflua_protocol::{build_auth_hello, build_auth_hello_with_metadata, decode_frame, FrameType};
use futures_util::{SinkExt, StreamExt};
use reqwest::header::{AUTHORIZATION, COOKIE, ORIGIN};
use reqwest::StatusCode;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::Message as TungMessage;

const TEST_ADMIN_PATH: &str = "/_ops/k8m2x9";
const TEST_ADMIN_TOKEN: &str = "adm_secret_token_0123456789abcdef";

fn base_http_config(static_dir: &str, instances_file: &str) -> GateConfig {
    let mut cfg = GateConfig::default();
    cfg.listen_addr = "127.0.0.1:0".to_string();
    cfg.static_dir = static_dir.to_string();
    cfg.instances_file = instances_file.to_string();
    cfg.allow_insecure_http = true;
    cfg.auto_register = true;
    cfg.heartbeat_interval = Duration::from_secs(30);
    cfg.heartbeat_timeout = Duration::from_secs(5);
    cfg
}

fn write_minimal_static(dir: &std::path::Path) {
    std::fs::create_dir_all(dir).expect("mkdir static");
    std::fs::write(
        dir.join("index.html"),
        "<!doctype html><html><body>SPA SHELL</body></html>",
    )
    .expect("write index.html");
}

fn test_client() -> reqwest::Client {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder().no_proxy().build().unwrap()
}

async fn spawn_gate(
    cfg: GateConfig,
    store: Arc<DeviceStore>,
) -> (String, Arc<GateServer>, oneshot::Sender<()>) {
    let gate = GateServer::new(cfg, store).expect("new gate");
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local_addr");
    let base_url = format!("http://{addr}");
    let (tx, rx) = oneshot::channel::<()>();
    let gate_clone = Arc::clone(&gate);
    tokio::spawn(async move {
        let _ = gate_clone
            .serve_listener(listener, async {
                let _ = rx.await;
            })
            .await;
    });
    (base_url, gate, tx)
}

async fn connect_tunnel(
    base_url: &str,
    hello_frame: Vec<u8>,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let ws_url = format!("{}/tunnel/v1", base_url.replacen("http://", "ws://", 1));
    let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .expect("ws connect");
    ws.send(TungMessage::Binary(hello_frame.into()))
        .await
        .expect("send auth_hello");
    let resp = ws
        .next()
        .await
        .expect("auth response frame")
        .expect("ws ok");
    let TungMessage::Binary(bytes) = resp else {
        panic!("expected binary auth_ok frame");
    };
    let frame = decode_frame(&bytes).expect("decode auth_ok");
    assert_eq!(frame.frame_type, FrameType::AuthOk);
    ws
}

#[test]
fn admin_config_validation_fail_fast_and_redacted_debug() {
    let dir = tempfile::tempdir().expect("tempdir");
    let static_dir = dir.path().to_str().unwrap();
    let inst_file = dir.path().join("inst.json");
    let inst_str = inst_file.to_str().unwrap();

    // 1. Unconfigured -> disabled cleanly.
    let mut cfg = base_http_config(static_dir, inst_str);
    assert!(cfg.validate().is_ok());
    assert!(!cfg.admin_enabled());

    // 2. Partial config -> fail-fast without leaking secret.
    let mut only_path = base_http_config(static_dir, inst_str);
    only_path.admin.path = "/_ops/secret".to_string();
    assert!(only_path
        .validate()
        .unwrap_err()
        .contains("must both be provided"));

    let mut only_token = base_http_config(static_dir, inst_str);
    only_token.admin.token = TEST_ADMIN_TOKEN.to_string();
    let err = only_token.validate().unwrap_err();
    assert!(err.contains("must both be provided"));
    assert!(!err.contains(TEST_ADMIN_TOKEN));

    // 3. Invalid paths & reserved prefix collisions.
    for bad_path in [
        "no-leading-slash",
        "/ab",
        "/_ops/../escape",
        "/_ops//double",
        "/_ops/bad space",
        "/api/admin",
        "/gate/admin",
        "/tunnel/admin",
        "/portal/admin",
        "/docs/admin",
        "/remote/admin",
        "/assets/admin",
        "/static/admin",
    ] {
        let mut bad = base_http_config(static_dir, inst_str);
        bad.admin = AdminConfig {
            path: bad_path.to_string(),
            token: TEST_ADMIN_TOKEN.to_string(),
        };
        assert!(
            bad.validate().is_err(),
            "expected invalid admin.path {bad_path:?} to fail validation"
        );
    }

    // 4. Short token -> fail-fast without leaking token.
    let mut weak = base_http_config(static_dir, inst_str);
    weak.admin = AdminConfig {
        path: TEST_ADMIN_PATH.to_string(),
        token: "too_short_123".to_string(),
    };
    let weak_err = weak.validate().unwrap_err();
    assert!(weak_err.contains("at least 16 characters"));
    assert!(!weak_err.contains("too_short_123"));

    // 5. Valid env config normalizes trailing slash and redacts Debug output.
    let mut ok = base_http_config(static_dir, inst_str);
    ok.apply_env_with(|key| match key {
        "CONFLUA_GATE_ADMIN_PATH" => Some(" /_ops/k8m2x9/ ".to_string()),
        "CONFLUA_GATE_ADMIN_TOKEN" => Some(format!("  {TEST_ADMIN_TOKEN}  ")),
        _ => None,
    })
    .expect("apply_env");
    ok.validate().expect("validate valid admin");
    assert!(ok.admin_enabled());
    assert_eq!(ok.admin.path, TEST_ADMIN_PATH);
    let dbg = format!("{:?}", ok.admin);
    assert!(dbg.contains("<redacted>"));
    assert!(!dbg.contains(TEST_ADMIN_TOKEN));
}

#[tokio::test]
async fn admin_disabled_exposes_no_admin_endpoints() {
    let dir = tempfile::tempdir().expect("tempdir");
    let static_dir = dir.path().join("web");
    write_minimal_static(&static_dir);
    let inst_file = dir.path().join("instances.json");
    let store = Arc::new(DeviceStore::open(&inst_file).await.expect("open store"));
    let cfg = base_http_config(static_dir.to_str().unwrap(), inst_file.to_str().unwrap());

    let (base_url, _gate, stop) = spawn_gate(cfg, store).await;
    let client = test_client();

    // When admin is disabled, guessing /_ops/k8m2x9/api/overview does NOT return admin JSON 401.
    let resp = client
        .get(format!("{base_url}{TEST_ADMIN_PATH}/api/overview"))
        .send()
        .await
        .expect("get");
    assert_ne!(resp.status(), StatusCode::UNAUTHORIZED);
    let body = resp.text().await.expect("body");
    assert!(body.contains("SPA SHELL"));

    let _ = stop.send(());
}

#[tokio::test]
async fn admin_auth_security_headers_rate_limit_and_overview_aggregation() {
    let dir = tempfile::tempdir().expect("tempdir");
    let static_dir = dir.path().join("web");
    write_minimal_static(&static_dir);
    let inst_file = dir.path().join("instances.json");

    // Seed legacy-format instances.json (no new metadata fields) to verify backward compatibility.
    std::fs::write(
        &inst_file,
        r#"{
  "version": 1,
  "instances": {
    "pc-revoked-01": {
      "serverDeviceId": "pc-revoked-01",
      "secretHash": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
      "revoked": true,
      "createdAt": "2026-12-01T00:00:00Z",
      "updatedAt": "2026-12-02T00:00:00Z",
      "revokedAt": "2026-12-02T00:00:00Z"
    }
  }
}
"#,
    )
    .expect("write legacy instances.json");

    let store = Arc::new(
        DeviceStore::open(&inst_file)
            .await
            .expect("open legacy store"),
    );
    let mut cfg = base_http_config(static_dir.to_str().unwrap(), inst_file.to_str().unwrap());
    cfg.admin = AdminConfig {
        path: TEST_ADMIN_PATH.to_string(),
        token: TEST_ADMIN_TOKEN.to_string(),
    };

    let (base_url, _gate, stop) = spawn_gate(cfg, Arc::clone(&store)).await;

    // 1. Connect modern tunnel (with version/platform/arch), legacy tunnel (no metadata),
    //    and an offline tunnel that connects then closes cleanly.
    let modern_secret = "sec_modern_0123456789abcdef";
    let legacy_secret = "sec_legacy_0123456789abcdef";
    let offline_secret = "sec_offline_0123456789abcdef";

    let mut ws_modern = connect_tunnel(
        &base_url,
        build_auth_hello_with_metadata(
            "pc-modern-01",
            modern_secret,
            Some("0.280.1"),
            Some("macos"),
            Some("aarch64"),
        ),
    )
    .await;
    let mut ws_legacy =
        connect_tunnel(&base_url, build_auth_hello("pc-legacy-01", legacy_secret)).await;
    let mut ws_offline = connect_tunnel(
        &base_url,
        build_auth_hello_with_metadata(
            "pc-offline-01",
            offline_secret,
            Some("0.279.0"),
            Some("windows"),
            Some("x86_64"),
        ),
    )
    .await;
    let _ = ws_offline.close(None).await;
    tokio::time::sleep(Duration::from_millis(80)).await;

    // Verify metadata persisted to SQLite WAL and reloads cleanly.
    let reloaded = DeviceStore::open(&inst_file).await.expect("reload store");
    let offline_summary = reloaded
        .list()
        .await
        .expect("list")
        .into_iter()
        .find(|i| i.server_device_id == "pc-offline-01")
        .expect("pc-offline-01 persisted");
    assert_eq!(offline_summary.last_app_version.as_deref(), Some("0.279.0"));
    assert_eq!(offline_summary.last_platform.as_deref(), Some("windows"));
    assert_eq!(offline_summary.last_arch.as_deref(), Some("x86_64"));
    assert!(offline_summary.last_connected_at.is_some());
    assert!(offline_summary.last_disconnected_at.is_some());

    let client = test_client();

    // 2. HTML shell on both <admin_path> and <admin_path>/ has strict security headers & zero leaked data.
    for suffix in ["", "/"] {
        let resp = client
            .get(format!("{base_url}{TEST_ADMIN_PATH}{suffix}"))
            .send()
            .await
            .expect("get page");
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get("x-robots-tag")
                .and_then(|v| v.to_str().ok()),
            Some("noindex, nofollow")
        );
        assert_eq!(
            resp.headers()
                .get("cache-control")
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        assert_eq!(
            resp.headers()
                .get("x-frame-options")
                .and_then(|v| v.to_str().ok()),
            Some("DENY")
        );
        let csp = resp
            .headers()
            .get("content-security-policy")
            .and_then(|v| v.to_str().ok())
            .expect("csp header");
        assert!(csp.contains("script-src 'sha256-"));
        assert!(!csp.contains("script-src 'unsafe-inline'"));
        let html = resp.text().await.expect("html");
        assert!(html.contains("autocomplete=\"current-password\""));
        assert!(!html.contains("pc-modern-01"));
        assert!(!html.contains("pc-legacy-01"));
        assert!(!html.contains(TEST_ADMIN_TOKEN));
    }

    // 3. Unauthenticated overview -> 401 with WWW-Authenticate & zero data.
    let unauth = client
        .get(format!("{base_url}{TEST_ADMIN_PATH}/api/overview"))
        .send()
        .await
        .expect("unauth overview");
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        unauth
            .headers()
            .get("www-authenticate")
            .and_then(|v| v.to_str().ok()),
        Some("Bearer")
    );
    let unauth_body = unauth.text().await.expect("unauth text");
    assert!(unauth_body.contains("admin_unauthorized"));
    assert!(!unauth_body.contains("pc-modern-01"));

    // 4. Method not allowed returns 405 + Allow header; unknown subpath returns 404.
    let bad_method = client
        .delete(format!("{base_url}{TEST_ADMIN_PATH}/api/overview"))
        .send()
        .await
        .expect("delete overview");
    assert_eq!(bad_method.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(
        bad_method
            .headers()
            .get("allow")
            .and_then(|v| v.to_str().ok()),
        Some("GET")
    );
    let unknown_sub = client
        .get(format!("{base_url}{TEST_ADMIN_PATH}/api/does-not-exist"))
        .send()
        .await
        .expect("unknown sub");
    assert_eq!(unknown_sub.status(), StatusCode::NOT_FOUND);

    // 5. Cross-origin POST login -> 403 origin_forbidden.
    let cross_origin = client
        .post(format!("{base_url}{TEST_ADMIN_PATH}/api/login"))
        .header(ORIGIN, "https://evil.example")
        .json(&serde_json::json!({ "token": TEST_ADMIN_TOKEN }))
        .send()
        .await
        .expect("cross origin login");
    assert_eq!(cross_origin.status(), StatusCode::FORBIDDEN);

    // 6. Valid Bearer token works directly (programmatic read-only check).
    let bearer_resp = client
        .get(format!("{base_url}{TEST_ADMIN_PATH}/api/overview"))
        .header(AUTHORIZATION, format!("Bearer {TEST_ADMIN_TOKEN}"))
        .send()
        .await
        .expect("bearer overview");
    assert_eq!(bearer_resp.status(), StatusCode::OK);

    // 7. Same-origin login with valid token sets HttpOnly SameSite=Strict cookie scoped to admin_path.
    let login_ok = client
        .post(format!("{base_url}{TEST_ADMIN_PATH}/api/login"))
        .header(ORIGIN, &base_url)
        .json(&serde_json::json!({ "token": TEST_ADMIN_TOKEN }))
        .send()
        .await
        .expect("login ok");
    assert_eq!(login_ok.status(), StatusCode::OK);
    let set_cookie = login_ok
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .expect("set-cookie")
        .to_string();
    assert!(set_cookie.contains("conflua_gate_admin="));
    assert!(set_cookie.contains(&format!("Path={TEST_ADMIN_PATH}")));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Strict"));
    let cookie_pair = set_cookie.split(';').next().unwrap().to_string();

    // 8. Authenticated overview via cookie verifies summary, buckets, sorting, and zero secret leak.
    let overview_resp = client
        .get(format!("{base_url}{TEST_ADMIN_PATH}/api/overview"))
        .header(COOKIE, &cookie_pair)
        .send()
        .await
        .expect("cookie overview");
    assert_eq!(overview_resp.status(), StatusCode::OK);
    let raw_overview = overview_resp.text().await.expect("overview text");
    assert!(!raw_overview.contains("secretHash"));
    assert!(!raw_overview.contains("secretDigestHint"));
    assert!(!raw_overview.contains(modern_secret));
    assert!(!raw_overview.contains(legacy_secret));
    assert!(!raw_overview.contains(TEST_ADMIN_TOKEN));

    let overview: AdminOverviewResponse =
        serde_json::from_str(&raw_overview).expect("parse overview");
    assert_eq!(overview.gate_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(overview.summary.total_devices, 4);
    assert_eq!(overview.summary.active_devices, 3);
    assert_eq!(overview.summary.revoked_devices, 1);
    assert_eq!(overview.summary.online_devices, 2);
    assert_eq!(overview.summary.offline_devices, 1);
    assert_eq!(overview.summary.unknown_version_online, 1);
    assert_eq!(overview.summary.unknown_version_total, 1);

    // Versions: 0.280.1 (online=1, total=1), 0.279.0 (online=0, total=1), unknown last (online=1, total=1).
    assert_eq!(overview.versions.len(), 3);
    assert_eq!(overview.versions[0].version, "0.280.1");
    assert_eq!(overview.versions[0].online_count, 1);
    assert_eq!(overview.versions[1].version, "0.279.0");
    assert_eq!(overview.versions[1].online_count, 0);
    assert_eq!(overview.versions[2].version, "unknown");
    assert_eq!(overview.versions[2].online_count, 1);

    // Platforms: macos/aarch64, windows/x86_64, unknown/unknown last.
    assert_eq!(overview.platforms.len(), 3);
    assert_eq!(overview.platforms[0].platform, "macos");
    assert_eq!(overview.platforms[0].arch, "aarch64");
    assert_eq!(overview.platforms[2].platform, "unknown");

    // Devices sorted: 2 online first, then 1 offline active, then 1 revoked last.
    assert_eq!(overview.pagination.total, 4);
    assert_eq!(overview.pagination.limit, 100);
    assert_eq!(overview.pagination.offset, 0);
    assert!(!overview.pagination.has_more);
    assert_eq!(overview.devices.len(), 4);
    assert!(overview.devices[0].online);
    assert!(overview.devices[1].online);
    assert!(!overview.devices[2].online);
    assert_eq!(overview.devices[2].status, "active");
    assert_eq!(overview.devices[3].server_device_id, "pc-revoked-01");
    assert_eq!(overview.devices[3].status, "revoked");

    // 9. Logout revokes session cookie immediately.
    let logout = client
        .post(format!("{base_url}{TEST_ADMIN_PATH}/api/logout"))
        .header(ORIGIN, &base_url)
        .header(COOKIE, &cookie_pair)
        .send()
        .await
        .expect("logout");
    assert_eq!(logout.status(), StatusCode::OK);
    let after_logout = client
        .get(format!("{base_url}{TEST_ADMIN_PATH}/api/overview"))
        .header(COOKIE, &cookie_pair)
        .send()
        .await
        .expect("after logout");
    assert_eq!(after_logout.status(), StatusCode::UNAUTHORIZED);

    // 10. Repeated failed logins trigger 429 rate limiting with Retry-After.
    for _ in 0..10 {
        let bad = client
            .post(format!("{base_url}{TEST_ADMIN_PATH}/api/login"))
            .header(ORIGIN, &base_url)
            .json(&serde_json::json!({ "token": "wrong_token_0000000000" }))
            .send()
            .await
            .expect("wrong login");
        assert_eq!(bad.status(), StatusCode::UNAUTHORIZED);
    }
    let throttled = client
        .post(format!("{base_url}{TEST_ADMIN_PATH}/api/login"))
        .header(ORIGIN, &base_url)
        .json(&serde_json::json!({ "token": TEST_ADMIN_TOKEN }))
        .send()
        .await
        .expect("throttled login");
    assert_eq!(throttled.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        throttled
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()),
        Some("60")
    );

    let _ = ws_modern.close(None).await;
    let _ = ws_legacy.close(None).await;
    let _ = stop.send(());
}

#[tokio::test]
async fn admin_overview_sql_pagination_filters_and_1200_devices_scale() {
    use chrono::Utc;
    use conflua_gate::TunnelClientMetadata;

    let dir = tempfile::tempdir().expect("tempdir");
    let static_dir = dir.path().join("web");
    write_minimal_static(&static_dir);
    let db_file = dir.path().join("scale-gate.db");
    let store = Arc::new(DeviceStore::open(&db_file).await.expect("open sqlite db"));

    // Seed 1,200 active devices + 50 revoked devices via SQLite WAL + concurrent metadata writes.
    let now = Utc::now();
    for i in 0..1200usize {
        let id = format!("pc-scale-{i:04}");
        let secret = format!("sec_scale_device_{i:04}_0123456789");
        assert!(store.authenticate_or_register(&id, &secret, true, 0).await);
        let meta = match i % 3 {
            0 => TunnelClientMetadata::sanitize(Some("0.280.1"), Some("macos"), Some("aarch64")),
            1 => TunnelClientMetadata::sanitize(Some("0.279.0"), Some("windows"), Some("x86_64")),
            _ => TunnelClientMetadata::default(),
        };
        store
            .record_tunnel_connected(&id, &meta, now - chrono::Duration::seconds(i as i64))
            .await;
    }
    for i in 0..50usize {
        let id = format!("pc-rev-{i:03}");
        store
            .add(&id, "https://gate.example.com")
            .await
            .expect("add revoked seed");
        store.revoke(&id).await.expect("revoke seed");
    }

    let mut cfg = base_http_config(static_dir.to_str().unwrap(), db_file.to_str().unwrap());
    cfg.db_file = db_file.to_string_lossy().to_string();
    cfg.admin = AdminConfig {
        path: TEST_ADMIN_PATH.to_string(),
        token: TEST_ADMIN_TOKEN.to_string(),
    };
    let (base_url, _gate, stop) = spawn_gate(cfg, Arc::clone(&store)).await;

    // Connect 3 live online tunnels (one of each version bucket).
    let mut ws0 = connect_tunnel(
        &base_url,
        build_auth_hello_with_metadata(
            "pc-scale-0000",
            "sec_scale_device_0000_0123456789",
            Some("0.280.1"),
            Some("macos"),
            Some("aarch64"),
        ),
    )
    .await;
    let mut ws1 = connect_tunnel(
        &base_url,
        build_auth_hello_with_metadata(
            "pc-scale-0001",
            "sec_scale_device_0001_0123456789",
            Some("0.279.0"),
            Some("windows"),
            Some("x86_64"),
        ),
    )
    .await;
    let mut ws2 = connect_tunnel(
        &base_url,
        build_auth_hello("pc-scale-0002", "sec_scale_device_0002_0123456789"),
    )
    .await;

    let client = test_client();

    // 1. Page 1 (limit=25, offset=0): global summary covers all 1,250 records, page has 25 rows with 3 online first.
    let p1: AdminOverviewResponse = client
        .get(format!(
            "{base_url}{TEST_ADMIN_PATH}/api/overview?limit=25&offset=0"
        ))
        .header(AUTHORIZATION, format!("Bearer {TEST_ADMIN_TOKEN}"))
        .send()
        .await
        .expect("page 1")
        .json()
        .await
        .expect("json p1");
    assert_eq!(p1.summary.total_devices, 1250);
    assert_eq!(p1.summary.active_devices, 1200);
    assert_eq!(p1.summary.revoked_devices, 50);
    assert_eq!(p1.summary.online_devices, 3);
    assert_eq!(p1.summary.offline_devices, 1197);
    assert_eq!(p1.summary.unknown_version_total, 400);
    assert_eq!(p1.summary.unknown_version_online, 1);
    assert_eq!(p1.pagination.total, 1250);
    assert_eq!(p1.pagination.limit, 25);
    assert_eq!(p1.pagination.offset, 0);
    assert!(p1.pagination.has_more);
    assert_eq!(p1.devices.len(), 25);
    assert!(p1.devices[0].online && p1.devices[1].online && p1.devices[2].online);
    assert!(!p1.devices[3].online);

    // 2. Status=online returns only 3 hydrated live tunnels (with createdAt from SQLite batch query).
    let online_only: AdminOverviewResponse = client
        .get(format!(
            "{base_url}{TEST_ADMIN_PATH}/api/overview?status=online&limit=10"
        ))
        .header(AUTHORIZATION, format!("Bearer {TEST_ADMIN_TOKEN}"))
        .send()
        .await
        .expect("online only")
        .json()
        .await
        .expect("json online");
    assert_eq!(online_only.pagination.total, 3);
    assert!(!online_only.pagination.has_more);
    assert_eq!(online_only.devices.len(), 3);
    assert!(online_only
        .devices
        .iter()
        .all(|i| i.online && i.created_at.is_some()));

    // 3. Compound SQL filter (status=offline, version=0.279.0, platform=windows, arch=x86_64, q=scale-01).
    let filtered: AdminOverviewResponse = client
        .get(format!(
            "{base_url}{TEST_ADMIN_PATH}/api/overview?status=offline&version=0.279.0&platform=windows&arch=x86_64&q=scale-01&limit=10&offset=0"
        ))
        .header(AUTHORIZATION, format!("Bearer {TEST_ADMIN_TOKEN}"))
        .send()
        .await
        .expect("filtered")
        .json()
        .await
        .expect("json filtered");
    assert!(filtered.pagination.total > 10);
    assert_eq!(filtered.devices.len(), 10);
    assert!(filtered.pagination.has_more);
    assert!(filtered.devices.iter().all(|i| {
        !i.online
            && i.app_version.as_deref() == Some("0.279.0")
            && i.platform.as_deref() == Some("windows")
            && i.arch.as_deref() == Some("x86_64")
            && i.server_device_id.contains("scale-01")
    }));

    // 4. Out-of-range offset short-circuits cleanly with accurate total and empty items.
    let oob: AdminOverviewResponse = client
        .get(format!(
            "{base_url}{TEST_ADMIN_PATH}/api/overview?status=revoked&limit=20&offset=9999"
        ))
        .header(AUTHORIZATION, format!("Bearer {TEST_ADMIN_TOKEN}"))
        .send()
        .await
        .expect("oob")
        .json()
        .await
        .expect("json oob");
    assert_eq!(oob.pagination.total, 50);
    assert!(!oob.pagination.has_more);
    assert!(oob.devices.is_empty());

    let _ = ws0.close(None).await;
    let _ = ws1.close(None).await;
    let _ = ws2.close(None).await;
    let _ = stop.send(());
}

#[tokio::test]
async fn admin_overview_downgraded_reconnect_and_literal_unknown_consistency() {
    let dir = tempfile::tempdir().expect("tempdir");
    let static_dir = dir.path().join("web");
    write_minimal_static(&static_dir);
    let db_file = dir.path().join("gate.db");
    let store = Arc::new(DeviceStore::open(&db_file).await.expect("open db"));

    let mut cfg = base_http_config(static_dir.to_str().unwrap(), "");
    cfg.db_file = db_file.to_string_lossy().to_string();
    cfg.admin = AdminConfig {
        path: TEST_ADMIN_PATH.to_string(),
        token: TEST_ADMIN_TOKEN.to_string(),
    };
    let (base_url, _gate, stop) = spawn_gate(cfg, Arc::clone(&store)).await;

    // 1. pc-downgraded reports 0.280.1 once, disconnects, then reconnects with a metadata-less legacy hello.
    let sec_down = "sec_downgraded_0123456789abcdef";
    let mut ws_v1 = connect_tunnel(
        &base_url,
        build_auth_hello_with_metadata(
            "pc-downgraded",
            sec_down,
            Some("0.280.1"),
            Some("macos"),
            Some("aarch64"),
        ),
    )
    .await;
    let _ = ws_v1.close(None).await;
    tokio::time::sleep(Duration::from_millis(60)).await;
    let mut ws_down = connect_tunnel(&base_url, build_auth_hello("pc-downgraded", sec_down)).await;

    // 2. pc-literal-unknown sends literal "unknown" strings -> normalized to None so buckets and filters stay bijective.
    let mut ws_lit = connect_tunnel(
        &base_url,
        build_auth_hello_with_metadata(
            "pc-literal-unknown",
            "sec_literal_unk_0123456789abcdef",
            Some("unknown"),
            Some("UNKNOWN"),
            Some("unknown"),
        ),
    )
    .await;

    // 3. pc-offline-modern stays offline at 0.280.1.
    let mut ws_off = connect_tunnel(
        &base_url,
        build_auth_hello_with_metadata(
            "pc-offline-modern",
            "sec_offline_mod_0123456789abcdef",
            Some("0.280.1"),
            Some("macos"),
            Some("aarch64"),
        ),
    )
    .await;
    let _ = ws_off.close(None).await;
    tokio::time::sleep(Duration::from_millis(60)).await;

    let client = test_client();

    let all: AdminOverviewResponse = client
        .get(format!("{base_url}{TEST_ADMIN_PATH}/api/overview"))
        .header(AUTHORIZATION, format!("Bearer {TEST_ADMIN_TOKEN}"))
        .send()
        .await
        .expect("all")
        .json()
        .await
        .expect("json all");
    assert_eq!(all.summary.online_devices, 2);
    assert_eq!(all.summary.unknown_version_online, 1);
    assert_eq!(all.summary.unknown_version_total, 1);
    let b_280 = all
        .versions
        .iter()
        .find(|b| b.version == "0.280.1")
        .expect("0.280.1 bucket");
    assert_eq!((b_280.online_count, b_280.total_count), (1, 2));
    let b_unk = all
        .versions
        .iter()
        .find(|b| b.version == "unknown")
        .expect("unknown bucket");
    assert_eq!((b_unk.online_count, b_unk.total_count), (1, 1));

    // ?version=0.280.1 must match both pc-downgraded (online, effective 0.280.1) and pc-offline-modern.
    let by_280: AdminOverviewResponse = client
        .get(format!(
            "{base_url}{TEST_ADMIN_PATH}/api/overview?version=0.280.1"
        ))
        .header(AUTHORIZATION, format!("Bearer {TEST_ADMIN_TOKEN}"))
        .send()
        .await
        .expect("by 280")
        .json()
        .await
        .expect("json 280");
    assert_eq!(by_280.pagination.total, 2);
    assert_eq!(by_280.devices.len(), 2);
    assert!(by_280
        .devices
        .iter()
        .any(|d| d.server_device_id == "pc-downgraded" && d.online));
    assert!(by_280
        .devices
        .iter()
        .any(|d| d.server_device_id == "pc-offline-modern" && !d.online));

    // ?version=unknown and ?status=unknown must both match ONLY pc-literal-unknown (1 row).
    for q in ["version=unknown", "status=unknown"] {
        let unk: AdminOverviewResponse = client
            .get(format!("{base_url}{TEST_ADMIN_PATH}/api/overview?{q}"))
            .header(AUTHORIZATION, format!("Bearer {TEST_ADMIN_TOKEN}"))
            .send()
            .await
            .expect(q)
            .json()
            .await
            .expect("json unk");
        assert_eq!(unk.pagination.total, 1, "mismatch for {q}");
        assert_eq!(unk.devices.len(), 1, "mismatch for {q}");
        assert_eq!(unk.devices[0].server_device_id, "pc-literal-unknown");
        assert_eq!(unk.devices[0].app_version, None);
    }

    let _ = ws_down.close(None).await;
    let _ = ws_lit.close(None).await;
    let _ = stop.send(());
}
