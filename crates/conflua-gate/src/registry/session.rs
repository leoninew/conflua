//! Active tunnel WebSocket session: priority writer, heartbeat watchdog, control RPCs, and stream demux.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::ws::{CloseFrame, Message, WebSocket};
use chrono::{DateTime, Utc};
use conflua_protocol::{
    decode_frame, decode_json_payload, encode_frame, encode_json_frame, AccessCheckPayload,
    AccessResultPayload, DeviceAuthChallengePayload, DeviceAuthChallengeResultPayload,
    DeviceAuthExchangePayload, DeviceAuthExchangeResultPayload, ErrorCode, Frame, FrameType,
    GrantRevokedAckPayload, GrantRevokedPayload, HttpRespHeadPayload, PairDecisionPayload,
    PairRequestPayload, StreamResetPayload, StreamWindowPayload, WsOpenedPayload, FLAG_FIN,
};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tokio::sync::{mpsc, oneshot, watch};

use crate::http_error::new_request_id;
use crate::instances::TunnelClientMetadata;
use crate::registry::stream::{StreamError, StreamHandle, StreamMessage};
use crate::registry::{PairDecisionCallback, RegistryConfig};

const CONTROL_CHANNEL_CAP: usize = 256;
const DATA_CHANNEL_CAP: usize = 1024;

#[derive(Debug, Clone)]
pub struct ActiveTunnelSnapshot {
    pub server_device_id: String,
    pub generation: u64,
    pub connected_at: DateTime<Utc>,
    pub app_version: Option<String>,
    pub platform: Option<String>,
    pub arch: Option<String>,
    pub active_streams: usize,
}

pub struct TunnelSession {
    pub server_device_id: String,
    pub generation: u64,
    pub connected_at: DateTime<Utc>,
    pub client_meta: TunnelClientMetadata,
    cfg: RegistryConfig,
    on_pair_decision: Option<PairDecisionCallback>,

    control_tx: mpsc::Sender<Vec<u8>>,
    data_tx: mpsc::Sender<Vec<u8>>,
    close_tx: watch::Sender<Option<(u16, String)>>,
    close_rx: watch::Receiver<Option<(u16, String)>>,
    closed: AtomicBool,

    streams: Mutex<HashMap<u32, Arc<StreamHandle>>>,
    next_stream_id: AtomicU32,

    pending_access: Mutex<HashMap<String, oneshot::Sender<AccessResultPayload>>>,
    pending_challenges: Mutex<HashMap<String, oneshot::Sender<DeviceAuthChallengeResultPayload>>>,
    pending_exchanges: Mutex<HashMap<String, oneshot::Sender<DeviceAuthExchangeResultPayload>>>,

    pong_waiter: Mutex<Option<oneshot::Sender<()>>>,
}

pub(crate) struct SessionChannels {
    pub control_rx: mpsc::Receiver<Vec<u8>>,
    pub data_rx: mpsc::Receiver<Vec<u8>>,
}

impl TunnelSession {
    pub(crate) fn new(
        server_device_id: String,
        generation: u64,
        connected_at: DateTime<Utc>,
        client_meta: TunnelClientMetadata,
        cfg: RegistryConfig,
        on_pair_decision: Option<PairDecisionCallback>,
    ) -> (Arc<Self>, SessionChannels) {
        let (control_tx, control_rx) = mpsc::channel(CONTROL_CHANNEL_CAP);
        let (data_tx, data_rx) = mpsc::channel(DATA_CHANNEL_CAP);
        let (close_tx, close_rx) = watch::channel(None);
        let session = Arc::new(Self {
            server_device_id,
            generation,
            connected_at,
            client_meta,
            cfg,
            on_pair_decision,
            control_tx,
            data_tx,
            close_tx,
            close_rx,
            closed: AtomicBool::new(false),
            streams: Mutex::new(HashMap::new()),
            next_stream_id: AtomicU32::new(0),
            pending_access: Mutex::new(HashMap::new()),
            pending_challenges: Mutex::new(HashMap::new()),
            pending_exchanges: Mutex::new(HashMap::new()),
            pong_waiter: Mutex::new(None),
        });
        (
            session,
            SessionChannels {
                control_rx,
                data_rx,
            },
        )
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    pub fn active_stream_count(&self) -> usize {
        self.streams.lock().unwrap_or_else(|p| p.into_inner()).len()
    }

    pub fn snapshot(&self) -> ActiveTunnelSnapshot {
        ActiveTunnelSnapshot {
            server_device_id: self.server_device_id.clone(),
            generation: self.generation,
            connected_at: self.connected_at,
            app_version: self.client_meta.app_version.clone(),
            platform: self.client_meta.platform.clone(),
            arch: self.client_meta.arch.clone(),
            active_streams: self.active_stream_count(),
        }
    }

    pub async fn wait_done(&self) {
        let mut rx = self.close_rx.clone();
        if rx.borrow().is_some() {
            return;
        }
        let _ = rx.wait_for(|v| v.is_some()).await;
    }

    pub fn close(&self, code: u16, reason: impl Into<String>) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = self.close_tx.send(Some((code, reason.into())));
        self.fail_pending();
    }

    fn fail_pending(&self) {
        self.pending_access
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        self.pending_challenges
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        self.pending_exchanges
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        let _ = self
            .pong_waiter
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();

        let all_streams: Vec<Arc<StreamHandle>> = {
            let mut guard = self.streams.lock().unwrap_or_else(|p| p.into_inner());
            guard.drain().map(|(_, st)| st).collect()
        };
        for st in all_streams {
            st.abort(ErrorCode::DeviceOffline.as_str(), "Tunnel disconnected");
        }
    }

    pub async fn send_control(&self, frame_bytes: Vec<u8>) -> Result<(), StreamError> {
        if self.is_closed() {
            return Err(StreamError::InstanceOffline);
        }
        tokio::select! {
            biased;
            _ = self.wait_done() => Err(StreamError::InstanceOffline),
            res = self.control_tx.send(frame_bytes) => {
                res.map_err(|_| StreamError::InstanceOffline)
            }
        }
    }

    pub async fn send_control_timeout(
        &self,
        frame_bytes: Vec<u8>,
        timeout: Duration,
    ) -> Result<(), StreamError> {
        match tokio::time::timeout(timeout, self.send_control(frame_bytes)).await {
            Ok(res) => res,
            Err(_) => Err(StreamError::Timeout),
        }
    }

    pub(crate) fn try_send_control(&self, frame_bytes: Vec<u8>) -> bool {
        if self.is_closed() {
            return false;
        }
        self.control_tx.try_send(frame_bytes).is_ok()
    }

    pub async fn send_data(&self, frame_bytes: Vec<u8>) -> Result<(), StreamError> {
        if self.is_closed() {
            return Err(StreamError::InstanceOffline);
        }
        tokio::select! {
            biased;
            _ = self.wait_done() => Err(StreamError::InstanceOffline),
            res = self.data_tx.send(frame_bytes) => {
                res.map_err(|_| StreamError::InstanceOffline)
            }
        }
    }

    pub async fn send_data_timeout(
        &self,
        frame_bytes: Vec<u8>,
        timeout: Duration,
    ) -> Result<(), StreamError> {
        match tokio::time::timeout(timeout, self.send_data(frame_bytes)).await {
            Ok(res) => res,
            Err(_) => Err(StreamError::Timeout),
        }
    }

    pub(crate) fn try_send_data(&self, frame_bytes: Vec<u8>) -> bool {
        if self.is_closed() {
            return false;
        }
        self.data_tx.try_send(frame_bytes).is_ok()
    }

    pub fn open_stream(self: &Arc<Self>) -> Result<Arc<StreamHandle>, StreamError> {
        let mut guard = self.streams.lock().unwrap_or_else(|p| p.into_inner());
        if self.is_closed() {
            return Err(StreamError::InstanceOffline);
        }
        if guard.len() >= self.cfg.max_concurrent_streams {
            return Err(StreamError::MaxStreamsReached);
        }
        let id = loop {
            let candidate = self
                .next_stream_id
                .fetch_add(1, Ordering::Relaxed)
                .wrapping_add(1);
            if candidate != 0 && !guard.contains_key(&candidate) {
                break candidate;
            }
        };
        let handle =
            StreamHandle::new(id, Some(Arc::downgrade(self)), self.cfg.stream_window_bytes);
        guard.insert(id, Arc::clone(&handle));
        Ok(handle)
    }

    pub(crate) fn remove_stream(&self, id: u32) {
        self.streams
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&id);
    }

    async fn do_control_rpc<Req, Resp>(
        &self,
        pending: &Mutex<HashMap<String, oneshot::Sender<Resp>>>,
        frame_type: FrameType,
        timeout: Duration,
        build_payload: impl FnOnce(String) -> Req,
    ) -> Result<Resp, StreamError>
    where
        Req: Serialize,
    {
        let req_id = new_request_id();
        let (tx, rx) = oneshot::channel();
        {
            let mut guard = pending.lock().unwrap_or_else(|p| p.into_inner());
            if self.is_closed() {
                return Err(StreamError::InstanceOffline);
            }
            guard.insert(req_id.clone(), tx);
        }

        struct Cleanup<'a, R> {
            pending: &'a Mutex<HashMap<String, oneshot::Sender<R>>>,
            req_id: String,
        }
        impl<R> Drop for Cleanup<'_, R> {
            fn drop(&mut self) {
                self.pending
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(&self.req_id);
            }
        }
        let _cleanup = Cleanup {
            pending,
            req_id: req_id.clone(),
        };

        let payload = build_payload(req_id);
        let frame_bytes = encode_json_frame(frame_type, 0, FLAG_FIN, &payload)?;

        let rpc_fut = async {
            self.send_control(frame_bytes).await?;
            tokio::select! {
                biased;
                _ = self.wait_done() => Err(StreamError::InstanceOffline),
                res = rx => res.map_err(|_| StreamError::InstanceOffline),
            }
        };

        match tokio::time::timeout(timeout, rpc_fut).await {
            Ok(res) => res,
            Err(_) => Err(StreamError::Timeout),
        }
    }

    pub async fn check_access(
        &self,
        token: &str,
        timeout: Duration,
    ) -> Result<AccessResultPayload, StreamError> {
        let token = token.to_string();
        self.do_control_rpc(
            &self.pending_access,
            FrameType::AccessCheck,
            timeout,
            move |request_id| AccessCheckPayload {
                request_id,
                grant_token: token,
            },
        )
        .await
    }

    pub async fn request_device_auth_challenge(
        &self,
        client_device_id: &str,
        access_mode: &str,
        timeout: Duration,
    ) -> Result<DeviceAuthChallengeResultPayload, StreamError> {
        let client_device_id = client_device_id.to_string();
        let access_mode = access_mode.to_string();
        self.do_control_rpc(
            &self.pending_challenges,
            FrameType::DeviceAuthChallenge,
            timeout,
            move |request_id| DeviceAuthChallengePayload {
                request_id,
                client_device_id,
                access_mode,
            },
        )
        .await
    }

    pub async fn request_device_auth_exchange(
        &self,
        challenge_id: &str,
        client_device_id: &str,
        signature: &str,
        access_mode: &str,
        timeout: Duration,
    ) -> Result<DeviceAuthExchangeResultPayload, StreamError> {
        let challenge_id = challenge_id.to_string();
        let client_device_id = client_device_id.to_string();
        let signature = signature.to_string();
        let access_mode = access_mode.to_string();
        self.do_control_rpc(
            &self.pending_exchanges,
            FrameType::DeviceAuthExchange,
            timeout,
            move |request_id| DeviceAuthExchangePayload {
                request_id,
                challenge_id,
                client_device_id,
                signature,
                access_mode,
            },
        )
        .await
    }

    pub async fn send_pair_request(
        &self,
        req: PairRequestPayload,
        timeout: Duration,
    ) -> Result<(), StreamError> {
        let frame_bytes = encode_json_frame(FrameType::PairRequest, 0, FLAG_FIN, &req)?;
        self.send_control_timeout(frame_bytes, timeout).await
    }

    pub(crate) async fn run(
        self: &Arc<Self>,
        ws_tx: SplitSink<WebSocket, Message>,
        ws_rx: SplitStream<WebSocket>,
        channels: SessionChannels,
    ) {
        let writer_session = Arc::clone(self);
        let writer = tokio::spawn(async move {
            writer_session
                .write_loop(ws_tx, channels.control_rx, channels.data_rx)
                .await;
        });

        let hb_session = Arc::clone(self);
        let heartbeat = tokio::spawn(async move {
            hb_session.heartbeat_loop().await;
        });

        let reader_session = Arc::clone(self);
        let reader = tokio::spawn(async move {
            reader_session.read_loop(ws_rx).await;
        });

        let _ = tokio::join!(writer, heartbeat, reader);
    }

    async fn write_loop(
        &self,
        mut ws_tx: SplitSink<WebSocket, Message>,
        mut control_rx: mpsc::Receiver<Vec<u8>>,
        mut data_rx: mpsc::Receiver<Vec<u8>>,
    ) {
        let mut close_rx = self.close_rx.clone();
        loop {
            if close_rx.borrow().is_some() {
                break;
            }
            // Control frames (streamId == 0) strictly preempt data frames.
            let next_frame = if let Ok(frame) = control_rx.try_recv() {
                Some(frame)
            } else {
                tokio::select! {
                    biased;
                    _ = close_rx.wait_for(|v| v.is_some()) => None,
                    maybe_ctrl = control_rx.recv() => maybe_ctrl,
                    maybe_data = data_rx.recv() => maybe_data,
                }
            };
            match next_frame {
                Some(bytes) => {
                    let res = tokio::time::timeout(
                        self.cfg.heartbeat_timeout,
                        ws_tx.send(Message::Binary(bytes.into())),
                    )
                    .await;
                    if !matches!(res, Ok(Ok(()))) {
                        self.close(1000, "writer stopped");
                        break;
                    }
                }
                None => break,
            }
        }

        let close_info = close_rx
            .borrow()
            .clone()
            .unwrap_or((1000, "writer stopped".to_string()));
        self.close(close_info.0, close_info.1.clone());
        let _ = tokio::time::timeout(
            Duration::from_secs(1),
            ws_tx.send(Message::Close(Some(CloseFrame {
                code: close_info.0,
                reason: close_info.1.into(),
            }))),
        )
        .await;
        let _ = tokio::time::timeout(Duration::from_secs(1), ws_tx.close()).await;
    }

    async fn heartbeat_loop(&self) {
        let mut close_rx = self.close_rx.clone();
        let interval = self.cfg.heartbeat_interval;
        let start = tokio::time::Instant::now() + interval;
        let mut ticker = tokio::time::interval_at(start, interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                biased;
                _ = close_rx.wait_for(|v| v.is_some()) => return,
                _ = ticker.tick() => {}
            }

            let (pong_tx, pong_rx) = oneshot::channel();
            {
                let mut guard = self.pong_waiter.lock().unwrap_or_else(|p| p.into_inner());
                *guard = Some(pong_tx);
            }

            let ping_bytes = encode_frame(FrameType::Ping, 0, FLAG_FIN, &[]);
            if self.send_control(ping_bytes).await.is_err() {
                return;
            }

            let wait_res = tokio::select! {
                biased;
                _ = close_rx.wait_for(|v| v.is_some()) => return,
                res = tokio::time::timeout(self.cfg.heartbeat_timeout, pong_rx) => res,
            };
            match wait_res {
                Ok(Ok(())) => {}
                Ok(Err(_)) => return,
                Err(_) => {
                    tracing::warn!(
                        serverDeviceId = %self.server_device_id,
                        generation = self.generation,
                        "tunnel heartbeat timeout"
                    );
                    self.close(1001, "heartbeat timeout");
                    return;
                }
            }
        }
    }

    async fn read_loop(&self, mut ws_rx: SplitStream<WebSocket>) {
        let mut close_rx = self.close_rx.clone();
        loop {
            let next_msg = tokio::select! {
                biased;
                _ = close_rx.wait_for(|v| v.is_some()) => break,
                msg = ws_rx.next() => msg,
            };
            match next_msg {
                Some(Ok(Message::Binary(raw))) => {
                    if let Ok(frame) = decode_frame(&raw) {
                        self.handle_frame(frame);
                    }
                }
                Some(Ok(Message::Close(_))) | None => break,
                Some(Ok(_)) => continue,
                Some(Err(_)) => break,
            }
        }
        self.close(1000, "reader closed");
    }

    pub(crate) fn handle_frame(&self, frame: Frame) {
        match frame.frame_type {
            FrameType::Ping => {
                let pong_bytes = encode_frame(FrameType::Pong, 0, FLAG_FIN, &frame.payload);
                if !self.try_send_control(pong_bytes) {
                    tracing::warn!(
                        serverDeviceId = %self.server_device_id,
                        "tunnel control channel full; dropping pong"
                    );
                }
            }
            FrameType::Pong => {
                let waiter = self
                    .pong_waiter
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .take();
                if let Some(tx) = waiter {
                    let _ = tx.send(());
                }
            }
            FrameType::AccessResult => {
                if let Ok(res) = decode_json_payload::<AccessResultPayload>(&frame) {
                    if !res.request_id.is_empty() {
                        let tx = self
                            .pending_access
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .remove(&res.request_id);
                        if let Some(tx) = tx {
                            let _ = tx.send(res);
                        }
                    }
                }
            }
            FrameType::DeviceAuthChallengeResult => {
                if let Ok(res) = decode_json_payload::<DeviceAuthChallengeResultPayload>(&frame) {
                    if !res.request_id.is_empty() {
                        let tx = self
                            .pending_challenges
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .remove(&res.request_id);
                        if let Some(tx) = tx {
                            let _ = tx.send(res);
                        }
                    }
                }
            }
            FrameType::DeviceAuthExchangeResult => {
                if let Ok(res) = decode_json_payload::<DeviceAuthExchangeResultPayload>(&frame) {
                    if !res.request_id.is_empty() {
                        let tx = self
                            .pending_exchanges
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .remove(&res.request_id);
                        if let Some(tx) = tx {
                            let _ = tx.send(res);
                        }
                    }
                }
            }
            FrameType::PairDecision => {
                if let Ok(decision) = decode_json_payload::<PairDecisionPayload>(&frame) {
                    if !decision.request_id.is_empty() {
                        if let Some(ref cb) = self.on_pair_decision {
                            cb(&self.server_device_id, decision);
                        }
                    }
                }
            }
            FrameType::GrantRevoked => {
                let Ok(payload) = decode_json_payload::<GrantRevokedPayload>(&frame) else {
                    return;
                };
                if payload.grant_id.is_empty() {
                    return;
                }
                let matched: Vec<Arc<StreamHandle>> = {
                    let mut guard = self.streams.lock().unwrap_or_else(|p| p.into_inner());
                    let matched_ids: Vec<u32> = guard
                        .iter()
                        .filter_map(|(&id, st)| (st.grant_id() == payload.grant_id).then_some(id))
                        .collect();
                    matched_ids
                        .into_iter()
                        .filter_map(|id| guard.remove(&id))
                        .collect()
                };
                for st in &matched {
                    st.abort(
                        ErrorCode::GrantRevoked.as_str(),
                        "Device authorization revoked",
                    );
                }
                tracing::info!(
                    serverDeviceId = %self.server_device_id,
                    grantId = %payload.grant_id,
                    closedStreams = matched.len(),
                    "tunnel grant revoked"
                );
                if let Ok(ack) = encode_json_frame(
                    FrameType::GrantRevokedAck,
                    0,
                    FLAG_FIN,
                    &GrantRevokedAckPayload {
                        grant_id: payload.grant_id.clone(),
                    },
                ) {
                    if !self.try_send_control(ack) {
                        tracing::warn!(
                            serverDeviceId = %self.server_device_id,
                            grantId = %payload.grant_id,
                            "tunnel control channel full; dropping grant_revoked_ack"
                        );
                    }
                }
            }
            FrameType::StreamWindow => {
                let Ok(payload) = decode_json_payload::<StreamWindowPayload>(&frame) else {
                    return;
                };
                if payload.delta_bytes == 0 {
                    return;
                }
                let st = self
                    .streams
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&frame.stream_id)
                    .cloned();
                if let Some(st) = st {
                    st.replenish_window(payload.delta_bytes);
                }
            }
            _ => {
                if frame.stream_id == 0 {
                    return;
                }
                let st = self
                    .streams
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&frame.stream_id)
                    .cloned();
                let Some(st) = st else {
                    return;
                };
                let push_or_reset = |msg: StreamMessage| {
                    if !st.push(msg) {
                        self.remove_stream(frame.stream_id);
                        tracing::warn!(
                            serverDeviceId = %self.server_device_id,
                            streamId = frame.stream_id,
                            "tunnel stream aborted on inbox overflow"
                        );
                        if let Ok(reset_bytes) = encode_json_frame(
                            FrameType::StreamReset,
                            frame.stream_id,
                            FLAG_FIN,
                            &StreamResetPayload {
                                code: ErrorCode::UpstreamTimeout.as_str().to_string(),
                                reason: Some("Stream inbox overflow".to_string()),
                            },
                        ) {
                            let _ = self.try_send_data(reset_bytes);
                        }
                    }
                };
                match frame.frame_type {
                    FrameType::HttpRespHead => {
                        if let Ok(head) = decode_json_payload::<HttpRespHeadPayload>(&frame) {
                            st.set_grant_id(&head.grant_id);
                        }
                        push_or_reset(StreamMessage {
                            frame_type: frame.frame_type,
                            flags: frame.flags,
                            payload: frame.payload,
                            reset: None,
                        });
                    }
                    FrameType::WsOpened => {
                        if let Ok(opened) = decode_json_payload::<WsOpenedPayload>(&frame) {
                            st.set_grant_id(&opened.grant_id);
                        }
                        push_or_reset(StreamMessage {
                            frame_type: frame.frame_type,
                            flags: frame.flags,
                            payload: frame.payload,
                            reset: None,
                        });
                    }
                    FrameType::StreamReset => {
                        let reset = decode_json_payload::<StreamResetPayload>(&frame).unwrap_or(
                            StreamResetPayload {
                                code: ErrorCode::UpstreamTimeout.as_str().to_string(),
                                reason: None,
                            },
                        );
                        self.remove_stream(frame.stream_id);
                        st.abort(&reset.code, reset.reason.as_deref().unwrap_or(""));
                    }
                    FrameType::HttpRespBody | FrameType::WsMsg | FrameType::WsClose => {
                        push_or_reset(StreamMessage {
                            frame_type: frame.frame_type,
                            flags: frame.flags,
                            payload: frame.payload,
                            reset: None,
                        });
                    }
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conflua_protocol::{STREAM_WINDOW_BYTES, VERSION};

    #[tokio::test]
    async fn handle_frame_non_blocking_when_control_channel_full() {
        let (sess, _channels) = TunnelSession::new(
            "pc-full-01".to_string(),
            1,
            Utc::now(),
            TunnelClientMetadata::default(),
            RegistryConfig {
                max_concurrent_streams: 8,
                stream_window_bytes: STREAM_WINDOW_BYTES,
                ..Default::default()
            },
            None,
        );

        // Fill control_tx to full capacity so any blocking send would deadlock.
        for _ in 0..CONTROL_CHANNEL_CAP {
            sess.control_tx.try_send(b"filler".to_vec()).expect("fill");
        }

        let st = sess.open_stream().expect("open stream");
        st.set_grant_id("grant-revoke-me");

        let sess_clone = Arc::clone(&sess);
        tokio::time::timeout(
            Duration::from_millis(500),
            tokio::task::spawn_blocking(move || {
                sess_clone.handle_frame(Frame {
                    version: VERSION,
                    frame_type: FrameType::Ping,
                    stream_id: 0,
                    flags: FLAG_FIN,
                    payload: b"ping".to_vec(),
                });
                let revoke_bytes = encode_json_frame(
                    FrameType::GrantRevoked,
                    0,
                    FLAG_FIN,
                    &GrantRevokedPayload {
                        grant_id: "grant-revoke-me".to_string(),
                    },
                )
                .unwrap();
                let decoded = decode_frame(&revoke_bytes).unwrap();
                sess_clone.handle_frame(decoded);
            }),
        )
        .await
        .expect("handle_frame must not block when control channel is full")
        .expect("spawn_blocking join");

        let msg = st.next().await.expect("revoked stream message");
        assert_eq!(msg.frame_type, FrameType::StreamReset);
        assert_eq!(
            msg.reset.as_ref().map(|r| r.code.as_str()),
            Some(ErrorCode::GrantRevoked.as_str())
        );
    }
}
