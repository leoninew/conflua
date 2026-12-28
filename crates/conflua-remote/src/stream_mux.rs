use crate::protocol::{
    build_grant_revoked, build_http_resp_body, build_http_resp_head, build_stream_reset,
    build_stream_window, build_ws_close, build_ws_msg, build_ws_opened, decode_json_payload, Frame,
    MAX_CHUNK_BYTES, MAX_CONCURRENT_STREAMS, STREAM_WINDOW_BYTES,
};
use crate::types::{AccessMode, DeviceGrant};
use axum::body::Body;
use axum::http::{HeaderName, HeaderValue, Method, Request, Response, Uri};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, Notify};
use tokio::task::JoinHandle;
use tokio_stream::wrappers::ReceiverStream;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame as WsCloseFrame;
use tokio_tungstenite::tungstenite::Message as TungsteniteMessage;

const STRIPPED_RESPONSE_HEADERS: &[&str] = &[
    "set-cookie",
    "connection",
    "keep-alive",
    "transfer-encoding",
    "upgrade",
];

/// Request extension injected on every request dispatched via remote tunnel or LAN gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteRequestContext {
    pub access_mode: AccessMode,
}

/// Type-erased in-process HTTP dispatcher (directly wraps an `axum::Router`).
pub trait InProcessHttpHandler: Send + Sync {
    fn handle(&self, req: Request<Body>) -> Pin<Box<dyn Future<Output = Response<Body>> + Send>>;
}

/// Adapter wrapping any cloneable `tower::Service<Request<Body>, Response = Response<Body>>` (e.g. `axum::Router`).
#[derive(Clone)]
pub struct TowerHttpHandler<S>(pub S);

impl<S> InProcessHttpHandler for TowerHttpHandler<S>
where
    S: tower::Service<Request<Body>, Response = Response<Body>> + Clone + Send + Sync + 'static,
    S::Future: Send + 'static,
    S::Error: std::fmt::Display + Send + 'static,
{
    fn handle(&self, req: Request<Body>) -> Pin<Box<dyn Future<Output = Response<Body>> + Send>> {
        let mut svc = self.0.clone();
        Box::pin(async move {
            use tower::ServiceExt;
            match svc.ready().await {
                Ok(ready) => match ready.call(req).await {
                    Ok(resp) => resp,
                    Err(err) => {
                        tracing::error!("In-process remote handler error: {err}");
                        Response::builder()
                            .status(502)
                            .body(Body::from("upstream error"))
                            .expect("static response")
                    }
                },
                Err(err) => {
                    tracing::error!("In-process remote handler not ready: {err}");
                    Response::builder()
                        .status(503)
                        .body(Body::from("upstream unavailable"))
                        .expect("static response")
                }
            }
        })
    }
}

/// Verifier callback allowing `TunnelStreamMux` to authorize streams without coupling to full manager.
pub trait StreamGrantVerifier: Send + Sync {
    fn verify_gate_grant(
        &self,
        server_device_id: String,
        grant_token: String,
    ) -> Pin<Box<dyn Future<Output = Option<DeviceGrant>> + Send + '_>>;
}

/// Callback sending encoded protocol frames onto the tunnel writer queues.
pub type FrameSender = Arc<dyn Fn(bool, Vec<u8>) + Send + Sync>;

struct FlowWindowInner {
    available: usize,
    closed: bool,
}

/// Per-stream send-credit flow control window matching Python `StreamFlowWindow`.
#[derive(Clone)]
pub struct StreamFlowWindow {
    inner: Arc<Mutex<FlowWindowInner>>,
    notify: Arc<Notify>,
}

impl StreamFlowWindow {
    pub fn new(initial_bytes: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(FlowWindowInner {
                available: initial_bytes,
                closed: false,
            })),
            notify: Arc::new(Notify::new()),
        }
    }

    pub fn available(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .available
    }

    pub fn replenish(&self, delta: usize) {
        if delta == 0 {
            return;
        }
        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.closed {
                return;
            }
            inner.available = inner.available.saturating_add(delta);
        }
        self.notify.notify_waiters();
    }

    pub fn close(&self) {
        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.closed = true;
        }
        self.notify.notify_waiters();
    }

    pub async fn acquire(&self, requested: usize) -> Option<usize> {
        if requested == 0 {
            return Some(0);
        }
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if inner.closed {
                    return None;
                }
                if inner.available > 0 {
                    let granted = requested.min(inner.available);
                    inner.available -= granted;
                    return Some(granted);
                }
            }
            notified.await;
        }
    }
}

enum WsInbound {
    Text(String),
    Binary(Vec<u8>),
    Close { code: u16, reason: String },
}

struct ActiveStream {
    grant_id: String,
    body_tx: Option<mpsc::Sender<Result<Bytes, std::io::Error>>>,
    ws_tx: Option<mpsc::Sender<WsInbound>>,
    flow_window: StreamFlowWindow,
    received_bytes: usize,
    task: JoinHandle<()>,
}

struct MuxState {
    streams: HashMap<u32, ActiveStream>,
    grant_streams: HashMap<String, HashSet<u32>>,
}

/// Manages concurrent HTTP and WebSocket streams multiplexed over one Gate tunnel session.
#[derive(Clone)]
pub struct TunnelStreamMux {
    app: Arc<dyn InProcessHttpHandler>,
    verifier: Arc<dyn StreamGrantVerifier>,
    send_frame: FrameSender,
    local_ws_base_url: Option<String>,
    max_concurrent_streams: usize,
    stream_window_bytes: usize,
    max_chunk_bytes: usize,
    state: Arc<Mutex<MuxState>>,
}

impl TunnelStreamMux {
    pub fn new(
        app: Arc<dyn InProcessHttpHandler>,
        verifier: Arc<dyn StreamGrantVerifier>,
        send_frame: FrameSender,
    ) -> Self {
        Self::with_limits(
            app,
            verifier,
            send_frame,
            MAX_CONCURRENT_STREAMS,
            STREAM_WINDOW_BYTES,
            MAX_CHUNK_BYTES,
        )
    }

    pub fn with_limits(
        app: Arc<dyn InProcessHttpHandler>,
        verifier: Arc<dyn StreamGrantVerifier>,
        send_frame: FrameSender,
        max_concurrent_streams: usize,
        stream_window_bytes: usize,
        max_chunk_bytes: usize,
    ) -> Self {
        Self::with_limits_and_ws(
            app,
            verifier,
            send_frame,
            None,
            max_concurrent_streams,
            stream_window_bytes,
            max_chunk_bytes,
        )
    }

    pub fn with_limits_and_ws(
        app: Arc<dyn InProcessHttpHandler>,
        verifier: Arc<dyn StreamGrantVerifier>,
        send_frame: FrameSender,
        local_ws_base_url: Option<String>,
        max_concurrent_streams: usize,
        stream_window_bytes: usize,
        max_chunk_bytes: usize,
    ) -> Self {
        Self {
            app,
            verifier,
            send_frame,
            local_ws_base_url,
            max_concurrent_streams: max_concurrent_streams.max(1),
            stream_window_bytes: stream_window_bytes.max(1024),
            max_chunk_bytes: max_chunk_bytes.max(1024),
            state: Arc::new(Mutex::new(MuxState {
                streams: HashMap::new(),
                grant_streams: HashMap::new(),
            })),
        }
    }

    pub fn active_stream_count(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .streams
            .len()
    }

    pub fn open_http_stream(&self, frame: &Frame, server_device_id: &str) {
        let stream_id = frame.stream_id;
        if stream_id == 0 {
            return;
        }
        let Ok(payload) = decode_json_payload(frame) else {
            (self.send_frame)(
                false,
                build_stream_reset(stream_id, "protocol_error", "Malformed frame payload"),
            );
            return;
        };

        // Check concurrency limit and create body channel immediately so early HTTP_REQ_BODY frames queue.
        let (body_tx, body_rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(32);
        let body_tx_opt = if frame.is_fin() {
            drop(body_tx);
            None
        } else {
            Some(body_tx)
        };
        let flow_window = StreamFlowWindow::new(self.stream_window_bytes);

        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if !st.streams.contains_key(&stream_id)
                && st.streams.len() >= self.max_concurrent_streams
            {
                (self.send_frame)(
                    false,
                    build_stream_reset(
                        stream_id,
                        "upstream_timeout",
                        "Maximum concurrent streams reached",
                    ),
                );
                return;
            }
            if let Some(old) = st.streams.remove(&stream_id) {
                old.flow_window.close();
                old.task.abort();
                if let Some(set) = st.grant_streams.get_mut(&old.grant_id) {
                    set.remove(&stream_id);
                    if set.is_empty() {
                        st.grant_streams.remove(&old.grant_id);
                    }
                }
            }
        }

        let grant_token = payload
            .get("grantToken")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let method_str = payload
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("GET")
            .to_ascii_uppercase();
        let path_str = payload
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("/")
            .to_string();
        let query_str = payload
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let raw_headers = payload.get("headers").and_then(Value::as_array).cloned();

        let mux = self.clone();
        let app = Arc::clone(&self.app);
        let verifier = Arc::clone(&self.verifier);
        let send_frame = Arc::clone(&self.send_frame);
        let server_id = server_device_id.to_string();
        let window = flow_window.clone();
        let max_chunk = self.max_chunk_bytes;
        let is_fin = frame.is_fin();

        let task = tokio::spawn(async move {
            let grant = verifier.verify_gate_grant(server_id, grant_token).await;
            let Some(grant) = grant else {
                send_frame(
                    false,
                    build_stream_reset(
                        stream_id,
                        "grant_revoked",
                        "Device authorization revoked or missing",
                    ),
                );
                mux.cleanup_stream(stream_id);
                return;
            };

            // Attach grant_id for revocation tracking.
            {
                let mut st = mux.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(active) = st.streams.get_mut(&stream_id) {
                    active.grant_id = grant.grant_id.clone();
                    st.grant_streams
                        .entry(grant.grant_id.clone())
                        .or_default()
                        .insert(stream_id);
                } else {
                    // Already cancelled before auth finished.
                    return;
                }
            }

            let uri_str = if query_str.is_empty() {
                path_str.clone()
            } else {
                format!("{path_str}?{query_str}")
            };
            let Ok(uri) = uri_str.parse::<Uri>() else {
                send_frame(
                    false,
                    build_stream_reset(stream_id, "protocol_error", "Invalid request URI"),
                );
                mux.cleanup_stream(stream_id);
                return;
            };
            let method = Method::from_bytes(method_str.as_bytes()).unwrap_or(Method::GET);
            let body = if is_fin {
                Body::empty()
            } else {
                Body::from_stream(ReceiverStream::new(body_rx))
            };
            let mut builder = Request::builder().method(method).uri(uri);
            if let Some(entries) = raw_headers {
                for entry in entries {
                    let Some(pair) = entry.as_array() else {
                        continue;
                    };
                    if pair.len() != 2 {
                        continue;
                    }
                    let (Some(name), Some(val)) = (pair[0].as_str(), pair[1].as_str()) else {
                        continue;
                    };
                    if let (Ok(hn), Ok(hv)) = (
                        HeaderName::from_bytes(name.to_ascii_lowercase().as_bytes()),
                        HeaderValue::from_str(val),
                    ) {
                        builder = builder.header(hn, hv);
                    }
                }
            }
            let Ok(mut req) = builder.body(body) else {
                send_frame(
                    false,
                    build_stream_reset(stream_id, "protocol_error", "Failed to build request"),
                );
                mux.cleanup_stream(stream_id);
                return;
            };
            req.extensions_mut().insert(RemoteRequestContext {
                access_mode: AccessMode::Gate,
            });

            let resp = app.handle(req).await;
            let status = resp.status().as_u16();
            let mut resp_headers = Vec::new();
            for (name, value) in resp.headers() {
                let lower = name.as_str().to_ascii_lowercase();
                if STRIPPED_RESPONSE_HEADERS.contains(&lower.as_str()) {
                    continue;
                }
                if let Ok(val_str) = value.to_str() {
                    resp_headers.push(vec![lower, val_str.to_string()]);
                }
            }
            send_frame(
                false,
                build_http_resp_head(stream_id, status, &grant.grant_id, &resp_headers),
            );

            let mut data_stream = resp.into_body().into_data_stream();
            while let Some(chunk_res) = data_stream.next().await {
                let Ok(chunk) = chunk_res else {
                    send_frame(
                        false,
                        build_stream_reset(
                            stream_id,
                            "upstream_timeout",
                            "Upstream response stream error",
                        ),
                    );
                    window.close();
                    mux.cleanup_stream(stream_id);
                    return;
                };
                if chunk.is_empty() {
                    continue;
                }
                let mut offset = 0;
                while offset < chunk.len() {
                    let want = (chunk.len() - offset).min(max_chunk);
                    let Some(granted) = window.acquire(want).await else {
                        mux.cleanup_stream(stream_id);
                        return;
                    };
                    let slice = &chunk[offset..offset + granted];
                    offset += granted;
                    send_frame(false, build_http_resp_body(stream_id, slice, false));
                }
            }
            send_frame(false, build_http_resp_body(stream_id, &[], true));
            window.close();
            mux.cleanup_stream(stream_id);
        });

        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.streams.insert(
            stream_id,
            ActiveStream {
                grant_id: String::new(),
                body_tx: body_tx_opt,
                ws_tx: None,
                flow_window,
                received_bytes: 0,
                task,
            },
        );
    }

    pub fn open_ws_stream(&self, frame: &Frame, server_device_id: &str) {
        let stream_id = frame.stream_id;
        if stream_id == 0 {
            return;
        }
        let Some(ref local_base) = self.local_ws_base_url else {
            (self.send_frame)(
                false,
                build_stream_reset(
                    stream_id,
                    "unsupported",
                    "WebSocket tunneling local endpoint is not configured",
                ),
            );
            return;
        };
        let Ok(payload) = decode_json_payload(frame) else {
            (self.send_frame)(
                false,
                build_stream_reset(stream_id, "protocol_error", "Malformed WS_OPEN payload"),
            );
            return;
        };
        let grant_token = payload
            .get("grantToken")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let path_str = payload
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let query_str = payload
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if !path_str.starts_with("/api/") {
            (self.send_frame)(
                false,
                build_stream_reset(
                    stream_id,
                    "forbidden",
                    "WebSocket path outside /api/ is forbidden",
                ),
            );
            return;
        }

        let (ws_tx, mut ws_rx) = mpsc::channel::<WsInbound>(64);
        let flow_window = StreamFlowWindow::new(self.stream_window_bytes);
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if !st.streams.contains_key(&stream_id)
                && st.streams.len() >= self.max_concurrent_streams
            {
                (self.send_frame)(
                    false,
                    build_stream_reset(
                        stream_id,
                        "upstream_timeout",
                        "Maximum concurrent streams reached",
                    ),
                );
                return;
            }
            if let Some(old) = st.streams.remove(&stream_id) {
                old.flow_window.close();
                old.task.abort();
                if let Some(set) = st.grant_streams.get_mut(&old.grant_id) {
                    set.remove(&stream_id);
                    if set.is_empty() {
                        st.grant_streams.remove(&old.grant_id);
                    }
                }
            }
        }

        let ws_origin = if let Some(rest) = local_base.strip_prefix("https://") {
            format!("wss://{rest}")
        } else if let Some(rest) = local_base.strip_prefix("http://") {
            format!("ws://{rest}")
        } else {
            local_base.clone()
        };
        let ws_url = if query_str.is_empty() {
            format!("{}{}", ws_origin.trim_end_matches('/'), path_str)
        } else {
            format!(
                "{}{}?{}",
                ws_origin.trim_end_matches('/'),
                path_str,
                query_str
            )
        };

        let mux = self.clone();
        let verifier = Arc::clone(&self.verifier);
        let send_frame = Arc::clone(&self.send_frame);
        let server_id = server_device_id.to_string();
        let window = flow_window.clone();

        let task = tokio::spawn(async move {
            let grant = verifier.verify_gate_grant(server_id, grant_token).await;
            let Some(grant) = grant else {
                send_frame(
                    false,
                    build_stream_reset(
                        stream_id,
                        "grant_revoked",
                        "Device authorization revoked or missing",
                    ),
                );
                mux.cleanup_stream(stream_id);
                return;
            };
            {
                let mut st = mux.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(active) = st.streams.get_mut(&stream_id) {
                    active.grant_id = grant.grant_id.clone();
                    st.grant_streams
                        .entry(grant.grant_id.clone())
                        .or_default()
                        .insert(stream_id);
                } else {
                    return;
                }
            }

            let Ok((ws_stream, _)) = tokio_tungstenite::connect_async(&ws_url).await else {
                send_frame(false, build_ws_close(stream_id, 1008, "WebSocket rejected"));
                mux.cleanup_stream(stream_id);
                return;
            };

            send_frame(false, build_ws_opened(stream_id, &grant.grant_id));

            let (mut sink, mut source) = ws_stream.split();
            let mut closed = false;
            loop {
                tokio::select! {
                    inbound = ws_rx.recv() => {
                        match inbound {
                            Some(WsInbound::Text(text)) => {
                                if sink.send(TungsteniteMessage::Text(text.into())).await.is_err() {
                                    break;
                                }
                            }
                            Some(WsInbound::Binary(bytes)) => {
                                if sink.send(TungsteniteMessage::Binary(bytes.into())).await.is_err() {
                                    break;
                                }
                            }
                            Some(WsInbound::Close { code, reason }) => {
                                let _ = sink.send(TungsteniteMessage::Close(Some(WsCloseFrame {
                                    code: CloseCode::from(code),
                                    reason: reason.into(),
                                }))).await;
                                closed = true;
                                break;
                            }
                            None => break,
                        }
                    }
                    outbound = source.next() => {
                        match outbound {
                            Some(Ok(TungsteniteMessage::Text(text))) => {
                                send_frame(false, build_ws_msg(stream_id, text.as_bytes(), false));
                            }
                            Some(Ok(TungsteniteMessage::Binary(bytes))) => {
                                send_frame(false, build_ws_msg(stream_id, &bytes, true));
                            }
                            Some(Ok(TungsteniteMessage::Ping(bytes))) => {
                                if sink.send(TungsteniteMessage::Pong(bytes)).await.is_err() {
                                    break;
                                }
                            }
                            Some(Ok(TungsteniteMessage::Pong(_))) => {}
                            Some(Ok(TungsteniteMessage::Close(frame))) => {
                                let (code, reason) = match frame {
                                    Some(f) => (u16::from(f.code), f.reason.to_string()),
                                    None => (1000, String::new()),
                                };
                                send_frame(false, build_ws_close(stream_id, code, &reason));
                                closed = true;
                                break;
                            }
                            Some(Ok(TungsteniteMessage::Frame(_))) => {}
                            Some(Err(_)) | None => break,
                        }
                    }
                }
            }
            if !closed {
                send_frame(false, build_ws_close(stream_id, 1000, ""));
            }
            window.close();
            mux.cleanup_stream(stream_id);
        });

        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.streams.insert(
            stream_id,
            ActiveStream {
                grant_id: String::new(),
                body_tx: None,
                ws_tx: Some(ws_tx),
                flow_window,
                received_bytes: 0,
                task,
            },
        );
    }

    pub async fn feed_ws_msg(&self, frame: &Frame) {
        let tx = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .streams
            .get(&frame.stream_id)
            .and_then(|s| s.ws_tx.clone());
        if let Some(sender) = tx {
            let msg = if frame.is_binary() {
                WsInbound::Binary(frame.payload.clone())
            } else {
                WsInbound::Text(String::from_utf8_lossy(&frame.payload).into_owned())
            };
            let _ = sender.send(msg).await;
        }
    }

    pub async fn feed_ws_close(&self, frame: &Frame) {
        let tx = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .streams
            .get_mut(&frame.stream_id)
            .and_then(|s| s.ws_tx.take());
        if let Some(sender) = tx {
            let (code, reason) = decode_json_payload(frame)
                .ok()
                .map(|m| {
                    let c = m.get("code").and_then(Value::as_u64).unwrap_or(1000) as u16;
                    let r = m
                        .get("reason")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    (c, r)
                })
                .unwrap_or((1000, String::new()));
            let _ = sender.send(WsInbound::Close { code, reason }).await;
        }
    }

    pub async fn feed_http_body(&self, frame: &Frame) {
        let (tx, window_delta) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let Some(active) = st.streams.get_mut(&frame.stream_id) else {
                return;
            };
            let tx = if frame.is_fin() {
                active.body_tx.take()
            } else {
                active.body_tx.clone()
            };
            let mut delta = None;
            if !frame.is_fin() {
                active.received_bytes = active.received_bytes.saturating_add(frame.payload.len());
                if active.received_bytes >= self.max_chunk_bytes {
                    delta = Some(active.received_bytes);
                    active.received_bytes = 0;
                }
            }
            (tx, delta)
        };
        if let Some(sender) = tx {
            if !frame.payload.is_empty() {
                let _ = sender.send(Ok(Bytes::from(frame.payload.clone()))).await;
            }
            if frame.is_fin() {
                drop(sender);
            }
        }
        if let Some(delta) = window_delta {
            (self.send_frame)(true, build_stream_window(frame.stream_id, delta));
        }
    }

    pub fn replenish_window(&self, stream_id: u32, delta: usize) {
        let window = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .streams
            .get(&stream_id)
            .map(|s| s.flow_window.clone());
        if let Some(w) = window {
            w.replenish(delta);
        }
    }

    pub fn cancel_stream(&self, stream_id: u32, send_reset: bool, code: &str, reason: &str) {
        let removed = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let active = st.streams.remove(&stream_id);
            if let Some(ref a) = active {
                if !a.grant_id.is_empty() {
                    if let Some(set) = st.grant_streams.get_mut(&a.grant_id) {
                        set.remove(&stream_id);
                        if set.is_empty() {
                            st.grant_streams.remove(&a.grant_id);
                        }
                    }
                }
            }
            active
        };
        if let Some(active) = removed {
            active.flow_window.close();
            active.task.abort();
            drop(active.body_tx);
            if send_reset {
                (self.send_frame)(false, build_stream_reset(stream_id, code, reason));
            }
        }
    }

    pub fn revoke_grant_streams(&self, grant_id: &str) {
        let ids: Vec<u32> = {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.grant_streams
                .get(grant_id)
                .map(|s| s.iter().copied().collect())
                .unwrap_or_default()
        };
        for id in ids {
            self.cancel_stream(id, true, "grant_revoked", "Device authorization revoked");
        }
        (self.send_frame)(true, build_grant_revoked(grant_id));
    }

    pub fn cancel_all_streams(&self) {
        let all: Vec<ActiveStream> = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.grant_streams.clear();
            st.streams.drain().map(|(_, s)| s).collect()
        };
        for active in all {
            active.flow_window.close();
            active.task.abort();
            drop(active.body_tx);
        }
    }

    fn cleanup_stream(&self, stream_id: u32) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(active) = st.streams.remove(&stream_id) {
            if !active.grant_id.is_empty() {
                if let Some(set) = st.grant_streams.get_mut(&active.grant_id) {
                    set.remove(&stream_id);
                    if set.is_empty() {
                        st.grant_streams.remove(&active.grant_id);
                    }
                }
            }
        }
    }
}
