//! Whitebox pairing Broker tests mirroring Go `broker_internal_test.go` & `broker_ttl_test.go`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, FromRequestParts, WebSocketUpgrade};
use axum::http::{Request, StatusCode};
use axum::Router;
use chrono::{TimeZone, Utc};
use conflua_protocol::{
    decode_frame, decode_json_payload, encode_json_frame, raw_request_path, AccessResponse,
    AccessResultPayload, AccessState, AuthHelloPayload, ErrorBody, ErrorCode, FrameType,
    PairDecisionPayload, PairRequestPayload, PairingStatus, PairingTicket, CLAIM_COOKIE_NAME,
    DEVICE_HEADER, FLAG_FIN, GRANT_COOKIE_PREFIX,
};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as TungMsg;

use super::{Broker, PairRecord, MAX_GLOBAL_PAIRINGS};
use crate::config::GateConfig;
use crate::devices::DeviceStore;
use crate::registry::{DeviceVerifier, Registry, RegistryConfig, StreamError};

fn test_client() -> reqwest::Client {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder().no_proxy().build().unwrap()
}

async fn spawn_router(router: Router) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local_addr");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });
    (format!("http://127.0.0.1:{}", addr.port()), handle)
}

async fn dial_mock_pc(
    base_url: &str,
    server_device_id: &str,
    secret: &str,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let ws_url = format!("{}/tunnel/v1", base_url.replacen("http://", "ws://", 1));
    let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .expect("connect ws");
    let hello = encode_json_frame(
        FrameType::AuthHello,
        0,
        FLAG_FIN,
        &AuthHelloPayload {
            server_device_id: server_device_id.to_string(),
            device_secret: secret.to_string(),
            ..Default::default()
        },
    )
    .expect("encode hello");
    ws.send(TungMsg::Binary(hello.into()))
        .await
        .expect("send hello");
    let msg = ws.next().await.expect("auth response").expect("ws ok");
    let raw = match msg {
        TungMsg::Binary(b) => b,
        other => panic!("expected binary auth_ok, got {other:?}"),
    };
    let frame = decode_frame(&raw).expect("decode auth_ok");
    assert_eq!(frame.frame_type, FrameType::AuthOk);
    ws
}

fn build_broker_router(registry: Arc<Registry>, broker: Arc<Broker>) -> Router {
    Router::new().fallback(move |req: Request<Body>| {
        let registry = Arc::clone(&registry);
        let broker = Arc::clone(&broker);
        async move {
            let peer_addr = req
                .extensions()
                .get::<ConnectInfo<SocketAddr>>()
                .map(|ConnectInfo(a)| *a);
            let req_host = req
                .headers()
                .get("host")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            let raw_uri = req
                .uri()
                .path_and_query()
                .map(|pq| pq.as_str())
                .unwrap_or("/");
            let raw_path = raw_request_path(raw_uri).to_string();
            let raw_query = req.uri().query().unwrap_or("").to_string();

            if raw_path == "/tunnel/v1" {
                let (mut parts, _) = req.into_parts();
                let ws = WebSocketUpgrade::from_request_parts(&mut parts, &())
                    .await
                    .expect("ws upgrade");
                return registry.handle_tunnel(ws, peer_addr);
            }
            if raw_path == "/gate/access" {
                return broker
                    .handle_access(
                        req.method(),
                        req.headers(),
                        &raw_query,
                        &req_host,
                        peer_addr,
                        false,
                    )
                    .await;
            }
            if raw_path == "/gate/pairing" {
                let (parts, body) = req.into_parts();
                return broker
                    .handle_create_pairing(
                        &parts.method,
                        &parts.headers,
                        &raw_query,
                        &req_host,
                        peer_addr,
                        false,
                        body,
                    )
                    .await;
            }
            if let Some(rest) = raw_path.strip_prefix("/gate/pairing/") {
                if let Some(req_id) = rest.strip_suffix("/claim") {
                    return broker.handle_claim_pairing(
                        req.method(),
                        req.headers(),
                        &raw_query,
                        &req_host,
                        peer_addr,
                        false,
                        req_id,
                    );
                }
                return broker.handle_pairing_status(
                    req.method(),
                    req.headers(),
                    &raw_query,
                    &req_host,
                    peer_addr,
                    false,
                    rest,
                );
            }
            axum::response::Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(Body::empty())
                .unwrap()
        }
    })
}

#[tokio::test]
async fn handle_access_with_device_offline_upstream_timeout_and_revoked_cookie_clear() {
    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-wrap-01".to_string(),
            "sec_wrap_1".to_string(),
        )]))
        .await
        .expect("store"),
    );
    let mut cfg = GateConfig::default();
    cfg.allow_insecure_http = true;
    cfg.heartbeat_interval = Duration::from_secs(10);
    cfg.heartbeat_timeout = Duration::from_secs(2);
    cfg.upstream_timeout = Duration::from_secs(2);

    let reg = Registry::new(
        Arc::clone(&store) as Arc<dyn DeviceVerifier>,
        RegistryConfig {
            heartbeat_interval: cfg.heartbeat_interval,
            heartbeat_timeout: cfg.heartbeat_timeout,
            ..Default::default()
        },
        None,
    );
    let broker = Broker::new(cfg, Arc::clone(&reg));
    let (base_url, srv_handle) =
        spawn_router(build_broker_router(Arc::clone(&reg), Arc::clone(&broker))).await;
    let _pc = dial_mock_pc(&base_url, "pc-wrap-01", "sec_wrap_1").await;

    let client = test_client();

    // 1. DeviceOffline resolves to 200 AccessOffline (not 504 upstream_timeout).
    broker.set_check_access_override(Some(Arc::new(|_, _| {
        Box::pin(async { Err(StreamError::DeviceOffline) })
    })));
    let resp = client
        .get(format!("{base_url}/gate/access"))
        .header(DEVICE_HEADER, "pc-wrap-01")
        .header("Cookie", format!("{GRANT_COOKIE_PREFIX}pc-wrap-01=tok_abc"))
        .send()
        .await
        .expect("access get");
    assert_eq!(resp.status(), StatusCode::OK);
    let acc: AccessResponse = resp.json().await.expect("decode access");
    assert_eq!(acc.state, AccessState::Offline);

    // 2. Non-offline error produces 504 upstream_timeout.
    broker.set_check_access_override(Some(Arc::new(|_, _| {
        Box::pin(async { Err(StreamError::Timeout) })
    })));
    let resp2 = client
        .get(format!("{base_url}/gate/access"))
        .header(DEVICE_HEADER, "pc-wrap-01")
        .header("Cookie", format!("{GRANT_COOKIE_PREFIX}pc-wrap-01=tok_abc"))
        .send()
        .await
        .expect("access get 2");
    assert_eq!(resp2.status(), StatusCode::GATEWAY_TIMEOUT);
    let err_body: ErrorBody = resp2.json().await.expect("decode error");
    assert_eq!(err_body.code, ErrorCode::UpstreamTimeout);

    // 3. Unauthorized access_result returns 200 revoked AND clears stale grant cookie (Max-Age=0).
    broker.set_check_access_override(Some(Arc::new(|_, _| {
        Box::pin(async {
            Ok(AccessResultPayload {
                request_id: "r1".to_string(),
                authorized: false,
                grant_id: None,
            })
        })
    })));
    let resp3 = client
        .get(format!("{base_url}/gate/access"))
        .header(DEVICE_HEADER, "pc-wrap-01")
        .header(
            "Cookie",
            format!("{GRANT_COOKIE_PREFIX}pc-wrap-01=tok_revoked"),
        )
        .send()
        .await
        .expect("access get 3");
    assert_eq!(resp3.status(), StatusCode::OK);
    let set_cookie = resp3
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(
        set_cookie.contains(&format!("{GRANT_COOKIE_PREFIX}pc-wrap-01="))
            && set_cookie.contains("Max-Age=0"),
        "expected Set-Cookie clearing revoked grant, got {set_cookie:?}"
    );
    let acc3: AccessResponse = resp3.json().await.expect("decode access 3");
    assert_eq!(acc3.state, AccessState::Revoked);

    broker.close();
    reg.close_all();
    srv_handle.abort();
}

#[tokio::test]
async fn global_pairings_cap_and_recovery_after_expiry() {
    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-cap-01".to_string(),
            "sec_cap_1".to_string(),
        )]))
        .await
        .expect("store"),
    );
    let mut cfg = GateConfig::default();
    cfg.allow_insecure_http = true;
    cfg.heartbeat_interval = Duration::from_secs(10);
    cfg.heartbeat_timeout = Duration::from_secs(2);
    cfg.upstream_timeout = Duration::from_secs(2);
    cfg.pair_rate_limit_per_minute = 500;
    cfg.pair_max_pending_per_device = 500;

    let reg = Registry::new(
        Arc::clone(&store) as Arc<dyn DeviceVerifier>,
        RegistryConfig {
            heartbeat_interval: cfg.heartbeat_interval,
            heartbeat_timeout: cfg.heartbeat_timeout,
            ..Default::default()
        },
        None,
    );
    let broker = Broker::new(cfg, Arc::clone(&reg));

    let clock = Arc::new(Mutex::new(
        Utc.with_ymd_and_hms(2026, 12, 13, 10, 0, 0).unwrap(),
    ));
    let clock_clone = Arc::clone(&clock);
    broker.set_clock(Arc::new(move || *clock_clone.lock().unwrap()));

    let (base_url, srv_handle) =
        spawn_router(build_broker_router(Arc::clone(&reg), Arc::clone(&broker))).await;
    let _pc = dial_mock_pc(&base_url, "pc-cap-01", "sec_cap_1").await;

    // Seed global pairings map to MAX_GLOBAL_PAIRINGS (256) on other serverDeviceIDs.
    {
        let now = *clock.lock().unwrap();
        let mut st = broker.state.lock().unwrap();
        for i in 0..MAX_GLOBAL_PAIRINGS {
            let id = format!("pair_seed_{i:03}");
            st.pairings.insert(
                id.clone(),
                PairRecord {
                    request_id: id,
                    server_device_id: format!("pc-other-{i:03}"),
                    confirm_code: "123456".to_string(),
                    claim_secret: "secret".to_string(),
                    status: PairingStatus::Pending,
                    expires_at: now + chrono::Duration::minutes(1),
                    claim_expires_at: None,
                    grant_id: String::new(),
                    token_bytes: Vec::new(),
                },
            );
        }
    }

    let client = test_client();
    let resp = client
        .post(format!("{base_url}/gate/pairing"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-cap-01")
        .body(r#"{"deviceLabel":"Phone"}"#)
        .send()
        .await
        .expect("create pairing at cap");
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(resp.headers().get("retry-after").is_some());
    let err_body: ErrorBody = resp.json().await.expect("decode error");
    assert_eq!(err_body.code, ErrorCode::PairingRateLimited);

    // Advance 2 minutes -> prune_locked frees capacity -> 200 OK.
    *clock.lock().unwrap() += chrono::Duration::minutes(2);
    let resp2 = client
        .post(format!("{base_url}/gate/pairing"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-cap-01")
        .body(r#"{"deviceLabel":"Phone"}"#)
        .send()
        .await
        .expect("create pairing after expiry");
    assert_eq!(resp2.status(), StatusCode::OK);

    broker.close();
    reg.close_all();
    srv_handle.abort();
}

#[tokio::test]
async fn separate_challenge_and_exchange_rate_limit_buckets() {
    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-rl-01".to_string(),
            "sec_1".to_string(),
        )]))
        .await
        .expect("store"),
    );
    let mut cfg = GateConfig::default();
    cfg.pair_rate_limit_per_minute = 3;
    let reg = Registry::new(
        store as Arc<dyn DeviceVerifier>,
        RegistryConfig::default(),
        None,
    );
    let broker = Broker::new(cfg, Arc::clone(&reg));

    let base = Utc.with_ymd_and_hms(2026, 12, 13, 11, 0, 0).unwrap();

    for i in 0..3 {
        assert!(
            broker.allow_auth_challenge_attempt("192.0.2.10", base + chrono::Duration::seconds(i))
        );
    }
    assert!(!broker.allow_auth_challenge_attempt("192.0.2.10", base + chrono::Duration::seconds(5)));

    // Exchange bucket for the same IP remains completely unaffected.
    for i in 0..3 {
        assert!(broker
            .allow_auth_exchange_attempt("192.0.2.10", base + chrono::Duration::seconds(i + 10)));
    }
    assert!(!broker.allow_auth_exchange_attempt("192.0.2.10", base + chrono::Duration::seconds(15)));

    // After 65s: challenge recovers while exchange is still inside its 60s window.
    assert!(broker.allow_auth_challenge_attempt("192.0.2.10", base + chrono::Duration::seconds(65)));
    assert!(!broker.allow_auth_exchange_attempt("192.0.2.10", base + chrono::Duration::seconds(65)));

    broker.close();
    reg.close_all();
}

#[tokio::test]
async fn broker_clamps_pairing_ttl_to_three_minutes_and_enforces_expiry() {
    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-ttl-01".to_string(),
            "sec_ttl_1".to_string(),
        )]))
        .await
        .expect("store"),
    );

    // Simulate bypassing cfg.validate() with oversized PairingTTL = 10m.
    let mut cfg = GateConfig::default();
    cfg.allow_insecure_http = true;
    cfg.heartbeat_interval = Duration::from_secs(10);
    cfg.heartbeat_timeout = Duration::from_secs(2);
    cfg.upstream_timeout = Duration::from_secs(2);
    cfg.pairing_ttl = Duration::from_secs(600);
    cfg.claim_memory_ttl = Duration::from_secs(60);

    let reg = Registry::new(
        Arc::clone(&store) as Arc<dyn DeviceVerifier>,
        RegistryConfig {
            heartbeat_interval: cfg.heartbeat_interval,
            heartbeat_timeout: cfg.heartbeat_timeout,
            ..Default::default()
        },
        None,
    );
    let broker = Broker::new(cfg, Arc::clone(&reg));
    let broker_cb = Arc::clone(&broker);
    reg.set_pair_decision_handler(Some(Arc::new(move |id, decision| {
        broker_cb.handle_pair_decision(id, decision);
    })));

    let clock = Arc::new(Mutex::new(
        Utc.with_ymd_and_hms(2026, 12, 10, 8, 0, 0).unwrap(),
    ));
    let clock_clone = Arc::clone(&clock);
    broker.set_clock(Arc::new(move || *clock_clone.lock().unwrap()));

    let (base_url, srv_handle) =
        spawn_router(build_broker_router(Arc::clone(&reg), Arc::clone(&broker))).await;
    let mut pc_ws = dial_mock_pc(&base_url, "pc-ttl-01", "sec_ttl_1").await;

    let client = test_client();

    // 1. Create pairing: ExpiresAt and conflua_claim Max-Age must be clamped to 180s.
    let resp = client
        .post(format!("{base_url}/gate/pairing"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-ttl-01")
        .body(r#"{"deviceLabel":"Phone"}"#)
        .send()
        .await
        .expect("create pairing");
    assert_eq!(resp.status(), StatusCode::OK);
    let set_cookie = resp
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .expect("set-cookie")
        .to_string();
    assert!(set_cookie.contains(&format!("{CLAIM_COOKIE_NAME}=")));
    assert!(
        set_cookie.contains("Max-Age=180"),
        "expected Max-Age=180, got {set_cookie}"
    );
    let claim_cookie_pair = set_cookie.split(';').next().unwrap().to_string();
    let ticket: PairingTicket = resp.json().await.expect("decode ticket");

    let want_expires = (*clock.lock().unwrap() + chrono::Duration::minutes(3))
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    assert_eq!(ticket.expires_at, want_expires);

    // PC receives clamped expiresAt in FramePairRequest.
    let raw_pair = match pc_ws.next().await.expect("pair frame").expect("ok") {
        TungMsg::Binary(b) => b,
        other => panic!("unexpected ws frame {other:?}"),
    };
    let pair_frame = decode_frame(&raw_pair).expect("decode pair frame");
    let pair_payload: PairRequestPayload =
        decode_json_payload(&pair_frame).expect("decode pair payload");
    assert_eq!(pair_payload.expires_at, want_expires);

    // 2. Advance exactly 3 minutes -> expired; cannot be approved, polled, or claimed.
    *clock.lock().unwrap() += chrono::Duration::minutes(3);
    broker.handle_pair_decision(
        "pc-ttl-01",
        PairDecisionPayload {
            request_id: ticket.request_id.clone(),
            approved: true,
            grant_id: Some("grant-late".to_string()),
            device_token: Some("tok_late".to_string()),
        },
    );

    let st_resp = client
        .get(format!("{base_url}/gate/pairing/{}", ticket.request_id))
        .header(DEVICE_HEADER, "pc-ttl-01")
        .header("Cookie", &claim_cookie_pair)
        .send()
        .await
        .expect("poll expired");
    assert_eq!(st_resp.status(), StatusCode::GONE);

    let cl_resp = client
        .post(format!(
            "{base_url}/gate/pairing/{}/claim",
            ticket.request_id
        ))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-ttl-01")
        .header("Cookie", &claim_cookie_pair)
        .send()
        .await
        .expect("claim expired");
    assert_eq!(cl_resp.status(), StatusCode::GONE);

    // 3. Approval near the 3m mark cannot extend past expiresAt via ClaimMemoryTTL (60s).
    let resp2 = client
        .post(format!("{base_url}/gate/pairing"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-ttl-01")
        .body(r#"{"deviceLabel":"Phone 2"}"#)
        .send()
        .await
        .expect("create pairing 2");
    assert_eq!(resp2.status(), StatusCode::OK);
    let claim_cookie2 = resp2
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let ticket2: PairingTicket = resp2.json().await.expect("decode ticket 2");
    let _ = pc_ws.next().await; // drain FramePairRequest

    *clock.lock().unwrap() += chrono::Duration::seconds(160);
    broker.handle_pair_decision(
        "pc-ttl-01",
        PairDecisionPayload {
            request_id: ticket2.request_id.clone(),
            approved: true,
            grant_id: Some("grant-near-expiry".to_string()),
            device_token: Some("tok_near_expiry".to_string()),
        },
    );
    *clock.lock().unwrap() += chrono::Duration::seconds(20); // total 180s, only 20s since approval
    let cl2_resp = client
        .post(format!(
            "{base_url}/gate/pairing/{}/claim",
            ticket2.request_id
        ))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-ttl-01")
        .header("Cookie", &claim_cookie2)
        .send()
        .await
        .expect("claim pairing 2");
    assert_eq!(cl2_resp.status(), StatusCode::GONE);

    broker.close();
    reg.close_all();
    srv_handle.abort();
}
