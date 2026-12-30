use crate::crypto::{constant_time_eq, format_rfc3339_utc, generate_device_token, random_hex_32};
use crate::stream_mux::{InProcessHttpHandler, RemoteRequestContext};
use crate::types::{
    is_lan_ipv4, AccessMode, DeviceAuthChallenge, DeviceGrant, LanInterface, LanListenerStatus,
    PairingApprovalResult, PendingPairing, RemoteAccessError, RemoteInstanceConfig,
};
use axum::body::Body;
use axum::extract::ws::{CloseFrame, Message as AxumWsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, FromRequestParts, Path, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use chrono::{DateTime, Duration, Utc};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame as WsCloseFrame;
use tokio_tungstenite::tungstenite::Message as TungsteniteMessage;

pub const PAIR_PATH: &str = "/lan/pairing";
pub const CLAIM_COOKIE: &str = "conflua_lan_pair_claim";
pub const GRANT_COOKIE: &str = "conflua_lan_grant";
pub const CLAIM_HEADER: &str = "x-conflua-pairing-claim";
pub const FORMAT_HEADER: &str = "x-conflua-claim-format";
pub const PAIRING_TTL_SECONDS: i64 = 120;
pub const CLAIM_TTL_SECONDS: i64 = 60;
pub const PAIRING_ATTEMPT_LIMIT: usize = 10;
pub const AUTH_ATTEMPT_LIMIT: usize = 20;
pub const RATE_WINDOW_SECONDS: i64 = 60;
const MAX_PENDING_TICKETS: usize = 256;
const GRANT_COOKIE_MAX_AGE: u64 = 31_536_000;

const VIRTUAL_INTERFACE_MARKERS: &[&str] = &[
    "wsl",
    "docker",
    "vpn",
    "vethernet",
    "veth",
    "virtual",
    "vmware",
    "vbox",
    "hyper-v",
    "tailscale",
    "wireguard",
    "tun",
    "tap",
    "utun",
    "zerotier",
    "bridge",
    "br-",
    "loopback",
];

pub fn is_virtual_interface_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    VIRTUAL_INTERFACE_MARKERS.iter().any(|m| lower.contains(m))
}

fn default_route_ipv4() -> Option<Ipv4Addr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("192.0.2.1:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if is_lan_ipv4(v4) => Some(v4),
        _ => None,
    }
}

/// Enumerate private IPv4 LAN interfaces via `if-addrs`, filtering loopback/link-local/IPv6.
pub fn active_lan_interfaces() -> Vec<LanInterface> {
    let Ok(ifaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let default_host = default_route_ipv4();
    let mut ranked = Vec::new();
    for iface in ifaces {
        if iface.is_loopback() {
            continue;
        }
        let IpAddr::V4(v4) = iface.ip() else {
            continue;
        };
        if !is_lan_ipv4(v4) {
            continue;
        }
        let virtual_flag = is_virtual_interface_name(&iface.name);
        let non_default_route = virtual_flag || default_host != Some(v4);
        let octets = v4.octets();
        let subnet_rank = if octets[0] == 192 && octets[1] == 168 {
            0u8
        } else if octets[0] == 10 {
            1u8
        } else {
            2u8
        };
        let host = v4.to_string();
        ranked.push((
            (
                virtual_flag,
                non_default_route,
                subnet_rank,
                iface.name.to_ascii_lowercase(),
                octets,
            ),
            LanInterface {
                host,
                label: iface.name,
                is_virtual: virtual_flag,
            },
        ));
    }
    ranked.sort_by(|a, b| a.0.cmp(&b.0));
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (_, item) in ranked {
        if seen.insert(item.host.clone()) {
            out.push(item);
        }
    }
    out
}

type GrantConnMap = HashMap<String, HashMap<u64, oneshot::Sender<()>>>;

/// Tracks active LAN WebSocket connections keyed by `grant_id` so revoking a LAN grant
/// immediately kicks all live WebSockets with `4401 grant_revoked`.
#[derive(Clone, Default)]
pub struct LanConnectionRegistry {
    next_id: Arc<AtomicU64>,
    connections: Arc<Mutex<GrantConnMap>>,
}

impl LanConnectionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, grant_id: &str) -> (u64, oneshot::Receiver<()>) {
        let conn_id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = oneshot::channel();
        let mut map = self.connections.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(grant_id.to_string())
            .or_default()
            .insert(conn_id, tx);
        (conn_id, rx)
    }

    pub fn remove(&self, grant_id: &str, conn_id: u64) {
        let mut map = self.connections.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entries) = map.get_mut(grant_id) {
            entries.remove(&conn_id);
            if entries.is_empty() {
                map.remove(grant_id);
            }
        }
    }

    pub fn revoke(&self, grant: &DeviceGrant) {
        if grant.access_mode != AccessMode::Lan {
            return;
        }
        let kicked: Vec<oneshot::Sender<()>> = {
            let mut map = self.connections.lock().unwrap_or_else(|e| e.into_inner());
            map.remove(&grant.grant_id)
                .map(|m| m.into_values().collect())
                .unwrap_or_default()
        };
        for tx in kicked {
            let _ = tx.send(());
        }
    }

    pub fn clear(&self) {
        let kicked: Vec<oneshot::Sender<()>> = {
            let mut map = self.connections.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *map)
                .into_values()
                .flat_map(|m| m.into_values())
                .collect()
        };
        for tx in kicked {
            let _ = tx.send(());
        }
    }

    pub fn active_count(&self) -> usize {
        self.connections
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(HashMap::len)
            .sum()
    }
}

/// Sliding-window in-memory rate limiter keyed by client IP.
#[derive(Clone)]
pub struct SlidingWindowRateLimiter {
    limit: usize,
    window: Duration,
    attempts: Arc<Mutex<HashMap<String, VecDeque<DateTime<Utc>>>>>,
}

impl SlidingWindowRateLimiter {
    pub fn new(limit: usize, window_seconds: i64) -> Self {
        Self {
            limit: limit.max(1),
            window: Duration::seconds(window_seconds.max(1)),
            attempts: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn allow(&self, key: &str, now: DateTime<Utc>) -> bool {
        let cutoff = now - self.window;
        let mut map = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        let entry = map.entry(key.to_string()).or_default();
        while entry.front().is_some_and(|&ts| ts <= cutoff) {
            entry.pop_front();
        }
        if entry.len() >= self.limit {
            return false;
        }
        entry.push_back(now);
        true
    }

    pub fn prune(&self, now: DateTime<Utc>) {
        let cutoff = now - self.window;
        let mut map = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, list| {
            while list.front().is_some_and(|&ts| ts <= cutoff) {
                list.pop_front();
            }
            !list.is_empty()
        });
    }

    pub fn clear(&self) {
        self.attempts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Backend hooks used by `LanPairingBroker` and `LanAccessGate`.
pub trait LanServiceHooks: Send + Sync {
    fn server_device_id(&self) -> String;
    fn validate_lan_pairing_proof(
        &self,
        server_device_id: &str,
        client_device_id: Option<&str>,
        client_key_algorithm: Option<&str>,
        client_public_key: Option<&str>,
        client_proof: Option<&str>,
        client_proof_issued_at: Option<&str>,
    ) -> Result<Option<String>, RemoteAccessError>;
    fn register_pair_request(&self, pending: PendingPairing, verified_proof: bool) -> bool;
    fn verify_lan_grant(
        &self,
        server_device_id: String,
        token: String,
    ) -> BoxFuture<'_, Option<DeviceGrant>>;
    fn issue_lan_challenge(
        &self,
        client_device_id: String,
    ) -> BoxFuture<'_, Result<DeviceAuthChallenge, RemoteAccessError>>;
    fn exchange_lan_challenge(
        &self,
        challenge_id: String,
        client_device_id: String,
        signature: String,
    ) -> BoxFuture<'_, Result<(DeviceGrant, String), RemoteAccessError>>;
}

#[derive(Clone)]
struct Ticket {
    pending: PendingPairing,
    claim_digest_hex: String,
    status: String,
    grant_id: String,
    token: Option<String>,
    claim_until: Option<DateTime<Utc>>,
}

impl Ticket {
    fn deadline(&self) -> DateTime<Utc> {
        self.claim_until.unwrap_or(self.pending.expires_at)
    }

    fn expire(&mut self) {
        self.status = "expired".to_string();
        self.token = None;
    }

    fn public_json(&self) -> Value {
        json!({
            "requestId": self.pending.request_id,
            "serverDeviceId": self.pending.server_device_id,
            "confirmCode": self.pending.confirm_code,
            "status": self.status,
            "expiresAt": self.pending.expires_at.to_rfc3339(),
        })
    }
}

fn sha256_hex(raw: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    hex::encode(hasher.finalize())
}

fn generate_6digit_code() -> String {
    let mut b = [0u8; 4];
    let _ = getrandom::getrandom(&mut b);
    let n = u32::from_be_bytes(b) % 1_000_000;
    format!("{n:06}")
}

/// Manages pending LAN pairing tickets with 6-digit codes, TTL expiry, and rate limiting.
#[derive(Clone)]
pub struct LanPairingBroker {
    tickets: Arc<Mutex<HashMap<String, Ticket>>>,
    rate_limiter: SlidingWindowRateLimiter,
}

impl Default for LanPairingBroker {
    fn default() -> Self {
        Self::new(PAIRING_ATTEMPT_LIMIT, RATE_WINDOW_SECONDS)
    }
}

impl LanPairingBroker {
    pub fn new(attempt_limit: usize, window_seconds: i64) -> Self {
        Self {
            tickets: Arc::new(Mutex::new(HashMap::new())),
            rate_limiter: SlidingWindowRateLimiter::new(attempt_limit, window_seconds),
        }
    }

    pub fn clear(&self) {
        let mut map = self.tickets.lock().unwrap_or_else(|e| e.into_inner());
        for t in map.values_mut() {
            t.expire();
        }
        map.clear();
        self.rate_limiter.clear();
    }

    pub fn decide(&self, result: &PairingApprovalResult, now: DateTime<Utc>) {
        let mut map = self.tickets.lock().unwrap_or_else(|e| e.into_inner());
        self.prune_locked(&mut map, now);
        let Some(ticket) = map.get_mut(&result.request_id) else {
            return;
        };
        if ticket.status != "pending" || ticket.pending.expires_at <= now {
            return;
        }
        if !result.approved || result.grant.is_none() || result.device_token.is_none() {
            ticket.status = "rejected".to_string();
            return;
        }
        ticket.status = "approved".to_string();
        ticket.grant_id = result.grant.as_ref().unwrap().grant_id.clone();
        ticket.token = result.device_token.clone();
        ticket.claim_until = Some(
            ticket
                .pending
                .expires_at
                .min(now + Duration::seconds(CLAIM_TTL_SECONDS)),
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_ticket(
        &self,
        hooks: &dyn LanServiceHooks,
        client_ip: &str,
        user_agent: &str,
        label: &str,
        claim_secret: &str,
        client_device_id: Option<String>,
        client_key_algorithm: Option<String>,
        client_public_key: Option<String>,
        client_proof: Option<String>,
        client_proof_issued_at: Option<String>,
        verified_fingerprint: Option<String>,
        now: DateTime<Utc>,
    ) -> Result<Value, (StatusCode, &'static str)> {
        let server_device_id = hooks.server_device_id();
        let fallback_fp = sha256_hex(&format!("{client_ip}\n{user_agent}"))[..12].to_string();
        let pending = PendingPairing {
            request_id: format!("lan_{}", random_hex_32()),
            server_device_id,
            device_label: label.to_string(),
            fingerprint: verified_fingerprint.unwrap_or(fallback_fp),
            confirm_code: generate_6digit_code(),
            received_at: now,
            expires_at: now + Duration::seconds(PAIRING_TTL_SECONDS),
            access_mode: AccessMode::Lan,
            client_device_id,
            client_key_algorithm,
            client_public_key,
            client_proof,
            client_proof_issued_at,
            gateway_id: None,
        };
        let req_id = pending.request_id.clone();
        let ticket = Ticket {
            pending: pending.clone(),
            claim_digest_hex: sha256_hex(claim_secret),
            status: "pending".to_string(),
            grant_id: String::new(),
            token: None,
            claim_until: None,
        };
        let payload = {
            let mut map = self.tickets.lock().unwrap_or_else(|e| e.into_inner());
            self.prune_locked(&mut map, now);
            if map.len() >= MAX_PENDING_TICKETS || !self.rate_limiter.allow(client_ip, now) {
                return Err((StatusCode::TOO_MANY_REQUESTS, "pairing_rate_limited"));
            }
            let p = ticket.public_json();
            map.insert(req_id.clone(), ticket);
            p
        };
        if !hooks.register_pair_request(pending, true) {
            self.tickets
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&req_id);
            return Err((StatusCode::SERVICE_UNAVAILABLE, "device_offline"));
        }
        Ok(payload)
    }

    pub fn lookup_or_claim(
        &self,
        request_id: &str,
        claim_secret: &str,
        claim: bool,
        now: DateTime<Utc>,
    ) -> Result<(Value, Option<String>), (StatusCode, &'static str)> {
        let provided_digest = sha256_hex(claim_secret);
        let mut map = self.tickets.lock().unwrap_or_else(|e| e.into_inner());
        self.prune_locked(&mut map, now);
        let Some(ticket) = map.get_mut(request_id) else {
            return Err((StatusCode::GONE, "pairing_expired"));
        };
        if !constant_time_eq(&ticket.claim_digest_hex, &provided_digest) {
            return Err((StatusCode::GONE, "pairing_expired"));
        }
        if now >= ticket.deadline() {
            ticket.expire();
        }
        if !claim {
            return Ok((ticket.public_json(), None));
        }
        if ticket.status != "approved" {
            return Err((StatusCode::GONE, "pairing_expired"));
        }
        let Some(token) = ticket.token.take() else {
            return Err((StatusCode::GONE, "pairing_expired"));
        };
        let payload = json!({
            "status": "claimed",
            "serverDeviceId": ticket.pending.server_device_id,
            "grantId": ticket.grant_id,
        });
        ticket.expire();
        map.remove(request_id);
        Ok((payload, Some(token)))
    }

    fn prune_locked(&self, map: &mut HashMap<String, Ticket>, now: DateTime<Utc>) {
        self.rate_limiter.prune(now);
        let win = Duration::seconds(RATE_WINDOW_SECONDS);
        let mut to_remove = Vec::new();
        for (k, t) in map.iter_mut() {
            if now >= t.deadline() {
                t.expire();
            }
            if now >= t.pending.expires_at + win {
                to_remove.push(k.clone());
            }
        }
        for k in to_remove {
            map.remove(&k);
        }
    }
}

fn lan_json(payload: Value, status: StatusCode) -> Response {
    let mut resp = (status, axum::Json(payload)).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

fn lan_error(status: StatusCode, code: &str) -> Response {
    let req_id = format!("req_{}", random_hex_32());
    let phrase = status.canonical_reason().unwrap_or("Error");
    let mut resp = lan_json(
        json!({
            "code": code,
            "error": phrase,
            "requestId": req_id,
        }),
        status,
    );
    if let Ok(hv) = HeaderValue::from_str(&req_id) {
        resp.headers_mut().insert("x-request-id", hv);
    }
    if status == StatusCode::TOO_MANY_REQUESTS {
        resp.headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    }
    resp
}

fn parse_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    for val in headers.get_all(header::COOKIE) {
        let Ok(raw) = val.to_str() else {
            continue;
        };
        for pair in raw.split(';') {
            let trimmed = pair.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim() == name {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

fn extract_credential(headers: &HeaderMap) -> (Option<String>, bool) {
    if let Some(cookie) = parse_cookie(headers, GRANT_COOKIE) {
        return (Some(cookie), true);
    }
    let Some(auth) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    else {
        return (None, false);
    };
    if let Some((scheme, token)) = auth.split_once(' ') {
        if scheme.eq_ignore_ascii_case("bearer") {
            return (Some(token.trim().to_string()), false);
        }
    }
    (Some(String::new()), false)
}

fn parse_authority(value: &str, scheme: &str) -> Option<(String, u16)> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (host_part, port_part) = if let Some(after) = trimmed.strip_prefix('[') {
        let (ipv6, rest) = after.split_once(']')?;
        if ipv6.is_empty()
            || !ipv6
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
        {
            return None;
        }
        let port = if rest.is_empty() {
            None
        } else {
            let p = rest.strip_prefix(':')?;
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(p)
        };
        (format!("[{}]", ipv6.to_ascii_lowercase()), port)
    } else if let Some((h, p)) = trimmed.rsplit_once(':') {
        if h.is_empty()
            || h.contains(':')
            || !h
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
            || p.is_empty()
            || !p.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        (h.to_ascii_lowercase(), Some(p))
    } else {
        if !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
        {
            return None;
        }
        (trimmed.to_ascii_lowercase(), None)
    };
    let default_port = if scheme == "https" { 443 } else { 80 };
    let port = match port_part {
        Some(p) => {
            let parsed = p.parse::<u16>().ok()?;
            if parsed == 0 {
                return None;
            }
            parsed
        }
        None => default_port,
    };
    Some((host_part, port))
}

fn is_valid_lan_request_id(request_id: &str) -> bool {
    !request_id.is_empty()
        && request_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn same_origin(headers: &HeaderMap, is_https: bool) -> bool {
    let origins: Vec<&HeaderValue> = headers.get_all(header::ORIGIN).iter().collect();
    let hosts: Vec<&HeaderValue> = headers.get_all(header::HOST).iter().collect();
    if origins.len() != 1 || hosts.len() != 1 {
        return false;
    }
    let (Ok(origin), Ok(host)) = (origins[0].to_str(), hosts[0].to_str()) else {
        return false;
    };
    let scheme = if is_https { "https" } else { "http" };
    let prefix = if is_https { "https://" } else { "http://" };
    let Some(origin_rest) = origin.strip_prefix(prefix) else {
        return false;
    };
    let Some(host_auth) = parse_authority(host, scheme) else {
        return false;
    };
    parse_authority(origin_rest, scheme).is_some_and(|origin_auth| origin_auth == host_auth)
}

fn extract_client_ip(req: &Request<Body>) -> String {
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

fn is_https_uri(uri: &axum::http::Uri) -> bool {
    matches!(uri.scheme_str(), Some("https" | "wss"))
}

fn strip_internal_headers(req: &mut Request<Body>) {
    let keys: Vec<_> = req
        .headers()
        .keys()
        .filter(|k| {
            let s = k.as_str();
            s.starts_with("x-conflua-") || s == "authorization" || s == "cookie"
        })
        .cloned()
        .collect();
    for k in keys {
        req.headers_mut().remove(k);
    }
}

#[derive(Clone)]
pub struct LanGateState {
    pub app: Arc<dyn InProcessHttpHandler>,
    pub hooks: Arc<dyn LanServiceHooks>,
    pub broker: LanPairingBroker,
    pub registry: LanConnectionRegistry,
    pub local_ws_base_url: Option<String>,
    pub auth_challenge_limiter: SlidingWindowRateLimiter,
    pub auth_exchange_limiter: SlidingWindowRateLimiter,
}

impl LanGateState {
    pub fn clear_rate_limits(&self) {
        self.auth_challenge_limiter.clear();
        self.auth_exchange_limiter.clear();
    }
}

/// Build the `axum::Router` serving LAN pairing, auth challenge/exchange, and authenticated `/api/*` forwarding.
pub fn build_lan_router(state: LanGateState) -> Router {
    Router::new()
        .route("/lan/access", get(handle_lan_access))
        .route("/lan/pairing", post(handle_lan_create_pairing))
        .route("/lan/pairing/{request_id}", get(handle_lan_pairing_status))
        .route(
            "/lan/pairing/{request_id}/claim",
            post(handle_lan_pairing_claim),
        )
        .route("/lan/auth/challenge", post(handle_lan_auth_challenge))
        .route("/lan/auth/exchange", post(handle_lan_auth_exchange))
        .route("/", get(|| async { Redirect::temporary("/static/") }))
        .method_not_allowed_fallback(|| async {
            lan_error(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")
        })
        .fallback(handle_lan_fallback)
        .with_state(state)
}

async fn handle_lan_access(State(state): State<LanGateState>, headers: HeaderMap) -> Response {
    let server_device_id = state.hooks.server_device_id();
    let (token, _) = extract_credential(&headers);
    let access_state = match token {
        None => "unpaired",
        Some(tok) => {
            if state
                .hooks
                .verify_lan_grant(server_device_id.clone(), tok)
                .await
                .is_some()
            {
                "authorized"
            } else {
                "revoked"
            }
        }
    };
    let host = crate::crypto::read_local_hostname();
    let label = if host.is_empty() {
        server_device_id.clone()
    } else {
        host
    };
    lan_json(
        json!({
            "mode": "lan",
            "serverDeviceId": server_device_id,
            "state": access_state,
            "label": label,
        }),
        StatusCode::OK,
    )
}

async fn read_json_limited(body: Body, error_code: &'static str) -> Result<Value, Response> {
    let bytes = axum::body::to_bytes(body, 4096)
        .await
        .map_err(|_| lan_error(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large"))?;
    if bytes.is_empty() {
        return Ok(json!({}));
    }
    let val: Value = serde_json::from_slice(&bytes)
        .map_err(|_| lan_error(StatusCode::BAD_REQUEST, error_code))?;
    if !val.is_object() {
        return Err(lan_error(StatusCode::BAD_REQUEST, error_code));
    }
    Ok(val)
}

async fn handle_lan_create_pairing(
    State(state): State<LanGateState>,
    req: Request<Body>,
) -> Response {
    let client_ip = extract_client_ip(&req);
    let is_https = is_https_uri(req.uri());
    let headers = req.headers().clone();
    if headers.contains_key(header::ORIGIN) && !same_origin(&headers, is_https) {
        return lan_error(StatusCode::FORBIDDEN, "origin_forbidden");
    }
    let parsed = match read_json_limited(req.into_body(), "invalid_request").await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let label = match parsed.get("deviceLabel") {
        None => "",
        Some(Value::String(s)) => s.as_str(),
        Some(_) => return lan_error(StatusCode::BAD_REQUEST, "invalid_request"),
    };
    if label.chars().count() > 128 || label.chars().any(char::is_control) {
        return lan_error(StatusCode::BAD_REQUEST, "invalid_request");
    }
    let claim_secret = match headers.get(CLAIM_HEADER).and_then(|v| v.to_str().ok()) {
        Some(s) => {
            if !(32..=256).contains(&s.len())
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return lan_error(StatusCode::BAD_REQUEST, "invalid_pairing_claim");
            }
            s.to_string()
        }
        None => generate_device_token(),
    };
    let parse_opt_identity_str = |k: &str| -> Result<Option<String>, Response> {
        match parsed.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(lan_error(StatusCode::BAD_REQUEST, "invalid_device_auth")),
        }
    };
    let cid = match parse_opt_identity_str("clientDeviceId") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let alg = match parse_opt_identity_str("clientKeyAlgorithm") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let pk = match parse_opt_identity_str("clientPublicKey") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let proof = match parse_opt_identity_str("clientProof") {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let issued_at = match parse_opt_identity_str("clientProofIssuedAt") {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    let server_device_id = state.hooks.server_device_id();
    let verified_fp = match state.hooks.validate_lan_pairing_proof(
        &server_device_id,
        cid.as_deref(),
        alg.as_deref(),
        pk.as_deref(),
        proof.as_deref(),
        issued_at.as_deref(),
    ) {
        Ok(fp) => fp,
        Err(err) => {
            let st = StatusCode::from_u16(err.http_status()).unwrap_or(StatusCode::BAD_REQUEST);
            return lan_error(st, err.code());
        }
    };
    let has_id = verified_fp.is_some();
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let final_label = {
        let t = label.trim();
        if t.is_empty() {
            "Web Browser"
        } else {
            t
        }
    };
    match state.broker.create_ticket(
        state.hooks.as_ref(),
        &client_ip,
        ua,
        final_label,
        &claim_secret,
        has_id.then_some(cid).flatten(),
        has_id.then_some(alg).flatten(),
        has_id.then_some(pk).flatten(),
        has_id.then_some(proof).flatten(),
        has_id.then_some(issued_at).flatten(),
        verified_fp,
        Utc::now(),
    ) {
        Ok(payload) => {
            let mut resp = lan_json(payload, StatusCode::CREATED);
            if let Ok(cookie) = HeaderValue::from_str(&format!(
                "{CLAIM_COOKIE}={claim_secret}; Max-Age={PAIRING_TTL_SECONDS}; Path={PAIR_PATH}; HttpOnly; SameSite=Lax"
            )) {
                resp.headers_mut().append(header::SET_COOKIE, cookie);
            }
            resp
        }
        Err((st, code)) => lan_error(st, code),
    }
}

async fn handle_lan_pairing_status(
    State(state): State<LanGateState>,
    Path(request_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    if !is_valid_lan_request_id(&request_id) {
        return lan_error(StatusCode::NOT_FOUND, "not_found");
    }
    let secret = headers
        .get(CLAIM_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned)
        .or_else(|| parse_cookie(&headers, CLAIM_COOKIE))
        .unwrap_or_default();
    match state
        .broker
        .lookup_or_claim(&request_id, &secret, false, Utc::now())
    {
        Ok((payload, _)) => lan_json(payload, StatusCode::OK),
        Err((st, code)) => lan_error(st, code),
    }
}

async fn handle_lan_pairing_claim(
    State(state): State<LanGateState>,
    Path(request_id): Path<String>,
    req: Request<Body>,
) -> Response {
    if !is_valid_lan_request_id(&request_id) {
        return lan_error(StatusCode::NOT_FOUND, "not_found");
    }
    let is_https = is_https_uri(req.uri());
    let headers = req.headers().clone();
    if headers.contains_key(header::ORIGIN) && !same_origin(&headers, is_https) {
        return lan_error(StatusCode::FORBIDDEN, "origin_forbidden");
    }
    let header_secret = headers
        .get(CLAIM_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);
    if header_secret.is_none() && !same_origin(&headers, is_https) {
        return lan_error(StatusCode::FORBIDDEN, "origin_forbidden");
    }
    let secret = header_secret
        .clone()
        .or_else(|| parse_cookie(&headers, CLAIM_COOKIE))
        .unwrap_or_default();
    match state
        .broker
        .lookup_or_claim(&request_id, &secret, true, Utc::now())
    {
        Ok((mut payload, Some(token))) => {
            let wants_token = header_secret.is_some()
                && headers.get(FORMAT_HEADER).and_then(|v| v.to_str().ok()) == Some("token");
            if wants_token {
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("grantToken".to_string(), json!(token));
                }
                return lan_json(payload, StatusCode::OK);
            }
            let mut resp = lan_json(payload, StatusCode::OK);
            if let Ok(cookie) = HeaderValue::from_str(&format!(
                "{GRANT_COOKIE}={token}; Max-Age={GRANT_COOKIE_MAX_AGE}; Path=/; HttpOnly; SameSite=Lax"
            )) {
                resp.headers_mut().append(header::SET_COOKIE, cookie);
            }
            if let Ok(clear) = HeaderValue::from_str(&format!(
                "{CLAIM_COOKIE}=; Max-Age=0; Path={PAIR_PATH}; HttpOnly; SameSite=Lax"
            )) {
                resp.headers_mut().append(header::SET_COOKIE, clear);
            }
            resp
        }
        Ok((payload, None)) => lan_json(payload, StatusCode::OK),
        Err((st, code)) => lan_error(st, code),
    }
}

async fn handle_lan_auth_challenge(
    State(state): State<LanGateState>,
    req: Request<Body>,
) -> Response {
    let ip = extract_client_ip(&req);
    let is_https = is_https_uri(req.uri());
    let headers = req.headers().clone();
    if headers.contains_key(header::ORIGIN) && !same_origin(&headers, is_https) {
        return lan_error(StatusCode::FORBIDDEN, "origin_forbidden");
    }
    if !state.auth_challenge_limiter.allow(&ip, Utc::now()) {
        return lan_error(StatusCode::TOO_MANY_REQUESTS, "pairing_rate_limited");
    }
    let parsed = match read_json_limited(req.into_body(), "invalid_device_auth").await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(cid) = parsed.get("clientDeviceId").and_then(Value::as_str) else {
        return lan_error(StatusCode::BAD_REQUEST, "invalid_device_auth");
    };
    match state.hooks.issue_lan_challenge(cid.to_string()).await {
        Ok(chl) => lan_json(
            json!({
                "challengeId": chl.challenge_id,
                "nonce": chl.nonce,
                "serverDeviceId": chl.server_device_id,
                "expiresAt": format_rfc3339_utc(chl.expires_at),
            }),
            StatusCode::OK,
        ),
        Err(err) => {
            let st = StatusCode::from_u16(err.http_status()).unwrap_or(StatusCode::BAD_REQUEST);
            lan_error(st, err.code())
        }
    }
}

async fn handle_lan_auth_exchange(
    State(state): State<LanGateState>,
    req: Request<Body>,
) -> Response {
    let ip = extract_client_ip(&req);
    let is_https = is_https_uri(req.uri());
    let headers = req.headers().clone();
    if headers.contains_key(header::ORIGIN) && !same_origin(&headers, is_https) {
        return lan_error(StatusCode::FORBIDDEN, "origin_forbidden");
    }
    if !state.auth_exchange_limiter.allow(&ip, Utc::now()) {
        return lan_error(StatusCode::TOO_MANY_REQUESTS, "pairing_rate_limited");
    }
    let parsed = match read_json_limited(req.into_body(), "invalid_device_auth").await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let (Some(chl_id), Some(cid), Some(sig)) = (
        parsed.get("challengeId").and_then(Value::as_str),
        parsed.get("clientDeviceId").and_then(Value::as_str),
        parsed.get("signature").and_then(Value::as_str),
    ) else {
        return lan_error(StatusCode::BAD_REQUEST, "invalid_device_auth");
    };
    match state
        .hooks
        .exchange_lan_challenge(chl_id.to_string(), cid.to_string(), sig.to_string())
        .await
    {
        Ok((grant, token)) => {
            let mut payload = json!({
                "status": "authorized",
                "serverDeviceId": grant.server_device_id,
                "grantId": grant.grant_id,
            });
            if headers.get(FORMAT_HEADER).and_then(|v| v.to_str().ok()) == Some("token") {
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("grantToken".to_string(), json!(token));
                }
                return lan_json(payload, StatusCode::OK);
            }
            let mut resp = lan_json(payload, StatusCode::OK);
            if let Ok(cookie) = HeaderValue::from_str(&format!(
                "{GRANT_COOKIE}={token}; Max-Age={GRANT_COOKIE_MAX_AGE}; Path=/; HttpOnly; SameSite=Lax"
            )) {
                resp.headers_mut().append(header::SET_COOKIE, cookie);
            }
            resp
        }
        Err(err) => {
            let st = StatusCode::from_u16(err.http_status()).unwrap_or(StatusCode::BAD_REQUEST);
            lan_error(st, err.code())
        }
    }
}

async fn run_lan_websocket_bridge(
    mut client_ws: WebSocket,
    registry: LanConnectionRegistry,
    grant_id: String,
    local_ws_url: Option<String>,
) {
    let (conn_id, mut revoke_rx) = registry.register(&grant_id);
    if let Some(ws_url) = local_ws_url {
        match tokio_tungstenite::connect_async(&ws_url).await {
            Ok((upstream_ws, _)) => {
                let (mut up_sink, mut up_stream) = upstream_ws.split();
                loop {
                    tokio::select! {
                        _ = &mut revoke_rx => {
                            let _ = client_ws
                                .send(AxumWsMessage::Close(Some(CloseFrame {
                                    code: 4401,
                                    reason: "grant_revoked".into(),
                                })))
                                .await;
                            let _ = up_sink
                                .send(TungsteniteMessage::Close(Some(WsCloseFrame {
                                    code: CloseCode::from(1000u16),
                                    reason: "".into(),
                                })))
                                .await;
                            break;
                        }
                        from_client = client_ws.recv() => {
                            match from_client {
                                Some(Ok(AxumWsMessage::Text(text))) => {
                                    if up_sink.send(TungsteniteMessage::Text(text.to_string().into())).await.is_err() {
                                        break;
                                    }
                                }
                                Some(Ok(AxumWsMessage::Binary(bytes))) => {
                                    if up_sink.send(TungsteniteMessage::Binary(bytes)).await.is_err() {
                                        break;
                                    }
                                }
                                Some(Ok(AxumWsMessage::Ping(bytes))) => {
                                    if client_ws.send(AxumWsMessage::Pong(bytes)).await.is_err() {
                                        break;
                                    }
                                }
                                Some(Ok(AxumWsMessage::Pong(_))) => {}
                                Some(Ok(AxumWsMessage::Close(frame))) => {
                                    let (code, reason) = match frame {
                                        Some(f) => (f.code, f.reason.to_string()),
                                        None => (1000, String::new()),
                                    };
                                    let _ = up_sink
                                        .send(TungsteniteMessage::Close(Some(WsCloseFrame {
                                            code: CloseCode::from(code),
                                            reason: reason.into(),
                                        })))
                                        .await;
                                    break;
                                }
                                Some(Err(_)) | None => {
                                    let _ = up_sink.close().await;
                                    break;
                                }
                            }
                        }
                        from_upstream = up_stream.next() => {
                            match from_upstream {
                                Some(Ok(TungsteniteMessage::Text(text))) => {
                                    if client_ws.send(AxumWsMessage::Text(text.to_string().into())).await.is_err() {
                                        break;
                                    }
                                }
                                Some(Ok(TungsteniteMessage::Binary(bytes))) => {
                                    if client_ws.send(AxumWsMessage::Binary(bytes)).await.is_err() {
                                        break;
                                    }
                                }
                                Some(Ok(TungsteniteMessage::Ping(bytes))) => {
                                    if up_sink.send(TungsteniteMessage::Pong(bytes)).await.is_err() {
                                        break;
                                    }
                                }
                                Some(Ok(TungsteniteMessage::Pong(_))) => {}
                                Some(Ok(TungsteniteMessage::Close(frame))) => {
                                    let (code, reason) = match frame {
                                        Some(f) => (u16::from(f.code), f.reason.to_string()),
                                        None => (1000, String::new()),
                                    };
                                    let _ = client_ws
                                        .send(AxumWsMessage::Close(Some(CloseFrame {
                                            code,
                                            reason: reason.into(),
                                        })))
                                        .await;
                                    break;
                                }
                                Some(Ok(TungsteniteMessage::Frame(_))) => {}
                                Some(Err(_)) | None => {
                                    let _ = client_ws
                                        .send(AxumWsMessage::Close(Some(CloseFrame {
                                            code: 1011,
                                            reason: "upstream_closed".into(),
                                        })))
                                        .await;
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            Err(_) => {
                let _ = client_ws
                    .send(AxumWsMessage::Close(Some(CloseFrame {
                        code: 1011,
                        reason: "upstream_unavailable".into(),
                    })))
                    .await;
            }
        }
    } else {
        loop {
            tokio::select! {
                _ = &mut revoke_rx => {
                    let _ = client_ws
                        .send(AxumWsMessage::Close(Some(CloseFrame {
                            code: 4401,
                            reason: "grant_revoked".into(),
                        })))
                        .await;
                    break;
                }
                msg = client_ws.recv() => {
                    match msg {
                        Some(Ok(AxumWsMessage::Ping(bytes))) => {
                            if client_ws.send(AxumWsMessage::Pong(bytes)).await.is_err() {
                                break;
                            }
                        }
                        Some(Ok(AxumWsMessage::Close(_))) | Some(Err(_)) | None => break,
                        Some(Ok(_)) => {}
                    }
                }
            }
        }
    }
    registry.remove(&grant_id, conn_id);
}

async fn handle_lan_fallback(State(state): State<LanGateState>, req: Request<Body>) -> Response {
    let is_https = is_https_uri(req.uri());
    let path = req.uri().path().to_string();
    let method = req.method().clone();
    let is_ws_upgrade = method == Method::GET
        && req
            .headers()
            .get(header::UPGRADE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));

    if is_ws_upgrade {
        let (mut parts, _body) = req.into_parts();
        if let Ok(ws_upgrade) = WebSocketUpgrade::from_request_parts(&mut parts, &state).await {
            if !path.starts_with("/api/") {
                return ws_upgrade
                    .on_upgrade(|mut socket| async move {
                        let _ = socket
                            .send(AxumWsMessage::Close(Some(CloseFrame {
                                code: 4403,
                                reason: "".into(),
                            })))
                            .await;
                    })
                    .into_response();
            }
            if !same_origin(&parts.headers, is_https) {
                return ws_upgrade
                    .on_upgrade(|mut socket| async move {
                        let _ = socket
                            .send(AxumWsMessage::Close(Some(CloseFrame {
                                code: 4403,
                                reason: "origin_forbidden".into(),
                            })))
                            .await;
                    })
                    .into_response();
            }
            let (token, _) = extract_credential(&parts.headers);
            let server_device_id = state.hooks.server_device_id();
            let grant = match token {
                None => None,
                Some(ref tok) => {
                    state
                        .hooks
                        .verify_lan_grant(server_device_id, tok.clone())
                        .await
                }
            };
            let Some(grant) = grant else {
                let reason = if token.is_none() {
                    "grant_missing"
                } else {
                    "grant_revoked"
                };
                return ws_upgrade
                    .on_upgrade(move |mut socket| async move {
                        let _ = socket
                            .send(AxumWsMessage::Close(Some(CloseFrame {
                                code: 4401,
                                reason: reason.into(),
                            })))
                            .await;
                    })
                    .into_response();
            };
            let local_ws_url = state.local_ws_base_url.as_ref().map(|base| {
                let ws_origin = if let Some(rest) = base.strip_prefix("https://") {
                    format!("wss://{rest}")
                } else if let Some(rest) = base.strip_prefix("http://") {
                    format!("ws://{rest}")
                } else {
                    base.clone()
                };
                match parts.uri.query() {
                    Some(q) if !q.is_empty() => {
                        format!("{}{}?{}", ws_origin.trim_end_matches('/'), path, q)
                    }
                    _ => format!("{}{}", ws_origin.trim_end_matches('/'), path),
                }
            });
            let registry = state.registry.clone();
            let grant_id = grant.grant_id;
            return ws_upgrade
                .on_upgrade(move |socket| {
                    run_lan_websocket_bridge(socket, registry, grant_id, local_ws_url)
                })
                .into_response();
        }
        return lan_error(StatusCode::BAD_REQUEST, "invalid_request");
    }

    let mut req = req;
    if path == "/local" || path.starts_with("/local/") {
        return lan_error(StatusCode::FORBIDDEN, "local_only");
    }
    if path == "/static" || path.starts_with("/static/") {
        if method != Method::GET && method != Method::HEAD {
            return lan_error(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed");
        }
        strip_internal_headers(&mut req);
        req.extensions_mut().insert(RemoteRequestContext {
            access_mode: AccessMode::Lan,
        });
        return state.app.handle(req).await;
    }
    if path.starts_with("/api/") {
        let (token, is_cookie) = extract_credential(req.headers());
        let Some(token) = token else {
            return lan_error(StatusCode::UNAUTHORIZED, "grant_missing");
        };
        let is_safe = matches!(method, Method::GET | Method::HEAD | Method::OPTIONS);
        if is_cookie && !is_safe && !same_origin(req.headers(), is_https) {
            return lan_error(StatusCode::FORBIDDEN, "origin_forbidden");
        }
        let server_device_id = state.hooks.server_device_id();
        if state
            .hooks
            .verify_lan_grant(server_device_id, token)
            .await
            .is_none()
        {
            return lan_error(StatusCode::UNAUTHORIZED, "grant_revoked");
        }
        strip_internal_headers(&mut req);
        req.extensions_mut().insert(RemoteRequestContext {
            access_mode: AccessMode::Lan,
        });
        return state.app.handle(req).await;
    }
    lan_error(StatusCode::NOT_FOUND, "not_found")
}

struct RunningHost {
    port: u16,
    shutdown_tx: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

/// Manages real LAN HTTP listener sockets bound to selected private IPv4 interfaces.
#[derive(Clone)]
pub struct LanListener {
    router: Router,
    state: Arc<Mutex<ListenerInner>>,
}

struct ListenerInner {
    hosts: BTreeMap<String, RunningHost>,
    status: LanListenerStatus,
}

impl LanListener {
    pub fn new(router: Router) -> Self {
        Self {
            router,
            state: Arc::new(Mutex::new(ListenerInner {
                hosts: BTreeMap::new(),
                status: LanListenerStatus::default(),
            })),
        }
    }

    pub fn status(&self) -> LanListenerStatus {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .status
            .clone()
    }

    pub fn resolve_target_hosts(
        config: &RemoteInstanceConfig,
        interfaces: &[LanInterface],
    ) -> Vec<String> {
        if !config.lan_enabled {
            return Vec::new();
        }
        if let Some(ref selected) = config.lan_interfaces {
            let wanted: std::collections::HashSet<String> =
                selected.iter().map(|s| s.to_lowercase()).collect();
            let mut seen = std::collections::HashSet::new();
            return interfaces
                .iter()
                .filter(|i| !i.host.is_empty() && wanted.contains(&i.label.to_lowercase()))
                .filter(|i| seen.insert(i.host.clone()))
                .map(|i| i.host.clone())
                .collect();
        }
        if !config.lan_host.is_empty() && interfaces.iter().any(|i| i.host == config.lan_host) {
            return vec![config.lan_host.clone()];
        }
        if let Some(first) = interfaces.first() {
            return vec![first.host.clone()];
        }
        Vec::new()
    }

    pub async fn apply_config(
        &self,
        config: &RemoteInstanceConfig,
        interfaces: Option<&[LanInterface]>,
    ) -> LanListenerStatus {
        let discovered;
        let ifaces = match interfaces {
            Some(list) => list,
            None => {
                discovered = active_lan_interfaces();
                &discovered
            }
        };
        let target_hosts = Self::resolve_target_hosts(config, ifaces);
        if !config.lan_enabled || target_hosts.is_empty() {
            self.stop_all().await;
            let status = LanListenerStatus::default();
            self.state.lock().unwrap_or_else(|e| e.into_inner()).status = status.clone();
            return status;
        }

        let desired_port = config.lan_port;
        let to_stop: Vec<RunningHost> = {
            let mut inner = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let stale: Vec<String> = inner
                .hosts
                .iter()
                .filter(|(host, rh)| !target_hosts.contains(host) || rh.port != desired_port)
                .map(|(host, _)| host.clone())
                .collect();
            stale
                .into_iter()
                .filter_map(|h| inner.hosts.remove(&h))
                .collect()
        };
        for rh in to_stop {
            let _ = rh.shutdown_tx.send(());
            rh.task.abort();
        }

        let mut host_errors = BTreeMap::new();
        for host in &target_hosts {
            let already_running = self
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .hosts
                .contains_key(host);
            if already_running {
                continue;
            }
            let addr_str = format!("{host}:{desired_port}");
            let Ok(addr) = addr_str.parse::<SocketAddr>() else {
                host_errors.insert(host.clone(), format!("Invalid address: {addr_str}"));
                continue;
            };
            match TcpListener::bind(addr).await {
                Ok(listener) => {
                    let (tx, rx) = oneshot::channel::<()>();
                    let router = self.router.clone();
                    let task = tokio::spawn(async move {
                        let _ = axum::serve(
                            listener,
                            router.into_make_service_with_connect_info::<SocketAddr>(),
                        )
                        .with_graceful_shutdown(async move {
                            let _ = rx.await;
                        })
                        .await;
                    });
                    self.state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .hosts
                        .insert(
                            host.clone(),
                            RunningHost {
                                port: desired_port,
                                shutdown_tx: tx,
                                task,
                            },
                        );
                }
                Err(err) => {
                    host_errors.insert(host.clone(), err.to_string());
                }
            }
        }

        let mut inner = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let listening_hosts: Vec<String> = inner.hosts.keys().cloned().collect();
        let last_error = host_errors.values().next().cloned().or_else(|| {
            listening_hosts
                .is_empty()
                .then(|| "Unable to bind any LAN interface".to_string())
        });
        let status = LanListenerStatus {
            status: if !listening_hosts.is_empty() {
                "listening".to_string()
            } else {
                "error".to_string()
            },
            last_error,
            listening_hosts,
            host_errors,
        };
        inner.status = status.clone();
        status
    }

    pub async fn stop_all(&self) {
        let hosts: Vec<RunningHost> = {
            let mut inner = self.state.lock().unwrap_or_else(|e| e.into_inner());
            inner.status = LanListenerStatus::default();
            std::mem::take(&mut inner.hosts).into_values().collect()
        };
        for rh in hosts {
            let _ = rh.shutdown_tx.send(());
            rh.task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::get;
    use futures_util::StreamExt;
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::Message as TungMessage;
    use tower::ServiceExt;

    struct DummyLanHooks {
        grant_valid: Arc<std::sync::atomic::AtomicBool>,
    }

    impl LanServiceHooks for DummyLanHooks {
        fn server_device_id(&self) -> String {
            "srv_test_01".to_string()
        }

        fn register_pair_request(&self, _pending: PendingPairing, _replace_pending: bool) -> bool {
            true
        }

        fn validate_lan_pairing_proof(
            &self,
            _server_device_id: &str,
            _client_device_id: Option<&str>,
            _client_key_algorithm: Option<&str>,
            _client_public_key: Option<&str>,
            _client_proof: Option<&str>,
            _client_proof_issued_at: Option<&str>,
        ) -> Result<Option<String>, RemoteAccessError> {
            Ok(None)
        }

        fn verify_lan_grant(
            &self,
            _server_device_id: String,
            token: String,
        ) -> BoxFuture<'_, Option<DeviceGrant>> {
            let valid = self.grant_valid.load(std::sync::atomic::Ordering::SeqCst);
            Box::pin(async move {
                if valid && token == "valid-token" {
                    Some(DeviceGrant {
                        grant_id: "g_test_1".to_string(),
                        access_mode: AccessMode::Lan,
                        server_device_id: "srv_test_01".to_string(),
                        client_device_id: None,
                        device_label: "Test".to_string(),
                        fingerprint: "fp".to_string(),
                        created_at: Utc::now(),
                        first_used_at: None,
                        last_seen_at: None,
                        revoked_at: None,
                    })
                } else {
                    None
                }
            })
        }

        fn issue_lan_challenge(
            &self,
            _client_device_id: String,
        ) -> BoxFuture<'_, Result<DeviceAuthChallenge, RemoteAccessError>> {
            Box::pin(async { Err(RemoteAccessError::peer(403, "device_not_trusted")) })
        }

        fn exchange_lan_challenge(
            &self,
            _challenge_id: String,
            _client_device_id: String,
            _signature: String,
        ) -> BoxFuture<'_, Result<(DeviceGrant, String), RemoteAccessError>> {
            Box::pin(async { Err(RemoteAccessError::peer(403, "device_not_trusted")) })
        }
    }

    #[test]
    fn same_origin_enforces_scheme_and_default_port_normalization() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_static("192.168.1.5"));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://192.168.1.5:80"),
        );
        assert!(same_origin(&h, false));
        assert!(!same_origin(&h, true));

        // Reject scheme mismatch
        let mut h2 = HeaderMap::new();
        h2.insert(header::HOST, HeaderValue::from_static("192.168.1.5:9082"));
        h2.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://192.168.1.5:9082"),
        );
        assert!(!same_origin(&h2, false));

        // Reject multiple Origin headers
        let mut h3 = HeaderMap::new();
        h3.insert(header::HOST, HeaderValue::from_static("192.168.1.5:9082"));
        h3.append(
            header::ORIGIN,
            HeaderValue::from_static("http://192.168.1.5:9082"),
        );
        h3.append(
            header::ORIGIN,
            HeaderValue::from_static("http://192.168.1.5:9082"),
        );
        assert!(!same_origin(&h3, false));
    }

    #[tokio::test]
    async fn lan_router_405_json_bad_types_bad_request_id_and_connect_info_rate_limit() {
        let inner_app = Router::new().route("/api/app", get(|| async { "ok" }));
        let registry = LanConnectionRegistry::default();
        let hooks = Arc::new(DummyLanHooks {
            grant_valid: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        });
        let state = LanGateState {
            app: Arc::new(crate::stream_mux::TowerHttpHandler(inner_app)),
            hooks,
            broker: LanPairingBroker::default(),
            registry,
            local_ws_base_url: None,
            auth_challenge_limiter: SlidingWindowRateLimiter::new(2, 60),
            auth_exchange_limiter: SlidingWindowRateLimiter::new(2, 60),
        };
        let router = build_lan_router(state);

        // 405 Method Not Allowed -> JSON envelope with X-Request-Id & Cache-Control: no-store
        let resp405 = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/lan/access")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp405.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert!(resp405.headers().contains_key("x-request-id"));
        assert_eq!(
            resp405.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
        let body405 = axum::body::to_bytes(resp405.into_body(), 4096)
            .await
            .unwrap();
        let json405: Value = serde_json::from_slice(&body405).unwrap();
        assert_eq!(json405["code"], "method_not_allowed");

        // Non-string deviceLabel -> 400
        let resp_bad = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/lan/pairing")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"deviceLabel": 42}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_bad.status(), StatusCode::BAD_REQUEST);

        // Invalid request_id chars -> 404
        let resp_404 = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/lan/pairing/bad.id!")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_404.status(), StatusCode::NOT_FOUND);

        // Rate limit ignores spoofed X-Forwarded-For and binds to real ConnectInfo IP
        let peer_addr: SocketAddr = "192.168.10.25:55555".parse().unwrap();
        for i in 0..3 {
            let mut req = Request::builder()
                .method("POST")
                .uri("/lan/auth/challenge")
                .header("x-forwarded-for", format!("10.0.0.{}", i + 1))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"clientDeviceId":"dev1"}"#))
                .unwrap();
            req.extensions_mut().insert(ConnectInfo(peer_addr));
            let resp = router.clone().oneshot(req).await.unwrap();
            if i < 2 {
                assert_eq!(resp.status(), StatusCode::FORBIDDEN);
            } else {
                // 3rd request from same ConnectInfo IP MUST be rate-limited despite different XFF!
                assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
            }
        }
    }

    #[tokio::test]
    async fn lan_ws_guard_enforces_4403_4401_and_kicks_on_grant_revoke() {
        let inner_app = Router::new().route("/api/app", get(|| async { "ok" }));
        let registry = LanConnectionRegistry::default();
        let hooks = Arc::new(DummyLanHooks {
            grant_valid: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        });
        let state = LanGateState {
            app: Arc::new(crate::stream_mux::TowerHttpHandler(inner_app)),
            hooks,
            broker: LanPairingBroker::default(),
            registry: registry.clone(),
            local_ws_base_url: None,
            auth_challenge_limiter: SlidingWindowRateLimiter::new(10, 60),
            auth_exchange_limiter: SlidingWindowRateLimiter::new(10, 60),
        };
        let router = build_lan_router(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });

        // 1. Non-/api/* WS -> Close 4403
        let mut req1 = format!("ws://{addr}/other/ws")
            .into_client_request()
            .unwrap();
        req1.headers_mut()
            .insert("origin", format!("http://{addr}").parse().unwrap());
        let (mut ws1, _) = tokio_tungstenite::connect_async(req1).await.unwrap();
        let msg1 = ws1.next().await.unwrap().unwrap();
        match msg1 {
            TungMessage::Close(Some(cf)) => assert_eq!(u16::from(cf.code), 4403),
            other => panic!("expected 4403 close frame, got {other:?}"),
        }

        // 2. Cross-origin WS -> Close 4403
        let mut req2 = format!("ws://{addr}/api/ws").into_client_request().unwrap();
        req2.headers_mut()
            .insert("origin", "http://evil.example".parse().unwrap());
        let (mut ws2, _) = tokio_tungstenite::connect_async(req2).await.unwrap();
        let msg2 = ws2.next().await.unwrap().unwrap();
        match msg2 {
            TungMessage::Close(Some(cf)) => assert_eq!(u16::from(cf.code), 4403),
            other => panic!("expected 4403 close frame, got {other:?}"),
        }

        // 3. Missing grant WS -> Close 4401
        let mut req3 = format!("ws://{addr}/api/ws").into_client_request().unwrap();
        req3.headers_mut()
            .insert("origin", format!("http://{addr}").parse().unwrap());
        let (mut ws3, _) = tokio_tungstenite::connect_async(req3).await.unwrap();
        let msg3 = ws3.next().await.unwrap().unwrap();
        match msg3 {
            TungMessage::Close(Some(cf)) => assert_eq!(u16::from(cf.code), 4401),
            other => panic!("expected 4401 close frame, got {other:?}"),
        }

        // 4. Valid grant WS stays open until LanConnectionRegistry::revoke kicks it with 4401!
        let mut req4 = format!("ws://{addr}/api/ws").into_client_request().unwrap();
        req4.headers_mut()
            .insert("origin", format!("http://{addr}").parse().unwrap());
        req4.headers_mut()
            .insert("authorization", "Bearer valid-token".parse().unwrap());
        let (mut ws4, _) = tokio_tungstenite::connect_async(req4).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        registry.revoke(&DeviceGrant {
            grant_id: "g_test_1".to_string(),
            access_mode: AccessMode::Lan,
            server_device_id: "srv_test_01".to_string(),
            client_device_id: None,
            device_label: "Test".to_string(),
            fingerprint: "fp".to_string(),
            created_at: Utc::now(),
            first_used_at: None,
            last_seen_at: None,
            revoked_at: Some(Utc::now()),
        });
        let msg4 = tokio::time::timeout(std::time::Duration::from_secs(2), ws4.next())
            .await
            .expect("must receive kick close frame")
            .unwrap()
            .unwrap();
        match msg4 {
            TungMessage::Close(Some(cf)) => {
                assert_eq!(u16::from(cf.code), 4401);
                assert_eq!(cf.reason.as_str(), "grant_revoked");
            }
            other => panic!("expected 4401 grant_revoked close frame, got {other:?}"),
        }

        server.abort();
    }
}
