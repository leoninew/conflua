use crate::crypto::{constant_time_eq, format_rfc3339_utc, generate_device_token, random_hex_32};
use crate::stream_mux::{InProcessHttpHandler, RemoteRequestContext};
use crate::types::{
    is_lan_ipv4, AccessMode, DeviceAuthChallenge, DeviceGrant, LanInterface, LanListenerStatus,
    PairingApprovalResult, PendingPairing, RemoteAccessError, RemoteInstanceConfig,
};
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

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

/// Enumerate private IPv4 LAN interfaces via `if-addrs`, filtering loopback/link-local/IPv6.
pub fn active_lan_interfaces() -> Vec<LanInterface> {
    let Ok(ifaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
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

fn same_origin(headers: &HeaderMap) -> bool {
    let origins: Vec<&HeaderValue> = headers.get_all(header::ORIGIN).iter().collect();
    let hosts: Vec<&HeaderValue> = headers.get_all(header::HOST).iter().collect();
    if origins.len() != 1 || hosts.len() != 1 {
        return false;
    }
    let (Ok(origin), Ok(host)) = (origins[0].to_str(), hosts[0].to_str()) else {
        return false;
    };
    let origin_authority = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"));
    origin_authority.is_some_and(|a| a.eq_ignore_ascii_case(host))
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
    let label = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| server_device_id.clone());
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
    let headers = req.headers().clone();
    if headers.contains_key(header::ORIGIN) && !same_origin(&headers) {
        return lan_error(StatusCode::FORBIDDEN, "origin_forbidden");
    }
    let parsed = match read_json_limited(req.into_body(), "invalid_request").await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let label = parsed
        .get("deviceLabel")
        .and_then(Value::as_str)
        .unwrap_or("");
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
    let opt_str = |k: &str| parsed.get(k).and_then(Value::as_str).map(ToOwned::to_owned);
    let cid = opt_str("clientDeviceId");
    let alg = opt_str("clientKeyAlgorithm");
    let pk = opt_str("clientPublicKey");
    let proof = opt_str("clientProof");
    let issued_at = opt_str("clientProofIssuedAt");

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
    let client_ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("lan-client");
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
        client_ip,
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
    headers: HeaderMap,
) -> Response {
    if headers.contains_key(header::ORIGIN) && !same_origin(&headers) {
        return lan_error(StatusCode::FORBIDDEN, "origin_forbidden");
    }
    let header_secret = headers
        .get(CLAIM_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);
    if header_secret.is_none() && !same_origin(&headers) {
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
    let headers = req.headers().clone();
    if headers.contains_key(header::ORIGIN) && !same_origin(&headers) {
        return lan_error(StatusCode::FORBIDDEN, "origin_forbidden");
    }
    let ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("lan-client");
    if !state.auth_challenge_limiter.allow(ip, Utc::now()) {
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
    let headers = req.headers().clone();
    if headers.contains_key(header::ORIGIN) && !same_origin(&headers) {
        return lan_error(StatusCode::FORBIDDEN, "origin_forbidden");
    }
    let ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("lan-client");
    if !state.auth_exchange_limiter.allow(ip, Utc::now()) {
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

async fn handle_lan_fallback(
    State(state): State<LanGateState>,
    mut req: Request<Body>,
) -> Response {
    let path = req.uri().path().to_string();
    let method = req.method().clone();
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
        if is_cookie && !is_safe && !same_origin(req.headers()) {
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
            return interfaces
                .iter()
                .filter(|i| wanted.contains(&i.label.to_lowercase()))
                .map(|i| i.host.clone())
                .collect();
        }
        if !config.lan_host.is_empty() {
            return vec![config.lan_host.clone()];
        }
        interfaces
            .iter()
            .filter(|i| !i.is_virtual)
            .map(|i| i.host.clone())
            .collect()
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
            let status = if config.lan_enabled {
                LanListenerStatus {
                    status: "error".to_string(),
                    last_error: Some("No active LAN interface found".to_string()),
                    listening_hosts: Vec::new(),
                    host_errors: BTreeMap::new(),
                }
            } else {
                LanListenerStatus::default()
            };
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
                        let _ = axum::serve(listener, router)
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
        let last_error = if listening_hosts.is_empty() {
            host_errors.values().next().cloned()
        } else {
            None
        };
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
