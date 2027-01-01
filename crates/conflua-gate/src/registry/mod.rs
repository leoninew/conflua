//! Tunnel connection registry: `/tunnel/v1` handshake, multi-generation takeover, and lookup.

pub mod session;
pub mod stream;

use std::collections::HashMap;
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use chrono::{DateTime, Utc};
use conflua_protocol::{
    decode_frame, decode_json_payload, encode_json_frame, AuthErrorPayload, AuthHelloPayload,
    AuthOkPayload, FrameType, PairDecisionPayload, FLAG_FIN, HEARTBEAT_INTERVAL_SECONDS,
    HEARTBEAT_TIMEOUT_SECONDS, MAX_CONCURRENT_STREAMS, MAX_WS_MESSAGE_SIZE, STREAM_WINDOW_BYTES,
};
use futures_util::{SinkExt, StreamExt};

use crate::devices::{DeviceStore, TunnelClientMetadata};
pub use session::{ActiveTunnelSnapshot, TunnelSession};
pub use stream::{StreamError, StreamHandle, StreamMessage};

pub type PairDecisionCallback = Arc<dyn Fn(&str, PairDecisionPayload) + Send + Sync>;
pub type VerifierFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait DeviceVerifier: Send + Sync {
    fn has_active_device(&self, server_device_id: &str) -> bool;
    fn authenticate_or_register<'a>(
        &'a self,
        server_device_id: &'a str,
        secret: &'a str,
        auto_register: bool,
        max_devices: usize,
    ) -> VerifierFuture<'a, bool>;
    fn record_tunnel_connected<'a>(
        &'a self,
        _server_device_id: &'a str,
        _meta: &'a TunnelClientMetadata,
        _connected_at: DateTime<Utc>,
    ) -> VerifierFuture<'a, ()> {
        Box::pin(async {})
    }
    fn record_tunnel_disconnected<'a>(
        &'a self,
        _server_device_id: &'a str,
        _disconnected_at: DateTime<Utc>,
    ) -> VerifierFuture<'a, ()> {
        Box::pin(async {})
    }
}

impl DeviceVerifier for DeviceStore {
    fn has_active_device(&self, server_device_id: &str) -> bool {
        DeviceStore::has_active_device(self, server_device_id)
    }

    fn authenticate_or_register<'a>(
        &'a self,
        server_device_id: &'a str,
        secret: &'a str,
        auto_register: bool,
        max_devices: usize,
    ) -> VerifierFuture<'a, bool> {
        Box::pin(DeviceStore::authenticate_or_register(
            self,
            server_device_id,
            secret,
            auto_register,
            max_devices,
        ))
    }

    fn record_tunnel_connected<'a>(
        &'a self,
        server_device_id: &'a str,
        meta: &'a TunnelClientMetadata,
        connected_at: DateTime<Utc>,
    ) -> VerifierFuture<'a, ()> {
        Box::pin(DeviceStore::record_tunnel_connected(
            self,
            server_device_id,
            meta,
            connected_at,
        ))
    }

    fn record_tunnel_disconnected<'a>(
        &'a self,
        server_device_id: &'a str,
        disconnected_at: DateTime<Utc>,
    ) -> VerifierFuture<'a, ()> {
        Box::pin(DeviceStore::record_tunnel_disconnected(
            self,
            server_device_id,
            disconnected_at,
        ))
    }
}

#[derive(Debug, Clone)]
pub struct RegistryConfig {
    pub heartbeat_interval: Duration,
    pub heartbeat_timeout: Duration,
    pub max_concurrent_streams: usize,
    pub stream_window_bytes: usize,
    pub auto_register: bool,
    pub max_registered_devices: usize,
}

impl Default for RegistryConfig {
    fn default() -> Self {
        Self {
            heartbeat_interval: Duration::from_secs(HEARTBEAT_INTERVAL_SECONDS),
            heartbeat_timeout: Duration::from_secs(HEARTBEAT_TIMEOUT_SECONDS),
            max_concurrent_streams: MAX_CONCURRENT_STREAMS,
            stream_window_bytes: STREAM_WINDOW_BYTES,
            auto_register: true,
            max_registered_devices: 128,
        }
    }
}

impl RegistryConfig {
    fn normalized(mut self) -> Self {
        if self.heartbeat_interval.is_zero() {
            self.heartbeat_interval = Duration::from_secs(HEARTBEAT_INTERVAL_SECONDS);
        }
        if self.heartbeat_timeout.is_zero() {
            self.heartbeat_timeout = Duration::from_secs(HEARTBEAT_TIMEOUT_SECONDS);
        }
        if self.max_concurrent_streams == 0 {
            self.max_concurrent_streams = MAX_CONCURRENT_STREAMS;
        }
        if self.stream_window_bytes == 0 {
            self.stream_window_bytes = STREAM_WINDOW_BYTES;
        }
        self
    }
}

struct RegistryState {
    tunnels: HashMap<String, Arc<TunnelSession>>,
    generations: HashMap<String, u64>,
    on_pair_decision: Option<PairDecisionCallback>,
}

pub struct Registry {
    verifier: Arc<dyn DeviceVerifier>,
    cfg: RegistryConfig,
    state: RwLock<RegistryState>,
}

impl Registry {
    pub fn new(
        verifier: Arc<dyn DeviceVerifier>,
        cfg: RegistryConfig,
        on_pair_decision: Option<PairDecisionCallback>,
    ) -> Arc<Self> {
        Arc::new(Self {
            verifier,
            cfg: cfg.normalized(),
            state: RwLock::new(RegistryState {
                tunnels: HashMap::new(),
                generations: HashMap::new(),
                on_pair_decision,
            }),
        })
    }

    pub fn set_pair_decision_handler(&self, cb: Option<PairDecisionCallback>) {
        let mut guard = self.state.write().unwrap_or_else(|p| p.into_inner());
        guard.on_pair_decision = cb;
    }

    pub fn has_device(&self, server_device_id: &str) -> bool {
        self.verifier.has_active_device(server_device_id)
    }

    pub fn get(&self, server_device_id: &str) -> Option<Arc<TunnelSession>> {
        let guard = self.state.read().unwrap_or_else(|p| p.into_inner());
        guard.tunnels.get(server_device_id).cloned()
    }

    pub fn active_snapshots(&self) -> Vec<ActiveTunnelSnapshot> {
        let sessions: Vec<Arc<TunnelSession>> = {
            let guard = self.state.read().unwrap_or_else(|p| p.into_inner());
            guard.tunnels.values().cloned().collect()
        };
        let mut out: Vec<ActiveTunnelSnapshot> = sessions
            .into_iter()
            .filter(|sess| !sess.is_closed())
            .map(|sess| sess.snapshot())
            .collect();
        out.sort_by(|a, b| a.server_device_id.cmp(&b.server_device_id));
        out
    }

    pub fn close_all(&self) {
        let all: Vec<Arc<TunnelSession>> = {
            let mut guard = self.state.write().unwrap_or_else(|p| p.into_inner());
            guard.tunnels.drain().map(|(_, sess)| sess).collect()
        };
        for sess in all {
            sess.close(1001, "Gate shutting down");
        }
    }

    pub fn handle_tunnel(
        self: &Arc<Self>,
        ws: WebSocketUpgrade,
        remote_addr: Option<SocketAddr>,
    ) -> Response {
        let reg = Arc::clone(self);
        ws.max_message_size(MAX_WS_MESSAGE_SIZE)
            .max_frame_size(MAX_WS_MESSAGE_SIZE)
            .on_upgrade(move |socket| async move {
                reg.serve_tunnel_socket(socket, remote_addr).await;
            })
    }

    async fn serve_tunnel_socket(
        self: Arc<Self>,
        mut socket: WebSocket,
        remote_addr: Option<SocketAddr>,
    ) {
        let remote_str = remote_addr
            .map(|a| a.to_string())
            .unwrap_or_else(|| "unknown".to_string());

        let raw_hello = match tokio::time::timeout(self.cfg.heartbeat_timeout, socket.recv()).await
        {
            Ok(Some(Ok(Message::Binary(bytes)))) => bytes,
            other => {
                tracing::warn!(
                    remoteAddr = %remote_str,
                    reason = "missing_auth_hello",
                    detail = ?other.err(),
                    "tunnel handshake rejected"
                );
                let _ = socket
                    .send(Message::Close(Some(CloseFrame {
                        code: 1008,
                        reason: "missing auth_hello".into(),
                    })))
                    .await;
                let _ = socket.close().await;
                return;
            }
        };

        let hello_frame = match decode_frame(&raw_hello) {
            Ok(frame) if frame.frame_type == FrameType::AuthHello && frame.stream_id == 0 => frame,
            _ => {
                tracing::warn!(
                    remoteAddr = %remote_str,
                    reason = "invalid_auth_frame",
                    "tunnel handshake rejected"
                );
                self.reject_auth(&mut socket, "Expected auth.hello control frame")
                    .await;
                return;
            }
        };

        let hello = match decode_json_payload::<AuthHelloPayload>(&hello_frame) {
            Ok(payload) => payload,
            Err(_) => {
                self.reject_auth(&mut socket, "Invalid device credentials")
                    .await;
                return;
            }
        };

        if !self
            .verifier
            .authenticate_or_register(
                &hello.server_device_id,
                &hello.device_secret,
                self.cfg.auto_register,
                self.cfg.max_registered_devices,
            )
            .await
        {
            self.reject_auth(&mut socket, "Invalid device credentials")
                .await;
            return;
        }

        let client_meta = TunnelClientMetadata::sanitize(
            hello.app_version.as_deref(),
            hello.platform.as_deref(),
            hello.arch.as_deref(),
        );
        let connected_at = Utc::now();
        self.verifier
            .record_tunnel_connected(&hello.server_device_id, &client_meta, connected_at)
            .await;

        let (gen, previous, session, channels) = {
            let mut guard = self.state.write().unwrap_or_else(|p| p.into_inner());
            let entry = guard
                .generations
                .entry(hello.server_device_id.clone())
                .or_insert(0);
            *entry += 1;
            let gen = *entry;
            let on_pair_decision = guard.on_pair_decision.clone();
            let (session, channels) = TunnelSession::new(
                hello.server_device_id.clone(),
                gen,
                connected_at,
                client_meta.clone(),
                self.cfg.clone(),
                on_pair_decision,
            );
            let previous = guard
                .tunnels
                .insert(hello.server_device_id.clone(), Arc::clone(&session));
            (gen, previous, session, channels)
        };

        if let Some(ref prev) = previous {
            prev.close(4001, "Superseded by new tunnel generation");
        }

        let auth_ok = match encode_json_frame(
            FrameType::AuthOk,
            0,
            FLAG_FIN,
            &AuthOkPayload {
                server_device_id: hello.server_device_id.clone(),
                generation: gen,
            },
        ) {
            Ok(bytes) => bytes,
            Err(err) => {
                tracing::warn!(
                    serverDeviceId = %hello.server_device_id,
                    generation = gen,
                    error = %err,
                    "tunnel auth_ok encode failed"
                );
                session.close(1011, "failed encoding auth_ok");
                self.remove_if_match(&hello.server_device_id, &session);
                return;
            }
        };

        if session.send_control(auth_ok).await.is_err() {
            tracing::warn!(
                serverDeviceId = %hello.server_device_id,
                generation = gen,
                "tunnel auth_ok send failed"
            );
            session.close(1011, "failed sending auth_ok");
            self.remove_if_match(&hello.server_device_id, &session);
            return;
        }

        tracing::info!(
            serverDeviceId = %hello.server_device_id,
            generation = gen,
            remoteAddr = %remote_str,
            replacedPrevious = previous.is_some(),
            appVersion = client_meta.app_version.as_deref().unwrap_or("unknown"),
            platform = client_meta.platform.as_deref().unwrap_or("unknown"),
            arch = client_meta.arch.as_deref().unwrap_or("unknown"),
            "tunnel connected"
        );

        let (ws_tx, ws_rx) = socket.split();
        session.run(ws_tx, ws_rx, channels).await;

        session.close(1000, "session ended");
        let removed_active = self.remove_if_match(&hello.server_device_id, &session);
        if removed_active {
            self.verifier
                .record_tunnel_disconnected(&hello.server_device_id, Utc::now())
                .await;
        }
        tracing::info!(
            serverDeviceId = %hello.server_device_id,
            generation = gen,
            "tunnel disconnected"
        );
    }

    fn remove_if_match(&self, server_device_id: &str, session: &Arc<TunnelSession>) -> bool {
        let mut guard = self.state.write().unwrap_or_else(|p| p.into_inner());
        let matches = guard
            .tunnels
            .get(server_device_id)
            .is_some_and(|existing| Arc::ptr_eq(existing, session));
        if matches {
            guard.tunnels.remove(server_device_id);
        }
        matches
    }

    async fn reject_auth(&self, socket: &mut WebSocket, message: &str) {
        if let Ok(err_bytes) = encode_json_frame(
            FrameType::AuthError,
            0,
            FLAG_FIN,
            &AuthErrorPayload {
                code: "auth_error".to_string(),
                error: Some(message.to_string()),
            },
        ) {
            let _ = tokio::time::timeout(
                self.cfg.heartbeat_timeout,
                socket.send(Message::Binary(err_bytes.into())),
            )
            .await;
        }
        let _ = tokio::time::timeout(
            Duration::from_secs(1),
            socket.send(Message::Close(Some(CloseFrame {
                code: 4401,
                reason: format!("auth_error: {message}").into(),
            }))),
        )
        .await;
        let _ = socket.close().await;
    }
}
