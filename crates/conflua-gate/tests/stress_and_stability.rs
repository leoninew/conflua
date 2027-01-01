//! Local stress & stability verification suite for Rust `conflua-gate` (Flow 3.3 / A03):
//! 1. >= 8 concurrent PC devices isolated connection & proxying
//! 2. 64 concurrent HTTP streaming uploads/downloads (> 512 KiB window backpressure) + 100% slot reclamation
//! 3. >= 1,000 bidirectional WebSocket burst messages (text & binary) integrity & strict FIFO ordering
//! 4. Heartbeat timeout cleanup & rapid multi-generation reconnect takeover stability

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use conflua_gate::config::GateConfig;
use conflua_gate::devices::DeviceStore;
use conflua_gate::server::GateServer;
use conflua_protocol::{
    decode_frame, decode_json_payload, encode_frame, encode_json_frame, AccessResponse,
    AccessState, AuthHelloPayload, AuthOkPayload, FrameType, HttpReqHeadPayload,
    HttpRespHeadPayload, StreamWindowPayload, WsOpenPayload, WsOpenedPayload, DEVICE_HEADER,
    FLAG_BINARY, FLAG_FIN, FLAG_NONE, GRANT_COOKIE_PREFIX, MAX_CHUNK_BYTES, MAX_CONCURRENT_STREAMS,
    STREAM_WINDOW_BYTES,
};
use futures_util::{SinkExt, StreamExt};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as TungMsg;

fn test_client() -> reqwest::Client {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .no_proxy()
        .pool_max_idle_per_host(128)
        .build()
        .unwrap()
}

async fn start_stress_gate(
    cfg: GateConfig,
    store: Arc<DeviceStore>,
) -> (String, Arc<GateServer>, oneshot::Sender<()>) {
    let gate = GateServer::new(cfg, store).expect("GateServer::new");
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().unwrap().port();
    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    let gate_run = Arc::clone(&gate);
    tokio::spawn(async move {
        let _ = gate_run
            .serve_listener(listener, async move {
                let _ = stop_rx.await;
            })
            .await;
    });
    (format!("http://127.0.0.1:{port}"), gate, stop_tx)
}

async fn spawn_stress_pc(
    ws_url: &str,
    server_device_id: &str,
    secret: &str,
    expected_token: &str,
    echo_full_body: bool,
) -> (u64, oneshot::Sender<()>) {
    let (ws, _) = tokio_tungstenite::connect_async(ws_url)
        .await
        .expect("dial tunnel");
    let (mut sink, mut stream) = ws.split();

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
    .unwrap();
    sink.send(TungMsg::Binary(hello.into())).await.unwrap();
    let first = stream.next().await.unwrap().unwrap();
    let TungMsg::Binary(raw) = first else {
        panic!("expected binary auth_ok");
    };
    let frame = decode_frame(&raw).unwrap();
    assert_eq!(frame.frame_type, FrameType::AuthOk);
    let ok_payload: AuthOkPayload = decode_json_payload(&frame).unwrap();

    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let (stop_tx, mut stop_rx) = oneshot::channel::<()>();

    let writer = tokio::spawn(async move {
        while let Some(bytes) = rx.recv().await {
            if sink.send(TungMsg::Binary(bytes.into())).await.is_err() {
                break;
            }
        }
    });

    let id_owned = server_device_id.to_string();
    let token_owned = expected_token.to_string();
    tokio::spawn(async move {
        struct PendingReq {
            path: String,
            body: Vec<u8>,
        }
        let mut pending: HashMap<u32, PendingReq> = HashMap::new();

        loop {
            let next_item = tokio::select! {
                _ = &mut stop_rx => break,
                m = stream.next() => m,
            };
            let Some(Ok(TungMsg::Binary(raw))) = next_item else {
                break;
            };
            let Ok(f) = decode_frame(&raw) else { continue };
            match f.frame_type {
                FrameType::Ping => {
                    let pong = encode_frame(FrameType::Pong, 0, FLAG_FIN, &f.payload);
                    let _ = tx.send(pong);
                }
                FrameType::HttpReqHead => {
                    let head: HttpReqHeadPayload = decode_json_payload(&f).unwrap();
                    if head.grant_token != token_owned {
                        let rst = encode_json_frame(
                            FrameType::StreamReset,
                            f.stream_id,
                            FLAG_FIN,
                            &conflua_protocol::StreamResetPayload {
                                code: "grant_revoked".to_string(),
                                reason: Some("invalid token".to_string()),
                            },
                        )
                        .unwrap();
                        let _ = tx.send(rst);
                        continue;
                    }
                    if f.is_fin() {
                        send_http_reply(
                            &tx,
                            f.stream_id,
                            &id_owned,
                            &head.path,
                            &[],
                            echo_full_body,
                        );
                    } else {
                        pending.insert(
                            f.stream_id,
                            PendingReq {
                                path: head.path,
                                body: Vec::new(),
                            },
                        );
                    }
                }
                FrameType::HttpReqBody => {
                    let Some(entry) = pending.get_mut(&f.stream_id) else {
                        continue;
                    };
                    entry.body.extend_from_slice(&f.payload);
                    if !f.is_fin() && !f.payload.is_empty() {
                        let win = encode_json_frame(
                            FrameType::StreamWindow,
                            f.stream_id,
                            FLAG_NONE,
                            &StreamWindowPayload {
                                delta_bytes: f.payload.len(),
                            },
                        )
                        .unwrap();
                        let _ = tx.send(win);
                    }
                    if f.is_fin() {
                        let done = pending.remove(&f.stream_id).unwrap();
                        send_http_reply(
                            &tx,
                            f.stream_id,
                            &id_owned,
                            &done.path,
                            &done.body,
                            echo_full_body,
                        );
                    }
                }
                FrameType::WsOpen => {
                    let wo: WsOpenPayload = decode_json_payload(&f).unwrap();
                    if wo.grant_token != token_owned {
                        let rst = encode_json_frame(
                            FrameType::StreamReset,
                            f.stream_id,
                            FLAG_FIN,
                            &conflua_protocol::StreamResetPayload {
                                code: "grant_revoked".to_string(),
                                reason: Some("invalid token".to_string()),
                            },
                        )
                        .unwrap();
                        let _ = tx.send(rst);
                        continue;
                    }
                    let opened = encode_json_frame(
                        FrameType::WsOpened,
                        f.stream_id,
                        FLAG_NONE,
                        &WsOpenedPayload {
                            grant_id: format!("grant-{id_owned}"),
                        },
                    )
                    .unwrap();
                    let _ = tx.send(opened);
                }
                FrameType::WsMsg => {
                    let echo = encode_frame(FrameType::WsMsg, f.stream_id, f.flags, &f.payload);
                    let _ = tx.send(echo);
                }
                _ => {}
            }
        }
        writer.abort();
    });

    (ok_payload.generation, stop_tx)
}

fn send_http_reply(
    tx: &mpsc::UnboundedSender<Vec<u8>>,
    stream_id: u32,
    server_device_id: &str,
    path: &str,
    req_body: &[u8],
    echo_full_body: bool,
) {
    if echo_full_body {
        let digest = hex::encode(Sha256::digest(req_body));
        let rh = encode_json_frame(
            FrameType::HttpRespHead,
            stream_id,
            FLAG_NONE,
            &HttpRespHeadPayload {
                status: 200,
                grant_id: format!("grant-{server_device_id}"),
                headers: vec![
                    vec![
                        "Content-Type".to_string(),
                        "application/octet-stream".to_string(),
                    ],
                    vec!["X-Echo-Sha256".to_string(), digest],
                ],
            },
        )
        .unwrap();
        let _ = tx.send(rh);
        if req_body.is_empty() {
            let _ = tx.send(encode_frame(
                FrameType::HttpRespBody,
                stream_id,
                FLAG_FIN,
                &[],
            ));
            return;
        }
        let mut offset = 0;
        while offset < req_body.len() {
            let end = (offset + MAX_CHUNK_BYTES).min(req_body.len());
            let flags = if end == req_body.len() {
                FLAG_FIN
            } else {
                FLAG_NONE
            };
            let _ = tx.send(encode_frame(
                FrameType::HttpRespBody,
                stream_id,
                flags,
                &req_body[offset..end],
            ));
            offset = end;
        }
    } else {
        let rh = encode_json_frame(
            FrameType::HttpRespHead,
            stream_id,
            FLAG_NONE,
            &HttpRespHeadPayload {
                status: 200,
                grant_id: format!("grant-{server_device_id}"),
                headers: vec![vec![
                    "Content-Type".to_string(),
                    "application/json".to_string(),
                ]],
            },
        )
        .unwrap();
        let body = serde_json::json!({
            "serverDeviceId": server_device_id,
            "path": path,
            "bytes": req_body.len(),
        })
        .to_string();
        let rb = encode_frame(
            FrameType::HttpRespBody,
            stream_id,
            FLAG_FIN,
            body.as_bytes(),
        );
        let _ = tx.send(rh);
        let _ = tx.send(rb);
    }
}

#[tokio::test]
#[ignore = "local stress suite; run with cargo test -p conflua-gate --test stress_and_stability -- --ignored"]
async fn stress_multi_device_concurrent_connections_and_isolation() {
    const DEVICE_COUNT: usize = 12;
    const REQS_PER_DEVICE: usize = 5;

    let tmp = tempfile::tempdir().unwrap();
    let static_dir = tmp.path().join("dist");
    std::fs::create_dir_all(&static_dir).unwrap();
    std::fs::write(static_dir.join("index.html"), "<html>ok</html>").unwrap();

    let mut seeds = HashMap::new();
    for i in 0..DEVICE_COUNT {
        seeds.insert(
            format!("pc-stress-{i:02}"),
            format!("sec_stress_token_{i:02}_0123456789"),
        );
    }
    let store = Arc::new(DeviceStore::new_memory(seeds.clone()).await.unwrap());
    let mut cfg = GateConfig::default();
    cfg.static_dir = static_dir.to_string_lossy().to_string();
    cfg.allow_insecure_http = true;
    cfg.heartbeat_interval = Duration::from_secs(10);
    cfg.heartbeat_timeout = Duration::from_secs(2);
    cfg.upstream_timeout = Duration::from_secs(10);

    let (base_url, gate, stop_gate) = start_stress_gate(cfg, store).await;
    let ws_url = format!("{}/tunnel/v1", base_url.replacen("http://", "ws://", 1));

    // Connect all 12 PC devices concurrently.
    let connect_start = Instant::now();
    let mut connect_tasks = Vec::with_capacity(DEVICE_COUNT);
    for i in 0..DEVICE_COUNT {
        let id = format!("pc-stress-{i:02}");
        let secret = seeds[&id].clone();
        let token = format!("tok-stress-{i:02}");
        let ws = ws_url.clone();
        connect_tasks.push(tokio::spawn(async move {
            let (gen, stop) = spawn_stress_pc(&ws, &id, &secret, &token, false).await;
            assert_eq!(gen, 1);
            stop
        }));
    }
    let mut pc_stops = Vec::with_capacity(DEVICE_COUNT);
    for task in connect_tasks {
        pc_stops.push(task.await.unwrap());
    }
    let connect_elapsed = connect_start.elapsed();

    // Fan out 60 concurrent HTTP proxy requests across all 12 isolated devices.
    let client = test_client();
    let req_start = Instant::now();
    let mut req_tasks = Vec::with_capacity(DEVICE_COUNT * REQS_PER_DEVICE);
    for i in 0..DEVICE_COUNT {
        for r in 0..REQS_PER_DEVICE {
            let c = client.clone();
            let url = format!("{base_url}/api/room/{r}");
            let id = format!("pc-stress-{i:02}");
            let cookie = format!("{GRANT_COOKIE_PREFIX}{id}=tok-stress-{i:02}");
            req_tasks.push(tokio::spawn(async move {
                let resp = c
                    .get(&url)
                    .header(DEVICE_HEADER, &id)
                    .header("Cookie", &cookie)
                    .send()
                    .await
                    .unwrap();
                assert_eq!(resp.status(), StatusCode::OK);
                let json: serde_json::Value = resp.json().await.unwrap();
                assert_eq!(json["serverDeviceId"], id);
            }));
        }
    }
    for task in req_tasks {
        task.await.unwrap();
    }
    let req_elapsed = req_start.elapsed();

    // Cross-device isolation check: pc-stress-00 cookie cannot access pc-stress-01.
    let cross = client
        .get(format!("{base_url}/api/room/cross"))
        .header(DEVICE_HEADER, "pc-stress-01")
        .header(
            "Cookie",
            format!("{GRANT_COOKIE_PREFIX}pc-stress-00=tok-stress-00"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(cross.status(), StatusCode::UNAUTHORIZED);

    let total_reqs = DEVICE_COUNT * REQS_PER_DEVICE;
    let rps = total_reqs as f64 / req_elapsed.as_secs_f64().max(0.000_001);
    println!(
        "[stress:multi-device] devices={DEVICE_COUNT} connect_ms={:.1} concurrent_reqs={total_reqs} req_ms={:.1} throughput={rps:.0} req/s",
        connect_elapsed.as_secs_f64() * 1000.0,
        req_elapsed.as_secs_f64() * 1000.0
    );

    for stop in pc_stops {
        let _ = stop.send(());
    }
    let _ = stop_gate.send(());
    gate.close();
}

#[tokio::test]
#[ignore = "local stress suite; run with cargo test -p conflua-gate --test stress_and_stability -- --ignored"]
async fn stress_64_concurrent_streaming_http_uploads_and_downloads_with_backpressure() {
    const CONCURRENCY: usize = MAX_CONCURRENT_STREAMS; // 64
    const PAYLOAD_BYTES: usize = 600 * 1024; // 600 KiB > 512 KiB STREAM_WINDOW_BYTES
    const {
        assert!(PAYLOAD_BYTES > STREAM_WINDOW_BYTES);
    }

    let tmp = tempfile::tempdir().unwrap();
    let static_dir = tmp.path().join("dist");
    std::fs::create_dir_all(&static_dir).unwrap();
    std::fs::write(static_dir.join("index.html"), "<html>ok</html>").unwrap();

    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-stream-64".to_string(),
            "sec_stream_64_0123456789".to_string(),
        )]))
        .await
        .unwrap(),
    );
    let mut cfg = GateConfig::default();
    cfg.static_dir = static_dir.to_string_lossy().to_string();
    cfg.allow_insecure_http = true;
    cfg.max_concurrent_streams = CONCURRENCY;
    cfg.stream_window_bytes = STREAM_WINDOW_BYTES;
    cfg.heartbeat_interval = Duration::from_secs(15);
    cfg.heartbeat_timeout = Duration::from_secs(5);
    cfg.upstream_timeout = Duration::from_secs(30);

    let (base_url, gate, stop_gate) = start_stress_gate(cfg, store).await;
    let ws_url = format!("{}/tunnel/v1", base_url.replacen("http://", "ws://", 1));
    let (gen, stop_pc) = spawn_stress_pc(
        &ws_url,
        "pc-stream-64",
        "sec_stream_64_0123456789",
        "tok-s64",
        true,
    )
    .await;
    assert_eq!(gen, 1);

    let client = test_client();
    let start = Instant::now();
    let mut tasks = Vec::with_capacity(CONCURRENCY);
    for idx in 0..CONCURRENCY {
        let c = client.clone();
        let url = format!("{base_url}/api/channel/c1/upload/{idx}");
        let origin = base_url.clone();
        tasks.push(tokio::spawn(async move {
            let fill = (idx as u8).wrapping_mul(31).wrapping_add(17);
            let mut body = vec![fill; PAYLOAD_BYTES];
            body[0..4].copy_from_slice(&(idx as u32).to_be_bytes());
            let expected_hash = hex::encode(Sha256::digest(&body));

            let resp = c
                .post(&url)
                .header("Origin", &origin)
                .header("Content-Type", "multipart/form-data; boundary=stress64")
                .header(DEVICE_HEADER, "pc-stream-64")
                .header(
                    "Cookie",
                    format!("{GRANT_COOKIE_PREFIX}pc-stream-64=tok-s64"),
                )
                .body(body)
                .send()
                .await
                .expect("streaming upload");
            assert_eq!(resp.status(), StatusCode::OK, "stream #{idx} status");
            let server_hash = resp
                .headers()
                .get("x-echo-sha256")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            assert_eq!(server_hash, expected_hash, "upload digest mismatch #{idx}");
            let echoed = resp.bytes().await.expect("read echoed download");
            assert_eq!(echoed.len(), PAYLOAD_BYTES, "download size mismatch #{idx}");
            let download_hash = hex::encode(Sha256::digest(&echoed));
            assert_eq!(
                download_hash, expected_hash,
                "download digest mismatch #{idx}"
            );
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    let elapsed = start.elapsed();

    // Wait briefly for response-body stream cleanup tasks to return all 64 slots.
    let session = gate.registry().get("pc-stream-64").expect("active session");
    let mut reclaimed = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        reclaimed.clear();
        let mut all_ok = true;
        for _ in 0..CONCURRENCY {
            match session.open_stream() {
                Ok(h) => reclaimed.push(h),
                Err(_) => {
                    all_ok = false;
                    break;
                }
            }
        }
        for h in reclaimed.drain(..) {
            h.close();
        }
        if all_ok {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "failed to reclaim all {CONCURRENCY} stream slots after 64 concurrent uploads"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let total_mib = (CONCURRENCY * PAYLOAD_BYTES * 2) as f64 / (1024.0 * 1024.0);
    let mib_per_sec = total_mib / elapsed.as_secs_f64().max(0.000_001);
    println!(
        "[stress:64-streams] concurrency={CONCURRENCY} payload_kib={} total_duplex_mib={total_mib:.1} elapsed_ms={:.1} throughput={mib_per_sec:.1} MiB/s slots_reclaimed={CONCURRENCY}/{CONCURRENCY}",
        PAYLOAD_BYTES / 1024,
        elapsed.as_secs_f64() * 1000.0
    );

    let _ = stop_pc.send(());
    let _ = stop_gate.send(());
    gate.close();
}

#[tokio::test]
#[ignore = "local stress suite; run with cargo test -p conflua-gate --test stress_and_stability -- --ignored"]
async fn stress_websocket_bidirectional_burst_1200_messages_ordering_and_integrity() {
    const TOTAL_MESSAGES: usize = 1200; // 600 text + 600 binary

    let tmp = tempfile::tempdir().unwrap();
    let static_dir = tmp.path().join("dist");
    std::fs::create_dir_all(&static_dir).unwrap();
    std::fs::write(static_dir.join("index.html"), "<html>ok</html>").unwrap();

    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-ws-burst".to_string(),
            "sec_ws_burst_0123456789".to_string(),
        )]))
        .await
        .unwrap(),
    );
    let mut cfg = GateConfig::default();
    cfg.static_dir = static_dir.to_string_lossy().to_string();
    cfg.allow_insecure_http = true;
    cfg.heartbeat_interval = Duration::from_secs(10);
    cfg.heartbeat_timeout = Duration::from_secs(2);
    cfg.upstream_timeout = Duration::from_secs(10);

    let (base_url, gate, stop_gate) = start_stress_gate(cfg, store).await;
    let ws_tunnel_url = format!("{}/tunnel/v1", base_url.replacen("http://", "ws://", 1));
    let (_gen, stop_pc) = spawn_stress_pc(
        &ws_tunnel_url,
        "pc-ws-burst",
        "sec_ws_burst_0123456789",
        "tok-ws",
        false,
    )
    .await;

    let api_ws_url = format!(
        "{}/api/channel/c1/event/stream?device=pc-ws-burst",
        base_url.replacen("http://", "ws://", 1)
    );
    let mut ws_req = api_ws_url.into_client_request().unwrap();
    ws_req
        .headers_mut()
        .insert("Origin", base_url.parse().unwrap());
    ws_req.headers_mut().insert(
        "Cookie",
        format!("{GRANT_COOKIE_PREFIX}pc-ws-burst=tok-ws")
            .parse()
            .unwrap(),
    );
    let (bws, _) = tokio_tungstenite::connect_async(ws_req)
        .await
        .expect("connect proxied WS");
    let (mut ws_sink, mut ws_stream) = bws.split();

    let start = Instant::now();
    let sender = tokio::spawn(async move {
        for seq in 0..TOTAL_MESSAGES {
            if seq.is_multiple_of(2) {
                let text = format!("msg-{seq:05}-{}", "x".repeat(128));
                ws_sink.send(TungMsg::Text(text.into())).await.unwrap();
            } else {
                let mut bin = vec![(seq & 0xff) as u8; 512];
                bin[0..4].copy_from_slice(&(seq as u32).to_be_bytes());
                ws_sink.send(TungMsg::Binary(bin.into())).await.unwrap();
            }
        }
        ws_sink
    });

    let mut received = 0usize;
    while received < TOTAL_MESSAGES {
        let msg = tokio::time::timeout(Duration::from_secs(10), ws_stream.next())
            .await
            .expect("WS burst receive timeout")
            .expect("WS stream open")
            .expect("WS ok");
        if received.is_multiple_of(2) {
            let expected = format!("msg-{received:05}-{}", "x".repeat(128));
            match msg {
                TungMsg::Text(t) => {
                    assert_eq!(t.as_str(), expected, "text mismatch at #{received}")
                }
                other => panic!("expected Text at #{received}, got {other:?}"),
            }
        } else {
            let mut expected = vec![(received & 0xff) as u8; 512];
            expected[0..4].copy_from_slice(&(received as u32).to_be_bytes());
            match msg {
                TungMsg::Binary(b) => {
                    assert_eq!(
                        b.as_ref(),
                        expected.as_slice(),
                        "binary mismatch at #{received}"
                    );
                }
                other => panic!("expected Binary at #{received}, got {other:?}"),
            }
        }
        received += 1;
    }
    let mut ws_sink = sender.await.unwrap();
    let _ = ws_sink.close().await;
    let elapsed = start.elapsed();

    let msg_per_sec = TOTAL_MESSAGES as f64 / elapsed.as_secs_f64().max(0.000_001);
    println!(
        "[stress:ws-burst] messages={TOTAL_MESSAGES} (600 text + 600 binary) elapsed_ms={:.1} throughput={msg_per_sec:.0} msg/s flags_checked=0x{:x}",
        elapsed.as_secs_f64() * 1000.0,
        FLAG_BINARY
    );

    let _ = stop_pc.send(());
    let _ = stop_gate.send(());
    gate.close();
}

#[tokio::test]
#[ignore = "local stress suite; run with cargo test -p conflua-gate --test stress_and_stability -- --ignored"]
async fn stress_heartbeat_timeout_cleanup_and_reconnect_generation_takeover_stability() {
    const TAKEOVER_ROUNDS: u64 = 20;
    const SILENT_DEVICES: usize = 8;

    let tmp = tempfile::tempdir().unwrap();
    let static_dir = tmp.path().join("dist");
    std::fs::create_dir_all(&static_dir).unwrap();
    std::fs::write(static_dir.join("index.html"), "<html>ok</html>").unwrap();

    let mut seeds = HashMap::from([(
        "pc-takeover".to_string(),
        "sec_takeover_0123456789".to_string(),
    )]);
    for i in 0..SILENT_DEVICES {
        seeds.insert(
            format!("pc-silent-{i:02}"),
            format!("sec_silent_{i:02}_0123456789"),
        );
    }
    let store = Arc::new(DeviceStore::new_memory(seeds.clone()).await.unwrap());
    let mut cfg = GateConfig::default();
    cfg.static_dir = static_dir.to_string_lossy().to_string();
    cfg.allow_insecure_http = true;
    cfg.heartbeat_interval = Duration::from_millis(40);
    cfg.heartbeat_timeout = Duration::from_millis(70);
    cfg.upstream_timeout = Duration::from_secs(5);

    let (base_url, gate, stop_gate) = start_stress_gate(cfg, store).await;
    let ws_url = format!("{}/tunnel/v1", base_url.replacen("http://", "ws://", 1));

    // Phase A: 20 rapid reconnect generations on pc-takeover; every superseded socket gets 4001.
    let takeover_start = Instant::now();
    let mut prev_ws: Option<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
    > = None;
    for expected_gen in 1..=TAKEOVER_ROUNDS {
        let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
        let hello = encode_json_frame(
            FrameType::AuthHello,
            0,
            FLAG_FIN,
            &AuthHelloPayload {
                server_device_id: "pc-takeover".to_string(),
                device_secret: "sec_takeover_0123456789".to_string(),
                ..Default::default()
            },
        )
        .unwrap();
        ws.send(TungMsg::Binary(hello.into())).await.unwrap();
        let first = ws.next().await.unwrap().unwrap();
        let TungMsg::Binary(raw) = first else {
            panic!("expected binary auth_ok");
        };
        let ok: AuthOkPayload = decode_json_payload(&decode_frame(&raw).unwrap()).unwrap();
        assert_eq!(ok.generation, expected_gen);

        if let Some(mut old_ws) = prev_ws.take() {
            let close_code = loop {
                match tokio::time::timeout(Duration::from_secs(2), old_ws.next())
                    .await
                    .expect("old gen close timeout")
                {
                    Some(Ok(TungMsg::Close(Some(cf)))) => break u16::from(cf.code),
                    Some(Ok(_)) => continue,
                    other => panic!("expected 4001 takeover close, got {other:?}"),
                }
            };
            assert_eq!(close_code, 4001);
        }
        prev_ws = Some(ws);
    }
    let takeover_elapsed = takeover_start.elapsed();
    // Replace final raw socket with a healthy full responder and verify generation 21 serves HTTP.
    let (gen_healthy, stop_healthy) = spawn_stress_pc(
        &ws_url,
        "pc-takeover",
        "sec_takeover_0123456789",
        "tok-take",
        false,
    )
    .await;
    assert_eq!(gen_healthy, TAKEOVER_ROUNDS + 1);
    drop(prev_ws);

    let client = test_client();
    let res = client
        .get(format!("{base_url}/api/room"))
        .header(DEVICE_HEADER, "pc-takeover")
        .header(
            "Cookie",
            format!("{GRANT_COOKIE_PREFIX}pc-takeover=tok-take"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Phase B: 8 silent PCs ignore Ping -> heartbeat watchdog cleans up all 8 automatically.
    let watchdog_start = Instant::now();
    let mut silent_sockets = Vec::with_capacity(SILENT_DEVICES);
    for i in 0..SILENT_DEVICES {
        let id = format!("pc-silent-{i:02}");
        let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
        let hello = encode_json_frame(
            FrameType::AuthHello,
            0,
            FLAG_FIN,
            &AuthHelloPayload {
                server_device_id: id.clone(),
                device_secret: seeds[&id].clone(),
                ..Default::default()
            },
        )
        .unwrap();
        ws.send(TungMsg::Binary(hello.into())).await.unwrap();
        let _ = ws.next().await.unwrap().unwrap(); // auth_ok
        assert!(gate.registry().get(&id).is_some());
        silent_sockets.push(ws);
    }

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        let remaining = (0..SILENT_DEVICES)
            .filter(|i| gate.registry().get(&format!("pc-silent-{i:02}")).is_some())
            .count();
        if remaining == 0 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{remaining} silent sessions were not reaped by heartbeat watchdog"
        );
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    let watchdog_elapsed = watchdog_start.elapsed();
    drop(silent_sockets);

    // Verify reaped device cleanly reports offline on /gate/access.
    let acc: AccessResponse = client
        .get(format!("{base_url}/gate/access?device=pc-silent-00"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(acc.state, AccessState::Offline);

    // Phase C: Reconnecting a reaped ID increments generation to 2 and restores service.
    let (re_gen, stop_re) = spawn_stress_pc(
        &ws_url,
        "pc-silent-00",
        &seeds["pc-silent-00"],
        "tok-re00",
        false,
    )
    .await;
    assert_eq!(re_gen, 2);
    let rec_res = client
        .get(format!("{base_url}/api/room"))
        .header(DEVICE_HEADER, "pc-silent-00")
        .header(
            "Cookie",
            format!("{GRANT_COOKIE_PREFIX}pc-silent-00=tok-re00"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(rec_res.status(), StatusCode::OK);

    println!(
        "[stress:stability] takeover_gens={TAKEOVER_ROUNDS} takeover_ms={:.1} watchdog_reaped={SILENT_DEVICES}/{SILENT_DEVICES} watchdog_ms={:.1} reconnect_gen={re_gen}",
        takeover_elapsed.as_secs_f64() * 1000.0,
        watchdog_elapsed.as_secs_f64() * 1000.0
    );

    let _ = stop_healthy.send(());
    let _ = stop_re.send(());
    let _ = stop_gate.send(());
    gate.close();
}
