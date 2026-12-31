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
use std::time::Duration;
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

const DEFAULT_DATA_SEND_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone)]
enum FrameTransport {
    Callback(FrameSender),
    Channels {
        control_tx: mpsc::Sender<Vec<u8>>,
        data_tx: mpsc::Sender<Vec<u8>>,
        send_timeout: Duration,
    },
}

impl FrameTransport {
    async fn send_data(&self, frame: Vec<u8>) -> Result<(), &'static str> {
        match self {
            Self::Callback(cb) => {
                cb(false, frame);
                Ok(())
            }
            Self::Channels {
                data_tx,
                send_timeout,
                ..
            } => match tokio::time::timeout(*send_timeout, data_tx.send(frame)).await {
                Ok(Ok(())) => Ok(()),
                Ok(Err(_)) => Err("tunnel_closed"),
                Err(_) => Err("backpressure_timeout"),
            },
        }
    }

    async fn send_control(&self, frame: Vec<u8>) -> bool {
        match self {
            Self::Callback(cb) => {
                cb(true, frame);
                true
            }
            Self::Channels {
                control_tx,
                send_timeout,
                ..
            } => tokio::time::timeout(*send_timeout, control_tx.send(frame))
                .await
                .is_ok_and(|res| res.is_ok()),
        }
    }

    fn send_nonblocking(&self, control: bool, frame: Vec<u8>) {
        match self {
            Self::Callback(cb) => cb(control, frame),
            Self::Channels {
                control_tx,
                data_tx,
                send_timeout,
            } => {
                let tx = if control { control_tx } else { data_tx };
                match tx.try_send(frame) {
                    Ok(()) => {}
                    Err(mpsc::error::TrySendError::Full(unsent)) => {
                        let tx_owned = tx.clone();
                        let timeout = *send_timeout;
                        if let Ok(handle) = tokio::runtime::Handle::try_current() {
                            handle.spawn(async move {
                                if tokio::time::timeout(timeout, tx_owned.send(unsent))
                                    .await
                                    .is_err()
                                {
                                    tracing::warn!(
                                        control,
                                        "Dropped tunnel frame after outbound queue timeout"
                                    );
                                }
                            });
                        }
                    }
                    Err(mpsc::error::TrySendError::Closed(_)) => {}
                }
            }
        }
    }

    async fn send_reset_on_backpressure(&self, stream_id: u32, reason: &str) {
        let reset = build_stream_reset(stream_id, "upstream_timeout", reason);
        match self {
            Self::Callback(cb) => cb(false, reset),
            Self::Channels { control_tx, .. } => {
                let _ = tokio::time::timeout(Duration::from_secs(5), control_tx.send(reset)).await;
            }
        }
    }
}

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
    transport: FrameTransport,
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

    #[allow(clippy::too_many_arguments)]
    pub fn with_limits_and_ws(
        app: Arc<dyn InProcessHttpHandler>,
        verifier: Arc<dyn StreamGrantVerifier>,
        send_frame: FrameSender,
        local_ws_base_url: Option<String>,
        max_concurrent_streams: usize,
        stream_window_bytes: usize,
        max_chunk_bytes: usize,
    ) -> Self {
        Self::from_transport(
            app,
            verifier,
            FrameTransport::Callback(send_frame),
            local_ws_base_url,
            max_concurrent_streams,
            stream_window_bytes,
            max_chunk_bytes,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_channels_and_ws(
        app: Arc<dyn InProcessHttpHandler>,
        verifier: Arc<dyn StreamGrantVerifier>,
        control_tx: mpsc::Sender<Vec<u8>>,
        data_tx: mpsc::Sender<Vec<u8>>,
        local_ws_base_url: Option<String>,
        max_concurrent_streams: usize,
        stream_window_bytes: usize,
        max_chunk_bytes: usize,
    ) -> Self {
        Self::with_channels_and_timeout(
            app,
            verifier,
            control_tx,
            data_tx,
            DEFAULT_DATA_SEND_TIMEOUT,
            local_ws_base_url,
            max_concurrent_streams,
            stream_window_bytes,
            max_chunk_bytes,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_channels_and_timeout(
        app: Arc<dyn InProcessHttpHandler>,
        verifier: Arc<dyn StreamGrantVerifier>,
        control_tx: mpsc::Sender<Vec<u8>>,
        data_tx: mpsc::Sender<Vec<u8>>,
        send_timeout: Duration,
        local_ws_base_url: Option<String>,
        max_concurrent_streams: usize,
        stream_window_bytes: usize,
        max_chunk_bytes: usize,
    ) -> Self {
        Self::from_transport(
            app,
            verifier,
            FrameTransport::Channels {
                control_tx,
                data_tx,
                send_timeout: send_timeout.max(Duration::from_millis(50)),
            },
            local_ws_base_url,
            max_concurrent_streams,
            stream_window_bytes,
            max_chunk_bytes,
        )
    }

    fn from_transport(
        app: Arc<dyn InProcessHttpHandler>,
        verifier: Arc<dyn StreamGrantVerifier>,
        transport: FrameTransport,
        local_ws_base_url: Option<String>,
        max_concurrent_streams: usize,
        stream_window_bytes: usize,
        max_chunk_bytes: usize,
    ) -> Self {
        Self {
            app,
            verifier,
            transport,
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
            self.transport.send_nonblocking(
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
                self.transport.send_nonblocking(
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
        let transport = self.transport.clone();
        let server_id = server_device_id.to_string();
        let window = flow_window.clone();
        let max_chunk = self.max_chunk_bytes;
        let is_fin = frame.is_fin();

        let task = tokio::spawn(async move {
            let grant = verifier.verify_gate_grant(server_id, grant_token).await;
            let Some(grant) = grant else {
                let _ = transport
                    .send_data(build_stream_reset(
                        stream_id,
                        "grant_revoked",
                        "Device authorization revoked or missing",
                    ))
                    .await;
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
                let _ = transport
                    .send_data(build_stream_reset(
                        stream_id,
                        "protocol_error",
                        "Invalid request URI",
                    ))
                    .await;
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
                let _ = transport
                    .send_data(build_stream_reset(
                        stream_id,
                        "protocol_error",
                        "Failed to build request",
                    ))
                    .await;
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
            if let Err(err) = transport
                .send_data(build_http_resp_head(
                    stream_id,
                    status,
                    &grant.grant_id,
                    &resp_headers,
                ))
                .await
            {
                if err == "backpressure_timeout" {
                    tracing::warn!(
                        stream_id,
                        "Resetting HTTP tunnel stream after head send backpressure timeout"
                    );
                    transport
                        .send_reset_on_backpressure(
                            stream_id,
                            "Tunnel outbound queue backpressure timeout",
                        )
                        .await;
                }
                window.close();
                mux.cleanup_stream(stream_id);
                return;
            }

            let mut data_stream = resp.into_body().into_data_stream();
            while let Some(chunk_res) = data_stream.next().await {
                let Ok(chunk) = chunk_res else {
                    let _ = transport
                        .send_data(build_stream_reset(
                            stream_id,
                            "upstream_timeout",
                            "Upstream response stream error",
                        ))
                        .await;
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
                    if let Err(err) = transport
                        .send_data(build_http_resp_body(stream_id, slice, false))
                        .await
                    {
                        if err == "backpressure_timeout" {
                            tracing::warn!(
                                stream_id,
                                "Resetting HTTP tunnel stream after body send backpressure timeout"
                            );
                            transport
                                .send_reset_on_backpressure(
                                    stream_id,
                                    "Tunnel outbound queue backpressure timeout",
                                )
                                .await;
                        }
                        window.close();
                        mux.cleanup_stream(stream_id);
                        return;
                    }
                }
            }
            if let Err(err) = transport
                .send_data(build_http_resp_body(stream_id, &[], true))
                .await
            {
                if err == "backpressure_timeout" {
                    tracing::warn!(
                        stream_id,
                        "Resetting HTTP tunnel stream after FIN send backpressure timeout"
                    );
                    transport
                        .send_reset_on_backpressure(
                            stream_id,
                            "Tunnel outbound queue backpressure timeout",
                        )
                        .await;
                }
            }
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
            self.transport.send_nonblocking(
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
            self.transport.send_nonblocking(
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
            self.transport.send_nonblocking(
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
                self.transport.send_nonblocking(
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
        let transport = self.transport.clone();
        let server_id = server_device_id.to_string();
        let window = flow_window.clone();

        let task = tokio::spawn(async move {
            let grant = verifier.verify_gate_grant(server_id, grant_token).await;
            let Some(grant) = grant else {
                let _ = transport
                    .send_data(build_stream_reset(
                        stream_id,
                        "grant_revoked",
                        "Device authorization revoked or missing",
                    ))
                    .await;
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
                let _ = transport
                    .send_data(build_ws_close(stream_id, 1008, "WebSocket rejected"))
                    .await;
                mux.cleanup_stream(stream_id);
                return;
            };

            if let Err(err) = transport
                .send_data(build_ws_opened(stream_id, &grant.grant_id))
                .await
            {
                if err == "backpressure_timeout" {
                    transport
                        .send_reset_on_backpressure(
                            stream_id,
                            "Tunnel outbound queue backpressure timeout",
                        )
                        .await;
                }
                window.close();
                mux.cleanup_stream(stream_id);
                return;
            }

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
                                if let Err(err) = transport
                                    .send_data(build_ws_msg(stream_id, text.as_bytes(), false))
                                    .await
                                {
                                    if err == "backpressure_timeout" {
                                        tracing::warn!(
                                            stream_id,
                                            "Resetting WS tunnel stream after backpressure timeout"
                                        );
                                        transport
                                            .send_reset_on_backpressure(
                                                stream_id,
                                                "Tunnel outbound queue backpressure timeout",
                                            )
                                            .await;
                                        closed = true;
                                    }
                                    break;
                                }
                            }
                            Some(Ok(TungsteniteMessage::Binary(bytes))) => {
                                if let Err(err) = transport
                                    .send_data(build_ws_msg(stream_id, &bytes, true))
                                    .await
                                {
                                    if err == "backpressure_timeout" {
                                        tracing::warn!(
                                            stream_id,
                                            "Resetting WS tunnel stream after backpressure timeout"
                                        );
                                        transport
                                            .send_reset_on_backpressure(
                                                stream_id,
                                                "Tunnel outbound queue backpressure timeout",
                                            )
                                            .await;
                                        closed = true;
                                    }
                                    break;
                                }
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
                                let _ = transport
                                    .send_data(build_ws_close(stream_id, code, &reason))
                                    .await;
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
                let _ = transport
                    .send_data(build_ws_close(stream_id, 1000, ""))
                    .await;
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
            let _ = self
                .transport
                .send_control(build_stream_window(frame.stream_id, delta))
                .await;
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
                self.transport
                    .send_nonblocking(false, build_stream_reset(stream_id, code, reason));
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
        self.transport
            .send_nonblocking(true, build_grant_revoked(grant_id));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{decode_frame, encode_json_frame, FrameType, FLAG_FIN};
    use axum::routing::get;
    use axum::Router;
    use chrono::Utc;
    use serde_json::json;

    struct AlwaysAllowVerifier;

    impl StreamGrantVerifier for AlwaysAllowVerifier {
        fn verify_gate_grant(
            &self,
            server_device_id: String,
            _grant_token: String,
        ) -> Pin<Box<dyn Future<Output = Option<DeviceGrant>> + Send + '_>> {
            Box::pin(async move {
                Some(DeviceGrant {
                    grant_id: "g_bp_1".to_string(),
                    access_mode: AccessMode::Gate,
                    server_device_id,
                    client_device_id: None,
                    device_label: "Test".to_string(),
                    fingerprint: "fp".to_string(),
                    created_at: Utc::now(),
                    first_used_at: None,
                    last_seen_at: None,
                    revoked_at: None,
                })
            })
        }
    }

    #[tokio::test]
    async fn channel_transport_applies_backpressure_without_dropping_frames() {
        let payload = "A".repeat(4096);
        let expected = payload.clone();
        let app = Router::new().route("/api/big", get(move || async move { payload.clone() }));

        let (control_tx, _control_rx) = mpsc::channel::<Vec<u8>>(8);
        // Tiny data queue capacity (1) forces async backpressure on every chunk.
        let (data_tx, mut data_rx) = mpsc::channel::<Vec<u8>>(1);
        let mux = TunnelStreamMux::with_channels_and_timeout(
            Arc::new(TowerHttpHandler(app)),
            Arc::new(AlwaysAllowVerifier),
            control_tx,
            data_tx,
            Duration::from_secs(2),
            None,
            8,
            64 * 1024,
            1024,
        );

        let head = decode_frame(
            &encode_json_frame(
                FrameType::HttpReqHead,
                7,
                FLAG_FIN,
                &json!({
                    "method": "GET",
                    "path": "/api/big",
                    "query": "",
                    "headers": [],
                    "grantToken": "tok"
                }),
            )
            .unwrap(),
        )
        .unwrap();
        mux.open_http_stream(&head, "srv_bp");

        let mut received = Vec::new();
        let mut saw_head = false;
        let mut saw_fin = false;
        while let Some(raw) = tokio::time::timeout(Duration::from_secs(2), data_rx.recv())
            .await
            .unwrap()
        {
            let frame = decode_frame(&raw).unwrap();
            assert_eq!(frame.stream_id, 7);
            match frame.frame_type {
                FrameType::HttpRespHead => saw_head = true,
                FrameType::HttpRespBody => {
                    received.extend_from_slice(&frame.payload);
                    if frame.is_fin() {
                        saw_fin = true;
                        break;
                    }
                }
                other => panic!("unexpected frame {other:?}"),
            }
        }
        assert!(saw_head && saw_fin);
        assert_eq!(received, expected.as_bytes());
    }

    #[tokio::test]
    async fn stalled_data_queue_resets_stream_on_backpressure_timeout() {
        let payload = "B".repeat(4096);
        let app = Router::new().route("/api/stall", get(move || async move { payload.clone() }));

        let (control_tx, mut control_rx) = mpsc::channel::<Vec<u8>>(8);
        let (data_tx, _stalled_data_rx) = mpsc::channel::<Vec<u8>>(1);
        let mux = TunnelStreamMux::with_channels_and_timeout(
            Arc::new(TowerHttpHandler(app)),
            Arc::new(AlwaysAllowVerifier),
            control_tx,
            data_tx,
            Duration::from_millis(80),
            None,
            8,
            64 * 1024,
            1024,
        );

        let head = decode_frame(
            &encode_json_frame(
                FrameType::HttpReqHead,
                9,
                FLAG_FIN,
                &json!({
                    "method": "GET",
                    "path": "/api/stall",
                    "query": "",
                    "headers": [],
                    "grantToken": "tok"
                }),
            )
            .unwrap(),
        )
        .unwrap();
        mux.open_http_stream(&head, "srv_bp");

        let reset_raw = tokio::time::timeout(Duration::from_secs(2), control_rx.recv())
            .await
            .unwrap()
            .expect("must emit STREAM_RESET when outbound queue stalls");
        let reset = decode_frame(&reset_raw).unwrap();
        assert_eq!(reset.stream_id, 9);
        assert_eq!(reset.frame_type, FrameType::StreamReset);
        let info = decode_json_payload(&reset).unwrap();
        assert_eq!(
            info.get("code").and_then(Value::as_str),
            Some("upstream_timeout")
        );
    }
}
