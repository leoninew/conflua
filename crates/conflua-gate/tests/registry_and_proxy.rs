//! Tunnel Registry & HTTP/WS Reverse Proxy parity tests mirroring Go
//! `gate/internal/registry/registry_test.go` and `gate/internal/proxy/proxy_test.go`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, FromRequestParts, WebSocketUpgrade};
use axum::http::{Request, StatusCode};
use axum::Router;
use conflua_gate::config::GateConfig;
use conflua_gate::devices::DeviceStore;
use conflua_gate::proxy::ProxyHandler;
use conflua_gate::registry::{DeviceVerifier, Registry, RegistryConfig, StreamError};
use conflua_protocol::{
    decode_frame, decode_json_payload, encode_frame, encode_json_frame, raw_request_path,
    AuthHelloPayload, AuthOkPayload, DeviceAuthChallengePayload, DeviceAuthChallengeResultPayload,
    DeviceAuthExchangePayload, DeviceAuthExchangeResultPayload, ErrorBody, ErrorCode, Frame,
    FrameType, GrantRevokedPayload, HttpReqHeadPayload, HttpRespHeadPayload, StreamResetPayload,
    DEVICE_HEADER, FLAG_FIN, FLAG_NONE, GRANT_COOKIE_PREFIX, STREAM_WINDOW_BYTES,
};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as TungMsg;

type PcWs =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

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

fn tunnel_router(registry: Arc<Registry>) -> Router {
    Router::new().fallback(move |req: Request<Body>| {
        let registry = Arc::clone(&registry);
        async move {
            let peer_addr = req
                .extensions()
                .get::<ConnectInfo<SocketAddr>>()
                .map(|ConnectInfo(a)| *a);
            let (mut parts, _) = req.into_parts();
            let ws = WebSocketUpgrade::from_request_parts(&mut parts, &())
                .await
                .expect("ws upgrade");
            registry.handle_tunnel(ws, peer_addr)
        }
    })
}

fn tunnel_and_proxy_router(registry: Arc<Registry>, proxy: Arc<ProxyHandler>) -> Router {
    Router::new().fallback(move |req: Request<Body>| {
        let registry = Arc::clone(&registry);
        let proxy = Arc::clone(&proxy);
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
            let raw_path = raw_request_path(raw_uri);
            if raw_path == "/tunnel/v1" {
                let (mut parts, _) = req.into_parts();
                let ws = WebSocketUpgrade::from_request_parts(&mut parts, &())
                    .await
                    .expect("ws upgrade");
                return registry.handle_tunnel(ws, peer_addr);
            }
            proxy.handle(req, peer_addr, false, &req_host).await
        }
    })
}

async fn connect_mock_pc(base_url: &str, server_device_id: &str, secret: &str) -> (PcWs, Frame) {
    let ws_url = format!("{}/tunnel/v1", base_url.replacen("http://", "ws://", 1));
    let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .expect("dial tunnel");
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
    let first = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .expect("auth timeout")
        .expect("ws item")
        .expect("ws ok");
    let raw = match first {
        TungMsg::Binary(b) => b,
        other => panic!("expected binary auth frame, got {other:?}"),
    };
    let frame = decode_frame(&raw).expect("decode auth frame");
    (ws, frame)
}

#[tokio::test]
async fn registry_auth_generation_replacement_and_revocation() {
    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-home-01".to_string(),
            "sec_valid_1".to_string(),
        )]))
        .await
        .expect("store"),
    );
    let reg = Registry::new(
        store as Arc<dyn DeviceVerifier>,
        RegistryConfig {
            heartbeat_interval: Duration::from_millis(50),
            heartbeat_timeout: Duration::from_millis(80),
            max_concurrent_streams: 2,
            stream_window_bytes: STREAM_WINDOW_BYTES,
            auto_register: false,
            max_registered_devices: 128,
        },
        None,
    );
    let (base_url, srv_handle) = spawn_router(tunnel_router(Arc::clone(&reg))).await;

    // 1. Bad secret receives AuthError + close 4401.
    let (mut bad_ws, bad_frame) = connect_mock_pc(&base_url, "pc-home-01", "sec_wrong").await;
    assert_eq!(bad_frame.frame_type, FrameType::AuthError);
    let close_code = loop {
        match tokio::time::timeout(Duration::from_secs(2), bad_ws.next())
            .await
            .expect("close wait")
        {
            Some(Ok(TungMsg::Close(Some(cf)))) => break u16::from(cf.code),
            Some(Ok(_)) => continue,
            other => panic!("expected close 4401, got {other:?}"),
        }
    };
    assert_eq!(close_code, 4401);

    // 2. Generation 1 connects cleanly and opens stream.
    let (mut conn1, ok_frame1) = connect_mock_pc(&base_url, "pc-home-01", "sec_valid_1").await;
    assert_eq!(ok_frame1.frame_type, FrameType::AuthOk);
    let ok1: AuthOkPayload = decode_json_payload(&ok_frame1).expect("decode auth_ok");
    assert_eq!(ok1.generation, 1);

    let sess1 = reg.get("pc-home-01").expect("active session 1");
    let stream1 = sess1.open_stream().expect("open stream1");

    let resp_head = encode_json_frame(
        FrameType::HttpRespHead,
        stream1.id,
        FLAG_NONE,
        &HttpRespHeadPayload {
            status: 200,
            grant_id: "grant-abc".to_string(),
            headers: vec![vec![
                "content-type".to_string(),
                "application/json".to_string(),
            ]],
        },
    )
    .unwrap();
    conn1.send(TungMsg::Binary(resp_head.into())).await.unwrap();
    let msg = stream1
        .next_timeout(Duration::from_secs(2))
        .await
        .expect("receive HTTP_RESP_HEAD");
    assert_eq!(msg.frame_type, FrameType::HttpRespHead);

    // Grant revocation cancels matching stream immediately and emits grant_revoked_ack.
    let revoke = encode_json_frame(
        FrameType::GrantRevoked,
        0,
        FLAG_FIN,
        &GrantRevokedPayload {
            grant_id: "grant-abc".to_string(),
        },
    )
    .unwrap();
    conn1.send(TungMsg::Binary(revoke.into())).await.unwrap();
    let rev_msg = stream1
        .next_timeout(Duration::from_secs(2))
        .await
        .expect("receive grant_revoked reset");
    assert_eq!(
        rev_msg.reset.as_ref().map(|r| r.code.as_str()),
        Some(ErrorCode::GrantRevoked.as_str())
    );

    let mut saw_ack = false;
    while !saw_ack {
        let item = tokio::time::timeout(Duration::from_secs(2), conn1.next())
            .await
            .expect("ack timeout")
            .expect("ws open")
            .expect("ws ok");
        if let TungMsg::Binary(raw) = item {
            let f = decode_frame(&raw).unwrap();
            if f.frame_type == FrameType::Ping {
                let pong = encode_frame(FrameType::Pong, 0, FLAG_FIN, &f.payload);
                let _ = conn1.send(TungMsg::Binary(pong.into())).await;
            } else if f.frame_type == FrameType::GrantRevokedAck {
                saw_ack = true;
            }
        }
    }

    // 3. Reconnecting same serverDeviceId issues generation 2 and replaces gen 1 with close 4001.
    let (mut conn2, ok_frame2) = connect_mock_pc(&base_url, "pc-home-01", "sec_valid_1").await;
    assert_eq!(ok_frame2.frame_type, FrameType::AuthOk);
    let ok2: AuthOkPayload = decode_json_payload(&ok_frame2).expect("decode ok2");
    assert_eq!(ok2.generation, 2);
    assert_eq!(reg.get("pc-home-01").unwrap().generation, 2);

    let gen1_close = loop {
        match tokio::time::timeout(Duration::from_secs(2), conn1.next())
            .await
            .expect("gen1 close timeout")
        {
            Some(Ok(TungMsg::Close(Some(cf)))) => break u16::from(cf.code),
            Some(Ok(_)) => continue,
            other => panic!("expected gen 1 close 4001, got {other:?}"),
        }
    };
    assert_eq!(gen1_close, 4001);

    // 4. Not responding to heartbeat PING triggers watchdog timeout disconnect on gen 2.
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(Ok(msg)) = conn2.next().await {
            if matches!(msg, TungMsg::Close(_)) {
                break;
            }
        }
    })
    .await;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while reg.get("pc-home-01").is_some() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        reg.get("pc-home-01").is_none(),
        "expected watchdog timeout to drop silent gen 2 session"
    );

    reg.close_all();
    srv_handle.abort();
}

#[tokio::test]
async fn registry_enforces_max_concurrent_streams() {
    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-max-01".to_string(),
            "sec_max_1".to_string(),
        )]))
        .await
        .expect("store"),
    );
    let reg = Registry::new(
        store as Arc<dyn DeviceVerifier>,
        RegistryConfig {
            heartbeat_interval: Duration::from_secs(10),
            heartbeat_timeout: Duration::from_secs(2),
            max_concurrent_streams: 2,
            ..Default::default()
        },
        None,
    );
    let (base_url, srv_handle) = spawn_router(tunnel_router(Arc::clone(&reg))).await;
    let (_conn, ok_frame) = connect_mock_pc(&base_url, "pc-max-01", "sec_max_1").await;
    assert_eq!(ok_frame.frame_type, FrameType::AuthOk);

    let sess = reg.get("pc-max-01").expect("session");
    let s1 = sess.open_stream().expect("stream 1");
    let s2 = sess.open_stream().expect("stream 2");
    assert_eq!(
        sess.open_stream().err(),
        Some(StreamError::MaxStreamsReached)
    );
    s1.close();
    let s3 = sess.open_stream().expect("stream 3 after closing s1");
    s2.close();
    s3.close();

    reg.close_all();
    srv_handle.abort();
}

#[tokio::test]
async fn priority_writer_control_preempts_data() {
    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-prio-01".to_string(),
            "sec_1".to_string(),
        )]))
        .await
        .expect("store"),
    );
    let reg = Registry::new(
        store as Arc<dyn DeviceVerifier>,
        RegistryConfig {
            heartbeat_interval: Duration::from_secs(10),
            heartbeat_timeout: Duration::from_secs(2),
            ..Default::default()
        },
        None,
    );
    let (base_url, srv_handle) = spawn_router(tunnel_router(Arc::clone(&reg))).await;
    let (mut conn, frame) = connect_mock_pc(&base_url, "pc-prio-01", "sec_1").await;
    assert_eq!(frame.frame_type, FrameType::AuthOk);

    let sess = reg.get("pc-prio-01").expect("session");
    for _ in 0..20 {
        let df = encode_frame(FrameType::HttpReqBody, 1, FLAG_NONE, b"chunk");
        sess.send_data_timeout(df, Duration::from_secs(2))
            .await
            .unwrap();
    }
    let cf = encode_frame(FrameType::Ping, 0, FLAG_FIN, b"urgent");
    sess.send_control_timeout(cf, Duration::from_secs(2))
        .await
        .unwrap();

    let mut seen = Vec::new();
    while seen.len() < 21 {
        let msg = tokio::time::timeout(Duration::from_secs(3), conn.next())
            .await
            .expect("read timeout")
            .expect("ws item")
            .expect("ws ok");
        if let TungMsg::Binary(raw) = msg {
            seen.push(decode_frame(&raw).unwrap().frame_type);
        }
    }
    let ping_pos = seen.iter().position(|t| *t == FrameType::Ping);
    assert!(
        ping_pos.is_some_and(|idx| idx <= 2),
        "expected control PING to preempt queued data chunks, observed index={ping_pos:?} in {seen:?}"
    );

    reg.close_all();
    srv_handle.abort();
}

#[tokio::test]
async fn device_auth_challenge_and_exchange_rpc() {
    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-auth-01".to_string(),
            "sec_auth_1".to_string(),
        )]))
        .await
        .expect("store"),
    );
    let reg = Registry::new(
        store as Arc<dyn DeviceVerifier>,
        RegistryConfig {
            heartbeat_interval: Duration::from_secs(10),
            heartbeat_timeout: Duration::from_secs(2),
            ..Default::default()
        },
        None,
    );
    let (base_url, srv_handle) = spawn_router(tunnel_router(Arc::clone(&reg))).await;
    let (mut conn, frame) = connect_mock_pc(&base_url, "pc-auth-01", "sec_auth_1").await;
    assert_eq!(frame.frame_type, FrameType::AuthOk);

    let sess = reg.get("pc-auth-01").expect("session");

    let pc_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = conn.next().await {
            let TungMsg::Binary(raw) = msg else { continue };
            let Ok(f) = decode_frame(&raw) else { continue };
            match f.frame_type {
                FrameType::DeviceAuthChallenge => {
                    let req: DeviceAuthChallengePayload = decode_json_payload(&f).unwrap();
                    if req.client_device_id == "dev-timeout" {
                        continue;
                    }
                    let resp_payload = if req.client_device_id == "dev-untrusted" {
                        DeviceAuthChallengeResultPayload {
                            request_id: req.request_id,
                            ok: false,
                            challenge_id: None,
                            nonce: None,
                            server_device_id: None,
                            expires_at: None,
                            error_code: Some(ErrorCode::DeviceNotTrusted.as_str().to_string()),
                        }
                    } else {
                        DeviceAuthChallengeResultPayload {
                            request_id: req.request_id,
                            ok: true,
                            challenge_id: Some(format!("chl_{}", req.client_device_id)),
                            nonce: Some(format!("nonce_{}", req.access_mode)),
                            server_device_id: Some("pc-auth-01".to_string()),
                            expires_at: Some("2026-12-12T12:00:30Z".to_string()),
                            error_code: None,
                        }
                    };
                    let out = encode_json_frame(
                        FrameType::DeviceAuthChallengeResult,
                        0,
                        FLAG_FIN,
                        &resp_payload,
                    )
                    .unwrap();
                    let _ = conn.send(TungMsg::Binary(out.into())).await;
                }
                FrameType::DeviceAuthExchange => {
                    let req: DeviceAuthExchangePayload = decode_json_payload(&f).unwrap();
                    if req.signature == "sig-timeout" {
                        continue;
                    }
                    let resp_payload = if req.signature == "sig-bad" {
                        DeviceAuthExchangeResultPayload {
                            request_id: req.request_id,
                            ok: false,
                            grant_id: None,
                            device_token: None,
                            server_device_id: None,
                            error_code: Some(
                                ErrorCode::InvalidDeviceSignature.as_str().to_string(),
                            ),
                        }
                    } else {
                        DeviceAuthExchangeResultPayload {
                            request_id: req.request_id,
                            ok: true,
                            grant_id: Some(format!("grant_{}", req.client_device_id)),
                            device_token: Some(format!("tok_{}", req.challenge_id)),
                            server_device_id: Some("pc-auth-01".to_string()),
                            error_code: None,
                        }
                    };
                    let out = encode_json_frame(
                        FrameType::DeviceAuthExchangeResult,
                        0,
                        FLAG_FIN,
                        &resp_payload,
                    )
                    .unwrap();
                    let _ = conn.send(TungMsg::Binary(out.into())).await;
                }
                _ => {}
            }
        }
    });

    // 1. Concurrent challenge & exchange RPCs match their respective requestIds.
    let mut joins = Vec::new();
    for id in ["dev-alpha", "dev-beta", "dev-gamma"] {
        let sess_c = Arc::clone(&sess);
        joins.push(tokio::spawn(async move {
            let chal = sess_c
                .request_device_auth_challenge(id, "gate", Duration::from_secs(2))
                .await
                .expect("challenge ok");
            assert!(chal.ok);
            assert_eq!(
                chal.challenge_id.as_deref(),
                Some(format!("chl_{id}").as_str())
            );
            assert_eq!(chal.nonce.as_deref(), Some("nonce_gate"));

            let exch = sess_c
                .request_device_auth_exchange(
                    chal.challenge_id.as_deref().unwrap(),
                    id,
                    "sig-ok",
                    "gate",
                    Duration::from_secs(2),
                )
                .await
                .expect("exchange ok");
            assert!(exch.ok);
            assert_eq!(
                exch.grant_id.as_deref(),
                Some(format!("grant_{id}").as_str())
            );
            assert_eq!(
                exch.device_token.as_deref(),
                Some(format!("tok_chl_{id}").as_str())
            );
        }));
    }
    for j in joins {
        j.await.unwrap();
    }

    // 2. Application error responses propagate cleanly.
    let chal_err = sess
        .request_device_auth_challenge("dev-untrusted", "gate", Duration::from_secs(2))
        .await
        .expect("untrusted reply");
    assert!(!chal_err.ok);
    assert_eq!(
        chal_err.error_code.as_deref(),
        Some(ErrorCode::DeviceNotTrusted.as_str())
    );
    let exch_err = sess
        .request_device_auth_exchange(
            "chl_1",
            "dev-alpha",
            "sig-bad",
            "gate",
            Duration::from_secs(2),
        )
        .await
        .expect("bad sig reply");
    assert!(!exch_err.ok);
    assert_eq!(
        exch_err.error_code.as_deref(),
        Some(ErrorCode::InvalidDeviceSignature.as_str())
    );

    // 3. Timeout returns StreamError::Timeout cleanly.
    assert_eq!(
        sess.request_device_auth_challenge("dev-timeout", "gate", Duration::from_millis(60))
            .await
            .unwrap_err(),
        StreamError::Timeout
    );
    assert_eq!(
        sess.request_device_auth_exchange(
            "chl_1",
            "dev-alpha",
            "sig-timeout",
            "gate",
            Duration::from_millis(60)
        )
        .await
        .unwrap_err(),
        StreamError::Timeout
    );

    // 4. Session close while awaiting response returns StreamError::DeviceOffline.
    let sess_wait = Arc::clone(&sess);
    let waiter = tokio::spawn(async move {
        sess_wait
            .request_device_auth_challenge("dev-timeout", "gate", Duration::from_secs(5))
            .await
    });
    tokio::time::sleep(Duration::from_millis(30)).await;
    sess.close(1000, "shutdown");
    assert_eq!(
        waiter.await.unwrap().unwrap_err(),
        StreamError::DeviceOffline
    );

    pc_task.abort();
    reg.close_all();
    srv_handle.abort();
}

async fn start_mock_proxy(
    upstream_timeout: Duration,
) -> (String, Arc<Registry>, PcWs, tokio::task::JoinHandle<()>) {
    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-home-01".to_string(),
            "sec_home".to_string(),
        )]))
        .await
        .expect("store"),
    );
    let mut cfg = GateConfig::default();
    cfg.allow_insecure_http = true;
    cfg.upstream_timeout = upstream_timeout;
    cfg.validate().expect("validate");
    let reg = Registry::new(
        store as Arc<dyn DeviceVerifier>,
        RegistryConfig {
            heartbeat_interval: Duration::from_secs(10),
            heartbeat_timeout: Duration::from_secs(2),
            ..Default::default()
        },
        None,
    );
    let proxy = Arc::new(ProxyHandler::new(cfg, Arc::clone(&reg)));
    let (base_url, srv_handle) =
        spawn_router(tunnel_and_proxy_router(Arc::clone(&reg), proxy)).await;
    let (pc_ws, ok_frame) = connect_mock_pc(&base_url, "pc-home-01", "sec_home").await;
    assert_eq!(ok_frame.frame_type, FrameType::AuthOk);
    (base_url, reg, pc_ws, srv_handle)
}

#[tokio::test]
async fn proxy_security_edges_headers_stripping_and_image_policy() {
    let (base_url, reg, mut pc_ws, srv_handle) = start_mock_proxy(Duration::from_secs(2)).await;

    let pc_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = pc_ws.next().await {
            let TungMsg::Binary(raw) = msg else { continue };
            let Ok(f) = decode_frame(&raw) else { continue };
            if f.frame_type != FrameType::HttpReqHead {
                continue;
            }
            let head: HttpReqHeadPayload = decode_json_payload(&f).unwrap();
            assert_eq!(head.query, "page=2");
            assert_eq!(head.grant_token, "tok_real_grant");
            for kv in &head.headers {
                let name = kv[0].as_str();
                assert_ne!(name, "cookie", "cookie header must be stripped");
                assert_ne!(
                    name, "authorization",
                    "authorization header must be stripped"
                );
                assert!(
                    !name.starts_with("x-conflua-"),
                    "x-conflua-* client header must be stripped: {name}"
                );
            }

            let mut resp_headers = vec![
                vec!["Set-Cookie".to_string(), "evil=1".to_string()],
                vec!["X-Conflua-Active-Agents".to_string(), "3".to_string()],
                vec!["X-Conflua-Total-Count".to_string(), "42".to_string()],
            ];
            let payload: &[u8] = if head.path.contains("/image/") {
                resp_headers.push(vec!["Content-Type".to_string(), "image/png".to_string()]);
                resp_headers.push(vec![
                    "Cache-Control".to_string(),
                    "public, max-age=99999".to_string(),
                ]);
                b"PNGDATA"
            } else {
                resp_headers.push(vec![
                    "Content-Type".to_string(),
                    "application/json".to_string(),
                ]);
                b"ok"
            };

            let rh = encode_json_frame(
                FrameType::HttpRespHead,
                f.stream_id,
                FLAG_NONE,
                &HttpRespHeadPayload {
                    status: 200,
                    grant_id: "grant-1".to_string(),
                    headers: resp_headers,
                },
            )
            .unwrap();
            let rb = encode_frame(FrameType::HttpRespBody, f.stream_id, FLAG_FIN, payload);
            let _ = pc_ws.send(TungMsg::Binary(rh.into())).await;
            let _ = pc_ws.send(TungMsg::Binary(rb.into())).await;
        }
    });

    let client = test_client();

    // 1. Conflicting Header vs Query -> 400 invalid_device_routing
    let conflict = client
        .get(format!("{base_url}/api/room?device=pc-other-02"))
        .header(DEVICE_HEADER, "pc-home-01")
        .send()
        .await
        .unwrap();
    assert_eq!(conflict.status(), StatusCode::BAD_REQUEST);

    // 2. Path traversal smuggling (%2e%2e) -> 400 invalid_device_routing (raw HTTP/1.1 wire path preserved!)
    {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let addr = base_url.strip_prefix("http://").unwrap();
        let mut sock = tokio::net::TcpStream::connect(addr).await.unwrap();
        let raw_req = format!(
            "GET /api/%2e%2e/etc/passwd?device=pc-home-01 HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
        );
        sock.write_all(raw_req.as_bytes()).await.unwrap();
        let mut raw_resp = String::new();
        sock.read_to_string(&mut raw_resp).await.unwrap();
        assert!(
            raw_resp.starts_with("HTTP/1.1 400 "),
            "expected 400 on raw path smuggling, got:\n{raw_resp}"
        );
        assert!(raw_resp.contains(ErrorCode::InvalidDeviceRouting.as_str()));
    }

    // 3. Cross-origin POST -> 403 origin_forbidden
    let bad_origin = client
        .post(format!("{base_url}/api/room"))
        .header(DEVICE_HEADER, "pc-home-01")
        .header("Origin", "https://evil.com")
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(bad_origin.status(), StatusCode::FORBIDDEN);

    // 4. Oversized non-multipart JSON body (>256 KiB) -> 413 Payload Too Large
    let big_json = vec![b'x'; 300 * 1024];
    let too_large = client
        .post(format!("{base_url}/api/room"))
        .header(DEVICE_HEADER, "pc-home-01")
        .header("Origin", &base_url)
        .header("Content-Type", "application/json")
        .header(
            "Cookie",
            format!("{GRANT_COOKIE_PREFIX}pc-home-01=tok_real_grant"),
        )
        .body(big_json)
        .send()
        .await
        .unwrap();
    assert_eq!(too_large.status(), StatusCode::PAYLOAD_TOO_LARGE);

    // 5. Valid GET strips sensitive client headers, drops upstream Set-Cookie, keeps business headers & CORP.
    let res = client
        .get(format!("{base_url}/api/room?device=pc-home-01&page=2"))
        .header(
            "Cookie",
            format!("{GRANT_COOKIE_PREFIX}pc-home-01=tok_real_grant; conflua_grant_pc-other=leak"),
        )
        .header("Authorization", "Bearer attacker")
        .header("X-Conflua-Session-Id", "spoofed-session")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers().get("set-cookie").is_none());
    assert_eq!(
        res.headers()
            .get("x-conflua-active-agents")
            .and_then(|v| v.to_str().ok()),
        Some("3")
    );
    assert_eq!(
        res.headers()
            .get("x-conflua-total-count")
            .and_then(|v| v.to_str().ok()),
        Some("42")
    );
    assert_eq!(
        res.headers()
            .get("cross-origin-resource-policy")
            .and_then(|v| v.to_str().ok()),
        Some("same-origin")
    );
    assert_eq!(res.text().await.unwrap(), "ok");

    // 6. Image response enforces nosniff + Cache-Control: private, max-age=0, must-revalidate
    let img = client
        .get(format!(
            "{base_url}/api/channel/c1/image/img1?device=pc-home-01&page=2"
        ))
        .header(
            "Cookie",
            format!("{GRANT_COOKIE_PREFIX}pc-home-01=tok_real_grant"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(img.status(), StatusCode::OK);
    assert_eq!(
        img.headers()
            .get("x-content-type-options")
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        img.headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("private, max-age=0, must-revalidate")
    );

    pc_task.abort();
    reg.close_all();
    srv_handle.abort();
}

#[tokio::test]
async fn large_upload_preserves_grant_revoked_and_early_response() {
    let (base_url, reg, mut pc_ws, srv_handle) = start_mock_proxy(Duration::from_secs(2)).await;

    let pc_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = pc_ws.next().await {
            let TungMsg::Binary(raw) = msg else { continue };
            let Ok(f) = decode_frame(&raw) else { continue };
            if f.frame_type != FrameType::HttpReqHead {
                continue;
            }
            let head: HttpReqHeadPayload = decode_json_payload(&f).unwrap();
            if head.path.contains("/revoked-upload") {
                let reset = encode_json_frame(
                    FrameType::StreamReset,
                    f.stream_id,
                    FLAG_FIN,
                    &StreamResetPayload {
                        code: ErrorCode::GrantRevoked.as_str().to_string(),
                        reason: Some("Device authorization revoked".to_string()),
                    },
                )
                .unwrap();
                let _ = pc_ws.send(TungMsg::Binary(reset.into())).await;
            } else if head.path.contains("/early-413") {
                let rh = encode_json_frame(
                    FrameType::HttpRespHead,
                    f.stream_id,
                    FLAG_NONE,
                    &HttpRespHeadPayload {
                        status: 413,
                        grant_id: "grant-1".to_string(),
                        headers: vec![vec![
                            "Content-Type".to_string(),
                            "application/json".to_string(),
                        ]],
                    },
                )
                .unwrap();
                let rb = encode_frame(
                    FrameType::HttpRespBody,
                    f.stream_id,
                    FLAG_FIN,
                    br#"{"detail":"too large"}"#,
                );
                let _ = pc_ws.send(TungMsg::Binary(rh.into())).await;
                let _ = pc_ws.send(TungMsg::Binary(rb.into())).await;
            }
        }
    });

    let client = test_client();
    let payload = vec![b'A'; 1_050_952]; // strictly > 512 KiB stream window

    // 1. Revoked grant on >512KB upload returns 401 grant_revoked (not 503 device_offline).
    let resp = client
        .post(format!("{base_url}/api/channel/c1/revoked-upload"))
        .header("Origin", &base_url)
        .header("Content-Type", "multipart/form-data; boundary=test")
        .header(DEVICE_HEADER, "pc-home-01")
        .header(
            "Cookie",
            format!("{GRANT_COOKIE_PREFIX}pc-home-01=tok_revoked"),
        )
        .body(payload.clone())
        .send()
        .await
        .expect("revoked upload");
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    let err_body: ErrorBody = resp.json().await.expect("error json");
    assert_eq!(err_body.code, ErrorCode::GrantRevoked);

    // 2. Early HTTP 413 response from PC stops uploading and returns PC's status & body.
    let early = client
        .post(format!("{base_url}/api/channel/c1/early-413"))
        .header("Origin", &base_url)
        .header("Content-Type", "multipart/form-data; boundary=test")
        .header(DEVICE_HEADER, "pc-home-01")
        .header("Cookie", format!("{GRANT_COOKIE_PREFIX}pc-home-01=tok_ok"))
        .body(payload)
        .send()
        .await
        .expect("early upload");
    assert_eq!(early.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(early.text().await.unwrap(), r#"{"detail":"too large"}"#);

    pc_task.abort();
    reg.close_all();
    srv_handle.abort();
}

#[tokio::test]
async fn large_upload_timeout_sends_stream_reset_to_pc() {
    let (base_url, reg, mut pc_ws, srv_handle) = start_mock_proxy(Duration::from_millis(250)).await;
    let (head_tx, mut head_rx) = tokio::sync::mpsc::channel::<u32>(4);
    let (reset_tx, mut reset_rx) = tokio::sync::mpsc::channel::<u32>(4);

    let pc_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = pc_ws.next().await {
            let TungMsg::Binary(raw) = msg else { continue };
            let Ok(f) = decode_frame(&raw) else { continue };
            match f.frame_type {
                FrameType::HttpReqHead => {
                    let _ = head_tx.try_send(f.stream_id);
                    // Intentionally do not replenish window -> Gate blocks until timeout.
                }
                FrameType::StreamReset => {
                    let _ = reset_tx.try_send(f.stream_id);
                }
                _ => {}
            }
        }
    });

    let client = test_client();
    let payload = vec![b'B'; 1_050_952];
    let resp = client
        .post(format!("{base_url}/api/channel/c1/stalled-upload"))
        .header("Origin", &base_url)
        .header("Content-Type", "multipart/form-data; boundary=test")
        .header(DEVICE_HEADER, "pc-home-01")
        .header("Cookie", format!("{GRANT_COOKIE_PREFIX}pc-home-01=tok_ok"))
        .body(payload)
        .send()
        .await
        .expect("stalled upload");
    assert_eq!(resp.status(), StatusCode::GATEWAY_TIMEOUT);
    let err_body: ErrorBody = resp.json().await.expect("error json");
    assert_eq!(err_body.code, ErrorCode::UpstreamTimeout);

    let head_stream_id = tokio::time::timeout(Duration::from_secs(2), head_rx.recv())
        .await
        .expect("head timeout")
        .expect("head id");
    let reset_stream_id = tokio::time::timeout(Duration::from_secs(2), reset_rx.recv())
        .await
        .expect("reset timeout")
        .expect("reset id");
    assert_eq!(reset_stream_id, head_stream_id);

    pc_task.abort();
    reg.close_all();
    srv_handle.abort();
}

#[tokio::test]
async fn large_upload_client_cancel_sends_stream_reset_to_pc() {
    let (base_url, reg, mut pc_ws, srv_handle) = start_mock_proxy(Duration::from_secs(5)).await;
    let (head_tx, mut head_rx) = tokio::sync::mpsc::channel::<u32>(4);
    let (reset_tx, mut reset_rx) = tokio::sync::mpsc::channel::<u32>(4);

    let pc_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = pc_ws.next().await {
            let TungMsg::Binary(raw) = msg else { continue };
            let Ok(f) = decode_frame(&raw) else { continue };
            match f.frame_type {
                FrameType::HttpReqHead => {
                    let _ = head_tx.try_send(f.stream_id);
                }
                FrameType::StreamReset => {
                    let _ = reset_tx.try_send(f.stream_id);
                }
                _ => {}
            }
        }
    });

    let client = test_client();
    let payload = vec![b'C'; 1_050_952];
    let req_url = format!("{base_url}/api/channel/c1/cancel-upload");
    let origin = base_url.clone();
    let req_task = tokio::spawn(async move {
        let _ = client
            .post(req_url)
            .header("Origin", origin)
            .header("Content-Type", "multipart/form-data; boundary=test")
            .header(DEVICE_HEADER, "pc-home-01")
            .header("Cookie", format!("{GRANT_COOKIE_PREFIX}pc-home-01=tok_ok"))
            .body(payload)
            .send()
            .await;
    });

    let head_stream_id = tokio::time::timeout(Duration::from_secs(2), head_rx.recv())
        .await
        .expect("head timeout")
        .expect("head id");
    tokio::time::sleep(Duration::from_millis(50)).await;
    req_task.abort();

    let reset_stream_id = tokio::time::timeout(Duration::from_secs(2), reset_rx.recv())
        .await
        .expect("PC never received StreamReset after client cancel")
        .expect("reset id");
    assert_eq!(reset_stream_id, head_stream_id);

    pc_task.abort();
    reg.close_all();
    srv_handle.abort();
}

#[tokio::test]
async fn idle_streaming_response_drop_sends_stream_reset_immediately_and_frees_slot() {
    let (base_url, reg, mut pc_ws, srv_handle) = start_mock_proxy(Duration::from_secs(10)).await;
    let (head_tx, mut head_rx) = tokio::sync::mpsc::channel::<u32>(4);
    let (reset_tx, mut reset_rx) = tokio::sync::mpsc::channel::<u32>(4);

    let pc_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = pc_ws.next().await {
            let TungMsg::Binary(raw) = msg else { continue };
            let Ok(f) = decode_frame(&raw) else { continue };
            match f.frame_type {
                FrameType::HttpReqHead => {
                    let _ = head_tx.try_send(f.stream_id);
                    // Reply with open streaming response head (e.g. SSE) and remain silent.
                    let head = encode_json_frame(
                        FrameType::HttpRespHead,
                        f.stream_id,
                        FLAG_NONE,
                        &HttpRespHeadPayload {
                            status: 200,
                            grant_id: "g_sse".to_string(),
                            headers: vec![vec![
                                "content-type".to_string(),
                                "text/event-stream".to_string(),
                            ]],
                        },
                    )
                    .unwrap();
                    let _ = pc_ws.send(TungMsg::Binary(head.into())).await;
                }
                FrameType::StreamReset => {
                    let _ = reset_tx.try_send(f.stream_id);
                }
                _ => {}
            }
        }
    });

    let client = test_client();
    let resp = client
        .get(format!("{base_url}/api/channel/c1/events"))
        .header(DEVICE_HEADER, "pc-home-01")
        .header("Cookie", format!("{GRANT_COOKIE_PREFIX}pc-home-01=tok_ok"))
        .send()
        .await
        .expect("sse open");
    assert_eq!(resp.status(), StatusCode::OK);

    let stream_id = tokio::time::timeout(Duration::from_secs(2), head_rx.recv())
        .await
        .expect("head timeout")
        .expect("head stream id");

    // Drop the idle response stream; Gate must detect tx.closed() well before the 10s timeout.
    drop(resp);

    let reset_stream_id = tokio::time::timeout(Duration::from_secs(2), reset_rx.recv())
        .await
        .expect("expected immediate StreamReset after dropping idle response stream")
        .expect("reset stream id");
    assert_eq!(reset_stream_id, stream_id);

    // Wait briefly for pump_stream.close() and verify all stream slots are released.
    let sess = reg.get("pc-home-01").expect("session");
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut handles = Vec::new();
    for _ in 0..conflua_protocol::MAX_CONCURRENT_STREAMS {
        handles.push(sess.open_stream().expect("no leaked stream slots"));
    }
    for h in handles {
        h.close();
    }

    pc_task.abort();
    reg.close_all();
    srv_handle.abort();
}

#[tokio::test]
async fn ws_open_client_cancel_sends_stream_reset_and_frees_slot() {
    let (base_url, reg, mut pc_ws, srv_handle) = start_mock_proxy(Duration::from_secs(10)).await;
    let (open_tx, mut open_rx) = tokio::sync::mpsc::channel::<u32>(4);
    let (reset_tx, mut reset_rx) = tokio::sync::mpsc::channel::<u32>(4);

    let pc_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = pc_ws.next().await {
            let TungMsg::Binary(raw) = msg else { continue };
            let Ok(f) = decode_frame(&raw) else { continue };
            match f.frame_type {
                FrameType::WsOpen => {
                    let _ = open_tx.try_send(f.stream_id);
                    // Stall without replying WsOpened while browser aborts.
                }
                FrameType::StreamReset => {
                    let _ = reset_tx.try_send(f.stream_id);
                }
                _ => {}
            }
        }
    });

    let ws_url = format!(
        "{}/api/channel/c1/event/stream?device=pc-home-01",
        base_url.replace("http://", "ws://")
    );
    let ws_req = tokio_tungstenite::tungstenite::http::Request::builder()
        .uri(&ws_url)
        .header("Host", base_url.trim_start_matches("http://"))
        .header("Origin", &base_url)
        .header("Cookie", format!("{GRANT_COOKIE_PREFIX}pc-home-01=tok_ok"))
        .header("Upgrade", "websocket")
        .header("Connection", "Upgrade")
        .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
        .header("Sec-WebSocket-Version", "13")
        .body(())
        .unwrap();
    let ws_task = tokio::spawn(async move {
        let _ = tokio_tungstenite::connect_async(ws_req).await;
    });

    let opened_id = tokio::time::timeout(Duration::from_secs(2), open_rx.recv())
        .await
        .expect("WsOpen timeout")
        .expect("opened id");
    tokio::time::sleep(Duration::from_millis(50)).await;
    ws_task.abort();

    let reset_id = tokio::time::timeout(Duration::from_secs(2), reset_rx.recv())
        .await
        .expect("expected StreamReset when WS handshake client cancels")
        .expect("reset id");
    assert_eq!(reset_id, opened_id);

    let sess = reg.get("pc-home-01").expect("session");
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut handles = Vec::new();
    for _ in 0..conflua_protocol::MAX_CONCURRENT_STREAMS {
        handles.push(sess.open_stream().expect("no leaked WS handshake slot"));
    }
    for h in handles {
        h.close();
    }

    pc_task.abort();
    reg.close_all();
    srv_handle.abort();
}

#[tokio::test]
async fn ws_proxy_immediate_close_releases_stream_slots_with_latched_cancel() {
    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-ws-race".to_string(),
            "sec_ws_race".to_string(),
        )]))
        .await
        .expect("store"),
    );
    let reg = Registry::new(
        store as Arc<dyn DeviceVerifier>,
        RegistryConfig {
            heartbeat_interval: Duration::from_secs(30),
            heartbeat_timeout: Duration::from_secs(5),
            max_concurrent_streams: 2,
            ..Default::default()
        },
        None,
    );
    let mut cfg = GateConfig::default();
    cfg.allow_insecure_http = true;
    cfg.upstream_timeout = Duration::from_secs(3);
    cfg.validate().unwrap();

    let proxy = Arc::new(ProxyHandler::new(cfg, Arc::clone(&reg)));
    let reg_router = Arc::clone(&reg);
    let app = axum::Router::new()
        .route(
            "/tunnel/v1",
            axum::routing::get(move |ws: axum::extract::ws::WebSocketUpgrade| {
                let r = Arc::clone(&reg_router);
                async move { r.handle_tunnel(ws, None) }
            }),
        )
        .fallback(move |req: axum::http::Request<axum::body::Body>| {
            let p = Arc::clone(&proxy);
            async move {
                let host = req
                    .headers()
                    .get("host")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                p.handle(req, None, false, &host).await
            }
        });
    let (base_url, srv_handle) = spawn_router(app).await;
    let (mut pc_ws, ok_frame) = connect_mock_pc(&base_url, "pc-ws-race", "sec_ws_race").await;
    assert_eq!(ok_frame.frame_type, FrameType::AuthOk);

    // PC immediately replies WsOpened + WsClose back-to-back to exercise early-exit cancel latching.
    let pc_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = pc_ws.next().await {
            let TungMsg::Binary(raw) = msg else { continue };
            let Ok(f) = decode_frame(&raw) else { continue };
            if f.frame_type == FrameType::WsOpen {
                let opened = encode_json_frame(
                    FrameType::WsOpened,
                    f.stream_id,
                    FLAG_NONE,
                    &conflua_protocol::WsOpenedPayload {
                        grant_id: "g_ws".to_string(),
                    },
                )
                .unwrap();
                let closed = encode_json_frame(
                    FrameType::WsClose,
                    f.stream_id,
                    FLAG_FIN,
                    &conflua_protocol::WsClosePayload {
                        code: 1000,
                        reason: "immediate-close".to_string(),
                    },
                )
                .unwrap();
                let _ = pc_ws.send(TungMsg::Binary(opened.into())).await;
                let _ = pc_ws.send(TungMsg::Binary(closed.into())).await;
            }
        }
    });

    // 10 sequential rapid cycles against max_concurrent_streams=2 would exhaust slots on cycle 3
    // if any pump_proxied_ws task hung due to a lost wakeup.
    let ws_url = format!(
        "{}/api/channel/c1/event/stream?device=pc-ws-race",
        base_url.replace("http://", "ws://")
    );
    for _ in 0..10 {
        let ws_req = tokio_tungstenite::tungstenite::http::Request::builder()
            .uri(&ws_url)
            .header("Host", base_url.trim_start_matches("http://"))
            .header("Origin", &base_url)
            .header("Cookie", format!("{GRANT_COOKIE_PREFIX}pc-ws-race=tok_ok"))
            .header("Upgrade", "websocket")
            .header("Connection", "Upgrade")
            .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
            .header("Sec-WebSocket-Version", "13")
            .body(())
            .unwrap();
        let (mut browser_ws, _) = tokio::time::timeout(
            Duration::from_secs(2),
            tokio_tungstenite::connect_async(ws_req),
        )
        .await
        .expect("browser ws connect timeout")
        .expect("browser ws connect ok");
        while let Some(item) = tokio::time::timeout(Duration::from_secs(2), browser_ws.next())
            .await
            .expect("browser ws close timeout")
        {
            if matches!(item, Ok(TungMsg::Close(_)) | Err(_)) {
                break;
            }
        }
    }

    let sess = reg.get("pc-ws-race").expect("session");
    tokio::time::sleep(Duration::from_millis(50)).await;
    let s1 = sess.open_stream().expect("slot 1 free");
    let s2 = sess.open_stream().expect("slot 2 free");
    s1.close();
    s2.close();

    pc_task.abort();
    reg.close_all();
    srv_handle.abort();
}
