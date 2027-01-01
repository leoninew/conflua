//! Pairing Broker black-box tests & Static/Portal/Docs/CSP hosting tests mirroring Go
//! `gate/internal/pairing/broker_test.go` and `gate/internal/static/static_test.go`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, FromRequestParts, WebSocketUpgrade};
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use conflua_gate::config::GateConfig;
use conflua_gate::devices::DeviceStore;
use conflua_gate::pairing::Broker;
use conflua_gate::registry::{DeviceVerifier, Registry, RegistryConfig};
use conflua_gate::static_files::{StaticHandler, StaticOptions};
use conflua_protocol::{
    decode_frame, decode_json_payload, encode_json_frame, raw_request_path, AccessResponse,
    AccessState, AuthHelloPayload, DeviceAuthChallengePayload, DeviceAuthChallengeResponse,
    DeviceAuthChallengeResultPayload, DeviceAuthExchangePayload, DeviceAuthExchangeResponse,
    DeviceAuthExchangeResultPayload, ErrorBody, ErrorCode, FrameType, PairDecisionPayload,
    PairRequestPayload, PairingStatus, PairingTicket, DEVICE_HEADER, FLAG_FIN, GRANT_COOKIE_PREFIX,
    GRANT_MAX_AGE_SECONDS,
};
use futures_util::{SinkExt, StreamExt};
use http_body_util::BodyExt;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as TungMsg;

type PcWs =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

fn test_client() -> reqwest::Client {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder().no_proxy().build().unwrap()
}

async fn spawn_broker_server(
    cfg: GateConfig,
    store: Arc<DeviceStore>,
) -> (
    String,
    Arc<Registry>,
    Arc<Broker>,
    tokio::task::JoinHandle<()>,
) {
    let reg = Registry::new(
        store as Arc<dyn DeviceVerifier>,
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

    let r = Arc::clone(&reg);
    let b = Arc::clone(&broker);
    let router = Router::new().fallback(move |req: Request<Body>| {
        let r = Arc::clone(&r);
        let b = Arc::clone(&b);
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
                return r.handle_tunnel(ws, peer_addr);
            }
            if raw_path == "/gate/access" {
                return b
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
            if raw_path == "/gate/auth/challenge" {
                let (parts, body) = req.into_parts();
                return b
                    .handle_device_auth_challenge(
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
            if raw_path == "/gate/auth/exchange" {
                let (parts, body) = req.into_parts();
                return b
                    .handle_device_auth_exchange(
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
            if raw_path == "/gate/pairing" {
                let (parts, body) = req.into_parts();
                return b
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
                    return b.handle_claim_pairing(
                        req.method(),
                        req.headers(),
                        &raw_query,
                        &req_host,
                        peer_addr,
                        false,
                        req_id,
                    );
                }
                return b.handle_pairing_status(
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
    });

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local_addr");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });
    (
        format!("http://127.0.0.1:{}", addr.port()),
        reg,
        broker,
        handle,
    )
}

async fn dial_pc(base_url: &str, id: &str, secret: &str) -> PcWs {
    let ws_url = format!("{}/tunnel/v1", base_url.replacen("http://", "ws://", 1));
    let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .expect("dial pc");
    let hello = encode_json_frame(
        FrameType::AuthHello,
        0,
        FLAG_FIN,
        &AuthHelloPayload {
            server_device_id: id.to_string(),
            device_secret: secret.to_string(),
            ..Default::default()
        },
    )
    .unwrap();
    ws.send(TungMsg::Binary(hello.into())).await.unwrap();
    let msg = ws.next().await.unwrap().unwrap();
    let TungMsg::Binary(raw) = msg else {
        panic!("expected binary")
    };
    assert_eq!(decode_frame(&raw).unwrap().frame_type, FrameType::AuthOk);
    ws
}

#[tokio::test]
async fn pairing_rate_limit_claim_security_and_expiration() {
    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-pair-01".to_string(),
            "sec_pair_1".to_string(),
        )]))
        .await
        .unwrap(),
    );
    let mut cfg = GateConfig::default();
    cfg.allow_insecure_http = true;
    cfg.heartbeat_interval = Duration::from_secs(10);
    cfg.heartbeat_timeout = Duration::from_secs(2);
    cfg.upstream_timeout = Duration::from_secs(2);
    cfg.pairing_ttl = Duration::from_secs(2);
    cfg.claim_memory_ttl = Duration::from_millis(250);
    cfg.pair_rate_limit_per_minute = 10;
    cfg.pair_max_pending_per_device = 5;
    cfg.validate().unwrap();

    let (base_url, reg, broker, srv_handle) = spawn_broker_server(cfg, store).await;
    let client = test_client();

    // Offline check before PC connects.
    let acc: AccessResponse = client
        .get(format!("{base_url}/gate/access?device=pc-pair-01"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(acc.state, AccessState::Offline);

    let mut pc_ws = dial_pc(&base_url, "pc-pair-01", "sec_pair_1").await;

    // Browser A starts pairing.
    let p_resp = client
        .post(format!("{base_url}/gate/pairing"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-pair-01")
        .body(r#"{"deviceLabel":"Phone A"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(p_resp.status(), StatusCode::OK);
    let claim_cookie_a = p_resp
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let ticket: PairingTicket = p_resp.json().await.unwrap();

    // PC reads PairRequest and approves it.
    let raw_pair = match pc_ws.next().await.unwrap().unwrap() {
        TungMsg::Binary(b) => b,
        other => panic!("unexpected {other:?}"),
    };
    let pair_frame = decode_frame(&raw_pair).unwrap();
    assert_eq!(pair_frame.frame_type, FrameType::PairRequest);
    let decision = encode_json_frame(
        FrameType::PairDecision,
        0,
        FLAG_FIN,
        &PairDecisionPayload {
            request_id: ticket.request_id.clone(),
            approved: true,
            grant_id: Some("grant-a1".to_string()),
            device_token: Some("tok_secret_a1".to_string()),
        },
    )
    .unwrap();
    pc_ws.send(TungMsg::Binary(decision.into())).await.unwrap();

    // Wait until Browser A sees Approved.
    let mut approved = false;
    for _ in 0..25 {
        let st: PairingTicket = client
            .get(format!("{base_url}/gate/pairing/{}", ticket.request_id))
            .header(DEVICE_HEADER, "pc-pair-01")
            .header("Cookie", &claim_cookie_a)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if st.status == PairingStatus::Approved {
            approved = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    assert!(approved, "expected pairing status to become approved");

    // Browser B (missing conflua_claim cookie) MUST fail to steal claim -> 410.
    let b_claim = client
        .post(format!(
            "{base_url}/gate/pairing/{}/claim",
            ticket.request_id
        ))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-pair-01")
        .send()
        .await
        .unwrap();
    assert_eq!(b_claim.status(), StatusCode::GONE);

    // Browser A claims successfully; second claim returns 410.
    let a_claim = client
        .post(format!(
            "{base_url}/gate/pairing/{}/claim",
            ticket.request_id
        ))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-pair-01")
        .header("Cookie", &claim_cookie_a)
        .send()
        .await
        .unwrap();
    assert_eq!(a_claim.status(), StatusCode::OK);

    let second_claim = client
        .post(format!(
            "{base_url}/gate/pairing/{}/claim",
            ticket.request_id
        ))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-pair-01")
        .header("Cookie", &claim_cookie_a)
        .send()
        .await
        .unwrap();
    assert_eq!(second_claim.status(), StatusCode::GONE);

    // Pending limit (5 per device) triggers 429 + Retry-After on the 6th.
    for i in 0..6 {
        let res = client
            .post(format!("{base_url}/gate/pairing"))
            .header("Origin", &base_url)
            .header(DEVICE_HEADER, "pc-pair-01")
            .body(r#"{"deviceLabel":"Flood"}"#)
            .send()
            .await
            .unwrap();
        if i < 5 {
            assert_eq!(res.status(), StatusCode::OK);
        } else {
            assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
            assert!(res.headers().get("retry-after").is_some());
        }
    }

    broker.close();
    reg.close_all();
    srv_handle.abort();
}

#[tokio::test]
async fn create_pairing_device_identity_passthrough_and_validation() {
    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-dev-01".to_string(),
            "sec_dev_1".to_string(),
        )]))
        .await
        .unwrap(),
    );
    let mut cfg = GateConfig::default();
    cfg.allow_insecure_http = true;
    cfg.pair_rate_limit_per_minute = 20;
    cfg.pair_max_pending_per_device = 20;
    cfg.validate().unwrap();

    let (base_url, reg, broker, srv_handle) = spawn_broker_server(cfg, store).await;
    let mut pc_ws = dial_pc(&base_url, "pc-dev-01", "sec_dev_1").await;
    let client = test_client();

    // 1. Legacy client omits all 5 optional device identity fields on wire.
    let legacy = client
        .post(format!("{base_url}/gate/pairing"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-dev-01")
        .body(r#"{"deviceLabel":"Legacy Browser"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(legacy.status(), StatusCode::OK);
    let raw_legacy = match pc_ws.next().await.unwrap().unwrap() {
        TungMsg::Binary(b) => b,
        other => panic!("unexpected {other:?}"),
    };
    let legacy_frame = decode_frame(&raw_legacy).unwrap();
    let legacy_map: serde_json::Value = serde_json::from_slice(&legacy_frame.payload).unwrap();
    for key in [
        "clientDeviceId",
        "clientKeyAlgorithm",
        "clientPublicKey",
        "clientProof",
        "clientProofIssuedAt",
    ] {
        assert!(legacy_map.get(key).is_none(), "expected {key} omitted");
    }

    // 2. Client with all 5 optional device identity fields forwards them verbatim.
    let with_id_body = r#"{
        "deviceLabel": "Android App",
        "clientDeviceId": "and-9f8e7d6c5b4a3210",
        "clientKeyAlgorithm": "ecdsa-p256",
        "clientPublicKey": "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEtestpub",
        "clientProof": "MEUCIQDtestproof",
        "clientProofIssuedAt": "2026-12-12T11:45:00Z"
    }"#;
    let id_resp = client
        .post(format!("{base_url}/gate/pairing"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-dev-01")
        .body(with_id_body)
        .send()
        .await
        .unwrap();
    assert_eq!(id_resp.status(), StatusCode::OK);
    let raw_id = match pc_ws.next().await.unwrap().unwrap() {
        TungMsg::Binary(b) => b,
        other => panic!("unexpected {other:?}"),
    };
    let id_frame = decode_frame(&raw_id).unwrap();
    let payload: PairRequestPayload = decode_json_payload(&id_frame).unwrap();
    assert_eq!(
        payload.client_device_id.as_deref(),
        Some("and-9f8e7d6c5b4a3210")
    );
    assert_eq!(payload.client_key_algorithm.as_deref(), Some("ecdsa-p256"));
    assert_eq!(
        payload.client_public_key.as_deref(),
        Some("MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEtestpub")
    );
    assert_eq!(payload.client_proof.as_deref(), Some("MEUCIQDtestproof"));
    assert_eq!(
        payload.client_proof_issued_at.as_deref(),
        Some("2026-12-12T11:45:00Z")
    );

    // 3. Invalid types or malformed clientDeviceId return 400 invalid_device_auth.
    for bad in [
        r#"{"deviceLabel":"App","clientDeviceId":123}"#,
        r#"{"deviceLabel":"App","clientDeviceId":"ab"}"#,
        r#"{"deviceLabel":"App","clientKeyAlgorithm":["ecdsa-p256"]}"#,
        r#"{"deviceLabel":"App","clientPublicKey":true}"#,
        r#"{"deviceLabel":"App","clientProof":{"raw":"x"}}"#,
        r#"{"deviceLabel":"App","clientProofIssuedAt":1700000000}"#,
    ] {
        let resp = client
            .post(format!("{base_url}/gate/pairing"))
            .header("Origin", &base_url)
            .header(DEVICE_HEADER, "pc-dev-01")
            .body(bad)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "body={bad}");
        let err: ErrorBody = resp.json().await.unwrap();
        assert_eq!(err.code, ErrorCode::InvalidDeviceAuth);
    }

    broker.close();
    reg.close_all();
    srv_handle.abort();
}

#[tokio::test]
async fn device_auth_challenge_and_exchange_handlers() {
    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-auth-01".to_string(),
            "sec_auth_1".to_string(),
        )]))
        .await
        .unwrap(),
    );
    let mut cfg = GateConfig::default();
    cfg.allow_insecure_http = true;
    cfg.upstream_timeout = Duration::from_millis(150);
    cfg.pair_rate_limit_per_minute = 8;
    cfg.validate().unwrap();

    let (base_url, reg, broker, srv_handle) = spawn_broker_server(cfg, store).await;
    let client = test_client();

    // Origin / device / offline checks before PC connects.
    let r = client
        .post(format!("{base_url}/gate/auth/challenge"))
        .header("Origin", "https://evil.example")
        .header(DEVICE_HEADER, "pc-auth-01")
        .body(r#"{"clientDeviceId":"and-12345678"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);

    let r = client
        .post(format!("{base_url}/gate/auth/challenge"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "unknown-pc")
        .body(r#"{"clientDeviceId":"and-12345678"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);

    let r = client
        .post(format!("{base_url}/gate/auth/challenge"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-auth-01")
        .body(r#"{"clientDeviceId":"and-12345678"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::SERVICE_UNAVAILABLE);

    let mut pc_ws = dial_pc(&base_url, "pc-auth-01", "sec_auth_1").await;
    let pc_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = pc_ws.next().await {
            let TungMsg::Binary(raw) = msg else { continue };
            let Ok(f) = decode_frame(&raw) else { continue };
            match f.frame_type {
                FrameType::DeviceAuthChallenge => {
                    let req: DeviceAuthChallengePayload = decode_json_payload(&f).unwrap();
                    assert_eq!(req.access_mode, "gate");
                    let out = match req.client_device_id.as_str() {
                        "and-trusted01" => DeviceAuthChallengeResultPayload {
                            request_id: req.request_id,
                            ok: true,
                            challenge_id: Some("chl_abc123".to_string()),
                            nonce: Some("nonce_xyz789".to_string()),
                            server_device_id: Some("pc-auth-01".to_string()),
                            expires_at: Some("2026-12-12T12:00:30Z".to_string()),
                            error_code: None,
                        },
                        "and-untrusted" => DeviceAuthChallengeResultPayload {
                            request_id: req.request_id,
                            ok: false,
                            challenge_id: None,
                            nonce: None,
                            server_device_id: None,
                            expires_at: None,
                            error_code: Some(ErrorCode::DeviceNotTrusted.as_str().to_string()),
                        },
                        _ => continue, // and-timeout01 dropped intentionally
                    };
                    let bytes =
                        encode_json_frame(FrameType::DeviceAuthChallengeResult, 0, FLAG_FIN, &out)
                            .unwrap();
                    let _ = pc_ws.send(TungMsg::Binary(bytes.into())).await;
                }
                FrameType::DeviceAuthExchange => {
                    let req: DeviceAuthExchangePayload = decode_json_payload(&f).unwrap();
                    assert_eq!(req.access_mode, "gate");
                    let out = match req.signature.as_str() {
                        "sig-valid" => DeviceAuthExchangeResultPayload {
                            request_id: req.request_id,
                            ok: true,
                            grant_id: Some("grant-silent-01".to_string()),
                            device_token: Some("tok_silent_secret_01".to_string()),
                            server_device_id: Some("pc-auth-01".to_string()),
                            error_code: None,
                        },
                        "sig-expired" => DeviceAuthExchangeResultPayload {
                            request_id: req.request_id,
                            ok: false,
                            grant_id: None,
                            device_token: None,
                            server_device_id: None,
                            error_code: Some(ErrorCode::AuthChallengeExpired.as_str().to_string()),
                        },
                        _ => DeviceAuthExchangeResultPayload {
                            request_id: req.request_id,
                            ok: false,
                            grant_id: None,
                            device_token: None,
                            server_device_id: None,
                            error_code: Some(
                                ErrorCode::InvalidDeviceSignature.as_str().to_string(),
                            ),
                        },
                    };
                    let bytes =
                        encode_json_frame(FrameType::DeviceAuthExchangeResult, 0, FLAG_FIN, &out)
                            .unwrap();
                    let _ = pc_ws.send(TungMsg::Binary(bytes.into())).await;
                }
                _ => {}
            }
        }
    });

    // Invalid bodies return 400 invalid_device_auth without consuming rate limit.
    let bad1 = client
        .post(format!("{base_url}/gate/auth/challenge"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-auth-01")
        .body(r#"{"clientDeviceId":"x"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(bad1.status(), StatusCode::BAD_REQUEST);
    let bad2 = client
        .post(format!("{base_url}/gate/auth/exchange"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-auth-01")
        .body(r#"{"challengeId":"chl_1","clientDeviceId":"and-trusted01"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(bad2.status(), StatusCode::BAD_REQUEST);

    // 1. Challenge success.
    let chal: DeviceAuthChallengeResponse = client
        .post(format!("{base_url}/gate/auth/challenge"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-auth-01")
        .body(r#"{"clientDeviceId":"and-trusted01"}"#)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(chal.challenge_id, "chl_abc123");
    assert_eq!(chal.nonce, "nonce_xyz789");
    assert_eq!(chal.server_device_id, "pc-auth-01");

    // 2. Exchange success writes HttpOnly SameSite=Lax grant cookie with 180-day Max-Age.
    let exch_http = client
        .post(format!("{base_url}/gate/auth/exchange"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-auth-01")
        .body(r#"{"challengeId":"chl_abc123","clientDeviceId":"and-trusted01","signature":"sig-valid"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(exch_http.status(), StatusCode::OK);
    let set_cookie = exch_http
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(set_cookie.contains(&format!(
        "{GRANT_COOKIE_PREFIX}pc-auth-01=tok_silent_secret_01"
    )));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Lax"));
    assert!(set_cookie.contains(&format!("Max-Age={GRANT_MAX_AGE_SECONDS}")));
    let exch: DeviceAuthExchangeResponse = exch_http.json().await.unwrap();
    assert_eq!(exch.status, "authorized");
    assert_eq!(exch.grant_id, "grant-silent-01");

    // 3. Error code mappings: 401 untrusted, 401 bad sig, 410 expired, 504 timeout.
    let r = client
        .post(format!("{base_url}/gate/auth/challenge"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-auth-01")
        .body(r#"{"clientDeviceId":"and-untrusted"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        r.json::<ErrorBody>().await.unwrap().code,
        ErrorCode::DeviceNotTrusted
    );

    let r = client
        .post(format!("{base_url}/gate/auth/exchange"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-auth-01")
        .body(r#"{"challengeId":"chl_abc123","clientDeviceId":"and-trusted01","signature":"sig-bad"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        r.json::<ErrorBody>().await.unwrap().code,
        ErrorCode::InvalidDeviceSignature
    );

    let r = client
        .post(format!("{base_url}/gate/auth/exchange"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-auth-01")
        .body(r#"{"challengeId":"chl_abc123","clientDeviceId":"and-trusted01","signature":"sig-expired"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::GONE);
    assert_eq!(
        r.json::<ErrorBody>().await.unwrap().code,
        ErrorCode::AuthChallengeExpired
    );

    let r = client
        .post(format!("{base_url}/gate/auth/challenge"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-auth-01")
        .body(r#"{"clientDeviceId":"and-timeout01"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(
        r.json::<ErrorBody>().await.unwrap().code,
        ErrorCode::UpstreamTimeout
    );

    // 4. Independent rate-limit buckets (limit = 8 each; 3 challenge + 3 exchange used above).
    for _ in 0..5 {
        let r = client
            .post(format!("{base_url}/gate/auth/challenge"))
            .header("Origin", &base_url)
            .header(DEVICE_HEADER, "pc-auth-01")
            .body(r#"{"clientDeviceId":"and-trusted01"}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
    }
    let rl_chal = client
        .post(format!("{base_url}/gate/auth/challenge"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-auth-01")
        .body(r#"{"clientDeviceId":"and-trusted01"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(rl_chal.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(rl_chal.headers().get("retry-after").is_some());

    // Exchange bucket still has 5 remaining.
    for _ in 0..5 {
        let r = client
            .post(format!("{base_url}/gate/auth/exchange"))
            .header("Origin", &base_url)
            .header(DEVICE_HEADER, "pc-auth-01")
            .body(r#"{"challengeId":"chl_abc123","clientDeviceId":"and-trusted01","signature":"sig-valid"}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
    }
    let rl_exch = client
        .post(format!("{base_url}/gate/auth/exchange"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-auth-01")
        .body(r#"{"challengeId":"chl_abc123","clientDeviceId":"and-trusted01","signature":"sig-valid"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(rl_exch.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(rl_exch.headers().get("retry-after").is_some());

    pc_task.abort();
    broker.close();
    reg.close_all();
    srv_handle.abort();
}

#[tokio::test]
async fn create_pairing_truncates_multibyte_utf8_device_label_by_runes() {
    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-utf8-01".to_string(),
            "sec_utf8_1".to_string(),
        )]))
        .await
        .unwrap(),
    );
    let mut cfg = GateConfig::default();
    cfg.allow_insecure_http = true;
    cfg.pair_rate_limit_per_minute = 20;
    cfg.pair_max_pending_per_device = 20;
    cfg.validate().unwrap();

    let (base_url, reg, broker, srv_handle) = spawn_broker_server(cfg, store).await;
    let mut pc_ws = dial_pc(&base_url, "pc-utf8-01", "sec_utf8_1").await;
    let client = test_client();

    let cases = [
        ("测".repeat(50), "测".repeat(50), 50usize),
        ("中".repeat(140), "中".repeat(128), 128),
        ("🚀".repeat(135), "🚀".repeat(128), 128),
        (
            format!("{}你🚀好", "a".repeat(127)),
            format!("{}你", "a".repeat(127)),
            128,
        ),
    ];

    for (input, want_label, want_runes) in cases {
        let body = serde_json::json!({ "deviceLabel": input }).to_string();
        let resp = client
            .post(format!("{base_url}/gate/pairing"))
            .header("Origin", &base_url)
            .header(DEVICE_HEADER, "pc-utf8-01")
            .body(body)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let raw = match pc_ws.next().await.unwrap().unwrap() {
            TungMsg::Binary(b) => b,
            other => panic!("unexpected {other:?}"),
        };
        let frame = decode_frame(&raw).unwrap();
        let payload: PairRequestPayload = decode_json_payload(&frame).unwrap();
        assert_eq!(payload.device_label.chars().count(), want_runes);
        assert_eq!(payload.device_label, want_label);
    }

    broker.close();
    reg.close_all();
    srv_handle.abort();
}

async fn response_text(resp: axum::response::Response) -> String {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&bytes).to_string()
}

#[tokio::test]
async fn static_serving_spa_refresh_404_missing_asset_and_strict_csp() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("assets")).unwrap();
    let index_html = r#"<!doctype html><html><head><script>console.log("boot");</script><style>body{margin:0}</style></head><body><div id="app"></div></body></html>"#;
    std::fs::write(dir.path().join("index.html"), index_html).unwrap();
    std::fs::write(dir.path().join("assets/app.js"), "console.log('ok');").unwrap();

    let h = StaticHandler::new(dir.path().to_string_lossy()).unwrap();

    for (path, query) in [
        ("/", ""),
        ("/remote", ""),
        ("/remote/pair", "device=pc-home-01"),
        ("/channel/0SD123", ""),
        ("/static/", ""),
        ("/static", ""),
    ] {
        let resp = h.handle(&Method::GET, path, query);
        assert_eq!(resp.status(), StatusCode::OK, "route={path}");
        let headers = resp.headers().clone();
        let body = response_text(resp).await;
        assert!(body.contains(r#"id="app""#), "route={path}");
        assert!(
            body.contains(r#"<meta name="conflua-access-mode" content="gate" /></head>"#),
            "expected gate access-mode meta on route={path}"
        );
        let csp = headers
            .get("content-security-policy")
            .unwrap()
            .to_str()
            .unwrap();
        assert!(csp.contains("frame-ancestors 'none'"));
        assert!(csp.contains("'sha256-"));
        assert!(!csp
            .split("style-src")
            .next()
            .unwrap()
            .contains("'unsafe-inline'"));
        assert!(csp.contains("img-src 'self' data: blob: https:"));
        assert_eq!(headers.get("referrer-policy").unwrap(), "no-referrer");
        assert_eq!(
            headers.get("cross-origin-resource-policy").unwrap(),
            "same-origin"
        );
        assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
    }

    // Existing static asset serves JS with immutable cache.
    let asset = h.handle(&Method::GET, "/static/assets/app.js", "");
    assert_eq!(asset.status(), StatusCode::OK);
    assert!(asset
        .headers()
        .get("cache-control")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("immutable"));
    assert!(response_text(asset).await.contains("console.log('ok')"));

    // Missing asset or traversal returns 404.
    for missing in [
        "/static/missing.js",
        "/missing.css",
        "/static/assets/missing",
        "/static/%2e%2e/secret.txt",
    ] {
        let resp = h.handle(&Method::GET, missing, "");
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "path={missing}");
    }
}

#[tokio::test]
async fn static_csp_allows_cloudflare_analytics_beacon_exact_origin() {
    let dir = tempfile::tempdir().unwrap();
    let html = r#"<!doctype html><html><head><script defer src="https://static.cloudflareinsights.com/beacon.min.js" data-cf-beacon='{"token":"abc"}'></script></head><body>ok</body></html>"#;
    std::fs::write(dir.path().join("index.html"), html).unwrap();

    let h = StaticHandler::new(dir.path().to_string_lossy()).unwrap();
    let resp = h.handle(&Method::GET, "/", "");
    assert_eq!(resp.status(), StatusCode::OK);
    let csp = resp
        .headers()
        .get("content-security-policy")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(csp.contains("https://static.cloudflareinsights.com"));
    assert!(csp.contains("https://cloudflareinsights.com"));
}

#[tokio::test]
async fn pwa_static_headers() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("manifest.webmanifest"), "{}").unwrap();
    std::fs::write(dir.path().join("sw.js"), "{}").unwrap();
    let h = StaticHandler::new(dir.path().to_string_lossy()).unwrap();

    for route in [
        "/sw.js",
        "/static/sw.js",
        "/manifest.webmanifest",
        "/static/manifest.webmanifest",
    ] {
        for method in [Method::GET, Method::HEAD] {
            let resp = h.handle(&method, route, "");
            assert_eq!(resp.status(), StatusCode::OK, "{method} {route}");
            assert_eq!(resp.headers().get("cache-control").unwrap(), "no-cache");
            if route.ends_with(".webmanifest") {
                assert_eq!(
                    resp.headers().get("content-type").unwrap(),
                    "application/manifest+json; charset=utf-8"
                );
            }
            if method == Method::HEAD {
                assert!(response_text(resp).await.is_empty());
            }
        }
    }
}

#[tokio::test]
async fn built_web_dist_smoke_if_present() {
    let dist_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/dist");
    if !dist_dir.join("index.html").is_file() {
        return;
    }
    let h = StaticHandler::new(dist_dir.to_string_lossy()).unwrap();
    let resp = h.handle(&Method::GET, "/remote/pair", "device=pc-home-01");
    assert_eq!(resp.status(), StatusCode::OK);
    let csp = resp
        .headers()
        .get("content-security-policy")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let body = response_text(resp).await;
    assert!(body.contains("/static/assets/"));
    assert!(csp.contains("'sha256-"));
    assert!(csp.contains("style-src 'self' 'unsafe-inline'"));
}

#[tokio::test]
async fn portal_and_docs_routing_preserves_spa_and_per_file_csp() {
    let web_dir = tempfile::tempdir().unwrap();
    let portal_dir = tempfile::tempdir().unwrap();
    let docs_dir = tempfile::tempdir().unwrap();

    // Web dist
    std::fs::create_dir_all(web_dir.path().join("assets")).unwrap();
    std::fs::write(
        web_dir.path().join("index.html"),
        r#"<!doctype html><html><head><script>window.__web=1;</script></head><body><div id="app">web-spa</div></body></html>"#,
    )
    .unwrap();
    std::fs::write(web_dir.path().join("assets/app.js"), "console.log('web');").unwrap();
    std::fs::write(web_dir.path().join("sw.js"), "self.skipWaiting();").unwrap();
    std::fs::write(
        web_dir.path().join("manifest.webmanifest"),
        r#"{"start_url":"/"}"#,
    )
    .unwrap();

    // Portal dist
    std::fs::create_dir_all(portal_dir.path().join("en")).unwrap();
    std::fs::create_dir_all(portal_dir.path().join("portal")).unwrap();
    std::fs::write(
        portal_dir.path().join("index.html"),
        r#"<!doctype html><html lang="zh-CN"><head><script>window.__portal="zh";</script></head><body>portal-zh</body></html>"#,
    )
    .unwrap();
    std::fs::write(
        portal_dir.path().join("en/index.html"),
        r#"<!doctype html><html lang="en"><head><script>window.__portal="en";</script></head><body>portal-en</body></html>"#,
    )
    .unwrap();
    std::fs::write(
        portal_dir.path().join("portal/portal.css"),
        "body{color:#000}",
    )
    .unwrap();
    std::fs::write(
        portal_dir.path().join("manifest.webmanifest"),
        r#"{"start_url":"/connections"}"#,
    )
    .unwrap();
    std::fs::write(
        portal_dir.path().join("robots.txt"),
        "User-agent: *\nAllow: /\n",
    )
    .unwrap();
    std::fs::write(portal_dir.path().join("sitemap.xml"), "<urlset></urlset>").unwrap();

    // Docs dist
    std::fs::create_dir_all(docs_dir.path().join("en")).unwrap();
    std::fs::create_dir_all(docs_dir.path().join("assets")).unwrap();
    std::fs::write(
        docs_dir.path().join("index.html"),
        r#"<!doctype html><html><head><script>window.__docs=1;</script></head><body>docs-zh</body></html>"#,
    )
    .unwrap();
    std::fs::write(
        docs_dir.path().join("en/index.html"),
        r#"<!doctype html><html><head><script>window.__docs="en";</script></head><body>docs-en</body></html>"#,
    )
    .unwrap();
    std::fs::write(
        docs_dir.path().join("404.html"),
        "<!doctype html><html><body>docs-404</body></html>",
    )
    .unwrap();
    std::fs::write(
        docs_dir.path().join("assets/chunk.js"),
        "export const ok = 1;",
    )
    .unwrap();

    let h = StaticHandler::new_with_options(StaticOptions {
        static_dir: web_dir.path().to_string_lossy().to_string(),
        portal_dir: portal_dir.path().to_string_lossy().to_string(),
        docs_dir: docs_dir.path().to_string_lossy().to_string(),
    })
    .unwrap();

    // 1. Bare root serves zh portal with its own inline script hash.
    let root = h.handle(&Method::GET, "/", "");
    assert_eq!(root.status(), StatusCode::OK);
    let portal_csp = root
        .headers()
        .get("content-security-policy")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(portal_csp.contains("'sha256-"));
    assert!(!portal_csp
        .split("style-src")
        .next()
        .unwrap()
        .contains("'unsafe-inline'"));
    assert!(response_text(root).await.contains("portal-zh"));

    // 2. /en redirects 301 -> /en/; /en/ serves en portal with distinct CSP hash.
    let en_redir = h.handle(&Method::GET, "/en", "");
    assert_eq!(en_redir.status(), StatusCode::MOVED_PERMANENTLY);
    assert_eq!(en_redir.headers().get("location").unwrap(), "/en/");
    let en = h.handle(&Method::GET, "/en/", "");
    assert_eq!(en.status(), StatusCode::OK);
    assert_ne!(
        en.headers()
            .get("content-security-policy")
            .unwrap()
            .to_str()
            .unwrap(),
        portal_csp
    );
    assert!(response_text(en).await.contains("portal-en"));

    // 3. Portal assets and SEO files serve directly; missing /portal/* returns 404.
    let css = h.handle(&Method::GET, "/portal/portal.css", "");
    assert_eq!(css.status(), StatusCode::OK);
    assert!(response_text(css).await.contains("body{color:#000}"));
    assert_eq!(
        h.handle(&Method::GET, "/portal/missing", "").status(),
        StatusCode::NOT_FOUND
    );
    for seo in ["/robots.txt", "/sitemap.xml"] {
        assert_eq!(h.handle(&Method::GET, seo, "").status(), StatusCode::OK);
    }

    // 4. Root with ?device= and Web App routes continue serving SPA with web CSP.
    for (p, q) in [
        ("/", "device=pc-home-01"),
        ("/connections", ""),
        ("/remote", ""),
        ("/remote/pair", "device=pc-home-01"),
        ("/room/r1", ""),
        ("/channel/c1", ""),
        ("/client-settings", ""),
    ] {
        let resp = h.handle(&Method::GET, p, q);
        assert_eq!(resp.status(), StatusCode::OK);
        assert_ne!(
            resp.headers()
                .get("content-security-policy")
                .unwrap()
                .to_str()
                .unwrap(),
            portal_csp
        );
        assert!(response_text(resp).await.contains("web-spa"));
    }

    // 5. Portal manifest override points start_url to /connections on both / and /static/.
    for mp in ["/manifest.webmanifest", "/static/manifest.webmanifest"] {
        let resp = h.handle(&Method::GET, mp, "");
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers().get("cache-control").unwrap(), "no-cache");
        assert_eq!(
            resp.headers().get("content-type").unwrap(),
            "application/manifest+json; charset=utf-8"
        );
        assert!(response_text(resp).await.contains(r#""/connections""#));
    }

    // 6. Docs routing: redirects, index, assets, custom 404 without SPA fallback.
    let docs_redir = h.handle(&Method::GET, "/docs", "");
    assert_eq!(docs_redir.status(), StatusCode::MOVED_PERMANENTLY);
    assert_eq!(docs_redir.headers().get("location").unwrap(), "/docs/");
    let docs_en_redir = h.handle(&Method::GET, "/docs/en", "");
    assert_eq!(docs_en_redir.status(), StatusCode::MOVED_PERMANENTLY);
    assert_eq!(
        docs_en_redir.headers().get("location").unwrap(),
        "/docs/en/"
    );
    let docs_idx = h.handle(&Method::GET, "/docs/", "");
    assert_eq!(docs_idx.status(), StatusCode::OK);
    assert!(response_text(docs_idx).await.contains("docs-zh"));
    let docs_asset = h.handle(&Method::GET, "/docs/assets/chunk.js", "");
    assert_eq!(docs_asset.status(), StatusCode::OK);
    assert!(docs_asset
        .headers()
        .get("cache-control")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("immutable"));
    let docs_missing = h.handle(&Method::GET, "/docs/no-such-page", "");
    assert_eq!(docs_missing.status(), StatusCode::NOT_FOUND);
    assert!(response_text(docs_missing).await.contains("docs-404"));

    // 7. Traversal attacks under /portal and /docs are blocked.
    for attack in [
        "/portal/%2e%2e/secret",
        "/docs/../secret",
        "/docs/%2e%2e/secret",
    ] {
        assert_eq!(
            h.handle(&Method::GET, attack, "").status(),
            StatusCode::NOT_FOUND,
            "attack={attack}"
        );
    }
}
