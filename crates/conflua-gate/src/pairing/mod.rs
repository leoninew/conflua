//! Pairing and silent device-authentication Broker aligned 100% with Go `gate/internal/pairing`.

pub mod device_auth;
pub mod handlers;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, COOKIE, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::Response;
use chrono::{DateTime, Duration as ChronoDuration, SecondsFormat, Utc};
use conflua_protocol::{
    extract_device_query_values, resolve_target_device, AccessResultPayload, ErrorCode,
    PairDecisionPayload, PairingStatus, PairingTicket, DEVICE_HEADER, PAIRING_TTL_SECONDS,
};
use http_body_util::BodyExt;
use serde_json::Map;
use subtle::ConstantTimeEq;
use tokio::sync::watch;

use crate::config::{GateConfig, MAX_PAIRING_TTL};
use crate::http_error::write_error;
use crate::registry::{Registry, StreamError, TunnelSession};

pub const MAX_GLOBAL_PAIRINGS: usize = 256;

pub type ClockFn = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;
pub type CheckAccessFuture =
    Pin<Box<dyn Future<Output = Result<AccessResultPayload, StreamError>> + Send>>;
pub type CheckAccessFn = Arc<dyn Fn(Arc<TunnelSession>, String) -> CheckAccessFuture + Send + Sync>;

#[derive(Debug, Clone)]
pub(crate) struct PairRecord {
    pub request_id: String,
    pub server_device_id: String,
    pub confirm_code: String,
    pub claim_secret: String,
    pub status: PairingStatus,
    pub expires_at: DateTime<Utc>,
    pub claim_expires_at: Option<DateTime<Utc>>,
    pub grant_id: String,
    pub token_bytes: Vec<u8>,
}

impl PairRecord {
    pub(crate) fn wipe(&mut self) {
        self.token_bytes.fill(0);
        self.token_bytes.clear();
        self.claim_secret.clear();
    }

    pub(crate) fn state(&self, now: DateTime<Utc>, online: bool) -> PairingStatus {
        let claim_expired = self.status == PairingStatus::Approved
            && self.claim_expires_at.is_some_and(|exp| now >= exp);
        if now >= self.expires_at || claim_expired {
            return PairingStatus::Expired;
        }
        if !online {
            return PairingStatus::Offline;
        }
        self.status
    }

    pub(crate) fn to_ticket(&self, now: DateTime<Utc>, online: bool) -> PairingTicket {
        PairingTicket {
            request_id: self.request_id.clone(),
            server_device_id: self.server_device_id.clone(),
            confirm_code: self.confirm_code.clone(),
            status: self.state(now, online),
            expires_at: self.expires_at.to_rfc3339_opts(SecondsFormat::Secs, true),
        }
    }
}

pub(crate) struct BrokerState {
    pub pairings: HashMap<String, PairRecord>,
    pub ip_attempts: HashMap<String, Vec<DateTime<Utc>>>,
    pub auth_challenge_attempts: HashMap<String, Vec<DateTime<Utc>>>,
    pub auth_exchange_attempts: HashMap<String, Vec<DateTime<Utc>>>,
}

pub struct Broker {
    pub(crate) cfg: GateConfig,
    pub(crate) registry: Arc<Registry>,
    clock: Mutex<ClockFn>,
    check_access_override: Mutex<Option<CheckAccessFn>>,
    pub(crate) state: Mutex<BrokerState>,
    stop_tx: watch::Sender<bool>,
}

impl Broker {
    pub fn new(cfg: GateConfig, registry: Arc<Registry>) -> Arc<Self> {
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let broker = Arc::new(Self {
            cfg,
            registry,
            clock: Mutex::new(Arc::new(Utc::now)),
            check_access_override: Mutex::new(None),
            state: Mutex::new(BrokerState {
                pairings: HashMap::new(),
                ip_attempts: HashMap::new(),
                auth_challenge_attempts: HashMap::new(),
                auth_exchange_attempts: HashMap::new(),
            }),
            stop_tx,
        });

        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let weak = Arc::downgrade(&broker);
            handle.spawn(async move {
                let mut ticker = tokio::time::interval(Duration::from_secs(5));
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    tokio::select! {
                        biased;
                        _ = stop_rx.wait_for(|stopped| *stopped) => return,
                        _ = ticker.tick() => {
                            let Some(b) = weak.upgrade() else { return; };
                            let now = b.now();
                            let mut guard = b.state.lock().unwrap_or_else(|p| p.into_inner());
                            b.prune_locked(&mut guard, now);
                        }
                    }
                }
            });
        }

        broker
    }

    pub fn close(&self) {
        let _ = self.stop_tx.send(true);
        let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
        for (_, mut rec) in guard.pairings.drain() {
            rec.wipe();
        }
        guard.ip_attempts.clear();
        guard.auth_challenge_attempts.clear();
        guard.auth_exchange_attempts.clear();
    }

    pub fn set_clock(&self, clock: ClockFn) {
        *self.clock.lock().unwrap_or_else(|p| p.into_inner()) = clock;
    }

    pub fn set_check_access_override(&self, hook: Option<CheckAccessFn>) {
        *self
            .check_access_override
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = hook;
    }

    pub(crate) fn check_access_override(&self) -> Option<CheckAccessFn> {
        self.check_access_override
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn now(&self) -> DateTime<Utc> {
        let cb = self.clock.lock().unwrap_or_else(|p| p.into_inner()).clone();
        cb()
    }

    pub(crate) fn prune_locked(&self, state: &mut BrokerState, now: DateTime<Utc>) {
        let expired_ids: Vec<String> = state
            .pairings
            .iter()
            .filter_map(|(id, rec)| {
                let claim_expired = rec.status == PairingStatus::Approved
                    && rec.claim_expires_at.is_some_and(|exp| now >= exp);
                (now >= rec.expires_at || claim_expired).then(|| id.clone())
            })
            .collect();
        for id in expired_ids {
            if let Some(mut rec) = state.pairings.remove(&id) {
                rec.wipe();
            }
        }
        let cutoff = now - ChronoDuration::seconds(60);
        prune_attempt_map(&mut state.ip_attempts, cutoff);
        prune_attempt_map(&mut state.auth_challenge_attempts, cutoff);
        prune_attempt_map(&mut state.auth_exchange_attempts, cutoff);
    }

    pub fn handle_pair_decision(&self, server_device_id: &str, decision: PairDecisionPayload) {
        let now = self.now();
        let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
        self.prune_locked(&mut guard, now);
        let Some(rec) = guard.pairings.get_mut(&decision.request_id) else {
            return;
        };
        if rec.server_device_id != server_device_id
            || rec.state(now, true) != PairingStatus::Pending
        {
            return;
        }
        let grant_id = decision.grant_id.as_deref().unwrap_or("");
        let device_token = decision.device_token.as_deref().unwrap_or("");
        if decision.approved && !grant_id.is_empty() && !device_token.is_empty() {
            rec.status = PairingStatus::Approved;
            rec.grant_id = grant_id.to_string();
            rec.token_bytes = device_token.as_bytes().to_vec();
            let claim_ttl = ChronoDuration::from_std(self.cfg.claim_memory_ttl)
                .unwrap_or_else(|_| ChronoDuration::seconds(60));
            let mut claim_exp = now + claim_ttl;
            if claim_exp > rec.expires_at {
                claim_exp = rec.expires_at;
            }
            rec.claim_expires_at = Some(claim_exp);
            tracing::info!(
                serverDeviceId = server_device_id,
                requestId = %decision.request_id,
                approved = true,
                grantId = grant_id,
                "pairing decision received"
            );
        } else if !decision.approved {
            rec.status = PairingStatus::Rejected;
            tracing::info!(
                serverDeviceId = server_device_id,
                requestId = %decision.request_id,
                approved = false,
                "pairing decision received"
            );
        }
    }

    pub(crate) fn effective_pairing_ttl(&self) -> Duration {
        let ttl = if self.cfg.pairing_ttl.is_zero() {
            Duration::from_secs(PAIRING_TTL_SECONDS)
        } else {
            self.cfg.pairing_ttl
        };
        ttl.min(MAX_PAIRING_TTL)
    }

    pub fn allow_auth_challenge_attempt(&self, client_ip: &str, now: DateTime<Utc>) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
        self.prune_locked(&mut guard, now);
        allow_attempt_locked(
            &mut guard.auth_challenge_attempts,
            client_ip,
            now,
            self.cfg.pair_rate_limit_per_minute,
        )
    }

    pub fn allow_auth_exchange_attempt(&self, client_ip: &str, now: DateTime<Utc>) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
        self.prune_locked(&mut guard, now);
        allow_attempt_locked(
            &mut guard.auth_exchange_attempts,
            client_ip,
            now,
            self.cfg.pair_rate_limit_per_minute,
        )
    }

    /// Seed synthetic pending pairings directly (for testing global cap enforcement & expiry).
    pub fn seed_pending_pairings_for_test(&self, count: usize, expires_at: DateTime<Utc>) {
        let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
        for i in 0..count {
            let id = format!("pair_seed_{i:03}");
            guard.pairings.insert(
                id.clone(),
                PairRecord {
                    request_id: id,
                    server_device_id: format!("pc-other-{i:03}"),
                    confirm_code: "123456".to_string(),
                    claim_secret: "secret".to_string(),
                    status: PairingStatus::Pending,
                    expires_at,
                    claim_expires_at: None,
                    grant_id: String::new(),
                    token_bytes: Vec::new(),
                },
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn resolve_target(
        &self,
        method: &Method,
        expected_method: &Method,
        headers: &HeaderMap,
        query: &str,
        req_host: &str,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
        check_origin: bool,
        require_online: bool,
        origin_reject_log: &str,
    ) -> Result<(String, Option<Arc<TunnelSession>>), Response> {
        if method != expected_method {
            let mut resp = Response::new(Body::empty());
            *resp.status_mut() = StatusCode::METHOD_NOT_ALLOWED;
            resp.headers_mut()
                .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
            return Err(resp);
        }
        if check_origin
            && !self
                .cfg
                .origin_allowed(peer_addr, is_tls, req_host, headers)
        {
            tracing::warn!(
                reason = ErrorCode::OriginForbidden.as_str(),
                origin = headers.get("origin").and_then(|v| v.to_str().ok()).unwrap_or(""),
                clientIP = %self.cfg.client_ip(peer_addr, headers),
                "{origin_reject_log}"
            );
            return Err(write_error(headers, ErrorCode::OriginForbidden, &[]));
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
            Err(code) => return Err(write_error(headers, code, &[])),
        };
        if !self.registry.has_instance(&server_device_id) {
            return Err(write_error(headers, ErrorCode::DeviceNotFound, &[]));
        }
        let tunnel = self.registry.get(&server_device_id);
        if require_online && tunnel.is_none() {
            return Err(write_error(headers, ErrorCode::DeviceOffline, &[]));
        }
        Ok((server_device_id, tunnel))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn append_cookie(
        &self,
        resp: &mut Response,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
        req_headers: &HeaderMap,
        name: &str,
        value: &str,
        max_age: i64,
    ) {
        let secure = self.cfg.is_secure_request(peer_addr, is_tls, req_headers);
        let cookie_val = build_set_cookie(name, value, max_age, secure);
        if let Ok(hv) = HeaderValue::from_str(&cookie_val) {
            resp.headers_mut().append(SET_COOKIE, hv);
        }
    }
}

impl Drop for Broker {
    fn drop(&mut self) {
        let _ = self.stop_tx.send(true);
    }
}

fn prune_attempt_map(attempts: &mut HashMap<String, Vec<DateTime<Utc>>>, cutoff: DateTime<Utc>) {
    attempts.retain(|_, times| {
        times.retain(|ts| *ts > cutoff);
        !times.is_empty()
    });
}

fn allow_attempt_locked(
    attempts_map: &mut HashMap<String, Vec<DateTime<Utc>>>,
    client_ip: &str,
    now: DateTime<Utc>,
    limit: usize,
) -> bool {
    let entries = attempts_map.entry(client_ip.to_string()).or_default();
    if entries.len() >= limit {
        return false;
    }
    entries.push(now);
    true
}

pub(crate) fn find_authorized_record<'a>(
    pairings: &'a HashMap<String, PairRecord>,
    request_id: &str,
    claim_cookie: Option<&str>,
) -> Option<&'a PairRecord> {
    let cookie = claim_cookie.filter(|s| !s.is_empty())?;
    if request_id.is_empty() {
        return None;
    }
    let rec = pairings.get(request_id)?;
    if bool::from(rec.claim_secret.as_bytes().ct_eq(cookie.as_bytes())) {
        Some(rec)
    } else {
        None
    }
}

pub(crate) fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    for hdr in headers.get_all(COOKIE) {
        let Ok(raw) = hdr.to_str() else { continue };
        for part in raw.split(';') {
            let trimmed = part.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim() == name {
                    let val = v.trim();
                    let unquoted = val
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .unwrap_or(val);
                    return Some(unquoted.to_string());
                }
            }
        }
    }
    None
}

pub(crate) fn build_set_cookie(name: &str, value: &str, max_age: i64, secure: bool) -> String {
    let secure_part = if secure { "; Secure" } else { "" };
    if max_age <= 0 {
        format!(
            "{name}={value}; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Max-Age=0; HttpOnly{secure_part}; SameSite=Lax"
        )
    } else {
        format!("{name}={value}; Path=/; Max-Age={max_age}; HttpOnly{secure_part}; SameSite=Lax")
    }
}

pub(crate) async fn read_json_object(
    body: Body,
    max_bytes: usize,
    allow_empty: bool,
) -> Result<Option<Map<String, serde_json::Value>>, ()> {
    let limited = http_body_util::Limited::new(body, max_bytes);
    let bytes = limited.collect().await.map_err(|_| ())?.to_bytes();
    let trimmed = std::str::from_utf8(&bytes).map_err(|_| ())?.trim();
    if trimmed.is_empty() {
        return if allow_empty { Ok(None) } else { Err(()) };
    }
    let val: serde_json::Value = serde_json::from_str(trimmed).map_err(|_| ())?;
    match val {
        serde_json::Value::Object(map) => Ok(Some(map)),
        _ => Err(()),
    }
}

pub(crate) fn parse_optional_string_field(
    raw_map: &Map<String, serde_json::Value>,
    key: &str,
    max_len: usize,
) -> Result<Option<String>, ()> {
    let Some(val) = raw_map.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let Some(s) = val.as_str() else {
        return Err(());
    };
    let trimmed = s.trim();
    if max_len > 0 && trimmed.len() > max_len {
        return Err(());
    }
    if trimmed.is_empty() {
        Ok(None)
    } else {
        Ok(Some(trimmed.to_string()))
    }
}

pub(crate) fn parse_required_string_field(
    raw_map: &Map<String, serde_json::Value>,
    key: &str,
    max_len: usize,
) -> Result<String, ()> {
    let Some(val) = raw_map.get(key) else {
        return Err(());
    };
    let Some(s) = val.as_str() else {
        return Err(());
    };
    let trimmed = s.trim();
    if trimmed.is_empty() || (max_len > 0 && trimmed.len() > max_len) {
        return Err(());
    }
    Ok(trimmed.to_string())
}
