use axum::extract::Extension;
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{Duration, Utc};
use conflua_remote::{
    build_pairing_proof_message, decode_frame, decode_json_payload, encode_frame,
    encode_json_frame, format_rfc3339_utc, generate_ecdsa_p256_keypair, hash_token,
    is_virtual_interface_name, normalize_peer_origin, peer_url, private_key_from_pkcs8_pem,
    private_key_to_pkcs8_pem, public_key_fingerprint, relay_headers, sign_payload,
    verify_device_auth_signature, verify_pairing_proof, verify_signature, AccessMode,
    ConnectionStatus, CreatePeerRequest, DeviceIdentityStore, FrameType, InProcessHttpHandler,
    PeerStatus, RemoteAccessError, RemoteAccessManager, RemoteAccessStore, RemoteInstanceConfig,
    RemoteRequestContext, SaveLanConfigRequest, SaveRemoteConfigRequest, SlidingWindowRateLimiter,
    StreamFlowWindow, StreamGrantVerifier, TowerHttpHandler, TunnelOptions, TunnelStreamMux,
    FLAG_FIN, FLAG_NONE, HEADER_SIZE_BYTES, VERSION,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::fs;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

#[test]
fn ecdsa_p256_pem_roundtrip_and_python_device_json_compat() {
    let (pub_b64, priv_b64) = generate_ecdsa_p256_keypair().expect("keygen");
    let pem = private_key_to_pkcs8_pem(&priv_b64).expect("to pem");
    assert!(pem.starts_with("-----BEGIN PRIVATE KEY-----"));
    let roundtrip_priv = private_key_from_pkcs8_pem(&pem).expect("from pem");
    assert_eq!(roundtrip_priv, priv_b64);

    let tmp = TempDir::new().expect("tempdir");
    let device_path = tmp.path().join("device.json");
    let python_json = json!({
        "version": 1,
        "deviceId": "my-mac-0123abcd",
        "deviceSecret": "secret-token-value-123456",
        "keyAlgorithm": "ecdsa-p256",
        "publicKey": pub_b64,
        "privateKey": priv_b64,
        "createdAt": "2026-12-28T01:00:00Z",
        "updatedAt": "2026-12-28T01:00:00Z"
    });
    fs::write(
        &device_path,
        serde_json::to_string_pretty(&python_json).unwrap(),
    )
    .unwrap();

    let store = DeviceIdentityStore::new(&device_path);
    let loaded = store.load().expect("load python device.json");
    assert_eq!(loaded.device_id, "my-mac-0123abcd");
    assert_eq!(loaded.public_key, pub_b64);

    let now = Utc::now();
    let issued_at = format_rfc3339_utc(now);
    let (sig, ts) = loaded
        .sign_pairing_proof("srv-pc-12345678", AccessMode::Gate, Some(&issued_at))
        .expect("sign proof");
    let fp = verify_pairing_proof(
        "srv-pc-12345678",
        AccessMode::Gate,
        &loaded.device_id,
        "ecdsa-p256",
        &loaded.public_key,
        &sig,
        &ts,
        now,
    )
    .expect("verify proof");
    assert_eq!(fp, public_key_fingerprint(&pub_b64).unwrap());

    // Tampered message & wrong server id must fail.
    let bad_msg =
        build_pairing_proof_message("other-srv", AccessMode::Gate, &loaded.device_id, &ts);
    assert!(!verify_signature(
        &loaded.public_key,
        bad_msg.as_bytes(),
        &sig
    ));
    assert!(verify_pairing_proof(
        "other-srv",
        AccessMode::Gate,
        &loaded.device_id,
        "ecdsa-p256",
        &loaded.public_key,
        &sig,
        &ts,
        now,
    )
    .is_err());

    // Expired timestamp (> 300s skew) must fail.
    let old_ts = format_rfc3339_utc(now - Duration::seconds(400));
    let old_sig = sign_payload(
        &priv_b64,
        build_pairing_proof_message(
            "srv-pc-12345678",
            AccessMode::Gate,
            &loaded.device_id,
            &old_ts,
        )
        .as_bytes(),
    )
    .unwrap();
    assert!(verify_pairing_proof(
        "srv-pc-12345678",
        AccessMode::Gate,
        &loaded.device_id,
        "ecdsa-p256",
        &loaded.public_key,
        &old_sig,
        &old_ts,
        now,
    )
    .is_err());

    // Auth challenge signature check.
    let chl_sig = loaded
        .sign_auth_challenge("chl_1", "nonce_abc", "srv-pc-12345678", AccessMode::Lan)
        .unwrap();
    assert!(verify_device_auth_signature(
        &loaded.public_key,
        "chl_1",
        "nonce_abc",
        "srv-pc-12345678",
        AccessMode::Lan,
        &loaded.device_id,
        &chl_sig,
    ));
    assert!(!verify_device_auth_signature(
        &loaded.public_key,
        "chl_1",
        "wrong_nonce",
        "srv-pc-12345678",
        AccessMode::Lan,
        &loaded.device_id,
        &chl_sig,
    ));

    // Corrupt/mismatched keypair gets repaired while keeping deviceId/deviceSecret.
    let (other_pub, _) = generate_ecdsa_p256_keypair().unwrap();
    let mismatch = json!({
        "version": 1,
        "deviceId": "my-mac-0123abcd",
        "deviceSecret": "secret-token-value-123456",
        "keyAlgorithm": "ecdsa-p256",
        "publicKey": other_pub,
        "privateKey": priv_b64,
    });
    fs::write(&device_path, serde_json::to_string(&mismatch).unwrap()).unwrap();
    let repaired = store.load().expect("repair");
    assert_eq!(repaired.device_id, "my-mac-0123abcd");
    assert_eq!(repaired.device_secret, "secret-token-value-123456");
    assert_ne!(repaired.public_key, other_pub);
}

#[test]
fn protocol_wire_format_matches_go_big_endian_header() {
    let raw = encode_json_frame(
        FrameType::HttpReqHead,
        42,
        FLAG_FIN,
        &json!({"method": "GET", "path": "/api/health"}),
    )
    .expect("encode");
    assert_eq!(raw[0], VERSION);
    assert_eq!(raw[1], FrameType::HttpReqHead as u8);
    assert_eq!(u32::from_be_bytes([raw[2], raw[3], raw[4], raw[5]]), 42);
    assert_eq!(u16::from_be_bytes([raw[6], raw[7]]), FLAG_FIN);
    assert!(raw.len() > HEADER_SIZE_BYTES);

    let decoded = decode_frame(&raw).expect("decode");
    assert_eq!(decoded.frame_type, FrameType::HttpReqHead);
    assert_eq!(decoded.stream_id, 42);
    assert!(decoded.is_fin());
    let payload = decode_json_payload(&decoded).expect("json");
    assert_eq!(
        payload.get("path").and_then(Value::as_str),
        Some("/api/health")
    );

    assert!(decode_frame(&[1, 2, 3]).is_err());
    assert!(decode_frame(&[99, 1, 0, 0, 0, 0, 0, 0]).is_err());
}

#[tokio::test]
async fn remote_access_db_migrates_v1_and_persists_grants_and_peers() {
    let tmp = TempDir::new().expect("tempdir");
    let db_path = tmp.path().join("remote_access.db");

    // Seed a legacy v1 SQLite database using instance_id and missing access_mode/client_device_id.
    {
        let opts = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true);
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .expect("seed pool");
        sqlx::query(
            "CREATE TABLE remote_device_grants (
                grant_id TEXT PRIMARY KEY,
                instance_id TEXT NOT NULL,
                device_label TEXT NOT NULL,
                fingerprint TEXT NOT NULL,
                token_hash TEXT NOT NULL,
                created_at TEXT NOT NULL,
                first_used_at TEXT,
                last_seen_at TEXT,
                revoked_at TEXT
            )",
        )
        .execute(&pool)
        .await
        .unwrap();
        let now_str = format_rfc3339_utc(Utc::now());
        sqlx::query("INSERT INTO remote_device_grants VALUES (?, ?, ?, ?, ?, ?, NULL, NULL, NULL)")
            .bind("grant_legacy")
            .bind("srv-legacy-01")
            .bind("Old Phone")
            .bind("0123456789abcdef")
            .bind(hash_token("legacy-raw-token"))
            .bind(&now_str)
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
    }

    let store = RemoteAccessStore::open(&db_path, None, None)
        .await
        .expect("open & migrate");
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(version, 2);

    // Existing legacy grant must verify seamlessly as gate mode!
    let verified = store
        .verify_grant_token(
            "srv-legacy-01",
            &hash_token("legacy-raw-token"),
            Utc::now(),
            60.0,
            AccessMode::Gate,
        )
        .await
        .expect("query")
        .expect("legacy grant valid");
    assert_eq!(verified.grant_id, "grant_legacy");
    assert!(verified.first_used_at.is_some());

    // Revoke grant & trusted device together.
    let (pub_b64, _) = generate_ecdsa_p256_keypair().unwrap();
    store
        .approve_device_grant(
            "grant_new",
            "srv-legacy-01",
            "Phone",
            "fp1234567890abcd",
            &hash_token("new-token"),
            Utc::now(),
            AccessMode::Lan,
            Some("client-phone-1"),
            Some("ecdsa-p256"),
            Some(&pub_b64),
        )
        .await
        .unwrap();
    let (revoked, all) = store
        .revoke_grant_and_device("grant_new", Utc::now())
        .await
        .unwrap();
    assert!(revoked.is_some());
    assert_eq!(all.len(), 1);
    assert!(store
        .get_trusted_device("client-phone-1")
        .await
        .unwrap()
        .unwrap()
        .revoked_at
        .is_some());

    // Peer DHCP /24 merge and optimistic conflict check.
    let req1 = CreatePeerRequest::new(
        AccessMode::Lan,
        "http://192.168.1.10:9082",
        "peer-pc-1111",
        "Office PC",
    )
    .unwrap();
    let p1 = store.upsert_peer(&req1, "", None).await.unwrap();
    let req2 = CreatePeerRequest::new(
        AccessMode::Lan,
        "http://192.168.1.25:9082",
        "peer-pc-1111",
        "",
    )
    .unwrap();
    let p2 = store.upsert_peer(&req2, "", None).await.unwrap();
    assert_eq!(p1.target_id, p2.target_id);
    assert_eq!(p2.base_url, "http://192.168.1.25:9082");
    assert_eq!(p2.label, "Office PC");

    let auth_p = store
        .save_peer_access(
            &p2,
            "peer-pc-1111",
            PeerStatus::Authorized,
            Some("g1"),
            Some("t1"),
            None,
        )
        .await
        .unwrap();
    assert_eq!(auth_p.status, PeerStatus::Authorized);
    // Stale previous snapshot must trigger conflict.
    assert!(matches!(
        store
            .save_peer_access(
                &p2,
                "peer-pc-1111",
                PeerStatus::Revoked,
                Some("g1"),
                None,
                None
            )
            .await,
        Err(RemoteAccessError::PeerConflict(_))
    ));
}

#[tokio::test]
async fn pairing_rate_limit_lan_gate_and_silent_auth_exchange() {
    let tmp = TempDir::new().expect("tempdir");
    let mgr = RemoteAccessManager::open(tmp.path(), None, 60.0)
        .await
        .expect("manager");
    let app = Router::new().route(
        "/api/whoami",
        get(|ext: Option<Extension<RemoteRequestContext>>| async move {
            let mode = ext
                .map(|e| e.0.access_mode.as_str().to_string())
                .unwrap_or_else(|| "local".to_string());
            Json(json!({ "mode": mode }))
        }),
    );
    mgr.attach_router(app, TunnelOptions::default());
    mgr.save_lan_config(
        SaveLanConfigRequest {
            enabled: Some(true),
            port: Some(19082),
            host: Some("127.0.0.1".to_string()),
            interfaces: None,
        },
        Some(&[]),
    )
    .await
    .unwrap();

    // Sliding window rate limiter blocks 11th attempt.
    let limiter = SlidingWindowRateLimiter::new(10, 60);
    let now = Utc::now();
    for _ in 0..10 {
        assert!(limiter.allow("192.168.1.5", now));
    }
    assert!(!limiter.allow("192.168.1.5", now));
    assert!(limiter.allow("192.168.1.5", now + Duration::seconds(61)));

    // LAN broker single-use claim flow (using manager's shared broker).
    let broker = mgr.lan_broker();
    let (pub_b64, priv_b64) = generate_ecdsa_p256_keypair().unwrap();
    let sid = mgr.get_config().server_device_id;
    let issued_at = format_rfc3339_utc(now);
    let proof = sign_payload(
        &priv_b64,
        build_pairing_proof_message(&sid, AccessMode::Lan, "client-laptop-1", &issued_at)
            .as_bytes(),
    )
    .unwrap();
    let claim_secret = "a".repeat(40);
    let created = broker
        .create_ticket(
            &mgr,
            "192.168.1.50",
            "test-agent",
            "Laptop",
            &claim_secret,
            Some("client-laptop-1".to_string()),
            Some("ecdsa-p256".to_string()),
            Some(pub_b64.clone()),
            Some(proof),
            Some(issued_at),
            Some(public_key_fingerprint(&pub_b64).unwrap()),
            now,
        )
        .expect("create ticket");
    let req_id = created["requestId"].as_str().unwrap().to_string();
    let code = created["confirmCode"].as_str().unwrap();
    assert_eq!(code.len(), 6);
    assert!(code.bytes().all(|b| b.is_ascii_digit()));

    // Wrong claim secret fails with 410.
    assert!(broker
        .lookup_or_claim(&req_id, "wrong", false, now)
        .is_err());

    let approved = mgr.approve_pairing(&req_id).await.expect("approve");
    assert!(approved.approved);
    let (claimed_json, token_opt) = broker
        .lookup_or_claim(&req_id, &claim_secret, true, now)
        .expect("claim");
    assert_eq!(claimed_json["status"], "claimed");
    let grant_token = token_opt.expect("token");
    // Second claim must fail.
    assert!(broker
        .lookup_or_claim(&req_id, &claim_secret, true, now)
        .is_err());

    // Verify LAN router blocks /local/* and unauthenticated /api/*, allows valid Bearer token.
    let lan_router = mgr.lan_router().expect("lan router");
    let lan_handler = TowerHttpHandler(lan_router);

    let local_req = axum::http::Request::builder()
        .uri("/local/remote-access/state")
        .body(axum::body::Body::empty())
        .unwrap();
    assert_eq!(
        lan_handler.handle(local_req).await.status(),
        StatusCode::FORBIDDEN
    );

    let unauth_req = axum::http::Request::builder()
        .uri("/api/whoami")
        .body(axum::body::Body::empty())
        .unwrap();
    assert_eq!(
        lan_handler.handle(unauth_req).await.status(),
        StatusCode::UNAUTHORIZED
    );

    let auth_req = axum::http::Request::builder()
        .uri("/api/whoami")
        .header(header::AUTHORIZATION, format!("Bearer {grant_token}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let auth_resp = lan_handler.handle(auth_req).await;
    assert_eq!(auth_resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(auth_resp.into_body(), 1024)
        .await
        .unwrap();
    let val: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(val["mode"], "lan");

    // Verify silent ECDSA device auth challenge -> exchange -> replay rejection over LAN router.
    let chl_req = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/lan/auth/challenge")
        .header(header::CONTENT_TYPE, "application/json")
        .body(axum::body::Body::from(
            json!({ "clientDeviceId": "client-laptop-1" }).to_string(),
        ))
        .unwrap();
    let chl_resp = lan_handler.handle(chl_req).await;
    assert_eq!(chl_resp.status(), StatusCode::OK);
    let chl_bytes = axum::body::to_bytes(chl_resp.into_body(), 2048)
        .await
        .unwrap();
    let chl_json: Value = serde_json::from_slice(&chl_bytes).unwrap();
    let chl_id = chl_json["challengeId"].as_str().unwrap();
    let nonce = chl_json["nonce"].as_str().unwrap();

    let ex_msg = conflua_remote::build_device_auth_message(
        chl_id,
        nonce,
        &sid,
        AccessMode::Lan,
        "client-laptop-1",
    );
    let ex_sig = sign_payload(&priv_b64, ex_msg.as_bytes()).unwrap();
    let ex_req = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/lan/auth/exchange")
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-conflua-claim-format", "token")
        .body(axum::body::Body::from(
            json!({
                "challengeId": chl_id,
                "clientDeviceId": "client-laptop-1",
                "signature": ex_sig
            })
            .to_string(),
        ))
        .unwrap();
    let ex_resp = lan_handler.handle(ex_req).await;
    assert_eq!(ex_resp.status(), StatusCode::OK);
    let ex_bytes = axum::body::to_bytes(ex_resp.into_body(), 2048)
        .await
        .unwrap();
    let ex_json: Value = serde_json::from_slice(&ex_bytes).unwrap();
    assert_eq!(ex_json["status"], "authorized");
    assert!(!ex_json["grantToken"].as_str().unwrap().is_empty());

    // Reusing the same single-use challenge must fail with 410.
    let replay_req = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/lan/auth/exchange")
        .header(header::CONTENT_TYPE, "application/json")
        .body(axum::body::Body::from(
            json!({
                "challengeId": chl_id,
                "clientDeviceId": "client-laptop-1",
                "signature": ex_sig
            })
            .to_string(),
        ))
        .unwrap();
    assert_eq!(
        lan_handler.handle(replay_req).await.status(),
        StatusCode::GONE
    );

    mgr.close().await;
}

struct StaticVerifier {
    grant: Option<conflua_remote::DeviceGrant>,
}
impl StreamGrantVerifier for StaticVerifier {
    fn verify_gate_grant(
        &self,
        _server_device_id: String,
        grant_token: String,
    ) -> Pin<Box<dyn std::future::Future<Output = Option<conflua_remote::DeviceGrant>> + Send + '_>>
    {
        let out = (grant_token == "ok-token")
            .then(|| self.grant.clone())
            .flatten();
        Box::pin(async move { out })
    }
}

#[tokio::test]
async fn stream_mux_concurrent_dispatch_flow_control_and_revocation() {
    let window = StreamFlowWindow::new(4);
    assert_eq!(window.acquire(10).await, Some(4));
    let w2 = window.clone();
    let waiter = tokio::spawn(async move { w2.acquire(5).await });
    tokio::task::yield_now().await;
    window.replenish(10);
    assert_eq!(waiter.await.unwrap(), Some(5));

    let app = Router::new()
        .route(
            "/api/echo",
            post(|body: String| async move {
                Response::builder()
                    .status(200)
                    .header(header::SET_COOKIE, "secret=1")
                    .header(header::CONTENT_TYPE, "text/plain")
                    .body(axum::body::Body::from(format!("echo:{body}")))
                    .unwrap()
            }),
        )
        .route(
            "/api/slow",
            get(|| async move {
                tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                "done"
            }),
        );

    type RecordedFrames = Arc<Mutex<Vec<(bool, Vec<u8>)>>>;
    let frames: RecordedFrames = Arc::new(Mutex::new(Vec::new()));
    let frames_clone = Arc::clone(&frames);
    let send_fn = Arc::new(move |ctrl: bool, data: Vec<u8>| {
        frames_clone.lock().unwrap().push((ctrl, data));
    });

    let grant = conflua_remote::DeviceGrant {
        grant_id: "grant_mux".to_string(),
        server_device_id: "srv-1234".to_string(),
        access_mode: AccessMode::Gate,
        device_label: "Browser".to_string(),
        fingerprint: "abcd".to_string(),
        created_at: Utc::now(),
        first_used_at: None,
        last_seen_at: None,
        revoked_at: None,
        client_device_id: None,
    };
    let mux = TunnelStreamMux::new(
        Arc::new(TowerHttpHandler(app)),
        Arc::new(StaticVerifier { grant: Some(grant) }),
        send_fn,
    );

    // 4 concurrent echo requests.
    for stream_id in 1..=4u32 {
        let head = decode_frame(
            &encode_json_frame(
                FrameType::HttpReqHead,
                stream_id,
                FLAG_NONE,
                &json!({
                    "method": "POST",
                    "path": "/api/echo",
                    "query": "",
                    "headers": [],
                    "grantToken": "ok-token"
                }),
            )
            .unwrap(),
        )
        .unwrap();
        mux.open_http_stream(&head, "srv-1234");
        let body = decode_frame(&encode_frame(
            FrameType::HttpReqBody,
            stream_id,
            FLAG_FIN,
            format!("msg-{stream_id}").as_bytes(),
        ))
        .unwrap();
        mux.feed_http_body(&body).await;
    }

    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    {
        let recorded = frames.lock().unwrap();
        for stream_id in 1..=4u32 {
            let mut saw_head = false;
            let mut body_acc = Vec::new();
            let mut saw_fin = false;
            for (_, raw) in recorded.iter() {
                let f = decode_frame(raw).unwrap();
                if f.stream_id != stream_id {
                    continue;
                }
                match f.frame_type {
                    FrameType::HttpRespHead => {
                        let json_obj = decode_json_payload(&f).unwrap();
                        assert_eq!(json_obj["status"], 200);
                        let hdrs = json_obj["headers"].as_array().unwrap();
                        // set-cookie must be stripped.
                        assert!(!hdrs.iter().any(|h| h[0] == "set-cookie"));
                        saw_head = true;
                    }
                    FrameType::HttpRespBody => {
                        body_acc.extend_from_slice(&f.payload);
                        if f.is_fin() {
                            saw_fin = true;
                        }
                    }
                    _ => {}
                }
            }
            assert!(saw_head && saw_fin);
            assert_eq!(
                String::from_utf8(body_acc).unwrap(),
                format!("echo:msg-{stream_id}")
            );
        }
    }

    // Open slow stream and revoke its grant -> must emit StreamReset + GrantRevoked.
    let slow_head = decode_frame(
        &encode_json_frame(
            FrameType::HttpReqHead,
            99,
            FLAG_FIN,
            &json!({
                "method": "GET",
                "path": "/api/slow",
                "query": "",
                "headers": [],
                "grantToken": "ok-token"
            }),
        )
        .unwrap(),
    )
    .unwrap();
    mux.open_http_stream(&slow_head, "srv-1234");
    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    mux.revoke_grant_streams("grant_mux");
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;

    let recorded = frames.lock().unwrap();
    assert!(recorded.iter().any(|(_, raw)| {
        let f = decode_frame(raw).unwrap();
        f.stream_id == 99 && f.frame_type == FrameType::StreamReset
    }));
    assert!(recorded.iter().any(|(ctrl, raw)| {
        let f = decode_frame(raw).unwrap();
        *ctrl && f.frame_type == FrameType::GrantRevoked
    }));
}

#[tokio::test]
async fn outbound_tunnel_connects_over_real_ws_and_dispatches_to_axum() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind gate");
    let addr = listener.local_addr().unwrap();

    let gate_task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut ws = tokio_tungstenite::accept_async(stream)
            .await
            .expect("ws accept");

        // Expect AUTH_HELLO
        let hello_msg = ws.next().await.unwrap().unwrap();
        let Message::Binary(hello_bytes) = hello_msg else {
            panic!("expected binary AUTH_HELLO");
        };
        let hello_frame = decode_frame(&hello_bytes).unwrap();
        assert_eq!(hello_frame.frame_type, FrameType::AuthHello);
        let hello_json = decode_json_payload(&hello_frame).unwrap();
        let sid = hello_json["serverDeviceId"].as_str().unwrap().to_string();
        assert_eq!(
            hello_json["appVersion"].as_str(),
            Some(conflua_domain::VERSION)
        );
        assert_eq!(hello_json["platform"].as_str(), Some(std::env::consts::OS));
        assert_eq!(hello_json["arch"].as_str(), Some(std::env::consts::ARCH));

        // Reply AUTH_OK
        let auth_ok = encode_json_frame(
            FrameType::AuthOk,
            0,
            FLAG_FIN,
            &json!({"serverDeviceId": sid, "generation": 1}),
        )
        .unwrap();
        ws.send(Message::Binary(auth_ok.into())).await.unwrap();

        // Send HTTP_REQ_HEAD
        let req_head = encode_json_frame(
            FrameType::HttpReqHead,
            7,
            FLAG_FIN,
            &json!({
                "requestId": "req-7",
                "method": "GET",
                "path": "/api/ping",
                "query": "",
                "headers": [],
                "grantToken": "gate-tok-7"
            }),
        )
        .unwrap();
        ws.send(Message::Binary(req_head.into())).await.unwrap();

        let mut got_status = 0u64;
        let mut body = Vec::new();
        while let Some(Ok(Message::Binary(bytes))) = ws.next().await {
            let f = decode_frame(&bytes).unwrap();
            if f.stream_id == 7 && f.frame_type == FrameType::HttpRespHead {
                got_status = decode_json_payload(&f).unwrap()["status"].as_u64().unwrap();
            } else if f.stream_id == 7 && f.frame_type == FrameType::HttpRespBody {
                body.extend_from_slice(&f.payload);
                if f.is_fin() {
                    break;
                }
            }
        }
        (got_status, String::from_utf8(body).unwrap())
    });

    let tmp = TempDir::new().expect("tempdir");
    let mgr = RemoteAccessManager::open(tmp.path(), None, 60.0)
        .await
        .unwrap();
    let app = Router::new().route("/api/ping", get(|| async { "pong-from-rust" }));
    mgr.attach_router(app, TunnelOptions::default());

    let snap = mgr
        .save_config(SaveRemoteConfigRequest {
            gate_url: format!("http://127.0.0.1:{}", addr.port()),
            server_device_id: Some("rust-pc-9999".to_string()),
            device_secret: Some("super-secret-value-123".to_string()),
            enabled: Some(false),
        })
        .await
        .unwrap();
    assert_eq!(snap.connection_status, ConnectionStatus::Disabled);

    mgr.store()
        .create_grant(
            "grant_gate_7",
            "rust-pc-9999",
            "Gate Client",
            "abcd",
            &hash_token("gate-tok-7"),
            Utc::now(),
            AccessMode::Gate,
            None,
        )
        .await
        .unwrap();

    mgr.set_enabled(true).await.unwrap();

    let (status, body) = tokio::time::timeout(std::time::Duration::from_secs(5), gate_task)
        .await
        .expect("gate timeout")
        .expect("gate join");
    assert_eq!(status, 200);
    assert_eq!(body, "pong-from-rust");

    mgr.close().await;
}

#[tokio::test]
async fn peer_proxy_relays_http_and_revokes_on_grant_error() {
    assert!(is_virtual_interface_name("docker0"));
    assert!(is_virtual_interface_name("utun3"));
    assert!(!is_virtual_interface_name("en0"));

    assert_eq!(
        normalize_peer_origin(AccessMode::Lan, "http://192.168.1.5:80/").unwrap(),
        "http://192.168.1.5"
    );
    assert!(normalize_peer_origin(AccessMode::Lan, "https://public.example.com").is_err());
    assert!(normalize_peer_origin(AccessMode::Gate, "http://gate.example.com").is_err());

    let filtered = relay_headers(
        &[
            ("Content-Type".into(), "application/json".into()),
            ("Connection".into(), "x-request-id".into()),
            ("X-Request-Id".into(), "r1".into()),
            ("Cookie".into(), "secret=1".into()),
        ],
        false,
    );
    assert_eq!(
        filtered,
        vec![("content-type".into(), "application/json".into())]
    );

    // Mock peer HTTP server.
    let mock_peer = Router::new()
        .route(
            "/api/room",
            get(|| async { Json(json!([{"id": "rm1", "name": "Demo"}])) }),
        )
        .route(
            "/api/revoked",
            get(|| async {
                (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({"code": "grant_revoked"})),
                )
                    .into_response()
            }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_peer).await;
    });

    let tmp = TempDir::new().unwrap();
    let mgr = RemoteAccessManager::open(tmp.path(), None, 60.0)
        .await
        .unwrap();
    let req = CreatePeerRequest::new(
        AccessMode::Lan,
        &format!("http://127.0.0.1:{port}"),
        "peer-srv-1",
        "Peer Box",
    )
    .unwrap();
    let peer = mgr.upsert_peer(&req, "", None).await.unwrap();
    let auth_peer = mgr
        .save_peer_access(
            &peer,
            "peer-srv-1",
            PeerStatus::Authorized,
            Some("g1"),
            Some("tok1"),
            None,
        )
        .await
        .unwrap();

    // Check peer_url blocks local/traversal paths.
    assert!(peer_url(&auth_peer, "local/desktop/shell", "", false).is_err());
    assert!(peer_url(&auth_peer, "../secret", "", false).is_err());
    assert!(peer_url(&auth_peer, "room", "", false).is_ok());

    let proxy = mgr.peer_proxy().expect("proxy");
    let ok_resp = proxy
        .forward_http(&auth_peer, Method::GET, "room", "", &[], Vec::new())
        .await
        .unwrap();
    assert_eq!(ok_resp.status, 200);
    let rooms: Value = serde_json::from_slice(&ok_resp.body).unwrap();
    assert_eq!(rooms[0]["id"], "rm1");

    // 401 grant_revoked must automatically transition peer status to Revoked in SQLite!
    let rev_resp = proxy
        .forward_http(&auth_peer, Method::GET, "revoked", "", &[], Vec::new())
        .await
        .unwrap();
    assert_eq!(rev_resp.status, 401);
    let updated = mgr.store().get_peer(&auth_peer.target_id).await.unwrap();
    assert_eq!(updated.status, PeerStatus::Revoked);
    assert!(updated.grant_token.is_none());

    // Sanity check unused import isn't needed.
    let _ = RemoteInstanceConfig::default();

    srv.abort();
    mgr.close().await;
}
