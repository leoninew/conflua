use crate::crypto::format_rfc3339_utc;
use crate::protocol::{
    build_access_result, build_auth_hello_with_metadata, build_device_auth_challenge_result,
    build_device_auth_exchange_result, build_pair_decision, build_ping, build_pong, decode_frame,
    decode_json_payload, FrameType, HEARTBEAT_INTERVAL_SECONDS, HEARTBEAT_TIMEOUT_SECONDS,
    MAX_CHUNK_BYTES, MAX_CONCURRENT_STREAMS, STREAM_WINDOW_BYTES,
};
use crate::stream_mux::{InProcessHttpHandler, StreamGrantVerifier, TunnelStreamMux};
use crate::types::{
    ws_tunnel_url, ConnectionStatus, DeviceAuthChallenge, DeviceGrant, PairingApprovalResult,
    PendingPairing, RemoteAccessError, RemoteInstanceConfig, TunnelStatus,
};
use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, Notify};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

const CONTROL_QUEUE_CAP: usize = 256;
const DATA_QUEUE_CAP: usize = 1024;

pub type TunnelFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Backend callbacks consumed by `RemoteAccessTunnelClient` (implemented by `RemoteAccessManager`).
pub trait TunnelServiceHooks: StreamGrantVerifier + Send + Sync {
    fn register_pair_request(&self, pending: PendingPairing);
    fn issue_gate_challenge(
        &self,
        client_device_id: String,
    ) -> TunnelFuture<'_, Result<DeviceAuthChallenge, RemoteAccessError>>;
    fn exchange_gate_challenge(
        &self,
        challenge_id: String,
        client_device_id: String,
        signature: String,
    ) -> TunnelFuture<'_, Result<(DeviceGrant, String), RemoteAccessError>>;
    fn on_state_changed(&self);
}

#[derive(Debug, Clone)]
pub struct TunnelOptions {
    pub heartbeat_interval: Duration,
    pub heartbeat_timeout: Duration,
    pub reconnect_base: Duration,
    pub reconnect_max: Duration,
    pub max_concurrent_streams: usize,
    pub stream_window_bytes: usize,
    pub max_chunk_bytes: usize,
    pub local_ws_base_url: Option<String>,
}

impl Default for TunnelOptions {
    fn default() -> Self {
        Self {
            heartbeat_interval: Duration::from_secs(HEARTBEAT_INTERVAL_SECONDS),
            heartbeat_timeout: Duration::from_secs(HEARTBEAT_TIMEOUT_SECONDS),
            reconnect_base: Duration::from_secs(1),
            reconnect_max: Duration::from_secs(30),
            max_concurrent_streams: MAX_CONCURRENT_STREAMS,
            stream_window_bytes: STREAM_WINDOW_BYTES,
            max_chunk_bytes: MAX_CHUNK_BYTES,
            local_ws_base_url: None,
        }
    }
}

struct TunnelInner {
    gateway_id: Option<String>,
    app: Arc<dyn InProcessHttpHandler>,
    hooks: Arc<dyn TunnelServiceHooks>,
    options: TunnelOptions,
    state: Mutex<TunnelState>,
    control_tx: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    data_tx: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    active_mux: Mutex<Option<TunnelStreamMux>>,
}

struct TunnelState {
    status: TunnelStatus,
    desired_config: RemoteInstanceConfig,
    generation: u64,
    closed: bool,
    runner: Option<JoinHandle<()>>,
}

/// Outbound WebSocket tunnel client matching Python `RemoteAccessTunnelClient` and Go `gate/`.
#[derive(Clone)]
pub struct RemoteAccessTunnelClient {
    inner: Arc<TunnelInner>,
}

impl RemoteAccessTunnelClient {
    pub fn new(
        app: Arc<dyn InProcessHttpHandler>,
        hooks: Arc<dyn TunnelServiceHooks>,
        gateway_id: Option<String>,
        options: TunnelOptions,
    ) -> Self {
        Self {
            inner: Arc::new(TunnelInner {
                gateway_id,
                app,
                hooks,
                options,
                state: Mutex::new(TunnelState {
                    status: TunnelStatus::default(),
                    desired_config: RemoteInstanceConfig::default(),
                    generation: 0,
                    closed: false,
                    runner: None,
                }),
                control_tx: Mutex::new(None),
                data_tx: Mutex::new(None),
                active_mux: Mutex::new(None),
            }),
        }
    }

    pub fn gateway_id(&self) -> Option<&str> {
        self.inner.gateway_id.as_deref()
    }

    pub fn status(&self) -> TunnelStatus {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .status
            .clone()
    }

    pub fn apply_config(&self, config: RemoteInstanceConfig) {
        let (old_runner, generation, should_spawn) = {
            let mut st = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.closed {
                return;
            }
            st.generation += 1;
            let gen = st.generation;
            st.desired_config = config.clone();
            let old = st.runner.take();
            if !config.enabled {
                st.status = TunnelStatus {
                    connection_status: ConnectionStatus::Disabled,
                    last_error: None,
                    connected_at: None,
                };
                (old, gen, false)
            } else {
                st.status = TunnelStatus {
                    connection_status: ConnectionStatus::Disconnected,
                    last_error: None,
                    connected_at: None,
                };
                (old, gen, true)
            }
        };

        if let Some(runner) = old_runner {
            runner.abort();
        }
        self.clear_session_handles();
        self.inner.hooks.on_state_changed();

        if should_spawn {
            let client = self.clone();
            let handle = tokio::spawn(async move {
                client.run_loop(config, generation).await;
            });
            let mut st = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.generation == generation && !st.closed {
                st.runner = Some(handle);
            } else {
                handle.abort();
            }
        }
    }

    pub fn reconnect(&self) {
        let config = {
            let st = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.closed || !st.desired_config.enabled {
                return;
            }
            st.desired_config.clone()
        };
        self.apply_config(config);
    }

    pub fn send_pair_decision(&self, result: &PairingApprovalResult) {
        let frame = build_pair_decision(
            &result.request_id,
            result.approved,
            result.grant.as_ref().map(|g| g.grant_id.as_str()),
            result.device_token.as_deref(),
        );
        self.enqueue(true, frame);
    }

    pub fn revoke_grant_streams(&self, grant_id: &str) {
        let mux = self
            .inner
            .active_mux
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(mux) = mux {
            mux.revoke_grant_streams(grant_id);
        }
    }

    pub fn close(&self) {
        let old_runner = {
            let mut st = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            st.closed = true;
            st.generation += 1;
            st.runner.take()
        };
        if let Some(runner) = old_runner {
            runner.abort();
        }
        self.clear_session_handles();
    }

    fn clear_session_handles(&self) {
        *self
            .inner
            .control_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        *self.inner.data_tx.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(mux) = self
            .inner
            .active_mux
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            mux.cancel_all_streams();
        }
    }

    fn enqueue(&self, control: bool, bytes: Vec<u8>) {
        let tx = if control {
            self.inner
                .control_tx
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        } else {
            self.inner
                .data_tx
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        };
        if let Some(sender) = tx {
            if let Err(mpsc::error::TrySendError::Full(unsent)) = sender.try_send(bytes) {
                if let Ok(handle) = tokio::runtime::Handle::try_current() {
                    handle.spawn(async move {
                        let _ =
                            tokio::time::timeout(Duration::from_secs(5), sender.send(unsent)).await;
                    });
                }
            }
        }
    }

    fn set_status(
        &self,
        connection_status: ConnectionStatus,
        last_error: Option<String>,
        connected_at: Option<DateTime<Utc>>,
        expected_generation: u64,
    ) {
        let changed = {
            let mut st = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.closed || st.generation != expected_generation {
                return;
            }
            let next = TunnelStatus {
                connection_status,
                last_error,
                connected_at,
            };
            if next != st.status {
                st.status = next;
                true
            } else {
                false
            }
        };
        if changed {
            self.inner.hooks.on_state_changed();
        }
    }

    fn is_current(&self, generation: u64) -> bool {
        let st = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        !st.closed && st.generation == generation
    }

    async fn run_loop(&self, config: RemoteInstanceConfig, generation: u64) {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();

        let ws_url = match ws_tunnel_url(&config.gate_url) {
            Ok(u) => u,
            Err(err) => {
                self.set_status(
                    ConnectionStatus::Error,
                    Some(err.to_string()),
                    None,
                    generation,
                );
                return;
            }
        };
        if config.server_device_id.is_empty() || config.device_secret.is_empty() {
            self.set_status(
                ConnectionStatus::Error,
                Some("Incomplete remote access configuration".to_string()),
                None,
                generation,
            );
            return;
        }

        let mut backoff = self.inner.options.reconnect_base;
        while self.is_current(generation) {
            self.set_status(ConnectionStatus::Connecting, None, None, generation);
            match tokio_tungstenite::connect_async(&ws_url).await {
                Ok((ws_stream, _)) => {
                    if !self.is_current(generation) {
                        return;
                    }
                    match self.run_session(ws_stream, &config, generation).await {
                        Ok(true) => backoff = self.inner.options.reconnect_base,
                        Ok(false) => {
                            if self.status().connection_status == ConnectionStatus::AuthError {
                                return;
                            }
                        }
                        Err(err) => {
                            if !self.is_current(generation) {
                                return;
                            }
                            tracing::warn!("Remote tunnel session interrupted: {err}");
                            self.set_status(
                                ConnectionStatus::Disconnected,
                                Some(err),
                                None,
                                generation,
                            );
                        }
                    }
                }
                Err(err) => {
                    if !self.is_current(generation) {
                        return;
                    }
                    tracing::warn!("Remote tunnel connect failed: {err}");
                    self.set_status(
                        ConnectionStatus::Disconnected,
                        Some(err.to_string()),
                        None,
                        generation,
                    );
                }
            }
            if !self.is_current(generation) {
                return;
            }
            let jitter: f64 = rand::thread_rng().gen_range(0.8..=1.2);
            let sleep_dur = Duration::from_secs_f64(backoff.as_secs_f64() * jitter);
            tokio::time::sleep(sleep_dur).await;
            backoff = (backoff * 2).min(self.inner.options.reconnect_max);
        }
    }

    async fn run_session(
        &self,
        ws_stream: tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        config: &RemoteInstanceConfig,
        generation: u64,
    ) -> Result<bool, String> {
        let (mut ws_sink, mut ws_source) = ws_stream.split();
        let hello = build_auth_hello_with_metadata(
            &config.server_device_id,
            &config.device_secret,
            Some(conflua_domain::VERSION),
            Some(std::env::consts::OS),
            Some(std::env::consts::ARCH),
        );
        ws_sink
            .send(Message::Binary(hello.into()))
            .await
            .map_err(|e| e.to_string())?;

        let raw_auth = tokio::time::timeout(self.inner.options.heartbeat_timeout, ws_source.next())
            .await
            .map_err(|_| "Tunnel auth handshake timed out".to_string())?
            .ok_or_else(|| "Tunnel closed before auth response".to_string())?
            .map_err(|e| e.to_string())?;
        let auth_bytes = match raw_auth {
            Message::Binary(b) => b,
            _ => return Err("Expected binary auth response frame".to_string()),
        };
        let auth_frame = decode_frame(&auth_bytes).map_err(|e| e.to_string())?;
        match auth_frame.frame_type {
            FrameType::AuthError => {
                let detail = decode_json_payload(&auth_frame)
                    .ok()
                    .and_then(|m| {
                        m.get("error")
                            .or_else(|| m.get("code"))
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned)
                    })
                    .unwrap_or_else(|| "Tunnel authentication failed".to_string());
                self.set_status(ConnectionStatus::AuthError, Some(detail), None, generation);
                return Ok(false);
            }
            FrameType::AuthOk => {}
            other => return Err(format!("Expected AUTH_OK, got {other:?}")),
        }

        let (control_tx, mut control_rx) = mpsc::channel::<Vec<u8>>(CONTROL_QUEUE_CAP);
        let (data_tx, mut data_rx) = mpsc::channel::<Vec<u8>>(DATA_QUEUE_CAP);
        *self
            .inner
            .control_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(control_tx.clone());
        *self.inner.data_tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(data_tx.clone());

        let mux = TunnelStreamMux::with_channels_and_ws(
            Arc::clone(&self.inner.app),
            Arc::clone(&self.inner.hooks) as Arc<dyn StreamGrantVerifier>,
            control_tx.clone(),
            data_tx.clone(),
            self.inner.options.local_ws_base_url.clone(),
            self.inner.options.max_concurrent_streams,
            self.inner.options.stream_window_bytes,
            self.inner.options.max_chunk_bytes,
        );
        *self
            .inner
            .active_mux
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(mux.clone());

        self.set_status(
            ConnectionStatus::Connected,
            None,
            Some(Utc::now()),
            generation,
        );

        let pong_notify = Arc::new(Notify::new());
        let writer = tokio::spawn(async move {
            loop {
                // Always prioritize control frames over data frames.
                while let Ok(ctrl) = control_rx.try_recv() {
                    if ws_sink.send(Message::Binary(ctrl.into())).await.is_err() {
                        return;
                    }
                }
                tokio::select! {
                    biased;
                    ctrl = control_rx.recv() => {
                        match ctrl {
                            Some(bytes) => {
                                if ws_sink.send(Message::Binary(bytes.into())).await.is_err() {
                                    return;
                                }
                            }
                            None => return,
                        }
                    }
                    data = data_rx.recv() => {
                        match data {
                            Some(bytes) => {
                                if ws_sink.send(Message::Binary(bytes.into())).await.is_err() {
                                    return;
                                }
                            }
                            None => return,
                        }
                    }
                }
            }
        });

        let hb_interval = self.inner.options.heartbeat_interval;
        let hb_timeout = self.inner.options.heartbeat_timeout;
        let hb_tx = control_tx.clone();
        let hb_pong = Arc::clone(&pong_notify);
        let heartbeat = tokio::spawn(async move {
            loop {
                tokio::time::sleep(hb_interval).await;
                let notified = hb_pong.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                if hb_tx.send(build_ping(&[])).await.is_err() {
                    return;
                }
                if tokio::time::timeout(hb_timeout, notified).await.is_err() {
                    return;
                }
            }
        });

        let mut reader_err: Option<String> = None;
        let reader_mux = mux.clone();
        let reader_hooks = Arc::clone(&self.inner.hooks);
        let reader_ctrl = control_tx.clone();
        let reader_server_id = config.server_device_id.clone();
        let reader_gw_id = self.inner.gateway_id.clone();
        let reader_pong = Arc::clone(&pong_notify);

        let reader = tokio::spawn(async move {
            while let Some(msg_res) = ws_source.next().await {
                let msg = match msg_res {
                    Ok(m) => m,
                    Err(err) => {
                        reader_err = Some(err.to_string());
                        break;
                    }
                };
                let bytes = match msg {
                    Message::Binary(b) => b,
                    Message::Close(_) => break,
                    _ => continue,
                };
                let Ok(frame) = decode_frame(&bytes) else {
                    tracing::warn!("Ignoring malformed remote tunnel frame");
                    continue;
                };
                match frame.frame_type {
                    FrameType::Ping => {
                        let _ = reader_ctrl.try_send(build_pong(&frame.payload));
                    }
                    FrameType::Pong => reader_pong.notify_waiters(),
                    FrameType::GrantRevokedAck => {}
                    FrameType::PairRequest => {
                        if let Ok(payload) = decode_json_payload(&frame) {
                            let req_id = payload
                                .get("requestId")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            if !req_id.is_empty() {
                                let expires_at = payload
                                    .get("expiresAt")
                                    .and_then(Value::as_str)
                                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                                    .map(|dt| dt.with_timezone(&Utc))
                                    .unwrap_or_else(Utc::now);
                                let opt_str = |k: &str| {
                                    payload
                                        .get(k)
                                        .and_then(Value::as_str)
                                        .filter(|s| !s.is_empty())
                                        .map(ToOwned::to_owned)
                                };
                                reader_hooks.register_pair_request(PendingPairing {
                                    request_id: req_id.to_string(),
                                    server_device_id: opt_str("serverDeviceId")
                                        .unwrap_or_else(|| reader_server_id.clone()),
                                    device_label: opt_str("deviceLabel")
                                        .unwrap_or_else(|| "Remote Browser".to_string()),
                                    fingerprint: opt_str("fingerprint").unwrap_or_default(),
                                    confirm_code: opt_str("confirmCode").unwrap_or_default(),
                                    received_at: Utc::now(),
                                    expires_at,
                                    access_mode: crate::types::AccessMode::Gate,
                                    client_device_id: opt_str("clientDeviceId"),
                                    client_key_algorithm: opt_str("clientKeyAlgorithm"),
                                    client_public_key: opt_str("clientPublicKey"),
                                    client_proof: opt_str("clientProof"),
                                    client_proof_issued_at: opt_str("clientProofIssuedAt"),
                                    gateway_id: reader_gw_id.clone(),
                                });
                            }
                        }
                    }
                    FrameType::AccessCheck => {
                        if let Ok(payload) = decode_json_payload(&frame) {
                            let req_id = payload
                                .get("requestId")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let token = payload
                                .get("grantToken")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let hooks = Arc::clone(&reader_hooks);
                            let sid = reader_server_id.clone();
                            let ctx = reader_ctrl.clone();
                            tokio::spawn(async move {
                                let grant = hooks.verify_gate_grant(sid, token).await;
                                let _ = ctx.try_send(build_access_result(
                                    &req_id,
                                    grant.is_some(),
                                    grant.as_ref().map(|g| g.grant_id.as_str()),
                                ));
                            });
                        }
                    }
                    FrameType::DeviceAuthChallenge => {
                        if let Ok(payload) = decode_json_payload(&frame) {
                            let req_id = payload
                                .get("requestId")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let mode = payload.get("accessMode").and_then(Value::as_str);
                            let cid = payload.get("clientDeviceId").and_then(Value::as_str);
                            match (req_id.is_empty(), mode, cid) {
                                (false, Some("gate"), Some(cid_str)) => {
                                    let hooks = Arc::clone(&reader_hooks);
                                    let cid = cid_str.to_string();
                                    let ctx = reader_ctrl.clone();
                                    tokio::spawn(async move {
                                        let frame = match hooks.issue_gate_challenge(cid).await {
                                            Ok(chl) => build_device_auth_challenge_result(
                                                &req_id,
                                                true,
                                                None,
                                                Some(&chl.challenge_id),
                                                Some(&chl.nonce),
                                                Some(&chl.server_device_id),
                                                Some(&format_rfc3339_utc(chl.expires_at)),
                                            ),
                                            Err(err) => build_device_auth_challenge_result(
                                                &req_id,
                                                false,
                                                Some(err.code()),
                                                None,
                                                None,
                                                None,
                                                None,
                                            ),
                                        };
                                        let _ = ctx.try_send(frame);
                                    });
                                }
                                _ => {
                                    let _ =
                                        reader_ctrl.try_send(build_device_auth_challenge_result(
                                            &req_id,
                                            false,
                                            Some("invalid_device_auth"),
                                            None,
                                            None,
                                            None,
                                            None,
                                        ));
                                }
                            }
                        }
                    }
                    FrameType::DeviceAuthExchange => {
                        if let Ok(payload) = decode_json_payload(&frame) {
                            let req_id = payload
                                .get("requestId")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let mode = payload.get("accessMode").and_then(Value::as_str);
                            let chl_id = payload.get("challengeId").and_then(Value::as_str);
                            let cid = payload.get("clientDeviceId").and_then(Value::as_str);
                            let sig = payload.get("signature").and_then(Value::as_str);
                            match (req_id.is_empty(), mode, chl_id, cid, sig) {
                                (false, Some("gate"), Some(chl_s), Some(cid_s), Some(sig_s)) => {
                                    let hooks = Arc::clone(&reader_hooks);
                                    let chl_id = chl_s.to_string();
                                    let cid = cid_s.to_string();
                                    let sig = sig_s.to_string();
                                    let ctx = reader_ctrl.clone();
                                    tokio::spawn(async move {
                                        let frame = match hooks
                                            .exchange_gate_challenge(chl_id, cid, sig)
                                            .await
                                        {
                                            Ok((grant, token)) => {
                                                build_device_auth_exchange_result(
                                                    &req_id,
                                                    true,
                                                    None,
                                                    Some(&grant.grant_id),
                                                    Some(&token),
                                                    Some(&grant.server_device_id),
                                                )
                                            }
                                            Err(err) => build_device_auth_exchange_result(
                                                &req_id,
                                                false,
                                                Some(err.code()),
                                                None,
                                                None,
                                                None,
                                            ),
                                        };
                                        let _ = ctx.try_send(frame);
                                    });
                                }
                                _ => {
                                    let _ =
                                        reader_ctrl.try_send(build_device_auth_exchange_result(
                                            &req_id,
                                            false,
                                            Some("invalid_device_auth"),
                                            None,
                                            None,
                                            None,
                                        ));
                                }
                            }
                        }
                    }
                    FrameType::HttpReqHead => {
                        reader_mux.open_http_stream(&frame, &reader_server_id)
                    }
                    FrameType::HttpReqBody => reader_mux.feed_http_body(&frame).await,
                    FrameType::StreamWindow => {
                        if let Ok(payload) = decode_json_payload(&frame) {
                            let delta = payload
                                .get("deltaBytes")
                                .and_then(Value::as_u64)
                                .unwrap_or(0) as usize;
                            reader_mux.replenish_window(frame.stream_id, delta);
                        }
                    }
                    FrameType::StreamReset => {
                        reader_mux.cancel_stream(frame.stream_id, false, "", "");
                    }
                    FrameType::WsOpen => {
                        reader_mux.open_ws_stream(&frame, &reader_server_id);
                    }
                    FrameType::WsMsg => {
                        reader_mux.feed_ws_msg(&frame).await;
                    }
                    FrameType::WsClose => {
                        reader_mux.feed_ws_close(&frame).await;
                    }
                    _ => {}
                }
            }
            reader_err
        });

        let mut writer = writer;
        let mut heartbeat = heartbeat;
        let mut reader = reader;
        let session_result = tokio::select! {
            _ = &mut writer => {
                heartbeat.abort();
                reader.abort();
                Ok(true)
            }
            _ = &mut heartbeat => {
                writer.abort();
                reader.abort();
                Err("Tunnel heartbeat pong timed out".to_string())
            }
            res = &mut reader => {
                writer.abort();
                heartbeat.abort();
                match res {
                    Ok(Some(err)) => Err(err),
                    _ => Ok(true),
                }
            }
        };

        self.clear_session_handles();
        if self.is_current(generation)
            && self.status().connection_status == ConnectionStatus::Connected
        {
            self.set_status(ConnectionStatus::Disconnected, None, None, generation);
        }
        session_result
    }
}
