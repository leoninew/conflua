//! HTTP and WebSocket tunnel reverse proxy aligned 100% with Go `gate/internal/proxy`.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::FromRequestParts;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode};
use axum::response::Response;
use bytes::Bytes;
use conflua_protocol::{
    encode_frame, encode_json_frame, extract_device_query_values, raw_request_path,
    resolve_target_device, ErrorCode, FrameType, HttpReqHeadPayload, HttpRespHeadPayload,
    StreamResetPayload, StreamWindowPayload, WsClosePayload, WsOpenPayload, DEVICE_HEADER,
    DEVICE_QUERY_PARAM, FLAG_BINARY, FLAG_FIN, FLAG_NONE, GRANT_COOKIE_PREFIX, MAX_CHUNK_BYTES,
    MAX_WS_MESSAGE_SIZE,
};
use futures_util::{SinkExt, StreamExt};
use percent_encoding::percent_decode_str;
use tokio::sync::{mpsc, watch};

use crate::config::GateConfig;
use crate::http_error::{request_id_for, write_error};
use crate::pairing::extract_cookie;
use crate::registry::{Registry, StreamError, StreamHandle, StreamMessage, TunnelSession};

const CLEANUP_SEND_TIMEOUT: Duration = Duration::from_secs(2);

pub struct ProxyHandler {
    cfg: GateConfig,
    registry: Arc<Registry>,
}

impl ProxyHandler {
    pub fn new(cfg: GateConfig, registry: Arc<Registry>) -> Self {
        Self { cfg, registry }
    }

    pub async fn handle(
        &self,
        req: Request<Body>,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
        req_host: &str,
    ) -> Response {
        if is_websocket_upgrade(req.headers()) {
            self.proxy_ws(req, peer_addr, is_tls, req_host).await
        } else {
            self.proxy_http(req, peer_addr, is_tls, req_host).await
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_proxy(
        &self,
        method: &Method,
        raw_uri: &str,
        query: &str,
        headers: &HeaderMap,
        req_host: &str,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
        is_ws: bool,
    ) -> Result<(Arc<TunnelSession>, String), ErrorCode> {
        let raw_path = raw_request_path(raw_uri);
        if has_unsafe_path(raw_path) {
            tracing::warn!(
                method = %method,
                path = raw_path,
                code = ErrorCode::InvalidDeviceRouting.as_str(),
                reason = "unsafe_path",
                clientIP = %self.cfg.client_ip(peer_addr, headers),
                "proxy rejected"
            );
            return Err(ErrorCode::InvalidDeviceRouting);
        }
        let header_vals: Vec<&str> = headers
            .get_all(DEVICE_HEADER)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .collect();
        let query_owned = extract_device_query_values(query);
        let query_vals: Vec<&str> = query_owned.iter().map(String::as_str).collect();
        let server_device_id = match resolve_target_device(&header_vals, &query_vals) {
            Ok(id) => id,
            Err(code) => {
                tracing::warn!(
                    method = %method,
                    path = raw_path,
                    code = code.as_str(),
                    clientIP = %self.cfg.client_ip(peer_addr, headers),
                    "proxy rejected"
                );
                return Err(code);
            }
        };
        if !self.registry.has_instance(&server_device_id) {
            tracing::warn!(
                method = %method,
                path = raw_path,
                serverDeviceId = %server_device_id,
                code = ErrorCode::DeviceNotFound.as_str(),
                clientIP = %self.cfg.client_ip(peer_addr, headers),
                "proxy rejected"
            );
            return Err(ErrorCode::DeviceNotFound);
        }
        if (is_ws
            || (*method != Method::GET && *method != Method::HEAD && *method != Method::OPTIONS))
            && !self
                .cfg
                .origin_allowed(peer_addr, is_tls, req_host, headers)
        {
            tracing::warn!(
                method = %method,
                path = raw_path,
                serverDeviceId = %server_device_id,
                code = ErrorCode::OriginForbidden.as_str(),
                origin = headers.get("origin").and_then(|v| v.to_str().ok()).unwrap_or(""),
                xfProto = headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).unwrap_or(""),
                clientIP = %self.cfg.client_ip(peer_addr, headers),
                "proxy rejected"
            );
            return Err(ErrorCode::OriginForbidden);
        }
        let Some(token) =
            extract_cookie(headers, &format!("{GRANT_COOKIE_PREFIX}{server_device_id}"))
                .filter(|v| !v.is_empty())
        else {
            return Err(ErrorCode::GrantMissing);
        };
        let Some(tunnel) = self.registry.get(&server_device_id) else {
            tracing::warn!(
                method = %method,
                path = raw_path,
                serverDeviceId = %server_device_id,
                code = ErrorCode::DeviceOffline.as_str(),
                "proxy rejected"
            );
            return Err(ErrorCode::DeviceOffline);
        };
        Ok((tunnel, token))
    }

    async fn proxy_http(
        &self,
        req: Request<Body>,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
        req_host: &str,
    ) -> Response {
        let (parts, body) = req.into_parts();
        let raw_uri = parts
            .uri
            .path_and_query()
            .map(|pq| pq.as_str())
            .unwrap_or("/");
        let raw_query = parts.uri.query().unwrap_or("");

        let (tunnel, token) = match self.prepare_proxy(
            &parts.method,
            raw_uri,
            raw_query,
            &parts.headers,
            req_host,
            peer_addr,
            is_tls,
            false,
        ) {
            Ok(v) => v,
            Err(code) => return write_error(&parts.headers, code, &[]),
        };

        let content_type = parts
            .headers
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let limit = if content_type.to_ascii_lowercase().starts_with("multipart/") {
            self.cfg.max_upload_bytes
        } else {
            self.cfg.max_body_bytes
        };

        let body_bytes = match read_body_bounded(body, limit).await {
            Ok(bytes) => bytes,
            Err(BodyReadError::TooLarge) => {
                let mut resp = Response::new(Body::empty());
                *resp.status_mut() = StatusCode::PAYLOAD_TOO_LARGE;
                return resp;
            }
            Err(BodyReadError::ReadFailed) => {
                return write_error(&parts.headers, ErrorCode::InvalidDeviceRouting, &[]);
            }
        };

        let Ok(stream) = tunnel.open_stream() else {
            return write_error(&parts.headers, ErrorCode::DeviceOffline, &[]);
        };

        // Guard sends STREAM_RESET to PC if this future is dropped/canceled before response head
        // (matching Go's request-context cancellation behavior on stalled uploads).
        let mut upload_guard = StreamResetOnDrop::new(
            Arc::clone(&tunnel),
            Arc::clone(&stream),
            ErrorCode::UpstreamTimeout,
            "Client canceled or upload timed out",
        );

        let (path, query, headers) =
            extract_proxy_details(raw_uri, raw_query, &parts.headers, false);
        let req_id = request_id_for(&parts.headers);
        let head_flags = if body_bytes.is_empty() {
            FLAG_FIN
        } else {
            FLAG_NONE
        };
        let Ok(head_bytes) = encode_json_frame(
            FrameType::HttpReqHead,
            stream.id,
            head_flags,
            &HttpReqHeadPayload {
                request_id: req_id,
                method: parts.method.as_str().to_string(),
                path,
                query,
                headers,
                grant_token: token,
            },
        ) else {
            upload_guard.disarm_close_only();
            return write_error(&parts.headers, ErrorCode::UpstreamTimeout, &[]);
        };

        let deadline = tokio::time::Instant::now() + self.cfg.upstream_timeout;
        let remaining = || deadline.saturating_duration_since(tokio::time::Instant::now());

        if let Err(err) = stream.send_data_timeout(head_bytes, remaining()).await {
            upload_guard.disarm_close_only();
            let code = if err == StreamError::InstanceOffline {
                ErrorCode::DeviceOffline
            } else {
                ErrorCode::UpstreamTimeout
            };
            return write_error(&parts.headers, code, &[]);
        }

        let mut offset = 0;
        while offset < body_bytes.len() {
            let end = (offset + MAX_CHUNK_BYTES).min(body_bytes.len());
            let chunk = &body_bytes[offset..end];
            match stream
                .acquire_window_timeout(chunk.len(), remaining())
                .await
            {
                Ok(()) => {}
                Err(StreamError::StreamClosed | StreamError::EarlyResponse) => break,
                Err(_) => {
                    upload_guard.fire_now("Client canceled or upload timed out");
                    return write_error(&parts.headers, ErrorCode::UpstreamTimeout, &[]);
                }
            }
            let chunk_flags = if end == body_bytes.len() {
                FLAG_FIN
            } else {
                FLAG_NONE
            };
            let frame_bytes = encode_frame(FrameType::HttpReqBody, stream.id, chunk_flags, chunk);
            if let Err(err) = stream.send_data_timeout(frame_bytes, remaining()).await {
                if err == StreamError::InstanceOffline {
                    upload_guard.disarm_close_only();
                    if let Some(msg) = stream.try_next() {
                        if msg.frame_type == FrameType::StreamReset {
                            return write_error(&parts.headers, reset_code_of(&msg), &[]);
                        }
                    }
                    return write_error(&parts.headers, ErrorCode::DeviceOffline, &[]);
                }
                upload_guard.fire_now("Client canceled or upload timed out");
                return write_error(&parts.headers, ErrorCode::UpstreamTimeout, &[]);
            }
            offset = end;
        }

        let first_msg = match stream.next_timeout(self.cfg.upstream_timeout).await {
            Ok(msg) => msg,
            Err(StreamError::StreamClosed) => {
                upload_guard.disarm_close_only();
                return write_error(&parts.headers, ErrorCode::DeviceOffline, &[]);
            }
            Err(_) => {
                upload_guard.fire_now("Client or upstream timed out");
                return write_error(&parts.headers, ErrorCode::UpstreamTimeout, &[]);
            }
        };

        if first_msg.frame_type == FrameType::StreamReset {
            upload_guard.disarm_close_only();
            return write_error(&parts.headers, reset_code_of(&first_msg), &[]);
        }
        if first_msg.frame_type != FrameType::HttpRespHead {
            upload_guard.disarm_close_only();
            return write_error(&parts.headers, ErrorCode::UpstreamTimeout, &[]);
        }

        let Ok(resp_head) = serde_json::from_slice::<HttpRespHeadPayload>(&first_msg.payload)
        else {
            upload_guard.disarm_close_only();
            return write_error(&parts.headers, ErrorCode::UpstreamTimeout, &[]);
        };

        // Hand off stream ownership to the streaming body pump task.
        upload_guard.disarm_keep_open();

        let status = StatusCode::from_u16(resp_head.status).unwrap_or(StatusCode::BAD_GATEWAY);
        let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(32);
        let pump_stream = Arc::clone(&stream);
        let pump_tunnel = Arc::clone(&tunnel);
        let upstream_timeout = self.cfg.upstream_timeout;

        tokio::spawn(async move {
            let mut finished = false;
            loop {
                let msg = tokio::select! {
                    biased;
                    _ = tx.closed() => break,
                    res = pump_stream.next_timeout(upstream_timeout) => match res {
                        Ok(m) => m,
                        Err(_) => break,
                    },
                };
                if msg.frame_type == FrameType::StreamReset {
                    finished = true;
                    break;
                }
                if msg.frame_type != FrameType::HttpRespBody {
                    continue;
                }
                let payload_len = msg.payload.len();
                let is_fin = (msg.flags & FLAG_FIN) != 0;
                if payload_len > 0 {
                    if tx.send(Ok(Bytes::from(msg.payload))).await.is_err() {
                        break;
                    }
                    if let Ok(win_bytes) = encode_json_frame(
                        FrameType::StreamWindow,
                        pump_stream.id,
                        FLAG_NONE,
                        &StreamWindowPayload {
                            delta_bytes: payload_len,
                        },
                    ) {
                        let _ = pump_tunnel
                            .send_data_timeout(win_bytes, CLEANUP_SEND_TIMEOUT)
                            .await;
                    }
                }
                if is_fin {
                    finished = true;
                    break;
                }
            }
            if !finished {
                send_stream_reset(
                    &pump_tunnel,
                    pump_stream.id,
                    ErrorCode::UpstreamTimeout,
                    "Browser stream terminated",
                )
                .await;
            }
            pump_stream.close();
        });

        let body_stream = futures_util::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|item| (item, rx))
        });
        let mut resp = Response::new(Body::from_stream(body_stream));
        *resp.status_mut() = status;
        let out_headers = resp.headers_mut();
        for pair in &resp_head.headers {
            if pair.len() != 2 {
                continue;
            }
            let lower = pair[0].to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "set-cookie"
                    | "content-length"
                    | "connection"
                    | "keep-alive"
                    | "transfer-encoding"
                    | "upgrade"
            ) {
                continue;
            }
            if let (Ok(hn), Ok(hv)) = (
                HeaderName::from_bytes(pair[0].as_bytes()),
                HeaderValue::from_str(&pair[1]),
            ) {
                out_headers.append(hn, hv);
            }
        }
        let is_image = out_headers
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.to_ascii_lowercase().starts_with("image/"));
        if is_image {
            out_headers.insert(
                HeaderName::from_static("x-content-type-options"),
                HeaderValue::from_static("nosniff"),
            );
            out_headers.insert(
                CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=0, must-revalidate"),
            );
        }
        out_headers.insert(
            HeaderName::from_static("cross-origin-resource-policy"),
            HeaderValue::from_static("same-origin"),
        );
        resp
    }

    async fn proxy_ws(
        &self,
        req: Request<Body>,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
        req_host: &str,
    ) -> Response {
        let (mut parts, _body) = req.into_parts();
        let raw_uri = parts
            .uri
            .path_and_query()
            .map(|pq| pq.as_str())
            .unwrap_or("/");
        let raw_query = parts.uri.query().unwrap_or("");

        let (tunnel, token) = match self.prepare_proxy(
            &parts.method,
            raw_uri,
            raw_query,
            &parts.headers,
            req_host,
            peer_addr,
            is_tls,
            true,
        ) {
            Ok(v) => v,
            Err(code) => return write_error(&parts.headers, code, &[]),
        };

        let Ok(stream) = tunnel.open_stream() else {
            return write_error(&parts.headers, ErrorCode::DeviceOffline, &[]);
        };

        // Guard sends STREAM_RESET and releases the stream slot if the client cancels
        // mid-handshake before the WebSocket upgrade takes ownership of `stream`.
        let mut open_guard = StreamResetOnDrop::new(
            Arc::clone(&tunnel),
            Arc::clone(&stream),
            ErrorCode::UpstreamTimeout,
            "Client canceled or WebSocket open timed out",
        );

        let (path, query, headers) =
            extract_proxy_details(raw_uri, raw_query, &parts.headers, true);
        let Ok(open_bytes) = encode_json_frame(
            FrameType::WsOpen,
            stream.id,
            FLAG_NONE,
            &WsOpenPayload {
                request_id: request_id_for(&parts.headers),
                path: path.clone(),
                query,
                headers,
                grant_token: token,
            },
        ) else {
            open_guard.disarm_close_only();
            return write_error(&parts.headers, ErrorCode::UpstreamTimeout, &[]);
        };

        if stream
            .send_data_timeout(open_bytes, self.cfg.upstream_timeout)
            .await
            .is_err()
        {
            open_guard.disarm_close_only();
            return write_error(&parts.headers, ErrorCode::DeviceOffline, &[]);
        }

        let first_msg = match stream.next_timeout(self.cfg.upstream_timeout).await {
            Ok(m) => m,
            Err(StreamError::StreamClosed) => {
                open_guard.disarm_close_only();
                return write_error(&parts.headers, ErrorCode::DeviceOffline, &[]);
            }
            Err(_) => {
                open_guard.fire_now("WebSocket open timed out");
                return write_error(&parts.headers, ErrorCode::UpstreamTimeout, &[]);
            }
        };

        if first_msg.frame_type != FrameType::WsOpened {
            let code = if first_msg.frame_type == FrameType::StreamReset {
                reset_code_of(&first_msg)
            } else {
                ErrorCode::UpstreamTimeout
            };
            open_guard.disarm_close_only();
            return write_error(&parts.headers, code, &[]);
        }

        let ws = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
            Ok(upgrade) => upgrade,
            Err(err) => {
                tracing::warn!(
                    serverDeviceId = %tunnel.server_device_id,
                    path = %path,
                    error = %err,
                    "browser websocket accept failed"
                );
                send_ws_close(
                    &tunnel,
                    stream.id,
                    1001,
                    "Browser WebSocket handshake failed",
                )
                .await;
                open_guard.disarm_close_only();
                return write_error(&parts.headers, ErrorCode::InvalidDeviceRouting, &[]);
            }
        };

        open_guard.disarm_keep_open();

        ws.max_message_size(MAX_WS_MESSAGE_SIZE)
            .max_frame_size(MAX_WS_MESSAGE_SIZE)
            .on_upgrade(move |socket| async move {
                pump_proxied_ws(socket, tunnel, stream).await;
            })
    }
}

async fn pump_proxied_ws(socket: WebSocket, tunnel: Arc<TunnelSession>, stream: Arc<StreamHandle>) {
    let (mut browser_tx, mut browser_rx) = socket.split();
    let (cancel_tx, cancel_rx) = watch::channel(false);

    // Browser -> PC tunnel
    let cancel_tx_b2p = cancel_tx.clone();
    let mut cancel_rx_b2p = cancel_rx.clone();
    let tunnel_b2p = Arc::clone(&tunnel);
    let stream_id = stream.id;
    let b2p = tokio::spawn(async move {
        loop {
            let next_msg = tokio::select! {
                biased;
                _ = cancel_rx_b2p.wait_for(|v| *v) => break,
                msg = browser_rx.next() => msg,
            };
            match next_msg {
                Some(Ok(Message::Text(text))) => {
                    let frame =
                        encode_frame(FrameType::WsMsg, stream_id, FLAG_NONE, text.as_bytes());
                    let send_res = tokio::select! {
                        biased;
                        _ = cancel_rx_b2p.wait_for(|v| *v) => break,
                        res = tunnel_b2p.send_data(frame) => res,
                    };
                    if send_res.is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Binary(bin))) => {
                    let frame = encode_frame(FrameType::WsMsg, stream_id, FLAG_BINARY, &bin);
                    let send_res = tokio::select! {
                        biased;
                        _ = cancel_rx_b2p.wait_for(|v| *v) => break,
                        res = tunnel_b2p.send_data(frame) => res,
                    };
                    if send_res.is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Ping(_))) | Some(Ok(Message::Pong(_))) => continue,
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => {
                    send_ws_close(&tunnel_b2p, stream_id, 1000, "").await;
                    break;
                }
            }
        }
        let _ = cancel_tx_b2p.send(true);
    });

    // PC tunnel -> Browser
    let cancel_tx_p2b = cancel_tx;
    let mut cancel_rx_p2b = cancel_rx;
    let tunnel_p2b = Arc::clone(&tunnel);
    let stream_p2b = Arc::clone(&stream);
    let p2b = tokio::spawn(async move {
        loop {
            let next_msg = tokio::select! {
                biased;
                _ = cancel_rx_p2b.wait_for(|v| *v) => break,
                msg = stream_p2b.next() => msg,
            };
            let msg = match next_msg {
                Ok(m) => m,
                Err(_) => {
                    let _ = browser_tx
                        .send(Message::Close(Some(CloseFrame {
                            code: 1001,
                            reason: "tunnel stream closed".into(),
                        })))
                        .await;
                    break;
                }
            };
            match msg.frame_type {
                FrameType::WsMsg => {
                    let payload_len = msg.payload.len();
                    let ws_msg = if (msg.flags & FLAG_BINARY) != 0 {
                        Message::Binary(msg.payload.into())
                    } else {
                        match String::from_utf8(msg.payload) {
                            Ok(text) => Message::Text(text.into()),
                            Err(err) => Message::Binary(err.into_bytes().into()),
                        }
                    };
                    let send_res = tokio::select! {
                        biased;
                        _ = cancel_rx_p2b.wait_for(|v| *v) => break,
                        res = browser_tx.send(ws_msg) => res,
                    };
                    if send_res.is_err() {
                        break;
                    }
                    if payload_len > 0 {
                        if let Ok(win_bytes) = encode_json_frame(
                            FrameType::StreamWindow,
                            stream_p2b.id,
                            FLAG_NONE,
                            &StreamWindowPayload {
                                delta_bytes: payload_len,
                            },
                        ) {
                            let _ = tokio::select! {
                                biased;
                                _ = cancel_rx_p2b.wait_for(|v| *v) => break,
                                res = tunnel_p2b.send_data(win_bytes) => res,
                            };
                        }
                    }
                }
                FrameType::WsClose => {
                    let close_payload = serde_json::from_slice::<WsClosePayload>(&msg.payload)
                        .unwrap_or(WsClosePayload {
                            code: 1000,
                            reason: String::new(),
                        });
                    let code = if close_payload.code == 0 {
                        1000
                    } else {
                        close_payload.code
                    };
                    let _ = browser_tx
                        .send(Message::Close(Some(CloseFrame {
                            code,
                            reason: close_payload.reason.into(),
                        })))
                        .await;
                    break;
                }
                FrameType::StreamReset => {
                    let (code, reason) = if let Some(ref reset) = msg.reset {
                        if reset.code == ErrorCode::GrantRevoked.as_str() {
                            (4401u16, ErrorCode::GrantRevoked.as_str().to_string())
                        } else {
                            (1001u16, reset.reason.clone().unwrap_or_default())
                        }
                    } else {
                        (1001u16, String::new())
                    };
                    let _ = browser_tx
                        .send(Message::Close(Some(CloseFrame {
                            code,
                            reason: reason.into(),
                        })))
                        .await;
                    break;
                }
                _ => {}
            }
        }
        let _ = browser_tx.close().await;
        let _ = cancel_tx_p2b.send(true);
    });

    let _ = tokio::join!(b2p, p2b);
    stream.close();
}

enum BodyReadError {
    TooLarge,
    ReadFailed,
}

async fn read_body_bounded(body: Body, limit: usize) -> Result<Bytes, BodyReadError> {
    let mut stream = body.into_data_stream();
    let mut out = Vec::new();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|_| BodyReadError::ReadFailed)?;
        if out.len().saturating_add(chunk.len()) > limit {
            return Err(BodyReadError::TooLarge);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(Bytes::from(out))
}

struct StreamResetOnDrop {
    tunnel: Arc<TunnelSession>,
    stream: Arc<StreamHandle>,
    code: ErrorCode,
    reason: &'static str,
    mode: DropMode,
}

enum DropMode {
    SendResetAndClose,
    CloseOnly,
    KeepOpen,
}

impl StreamResetOnDrop {
    fn new(
        tunnel: Arc<TunnelSession>,
        stream: Arc<StreamHandle>,
        code: ErrorCode,
        reason: &'static str,
    ) -> Self {
        Self {
            tunnel,
            stream,
            code,
            reason,
            mode: DropMode::SendResetAndClose,
        }
    }

    fn fire_now(&mut self, reason: &str) {
        self.mode = DropMode::CloseOnly;
        send_stream_reset_best_effort(&self.tunnel, self.stream.id, self.code, reason);
        self.stream.close();
    }

    fn disarm_close_only(&mut self) {
        self.mode = DropMode::CloseOnly;
    }

    fn disarm_keep_open(&mut self) {
        self.mode = DropMode::KeepOpen;
    }
}

impl Drop for StreamResetOnDrop {
    fn drop(&mut self) {
        match self.mode {
            DropMode::SendResetAndClose => {
                send_stream_reset_best_effort(&self.tunnel, self.stream.id, self.code, self.reason);
                self.stream.close();
            }
            DropMode::CloseOnly => {
                self.stream.close();
            }
            DropMode::KeepOpen => {}
        }
    }
}

fn send_stream_reset_best_effort(
    tunnel: &Arc<TunnelSession>,
    stream_id: u32,
    code: ErrorCode,
    reason: &str,
) {
    let Ok(reset_bytes) = encode_json_frame(
        FrameType::StreamReset,
        stream_id,
        FLAG_FIN,
        &StreamResetPayload {
            code: code.as_str().to_string(),
            reason: (!reason.is_empty()).then(|| reason.to_string()),
        },
    ) else {
        return;
    };
    if !tunnel.try_send_data(reset_bytes.clone()) {
        let tunnel_clone = Arc::clone(tunnel);
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let _ = tunnel_clone
                    .send_data_timeout(reset_bytes, CLEANUP_SEND_TIMEOUT)
                    .await;
            });
        }
    }
}

async fn send_stream_reset(
    tunnel: &Arc<TunnelSession>,
    stream_id: u32,
    code: ErrorCode,
    reason: &str,
) {
    if let Ok(reset_bytes) = encode_json_frame(
        FrameType::StreamReset,
        stream_id,
        FLAG_FIN,
        &StreamResetPayload {
            code: code.as_str().to_string(),
            reason: (!reason.is_empty()).then(|| reason.to_string()),
        },
    ) {
        let _ = tunnel
            .send_data_timeout(reset_bytes, CLEANUP_SEND_TIMEOUT)
            .await;
    }
}

async fn send_ws_close(tunnel: &Arc<TunnelSession>, stream_id: u32, code: u16, reason: &str) {
    if let Ok(close_bytes) = encode_json_frame(
        FrameType::WsClose,
        stream_id,
        FLAG_FIN,
        &WsClosePayload {
            code,
            reason: reason.to_string(),
        },
    ) {
        let _ = tunnel
            .send_data_timeout(close_bytes, CLEANUP_SEND_TIMEOUT)
            .await;
    }
}

fn reset_code_of(msg: &StreamMessage) -> ErrorCode {
    msg.reset
        .as_ref()
        .and_then(|r| ErrorCode::parse(&r.code))
        .unwrap_or(ErrorCode::GrantRevoked)
}

pub fn is_websocket_upgrade(headers: &HeaderMap) -> bool {
    let is_ws = headers
        .get("upgrade")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
    if !is_ws {
        return false;
    }
    headers
        .get_all("connection")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|raw| {
            raw.split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("upgrade"))
        })
}

pub fn has_unsafe_path(raw_path: &str) -> bool {
    let lower_raw = raw_path.to_ascii_lowercase();
    if lower_raw.contains("%2f")
        || lower_raw.contains("%5c")
        || lower_raw.contains("%00")
        || raw_path.contains('\\')
        || raw_path.contains('\0')
    {
        return true;
    }
    let Ok(decoded) = percent_decode_str(raw_path).decode_utf8() else {
        return true;
    };
    if decoded.contains('\\') || decoded.contains('\0') {
        return true;
    }
    decoded.split('/').any(|seg| seg == "..")
}

fn extract_proxy_details(
    raw_uri: &str,
    raw_query: &str,
    headers: &HeaderMap,
    is_ws: bool,
) -> (String, String, Vec<Vec<String>>) {
    let path = raw_request_path(raw_uri).to_string();
    let query = if raw_query.is_empty() {
        String::new()
    } else {
        let kept: Vec<&str> = raw_query
            .split('&')
            .filter(|part| {
                if part.is_empty() {
                    return false;
                }
                let key_raw = part.split_once('=').map_or(*part, |(k, _)| k);
                let key_decoded = percent_decode_str(&key_raw.replace('+', " "))
                    .decode_utf8()
                    .map(|c| c.into_owned())
                    .unwrap_or_else(|_| key_raw.to_string());
                key_decoded != DEVICE_QUERY_PARAM
            })
            .collect();
        kept.join("&")
    };

    let mut out_headers = Vec::with_capacity(headers.len());
    for (name, value) in headers {
        let lower = name.as_str().to_ascii_lowercase();
        if lower == "cookie"
            || lower == "authorization"
            || lower.starts_with("x-conflua-")
            || matches!(
                lower.as_str(),
                "connection"
                    | "keep-alive"
                    | "proxy-authenticate"
                    | "proxy-authorization"
                    | "te"
                    | "trailers"
                    | "transfer-encoding"
                    | "upgrade"
            )
        {
            continue;
        }
        if is_ws && lower.starts_with("sec-websocket-") {
            continue;
        }
        if let Ok(val_str) = value.to_str() {
            out_headers.push(vec![lower, val_str.to_string()]);
        }
    }
    (path, query, out_headers)
}
