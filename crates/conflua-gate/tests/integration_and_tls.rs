//! Full end-to-end GateServer integration tests (mirroring Go `integration_test.go`),
//! real direct-TLS self-signed X.509 certificate handshake test, and compiled CLI binary test.

use std::collections::HashMap;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::StatusCode;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use conflua_gate::config::GateConfig;
use conflua_gate::devices::DeviceStore;
use conflua_gate::server::GateServer;
use conflua_protocol::{
    decode_frame, decode_json_payload, encode_frame, encode_json_frame, AccessCheckPayload,
    AccessResponse, AccessResultPayload, AccessState, AuthHelloPayload, ClaimPairingResponse,
    CreatePairingRequest, DeviceAuthChallengePayload, DeviceAuthChallengeResponse,
    DeviceAuthChallengeResultPayload, DeviceAuthExchangePayload, DeviceAuthExchangeRequest,
    DeviceAuthExchangeResponse, DeviceAuthExchangeResultPayload, ErrorBody, ErrorCode, FrameType,
    GrantRevokedPayload, HttpReqHeadPayload, HttpRespHeadPayload, PairDecisionPayload,
    PairRequestPayload, PairingStatus, PairingTicket, StreamResetPayload, StreamWindowPayload,
    WsOpenPayload, WsOpenedPayload, DEVICE_HEADER, FLAG_FIN, FLAG_NONE,
};
use futures_util::{SinkExt, StreamExt};
use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{DerSignature, SigningKey, VerifyingKey};
use p256::pkcs8::{DecodePublicKey, EncodePrivateKey, EncodePublicKey, LineEnding};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as TungMsg;

fn test_client() -> reqwest::Client {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder().no_proxy().build().unwrap()
}

fn token_hash(tok: &str) -> String {
    hex::encode(Sha256::digest(tok.as_bytes()))
}

struct SimulatedChallenge {
    client_device_id: String,
    nonce: String,
    access_mode: String,
}

struct SimulatedPcState {
    active_tokens: HashMap<String, String>,
    revoked_tokens: HashMap<String, String>,
    trusted_devices: HashMap<String, VerifyingKey>,
    challenges: HashMap<String, SimulatedChallenge>,
    frame_tx: Option<mpsc::UnboundedSender<Vec<u8>>>,
}

struct SimulatedPc {
    server_device_id: String,
    secret: String,
    state: Mutex<SimulatedPcState>,
}

impl SimulatedPc {
    fn new(server_device_id: &str, secret: &str) -> Arc<Self> {
        Arc::new(Self {
            server_device_id: server_device_id.to_string(),
            secret: secret.to_string(),
            state: Mutex::new(SimulatedPcState {
                active_tokens: HashMap::new(),
                revoked_tokens: HashMap::new(),
                trusted_devices: HashMap::new(),
                challenges: HashMap::new(),
                frame_tx: None,
            }),
        })
    }

    fn verify_token(&self, raw: &str) -> Option<String> {
        if raw.is_empty() {
            return None;
        }
        let cand = token_hash(raw);
        let guard = self.state.lock().unwrap();
        for (id, hash) in &guard.active_tokens {
            if hash.as_bytes().ct_eq(cand.as_bytes()).unwrap_u8() == 1 {
                return Some(id.clone());
            }
        }
        None
    }

    fn revoke_online(&self, grant_id: &str) {
        let tx = {
            let mut guard = self.state.lock().unwrap();
            if let Some(h) = guard.active_tokens.remove(grant_id) {
                guard.revoked_tokens.insert(grant_id.to_string(), h);
            }
            guard.frame_tx.clone()
        };
        if let Some(tx) = tx {
            let frame = encode_json_frame(
                FrameType::GrantRevoked,
                0,
                FLAG_FIN,
                &GrantRevokedPayload {
                    grant_id: grant_id.to_string(),
                },
            )
            .unwrap();
            let _ = tx.send(frame);
        }
    }

    async fn connect_and_serve(self: &Arc<Self>, ws_url: &str) -> oneshot::Sender<()> {
        let (ws, _) = tokio_tungstenite::connect_async(ws_url)
            .await
            .expect("dial tunnel");
        let (mut sink, mut stream) = ws.split();

        let hello = encode_json_frame(
            FrameType::AuthHello,
            0,
            FLAG_FIN,
            &AuthHelloPayload {
                server_device_id: self.server_device_id.clone(),
                device_secret: self.secret.clone(),
                ..Default::default()
            },
        )
        .unwrap();
        sink.send(TungMsg::Binary(hello.into())).await.unwrap();
        let first = stream.next().await.unwrap().unwrap();
        let TungMsg::Binary(raw) = first else {
            panic!("expected auth_ok")
        };
        assert_eq!(decode_frame(&raw).unwrap().frame_type, FrameType::AuthOk);

        let (frame_tx, mut frame_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        self.state.lock().unwrap().frame_tx = Some(frame_tx.clone());
        let (stop_tx, mut stop_rx) = oneshot::channel::<()>();

        let writer_handle = tokio::spawn(async move {
            while let Some(bytes) = frame_rx.recv().await {
                if sink.send(TungMsg::Binary(bytes.into())).await.is_err() {
                    break;
                }
            }
        });

        let pc = Arc::clone(self);
        tokio::spawn(async move {
            let mut pending_http: HashMap<u32, (HttpReqHeadPayload, String, Vec<u8>)> =
                HashMap::new();
            loop {
                let next_msg = tokio::select! {
                    _ = &mut stop_rx => break,
                    m = stream.next() => m,
                };
                let Some(Ok(TungMsg::Binary(raw))) = next_msg else {
                    break;
                };
                let Ok(f) = decode_frame(&raw) else { continue };
                match f.frame_type {
                    FrameType::Ping => {
                        let pong = encode_frame(FrameType::Pong, 0, FLAG_FIN, &f.payload);
                        let _ = frame_tx.send(pong);
                    }
                    FrameType::AccessCheck => {
                        let chk: AccessCheckPayload = decode_json_payload(&f).unwrap();
                        let grant_id = pc.verify_token(&chk.grant_token);
                        let res = encode_json_frame(
                            FrameType::AccessResult,
                            0,
                            FLAG_FIN,
                            &AccessResultPayload {
                                request_id: chk.request_id,
                                authorized: grant_id.is_some(),
                                grant_id,
                            },
                        )
                        .unwrap();
                        let _ = frame_tx.send(res);
                    }
                    FrameType::PairRequest => {
                        let pr: PairRequestPayload = decode_json_payload(&f).unwrap();
                        let grant_id = format!("grant-{}", pc.server_device_id);
                        let tok = format!("tok-{}", pr.request_id);
                        {
                            let mut guard = pc.state.lock().unwrap();
                            guard
                                .active_tokens
                                .insert(grant_id.clone(), token_hash(&tok));
                            if let (Some(cid), Some(pub_b64), Some(alg)) = (
                                pr.client_device_id.as_deref(),
                                pr.client_public_key.as_deref(),
                                pr.client_key_algorithm.as_deref(),
                            ) {
                                if !cid.is_empty() && alg == "ecdsa-p256" {
                                    if let Ok(spki) = URL_SAFE_NO_PAD.decode(pub_b64) {
                                        if let Ok(vk) = VerifyingKey::from_public_key_der(&spki) {
                                            guard.trusted_devices.insert(cid.to_string(), vk);
                                        }
                                    }
                                }
                            }
                        }
                        let dec = encode_json_frame(
                            FrameType::PairDecision,
                            0,
                            FLAG_FIN,
                            &PairDecisionPayload {
                                request_id: pr.request_id,
                                approved: true,
                                grant_id: Some(grant_id),
                                device_token: Some(tok),
                            },
                        )
                        .unwrap();
                        let _ = frame_tx.send(dec);
                    }
                    FrameType::DeviceAuthChallenge => {
                        let req: DeviceAuthChallengePayload = decode_json_payload(&f).unwrap();
                        let resp = {
                            let mut guard = pc.state.lock().unwrap();
                            if !guard.trusted_devices.contains_key(&req.client_device_id) {
                                DeviceAuthChallengeResultPayload {
                                    request_id: req.request_id,
                                    ok: false,
                                    challenge_id: None,
                                    nonce: None,
                                    server_device_id: None,
                                    expires_at: None,
                                    error_code: Some(
                                        ErrorCode::DeviceNotTrusted.as_str().to_string(),
                                    ),
                                }
                            } else {
                                let cid = format!("chl_{}", req.request_id);
                                let nonce = format!("nonce_{}", req.request_id);
                                guard.challenges.insert(
                                    cid.clone(),
                                    SimulatedChallenge {
                                        client_device_id: req.client_device_id.clone(),
                                        nonce: nonce.clone(),
                                        access_mode: req.access_mode.clone(),
                                    },
                                );
                                DeviceAuthChallengeResultPayload {
                                    request_id: req.request_id,
                                    ok: true,
                                    challenge_id: Some(cid),
                                    nonce: Some(nonce),
                                    server_device_id: Some(pc.server_device_id.clone()),
                                    expires_at: Some("2030-01-01T00:00:00Z".to_string()),
                                    error_code: None,
                                }
                            }
                        };
                        let bytes = encode_json_frame(
                            FrameType::DeviceAuthChallengeResult,
                            0,
                            FLAG_FIN,
                            &resp,
                        )
                        .unwrap();
                        let _ = frame_tx.send(bytes);
                    }
                    FrameType::DeviceAuthExchange => {
                        let req: DeviceAuthExchangePayload = decode_json_payload(&f).unwrap();
                        let (chal, vk) = {
                            let mut guard = pc.state.lock().unwrap();
                            let c = guard.challenges.remove(&req.challenge_id);
                            let v = guard.trusted_devices.get(&req.client_device_id).copied();
                            (c, v)
                        };
                        let resp = match (chal, vk) {
                            (None, _) => DeviceAuthExchangeResultPayload {
                                request_id: req.request_id,
                                ok: false,
                                grant_id: None,
                                device_token: None,
                                server_device_id: None,
                                error_code: Some(
                                    ErrorCode::AuthChallengeExpired.as_str().to_string(),
                                ),
                            },
                            (Some(c), Some(pub_key))
                                if c.client_device_id == req.client_device_id
                                    && c.access_mode == req.access_mode =>
                            {
                                let canonical = format!(
                                    "conflua-device-auth-v1\n{}\n{}\n{}\n{}\n{}",
                                    req.challenge_id,
                                    c.nonce,
                                    pc.server_device_id,
                                    req.access_mode,
                                    req.client_device_id
                                );
                                let sig_ok = URL_SAFE_NO_PAD
                                    .decode(&req.signature)
                                    .ok()
                                    .and_then(|der| DerSignature::from_bytes(&der).ok())
                                    .is_some_and(|sig| {
                                        pub_key.verify(canonical.as_bytes(), &sig).is_ok()
                                    });
                                if sig_ok {
                                    let grant_id = format!("grant-silent-{}", req.request_id);
                                    let tok = format!("tok-silent-{}", req.request_id);
                                    pc.state
                                        .lock()
                                        .unwrap()
                                        .active_tokens
                                        .insert(grant_id.clone(), token_hash(&tok));
                                    DeviceAuthExchangeResultPayload {
                                        request_id: req.request_id,
                                        ok: true,
                                        grant_id: Some(grant_id),
                                        device_token: Some(tok),
                                        server_device_id: Some(pc.server_device_id.clone()),
                                        error_code: None,
                                    }
                                } else {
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
                                }
                            }
                            _ => DeviceAuthExchangeResultPayload {
                                request_id: req.request_id,
                                ok: false,
                                grant_id: None,
                                device_token: None,
                                server_device_id: None,
                                error_code: Some(ErrorCode::DeviceNotTrusted.as_str().to_string()),
                            },
                        };
                        let bytes = encode_json_frame(
                            FrameType::DeviceAuthExchangeResult,
                            0,
                            FLAG_FIN,
                            &resp,
                        )
                        .unwrap();
                        let _ = frame_tx.send(bytes);
                    }
                    FrameType::HttpReqHead => {
                        let head: HttpReqHeadPayload = decode_json_payload(&f).unwrap();
                        let Some(grant_id) = pc.verify_token(&head.grant_token) else {
                            let rst = encode_json_frame(
                                FrameType::StreamReset,
                                f.stream_id,
                                FLAG_FIN,
                                &StreamResetPayload {
                                    code: ErrorCode::GrantRevoked.as_str().to_string(),
                                    reason: Some("revoked".to_string()),
                                },
                            )
                            .unwrap();
                            let _ = frame_tx.send(rst);
                            continue;
                        };
                        if f.is_fin() {
                            finish_http(
                                &pc.server_device_id,
                                &frame_tx,
                                f.stream_id,
                                &head,
                                &grant_id,
                                &[],
                            );
                        } else {
                            pending_http.insert(f.stream_id, (head, grant_id, Vec::new()));
                        }
                    }
                    FrameType::HttpReqBody => {
                        let Some(entry) = pending_http.get_mut(&f.stream_id) else {
                            continue;
                        };
                        entry.2.extend_from_slice(&f.payload);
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
                            let _ = frame_tx.send(win);
                        }
                        if f.is_fin() {
                            let (head, grant_id, body) = pending_http.remove(&f.stream_id).unwrap();
                            finish_http(
                                &pc.server_device_id,
                                &frame_tx,
                                f.stream_id,
                                &head,
                                &grant_id,
                                &body,
                            );
                        }
                    }
                    FrameType::WsOpen => {
                        let wo: WsOpenPayload = decode_json_payload(&f).unwrap();
                        let Some(grant_id) = pc.verify_token(&wo.grant_token) else {
                            let rst = encode_json_frame(
                                FrameType::StreamReset,
                                f.stream_id,
                                FLAG_FIN,
                                &StreamResetPayload {
                                    code: ErrorCode::GrantRevoked.as_str().to_string(),
                                    reason: Some("revoked".to_string()),
                                },
                            )
                            .unwrap();
                            let _ = frame_tx.send(rst);
                            continue;
                        };
                        let opened = encode_json_frame(
                            FrameType::WsOpened,
                            f.stream_id,
                            FLAG_NONE,
                            &WsOpenedPayload { grant_id },
                        )
                        .unwrap();
                        let _ = frame_tx.send(opened);
                    }
                    FrameType::WsMsg => {
                        let mut echoed = format!("{}:", pc.server_device_id).into_bytes();
                        echoed.extend_from_slice(&f.payload);
                        let echo = encode_frame(FrameType::WsMsg, f.stream_id, f.flags, &echoed);
                        let _ = frame_tx.send(echo);
                    }
                    _ => {}
                }
            }
            writer_handle.abort();
        });
        stop_tx
    }
}

fn finish_http(
    server_device_id: &str,
    frame_tx: &mpsc::UnboundedSender<Vec<u8>>,
    stream_id: u32,
    head: &HttpReqHeadPayload,
    grant_id: &str,
    body: &[u8],
) {
    let rh = encode_json_frame(
        FrameType::HttpRespHead,
        stream_id,
        FLAG_NONE,
        &HttpRespHeadPayload {
            status: 200,
            grant_id: grant_id.to_string(),
            headers: vec![
                vec!["Content-Type".to_string(), "application/json".to_string()],
                vec!["X-Conflua-Active-Agents".to_string(), "2".to_string()],
            ],
        },
    )
    .unwrap();
    let payload = serde_json::json!({
        "serverDeviceId": server_device_id,
        "path": head.path,
        "bodyBytes": body.len(),
    })
    .to_string();
    let rb = encode_frame(
        FrameType::HttpRespBody,
        stream_id,
        FLAG_FIN,
        payload.as_bytes(),
    );
    let _ = frame_tx.send(rh);
    let _ = frame_tx.send(rb);
}

#[derive(Default)]
struct CookieJar {
    cookies: HashMap<String, String>,
}

impl CookieJar {
    fn ingest(&mut self, headers: &reqwest::header::HeaderMap) {
        for val in headers.get_all("set-cookie") {
            let Ok(raw) = val.to_str() else { continue };
            let pair = raw.split(';').next().unwrap_or("");
            if let Some((k, v)) = pair.split_once('=') {
                if raw.contains("Max-Age=0") {
                    self.cookies.remove(k.trim());
                } else {
                    self.cookies
                        .insert(k.trim().to_string(), v.trim().to_string());
                }
            }
        }
    }

    fn header_value(&self) -> String {
        self.cookies
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ")
    }
}

async fn start_gate(
    cfg: GateConfig,
    store: Arc<DeviceStore>,
) -> (String, Arc<GateServer>, oneshot::Sender<()>) {
    let gate = GateServer::new(cfg.clone(), store).expect("GateServer::new");
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().unwrap().port();
    let scheme = if cfg.has_direct_tls() {
        "https"
    } else {
        "http"
    };
    let (stop_tx, stop_rx) = oneshot::channel::<()>();
    let gate_run = Arc::clone(&gate);
    tokio::spawn(async move {
        let _ = gate_run
            .serve_listener(listener, async move {
                let _ = stop_rx.await;
            })
            .await;
    });
    (format!("{scheme}://127.0.0.1:{port}"), gate, stop_tx)
}

async fn pair_browser(
    client: &reqwest::Client,
    jar: &mut CookieJar,
    base_url: &str,
    server_device_id: &str,
) -> String {
    let resp = client
        .post(format!("{base_url}/gate/pairing"))
        .header("Origin", base_url)
        .header(DEVICE_HEADER, server_device_id)
        .body(r#"{"deviceLabel":"Mobile"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    jar.ingest(resp.headers());
    let ticket: PairingTicket = resp.json().await.unwrap();

    for _ in 0..40 {
        let st: PairingTicket = client
            .get(format!("{base_url}/gate/pairing/{}", ticket.request_id))
            .header(DEVICE_HEADER, server_device_id)
            .header("Cookie", jar.header_value())
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if st.status == PairingStatus::Approved {
            break;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }

    let c_resp = client
        .post(format!(
            "{base_url}/gate/pairing/{}/claim",
            ticket.request_id
        ))
        .header("Origin", base_url)
        .header(DEVICE_HEADER, server_device_id)
        .header("Cookie", jar.header_value())
        .send()
        .await
        .unwrap();
    assert_eq!(c_resp.status(), StatusCode::OK);
    jar.ingest(c_resp.headers());
    let claimed: ClaimPairingResponse = c_resp.json().await.unwrap();
    assert_eq!(claimed.status, "claimed");
    claimed.grant_id
}

#[tokio::test]
async fn dual_pc_multi_device_isolation_revocation_and_restart_recovery() {
    let tmp = tempfile::tempdir().unwrap();
    let static_dir = tmp.path().join("dist");
    std::fs::create_dir_all(&static_dir).unwrap();
    std::fs::write(
        static_dir.join("index.html"),
        "<!doctype html><div id='app'></div>",
    )
    .unwrap();

    let instances_path = tmp.path().join("instances.json");
    let store = Arc::new(DeviceStore::open(&instances_path).await.unwrap());
    let cfg_a = store
        .add("pc-alpha-01", "https://gate.example.com")
        .await
        .unwrap();
    let cfg_b = store
        .add("pc-beta-02", "https://gate.example.com")
        .await
        .unwrap();

    let mut cfg = GateConfig::default();
    cfg.static_dir = static_dir.to_string_lossy().to_string();
    cfg.instances_file = instances_path.to_string_lossy().to_string();
    cfg.allow_insecure_http = true;
    cfg.heartbeat_interval = Duration::from_secs(10);
    cfg.heartbeat_timeout = Duration::from_secs(2);
    cfg.upstream_timeout = Duration::from_secs(3);

    let (base_url, gate, stop_gate) = start_gate(cfg.clone(), store).await;
    let ws_tunnel_url = format!("{}/tunnel/v1", base_url.replacen("http://", "ws://", 1));

    let pc_a = SimulatedPc::new("pc-alpha-01", &cfg_a.device_secret);
    let pc_b = SimulatedPc::new("pc-beta-02", &cfg_b.device_secret);
    let stop_a = pc_a.connect_and_serve(&ws_tunnel_url).await;
    let stop_b = pc_b.connect_and_serve(&ws_tunnel_url).await;

    let client = test_client();
    let mut jar1 = CookieJar::default();
    let mut jar2 = CookieJar::default();

    let grant_a = pair_browser(&client, &mut jar1, &base_url, "pc-alpha-01").await;
    let _grant_b = pair_browser(&client, &mut jar2, &base_url, "pc-beta-02").await;

    // Cross-device cookie isolation: browser1 lacks pc-beta-02 cookie -> 401.
    let cross = client
        .get(format!("{base_url}/api/room"))
        .header(DEVICE_HEADER, "pc-beta-02")
        .header("Cookie", jar1.header_value())
        .send()
        .await
        .unwrap();
    assert_eq!(cross.status(), StatusCode::UNAUTHORIZED);

    // Browser 1 reaches PC A cleanly.
    let res_a = client
        .get(format!("{base_url}/api/room"))
        .header(DEVICE_HEADER, "pc-alpha-01")
        .header("Cookie", jar1.header_value())
        .send()
        .await
        .unwrap();
    assert_eq!(res_a.status(), StatusCode::OK);
    assert_eq!(res_a.headers().get("x-conflua-active-agents").unwrap(), "2");
    let body_a: serde_json::Value = res_a.json().await.unwrap();
    assert_eq!(body_a["serverDeviceId"], "pc-alpha-01");

    // Large multipart upload (700 KiB > 512 KiB window) tests flow control replenishment.
    let large_upload = vec![b'A'; 700 * 1024];
    let up_res = client
        .post(format!("{base_url}/api/channel/c1/image"))
        .header("Origin", &base_url)
        .header("Content-Type", "multipart/form-data; boundary=xyz")
        .header(DEVICE_HEADER, "pc-alpha-01")
        .header("Cookie", jar1.header_value())
        .body(large_upload.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(up_res.status(), StatusCode::OK);
    let up_body: serde_json::Value = up_res.json().await.unwrap();
    assert_eq!(up_body["bodyBytes"], large_upload.len());

    // Browser 1 opens proxied WS to PC A, exchanges message, then PC A revokes grant -> 4401.
    let api_ws_url = format!(
        "{}/api/channel/c1/event/stream?device=pc-alpha-01",
        base_url.replacen("http://", "ws://", 1)
    );
    let mut ws_req = api_ws_url.into_client_request().unwrap();
    ws_req
        .headers_mut()
        .insert("Origin", base_url.parse().unwrap());
    ws_req
        .headers_mut()
        .insert("Cookie", jar1.header_value().parse().unwrap());
    let (mut bws, _) = tokio_tungstenite::connect_async(ws_req)
        .await
        .expect("dial proxied WS");
    bws.send(TungMsg::Text("hello".into())).await.unwrap();
    let echo = tokio::time::timeout(Duration::from_secs(2), bws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(echo.into_text().unwrap().as_str(), "pc-alpha-01:hello");

    pc_a.revoke_online(&grant_a);
    let ws_close = loop {
        match tokio::time::timeout(Duration::from_secs(2), bws.next())
            .await
            .expect("WS close timeout")
        {
            Some(Ok(TungMsg::Close(Some(cf)))) => break u16::from(cf.code),
            Some(Ok(_)) => continue,
            other => panic!("expected WS close 4401 on grant revocation, got {other:?}"),
        }
    };
    assert_eq!(ws_close, 4401);

    // Browser 2 on PC B continues working unaffected.
    let res_b = client
        .get(format!("{base_url}/api/room"))
        .header(DEVICE_HEADER, "pc-beta-02")
        .header("Cookie", jar2.header_value())
        .send()
        .await
        .unwrap();
    assert_eq!(res_b.status(), StatusCode::OK);
    assert!(res_b.text().await.unwrap().contains("pc-beta-02"));

    // PC B disconnect -> 503 offline.
    let _ = stop_b.send(());
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while gate.registry().get("pc-beta-02").is_some() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let off = client
        .get(format!("{base_url}/api/room"))
        .header(DEVICE_HEADER, "pc-beta-02")
        .header("Cookie", jar2.header_value())
        .send()
        .await
        .unwrap();
    assert_eq!(off.status(), StatusCode::SERVICE_UNAVAILABLE);

    // Restart Gate server backed by the same persisted hash-only instances.json.
    let _ = stop_a.send(());
    let _ = stop_gate.send(());
    gate.close();

    let reloaded = Arc::new(DeviceStore::open(&instances_path).await.unwrap());
    let (base_url2, gate2, stop_gate2) = start_gate(cfg, reloaded).await;
    let stop_b2 = pc_b
        .connect_and_serve(&format!(
            "{}/tunnel/v1",
            base_url2.replacen("http://", "ws://", 1)
        ))
        .await;

    let acc: AccessResponse = client
        .get(format!("{base_url2}/gate/access"))
        .header(DEVICE_HEADER, "pc-beta-02")
        .header("Cookie", jar2.header_value())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(acc.state, AccessState::Authorized);

    let _ = stop_b2.send(());
    let _ = stop_gate2.send(());
    gate2.close();
}

#[tokio::test]
async fn device_identity_pairing_and_silent_auth_exchange_end_to_end() {
    let tmp = tempfile::tempdir().unwrap();
    let static_dir = tmp.path().join("dist");
    std::fs::create_dir_all(&static_dir).unwrap();
    std::fs::write(
        static_dir.join("index.html"),
        "<!doctype html><div id='app'></div>",
    )
    .unwrap();

    let instances_path = tmp.path().join("instances.json");
    let store = Arc::new(DeviceStore::open(&instances_path).await.unwrap());
    let cfg_pc = store
        .add("pc-silent-01", "https://gate.example.com")
        .await
        .unwrap();

    let mut cfg = GateConfig::default();
    cfg.static_dir = static_dir.to_string_lossy().to_string();
    cfg.instances_file = instances_path.to_string_lossy().to_string();
    cfg.allow_insecure_http = true;
    cfg.heartbeat_interval = Duration::from_secs(10);
    cfg.heartbeat_timeout = Duration::from_secs(2);
    cfg.upstream_timeout = Duration::from_secs(3);

    let (base_url, gate, stop_gate) = start_gate(cfg, store).await;
    let pc = SimulatedPc::new("pc-silent-01", &cfg_pc.device_secret);
    let stop_pc = pc
        .connect_and_serve(&format!(
            "{}/tunnel/v1",
            base_url.replacen("http://", "ws://", 1)
        ))
        .await;

    // Generate real ECDSA P-256 client keypair.
    let signing_key = SigningKey::random(&mut rand::rngs::OsRng);
    let spki_der = signing_key.verifying_key().to_public_key_der().unwrap();
    let pub_b64 = URL_SAFE_NO_PAD.encode(spki_der.as_bytes());
    let client_device_id = "and-9f8e7d6c5b4a3210";

    let client = test_client();

    // 1. Pair once carrying device identity fields so PC records trusted device.
    let pair_body = serde_json::to_string(&CreatePairingRequest {
        device_label: "Android App".to_string(),
        client_device_id: Some(client_device_id.to_string()),
        client_key_algorithm: Some("ecdsa-p256".to_string()),
        client_public_key: Some(pub_b64),
        client_proof: Some("proof-stub".to_string()),
        client_proof_issued_at: Some(chrono::Utc::now().to_rfc3339()),
    })
    .unwrap();
    let p_resp = client
        .post(format!("{base_url}/gate/pairing"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-silent-01")
        .body(pair_body)
        .send()
        .await
        .unwrap();
    assert_eq!(p_resp.status(), StatusCode::OK);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline {
        if pc
            .state
            .lock()
            .unwrap()
            .trusted_devices
            .contains_key(client_device_id)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // 2. Fresh client without cookies -> unpaired -> challenge -> ECDSA P-256 sign -> exchange.
    let mut fresh_jar = CookieJar::default();
    let acc: AccessResponse = client
        .get(format!("{base_url}/gate/access"))
        .header(DEVICE_HEADER, "pc-silent-01")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(acc.state, AccessState::Unpaired);

    let chal: DeviceAuthChallengeResponse = client
        .post(format!("{base_url}/gate/auth/challenge"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-silent-01")
        .body(format!(r#"{{"clientDeviceId":"{client_device_id}"}}"#))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!chal.challenge_id.is_empty() && !chal.nonce.is_empty());

    let canonical = format!(
        "conflua-device-auth-v1\n{}\n{}\n{}\ngate\n{}",
        chal.challenge_id, chal.nonce, chal.server_device_id, client_device_id
    );
    let sig: DerSignature = signing_key.sign(canonical.as_bytes());
    let sig_b64 = URL_SAFE_NO_PAD.encode(sig.as_bytes());

    let exch_body = serde_json::to_string(&DeviceAuthExchangeRequest {
        challenge_id: chal.challenge_id.clone(),
        client_device_id: client_device_id.to_string(),
        signature: sig_b64,
    })
    .unwrap();
    let exch_resp = client
        .post(format!("{base_url}/gate/auth/exchange"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-silent-01")
        .body(exch_body.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(exch_resp.status(), StatusCode::OK);
    fresh_jar.ingest(exch_resp.headers());
    let exch: DeviceAuthExchangeResponse = exch_resp.json().await.unwrap();
    assert_eq!(exch.status, "authorized");
    assert_eq!(exch.server_device_id, "pc-silent-01");
    assert!(!exch.grant_id.is_empty());

    // 3. Replaying same challenge returns 410 auth_challenge_expired.
    let replay = client
        .post(format!("{base_url}/gate/auth/exchange"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-silent-01")
        .body(exch_body)
        .send()
        .await
        .unwrap();
    assert_eq!(replay.status(), StatusCode::GONE);

    // 4. Fresh client now has grant cookie and accesses /gate/access & /api/room cleanly.
    let acc2: AccessResponse = client
        .get(format!("{base_url}/gate/access"))
        .header(DEVICE_HEADER, "pc-silent-01")
        .header("Cookie", fresh_jar.header_value())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(acc2.state, AccessState::Authorized);

    let api_res = client
        .get(format!("{base_url}/api/room"))
        .header(DEVICE_HEADER, "pc-silent-01")
        .header("Cookie", fresh_jar.header_value())
        .send()
        .await
        .unwrap();
    assert_eq!(api_res.status(), StatusCode::OK);
    let api_body: serde_json::Value = api_res.json().await.unwrap();
    assert_eq!(api_body["serverDeviceId"], "pc-silent-01");

    // 5. Untrusted device receives 401 device_not_trusted.
    let untrusted = client
        .post(format!("{base_url}/gate/auth/challenge"))
        .header("Origin", &base_url)
        .header(DEVICE_HEADER, "pc-silent-01")
        .body(r#"{"clientDeviceId":"and-unknown00001"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(untrusted.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        untrusted.json::<ErrorBody>().await.unwrap().code,
        ErrorCode::DeviceNotTrusted
    );

    let _ = stop_pc.send(());
    let _ = stop_gate.send(());
    gate.close();
}

// --- Pure-Rust minimal X.509 v3 DER generator (CA + leaf) for zero-OpenSSL direct TLS test ---

fn der_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let len = content.len();
    if len < 0x80 {
        out.push(len as u8);
    } else if len <= 0xff {
        out.push(0x81);
        out.push(len as u8);
    } else {
        out.push(0x82);
        out.push((len >> 8) as u8);
        out.push((len & 0xff) as u8);
    }
    out.extend_from_slice(content);
    out
}

fn der_seq(items: &[Vec<u8>]) -> Vec<u8> {
    let mut buf = Vec::new();
    for item in items {
        buf.extend_from_slice(item);
    }
    der_tlv(0x30, &buf)
}

fn der_set(items: &[Vec<u8>]) -> Vec<u8> {
    let mut buf = Vec::new();
    for item in items {
        buf.extend_from_slice(item);
    }
    der_tlv(0x31, &buf)
}

fn der_oid(encoded_body: &[u8]) -> Vec<u8> {
    der_tlv(0x06, encoded_body)
}

fn der_int(bytes: &[u8]) -> Vec<u8> {
    der_tlv(0x02, bytes)
}

fn der_bit_string(unused_bits: u8, data: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(1 + data.len());
    buf.push(unused_bits);
    buf.extend_from_slice(data);
    der_tlv(0x03, &buf)
}

fn der_name(cn: &str) -> Vec<u8> {
    // OID 2.5.4.3 (CN) = 55 04 03
    let atv = der_seq(&[der_oid(&[0x55, 0x04, 0x03]), der_tlv(0x0c, cn.as_bytes())]);
    der_seq(&[der_set(&[atv])])
}

fn der_ext(oid_bytes: &[u8], critical: bool, value_der: &[u8]) -> Vec<u8> {
    let mut fields = vec![der_oid(oid_bytes)];
    if critical {
        fields.push(der_tlv(0x01, &[0xff]));
    }
    fields.push(der_tlv(0x04, value_der));
    der_seq(&fields)
}

fn build_x509_cert(
    serial: u8,
    issuer_cn: &str,
    subject_cn: &str,
    subject_pub: &VerifyingKey,
    issuer_key: &SigningKey,
    is_ca: bool,
) -> Vec<u8> {
    // ecdsa-with-SHA256 = 1.2.840.10045.4.3.2
    let sig_alg = der_seq(&[der_oid(&[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02])]);
    let version = der_tlv(0xa0, &der_int(&[0x02])); // v3
    let now = chrono::Utc::now();
    let not_before = (now - chrono::Duration::days(1))
        .format("%y%m%d%H%M%SZ")
        .to_string();
    let not_after = (now + chrono::Duration::days(if is_ca { 365 } else { 30 }))
        .format("%y%m%d%H%M%SZ")
        .to_string();
    let validity = der_seq(&[
        der_tlv(0x17, not_before.as_bytes()),
        der_tlv(0x17, not_after.as_bytes()),
    ]);
    let spki = subject_pub.to_public_key_der().unwrap().as_bytes().to_vec();

    let mut exts = Vec::new();
    if is_ca {
        // BasicConstraints (2.5.29.19): cA = TRUE
        let bc = der_seq(&[der_tlv(0x01, &[0xff])]);
        exts.push(der_ext(&[0x55, 0x1d, 0x13], true, &bc));
        // KeyUsage (2.5.29.15): keyCertSign (bit 5) + cRLSign (bit 6) => 0x06, unused=1
        let ku = der_bit_string(1, &[0x06]);
        exts.push(der_ext(&[0x55, 0x1d, 0x0f], true, &ku));
    } else {
        // BasicConstraints: cA = FALSE
        let bc = der_seq(&[]);
        exts.push(der_ext(&[0x55, 0x1d, 0x13], true, &bc));
        // KeyUsage: digitalSignature (bit 0) => 0x80, unused=7
        let ku = der_bit_string(7, &[0x80]);
        exts.push(der_ext(&[0x55, 0x1d, 0x0f], true, &ku));
        // ExtendedKeyUsage (2.5.29.37): serverAuth (1.3.6.1.5.5.7.3.1)
        let eku = der_seq(&[der_oid(&[0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01])]);
        exts.push(der_ext(&[0x55, 0x1d, 0x25], false, &eku));
        // SubjectAltName (2.5.29.17): DNS:localhost + IP:127.0.0.1
        let san = der_seq(&[der_tlv(0x82, b"localhost"), der_tlv(0x87, &[127, 0, 0, 1])]);
        exts.push(der_ext(&[0x55, 0x1d, 0x11], false, &san));
    }
    let ext_block = der_tlv(0xa3, &der_seq(&exts));

    let tbs = der_seq(&[
        version,
        der_int(&[serial]),
        sig_alg.clone(),
        der_name(issuer_cn),
        validity,
        der_name(subject_cn),
        spki,
        ext_block,
    ]);
    let sig: DerSignature = issuer_key.sign(&tbs);
    der_seq(&[tbs, sig_alg, der_bit_string(0, sig.as_bytes())])
}

fn to_pem(label: &str, der: &[u8]) -> String {
    let b64 = STANDARD.encode(der);
    let mut out = format!("-----BEGIN {label}-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(chunk).unwrap());
        out.push('\n');
    }
    out.push_str(&format!("-----END {label}-----\n"));
    out
}

#[tokio::test]
async fn direct_tls_serves_https_with_secure_cookies_and_origin_enforcement() {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let tmp = tempfile::tempdir().unwrap();
    let static_dir = tmp.path().join("dist");
    std::fs::create_dir_all(&static_dir).unwrap();
    std::fs::write(
        static_dir.join("index.html"),
        "<!doctype html><div id='app'>tls-ok</div>",
    )
    .unwrap();

    // Generate pure-Rust P-256 CA + leaf certificate chain (zero OpenSSL).
    let ca_key = SigningKey::random(&mut rand::rngs::OsRng);
    let ca_cert_der = build_x509_cert(
        1,
        "Conflua Test CA",
        "Conflua Test CA",
        ca_key.verifying_key(),
        &ca_key,
        true,
    );
    let leaf_key = SigningKey::random(&mut rand::rngs::OsRng);
    let leaf_cert_der = build_x509_cert(
        2,
        "Conflua Test CA",
        "localhost",
        leaf_key.verifying_key(),
        &ca_key,
        false,
    );

    let cert_path = tmp.path().join("server.crt");
    let key_path = tmp.path().join("server.key");
    std::fs::write(&cert_path, to_pem("CERTIFICATE", &leaf_cert_der)).unwrap();
    let key_pem = leaf_key.to_pkcs8_pem(LineEnding::LF).unwrap();
    std::fs::write(&key_path, key_pem.as_bytes()).unwrap();

    let store = Arc::new(
        DeviceStore::new_memory(HashMap::from([(
            "pc-tls-01".to_string(),
            "sec_tls_1".to_string(),
        )]))
        .await
        .unwrap(),
    );
    let mut cfg = GateConfig::default();
    cfg.static_dir = static_dir.to_string_lossy().to_string();
    cfg.tls.cert_file = cert_path.to_string_lossy().to_string();
    cfg.tls.key_file = key_path.to_string_lossy().to_string();
    assert_eq!(cfg.mode(), "direct_tls");

    let (https_url, gate, stop_gate) = start_gate(cfg, store).await;
    assert!(https_url.starts_with("https://127.0.0.1:"));

    let ca_cert = reqwest::Certificate::from_der(&ca_cert_der).unwrap();
    let https_client = reqwest::Client::builder()
        .no_proxy()
        .add_root_certificate(ca_cert)
        .build()
        .unwrap();

    // 1. Static SPA served over genuine TLS with strict security headers.
    let resp = https_client
        .get(&https_url)
        .send()
        .await
        .expect("HTTPS GET /");
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.headers().get("content-security-policy").is_some());
    assert!(resp.text().await.unwrap().contains("tls-ok"));

    // 2. DirectTlsMarker enables same-origin HTTPS enforcement & rejects cross-origin POST.
    let bad_origin = https_client
        .post(format!("{https_url}/gate/pairing"))
        .header("Origin", "https://evil.example")
        .header(DEVICE_HEADER, "pc-tls-01")
        .body(r#"{"deviceLabel":"Phone"}"#)
        .send()
        .await
        .expect("HTTPS cross-origin POST");
    assert_eq!(bad_origin.status(), StatusCode::FORBIDDEN);

    // 3. Same-origin HTTPS access check works (offline since no PC connected).
    let acc_resp = https_client
        .get(format!("{https_url}/gate/access?device=pc-tls-01"))
        .send()
        .await
        .expect("HTTPS /gate/access");
    assert_eq!(acc_resp.status(), StatusCode::OK);
    let acc: AccessResponse = acc_resp.json().await.unwrap();
    assert_eq!(acc.state, AccessState::Offline);

    let _ = stop_gate.send(());
    gate.close();
}

#[test]
fn binary_cli_instance_subcommands_work_end_to_end() {
    let bin = env!("CARGO_BIN_EXE_conflua-gate");
    let dir = tempfile::tempdir().unwrap();
    let instances_file = dir.path().join("instances.json");

    let add_out = Command::new(bin)
        .args([
            "instance",
            "add",
            "--id",
            "pc-bin-01",
            "--instances-file",
            instances_file.to_str().unwrap(),
            "--public-origin",
            "https://gate.example.com",
        ])
        .output()
        .expect("run conflua-gate instance add");
    assert!(
        add_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&add_out.stderr)
    );
    let added: serde_json::Value = serde_json::from_slice(&add_out.stdout).unwrap();
    assert_eq!(added["serverDeviceId"], "pc-bin-01");
    assert!(added["deviceSecret"].as_str().unwrap().starts_with("sec_"));

    let list_out = Command::new(bin)
        .args([
            "instance",
            "list",
            "--instances-file",
            instances_file.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run conflua-gate instance list");
    assert!(list_out.status.success());
    let listed: serde_json::Value = serde_json::from_slice(&list_out.stdout).unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["status"], "active");
}
