use crate::crypto::generate_device_token;
use crate::device_identity::DeviceIdentity;
use crate::store::RemoteAccessStore;
use crate::types::{
    is_valid_server_device_id, normalize_peer_origin, sanitize_printable_label, AccessMode,
    AccessState, PeerGrant, PeerPairingTicket, PeerProjectRoomView, PeerStatus, RemoteAccessError,
    RemotePeerTarget,
};
use axum::body::Body as AxumBody;
use axum::http::Method;
use bytes::Bytes;
use chrono::{DateTime, Utc};
use flate2::read::{DeflateDecoder, GzDecoder, ZlibDecoder};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue as WsHeaderValue;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame as WsCloseFrame;
use tokio_tungstenite::tungstenite::Message as TungsteniteMessage;
use url::Url;

pub const ERROR_BODY_LIMIT: usize = 16 * 1024;
pub const ROOMS_RESPONSE_LIMIT: usize = 2 * 1024 * 1024;
pub const LAN_ACCESS_TIMEOUT_SECONDS: u64 = 3;
pub const GATE_ACCESS_TIMEOUT_SECONDS: u64 = 8;
pub const DEFAULT_REQUEST_TIMEOUT_SECONDS: u64 = 15;

const ALLOWED_REQUEST_HEADERS: &[&str] = &[
    "accept",
    "accept-language",
    "content-type",
    "content-length",
    "content-encoding",
    "range",
    "if-range",
    "if-match",
    "if-none-match",
    "if-modified-since",
    "if-unmodified-since",
    "x-request-id",
];

const ALLOWED_RESPONSE_HEADERS: &[&str] = &[
    "content-type",
    "content-length",
    "content-encoding",
    "content-language",
    "content-disposition",
    "content-range",
    "accept-ranges",
    "cache-control",
    "etag",
    "last-modified",
    "retry-after",
    "allow",
    "x-request-id",
    "x-content-type-options",
    "content-security-policy",
];

fn build_streaming_http_client() -> Result<reqwest::Client, RemoteAccessError> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .use_rustls_tls()
        .build()
        .map_err(|e| RemoteAccessError::peer(502, format!("http_client_error: {e}")))
}

fn build_reusable_http_client() -> Result<reqwest::Client, RemoteAccessError> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .use_rustls_tls()
        .build()
        .map_err(|e| RemoteAccessError::peer(502, format!("http_client_error: {e}")))
}

pub fn relay_headers(raw: &[(String, String)], response: bool) -> Vec<(String, String)> {
    let mut hop: HashSet<String> = HashSet::new();
    for (name, val) in raw {
        if name.eq_ignore_ascii_case("connection") {
            for token in val.split(',') {
                let t = token.trim().to_ascii_lowercase();
                if !t.is_empty() {
                    hop.insert(t);
                }
            }
        }
    }
    let allow = if response {
        ALLOWED_RESPONSE_HEADERS
    } else {
        ALLOWED_REQUEST_HEADERS
    };
    raw.iter()
        .filter_map(|(name, val)| {
            let lower = name.to_ascii_lowercase();
            (allow.contains(&lower.as_str()) && !hop.contains(&lower)).then(|| (lower, val.clone()))
        })
        .collect()
}

pub fn is_valid_ws_stream_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 4 && parts[0] == "channel" && !parts[1].is_empty() {
        return parts[2] == "event" && parts[3] == "stream";
    }
    if parts.len() == 6 && parts[0] == "channel" && !parts[1].is_empty() {
        return parts[2] == "member"
            && !parts[3].is_empty()
            && parts[4] == "terminal"
            && parts[5] == "stream";
    }
    false
}

pub fn peer_url(
    target: &RemotePeerTarget,
    path: &str,
    query: &str,
    websocket: bool,
) -> Result<Url, RemoteAccessError> {
    let invalid = || RemoteAccessError::peer(400, "invalid_proxy_path");
    let trimmed = path.trim_end_matches('/');
    let segments: Vec<&str> = trimmed.split('/').collect();
    if segments.is_empty()
        || segments.iter().any(|s| matches!(*s, "" | "." | ".."))
        || matches!(segments[0], "local" | "lan" | "gate")
        || path
            .chars()
            .any(|c| matches!(c, '%' | '\\' | '?' | '#' | ':' | ';') || c.is_control())
        || query.bytes().any(|b| !(33..=126).contains(&b) || b == b'#')
        || (websocket && !is_valid_ws_stream_path(path))
    {
        return Err(invalid());
    }
    let origin = normalize_peer_origin(target.mode, &target.base_url)?;
    let mut url = Url::parse(&origin).map_err(|_| invalid())?;
    if websocket {
        let next_scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        let _ = url.set_scheme(next_scheme);
    }
    url.set_path(&format!("/api/{path}"));

    if target.mode == AccessMode::Gate {
        let mut parts: Vec<String> = query
            .split('&')
            .filter(|item| !item.is_empty())
            .filter(|item| {
                let key = item.split_once('=').map(|(k, _)| k).unwrap_or(item);
                key != "device"
            })
            .map(ToOwned::to_owned)
            .collect();
        parts.push(format!("device={}", target.server_device_id));
        url.set_query(Some(&parts.join("&")));
    } else if !query.is_empty() {
        url.set_query(Some(query));
    }
    Ok(url)
}

pub fn credential_cookie(target: &RemotePeerTarget) -> Result<String, RemoteAccessError> {
    let Some(ref token) = target.grant_token.as_ref().filter(|s| !s.is_empty()) else {
        return Err(RemoteAccessError::peer(401, "grant_missing"));
    };
    if target.status != PeerStatus::Authorized {
        return Err(RemoteAccessError::peer(401, "grant_missing"));
    }
    let name = match target.mode {
        AccessMode::Gate => format!("conflua_grant_{}", target.server_device_id),
        AccessMode::Lan => "conflua_lan_grant".to_string(),
    };
    Ok(format!("{name}={token}"))
}

pub fn is_grant_error_body(body: &[u8]) -> bool {
    is_grant_error_body_with_encoding(body, "identity")
}

pub fn is_grant_error_body_with_encoding(body: &[u8], content_encoding: &str) -> bool {
    if body.len() > ERROR_BODY_LIMIT {
        return false;
    }
    let encoding = content_encoding.trim().to_ascii_lowercase();
    let decoded_storage: Vec<u8>;
    let slice: &[u8] = match encoding.as_str() {
        "" | "identity" => body,
        "gzip" => {
            let mut decoder = GzDecoder::new(body).take((ERROR_BODY_LIMIT + 1) as u64);
            let mut out = Vec::new();
            if decoder.read_to_end(&mut out).is_err() || out.len() > ERROR_BODY_LIMIT {
                return false;
            }
            decoded_storage = out;
            &decoded_storage
        }
        "deflate" => {
            let mut zdec = ZlibDecoder::new(body).take((ERROR_BODY_LIMIT + 1) as u64);
            let mut out = Vec::new();
            if zdec.read_to_end(&mut out).is_ok() && out.len() <= ERROR_BODY_LIMIT {
                decoded_storage = out;
            } else {
                let mut ddec = DeflateDecoder::new(body).take((ERROR_BODY_LIMIT + 1) as u64);
                let mut raw_out = Vec::new();
                if ddec.read_to_end(&mut raw_out).is_err() || raw_out.len() > ERROR_BODY_LIMIT {
                    return false;
                }
                decoded_storage = raw_out;
            }
            &decoded_storage
        }
        _ => return false,
    };
    let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(slice) else {
        return false;
    };
    matches!(
        map.get("code").and_then(Value::as_str),
        Some("grant_missing" | "grant_revoked")
    )
}

fn extract_cookie_from_headers(headers: &reqwest::header::HeaderMap, name: &str) -> Option<String> {
    for val in headers.get_all(reqwest::header::SET_COOKIE) {
        let Ok(raw) = val.to_str() else {
            continue;
        };
        let first_pair = raw.split(';').next().unwrap_or("").trim();
        if let Some((k, v)) = first_pair.split_once('=') {
            if k.trim() == name {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

fn parse_server_device_id(body: &Value, expected: &str) -> Result<String, RemoteAccessError> {
    let raw = body
        .get("serverDeviceId")
        .and_then(Value::as_str)
        .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?;
    if !is_valid_server_device_id(raw) {
        return Err(RemoteAccessError::peer(502, "invalid_peer_response"));
    }
    if !expected.is_empty() && raw != expected {
        return Err(RemoteAccessError::peer(409, "peer_device_changed"));
    }
    Ok(raw.to_string())
}

fn parse_ticket(
    body: &Value,
    expected_server_id: &str,
) -> Result<PeerPairingTicket, RemoteAccessError> {
    let req_id = body
        .get("requestId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?;
    let confirm_code = body
        .get("confirmCode")
        .and_then(Value::as_str)
        .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_digit()))
        .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?;
    let status = body
        .get("status")
        .and_then(Value::as_str)
        .filter(|s| {
            matches!(
                *s,
                "pending" | "approved" | "rejected" | "expired" | "offline"
            )
        })
        .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?;
    let expires_raw = body
        .get("expiresAt")
        .and_then(Value::as_str)
        .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?;
    let expires_at = DateTime::parse_from_rfc3339(expires_raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|_| RemoteAccessError::peer(502, "invalid_peer_response"))?;
    let server_device_id = parse_server_device_id(body, expected_server_id)?;
    Ok(PeerPairingTicket {
        request_id: req_id.to_string(),
        confirm_code: confirm_code.to_string(),
        status: status.to_string(),
        expires_at,
        server_device_id,
    })
}

struct PairSession {
    claim_header: Option<String>,
    cookies: HashMap<String, String>,
    server_device_id: String,
    expires_at: DateTime<Utc>,
}

/// Outbound HTTP client for peer discovery, pairing, auth exchange, and room sync.
#[derive(Clone)]
pub struct RemotePeerClient {
    client: reqwest::Client,
    sessions: Arc<Mutex<HashMap<(String, String), PairSession>>>,
    max_sessions: usize,
}

impl Default for RemotePeerClient {
    fn default() -> Self {
        Self::new(128)
    }
}

impl RemotePeerClient {
    pub fn new(max_sessions: usize) -> Self {
        let client = build_reusable_http_client().unwrap_or_else(|_| reqwest::Client::new());
        Self {
            client,
            sessions: Arc::new(Mutex::new(HashMap::new())),
            max_sessions: max_sessions.max(1),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn request_json(
        &self,
        target: &RemotePeerTarget,
        method: Method,
        path: &str,
        session_cookie: Option<&str>,
        claim_secret: Option<&str>,
        claim_format_token: bool,
        include_access: bool,
        payload: Option<Value>,
        timeout_secs: u64,
    ) -> Result<(Value, reqwest::header::HeaderMap), RemoteAccessError> {
        let url = format!(
            "{}/{}/{}",
            target.base_url.trim_end_matches('/'),
            target.mode.as_str(),
            path
        );
        let mut req = self
            .client
            .request(method, &url)
            .timeout(Duration::from_secs(timeout_secs))
            .header("Origin", &target.base_url)
            .header("Accept-Encoding", "identity");

        let mut cookie_parts = Vec::new();
        if let Some(sc) = session_cookie.filter(|s| !s.is_empty()) {
            cookie_parts.push(sc.to_string());
        }
        if target.mode == AccessMode::Gate {
            req = req.header("X-Conflua-Device", &target.server_device_id);
            if include_access {
                if let Some(ref tok) = target.grant_token.as_ref().filter(|s| !s.is_empty()) {
                    cookie_parts.push(format!("conflua_grant_{}={tok}", target.server_device_id));
                }
            }
        } else {
            if include_access {
                if let Some(ref tok) = target.grant_token.as_ref().filter(|s| !s.is_empty()) {
                    req = req.header("Authorization", format!("Bearer {tok}"));
                }
            }
            if let Some(claim) = claim_secret.filter(|s| !s.is_empty()) {
                req = req.header("X-Conflua-Pairing-Claim", claim);
            }
            if claim_format_token {
                req = req.header("X-Conflua-Claim-Format", "token");
            }
        }
        if !cookie_parts.is_empty() {
            req = req.header("Cookie", cookie_parts.join("; "));
        }
        if let Some(body) = payload {
            req = req.json(&body);
        }

        let resp = req
            .send()
            .await
            .map_err(|_| RemoteAccessError::peer(503, "peer_offline"))?;
        let status = resp.status().as_u16();
        let headers = resp.headers().clone();
        if !(200..300).contains(&status) {
            let mapped = if matches!(status, 400 | 401 | 403 | 404 | 405 | 409 | 410 | 429) {
                status
            } else {
                502
            };
            return Err(RemoteAccessError::peer(mapped, "peer_request_rejected"));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|_| RemoteAccessError::peer(503, "peer_offline"))?;
        if bytes.len() > ERROR_BODY_LIMIT {
            return Err(RemoteAccessError::peer(502, "invalid_peer_response"));
        }
        let parsed: Value = serde_json::from_slice(&bytes)
            .map_err(|_| RemoteAccessError::peer(502, "invalid_peer_response"))?;
        if !parsed.is_object() {
            return Err(RemoteAccessError::peer(502, "invalid_peer_response"));
        }
        Ok((parsed, headers))
    }

    fn validate_probe_response(
        target: &RemotePeerTarget,
        body: &Value,
        expected_server_device_id: &str,
        allow_authorized: bool,
    ) -> Result<(AccessState, String, Option<String>), RemoteAccessError> {
        let state = match body.get("state").and_then(Value::as_str) {
            Some("authorized") if allow_authorized => AccessState::Authorized,
            Some("unpaired") => AccessState::Unpaired,
            Some("revoked") => AccessState::Revoked,
            Some("offline") => AccessState::Offline,
            _ => return Err(RemoteAccessError::peer(502, "invalid_peer_response")),
        };
        let sid = parse_server_device_id(body, expected_server_device_id)?;
        let label = if target.mode == AccessMode::Lan {
            body.get("label")
                .and_then(Value::as_str)
                .map(|s| sanitize_printable_label(s, 128))
                .filter(|s| !s.is_empty())
        } else {
            None
        };
        Ok((state, sid, label))
    }

    async fn fetch_access_body(
        &self,
        target: &RemotePeerTarget,
        include_access: bool,
        timeout: u64,
    ) -> Result<Option<Value>, RemoteAccessError> {
        match self
            .request_json(
                target,
                Method::GET,
                "access",
                None,
                None,
                false,
                include_access,
                None,
                timeout,
            )
            .await
        {
            Ok((b, _)) => Ok(Some(b)),
            Err(RemoteAccessError::Peer {
                status: 404 | 502 | 503,
                ..
            }) => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub async fn probe_access(
        &self,
        target: &RemotePeerTarget,
        timeout_secs: Option<u64>,
    ) -> Result<(AccessState, String, Option<String>), RemoteAccessError> {
        let timeout = timeout_secs.unwrap_or(match target.mode {
            AccessMode::Lan => LAN_ACCESS_TIMEOUT_SECONDS,
            AccessMode::Gate => GATE_ACCESS_TIMEOUT_SECONDS,
        });
        let has_token = target.grant_token.as_deref().is_some_and(|s| !s.is_empty());

        // Two-phase LAN probe: verify serverDeviceId anonymously BEFORE sending Bearer token
        // so DHCP IP reassignment never leaks a grant token to a different machine.
        if target.mode == AccessMode::Lan && has_token && !target.server_device_id.is_empty() {
            let Some(anon_body) = self.fetch_access_body(target, false, timeout).await? else {
                return Ok((AccessState::Offline, target.server_device_id.clone(), None));
            };
            let (anon_state, probed_id, anon_label) =
                Self::validate_probe_response(target, &anon_body, &target.server_device_id, false)?;
            if anon_state == AccessState::Offline {
                return Ok((AccessState::Offline, probed_id, anon_label));
            }
            let Some(auth_body) = self.fetch_access_body(target, true, timeout).await? else {
                return Ok((AccessState::Offline, target.server_device_id.clone(), None));
            };
            return Self::validate_probe_response(target, &auth_body, &probed_id, true);
        }

        let Some(body) = self.fetch_access_body(target, has_token, timeout).await? else {
            return Ok((AccessState::Offline, target.server_device_id.clone(), None));
        };
        Self::validate_probe_response(target, &body, &target.server_device_id, has_token)
    }

    pub async fn fetch_rooms(
        &self,
        target: &RemotePeerTarget,
        timeout_secs: Option<u64>,
    ) -> Result<Vec<PeerProjectRoomView>, RemoteAccessError> {
        let timeout = timeout_secs.unwrap_or(match target.mode {
            AccessMode::Lan => LAN_ACCESS_TIMEOUT_SECONDS,
            AccessMode::Gate => GATE_ACCESS_TIMEOUT_SECONDS,
        });
        let cookie = credential_cookie(target)?;
        let url = peer_url(target, "room", "", false)?;
        let mut req = self
            .client
            .get(url)
            .timeout(Duration::from_secs(timeout))
            .header("Origin", &target.base_url)
            .header("Accept-Encoding", "identity")
            .header("Cookie", cookie);
        if target.mode == AccessMode::Gate {
            req = req.header("X-Conflua-Device", &target.server_device_id);
        }
        let resp = req
            .send()
            .await
            .map_err(|_| RemoteAccessError::peer(503, "peer_offline"))?;
        let status = resp.status().as_u16();
        let bytes = resp
            .bytes()
            .await
            .map_err(|_| RemoteAccessError::peer(503, "peer_offline"))?;
        if status == 401 {
            if is_grant_error_body(&bytes) {
                return Err(RemoteAccessError::peer(401, "grant_revoked"));
            }
            return Err(RemoteAccessError::peer(502, "peer_request_rejected"));
        }
        if !(200..300).contains(&status) {
            return Err(RemoteAccessError::peer(502, "peer_request_rejected"));
        }
        if bytes.len() > ROOMS_RESPONSE_LIMIT {
            return Err(RemoteAccessError::peer(502, "invalid_peer_response"));
        }
        let arr = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v.as_array().cloned())
            .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?;
        let mut rooms = Vec::new();
        for item in arr {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let Some(id) = obj
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            else {
                continue;
            };
            let name = obj
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let workspace_path = obj
                .get("workspacePath")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let raw_workspace_path = obj
                .get("rawWorkspacePath")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| workspace_path.clone());
            let repository_key = obj
                .get("repositoryKey")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            rooms.push(PeerProjectRoomView {
                id: id.to_string(),
                name,
                workspace_path,
                raw_workspace_path,
                repository_key,
            });
        }
        Ok(rooms)
    }

    pub async fn create_pairing(
        &self,
        target: &RemotePeerTarget,
        device_label: &str,
        identity: Option<&DeviceIdentity>,
    ) -> Result<PeerPairingTicket, RemoteAccessError> {
        {
            let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let now = Utc::now();
            map.retain(|_, s| s.expires_at > now);
            if map.len() >= self.max_sessions {
                return Err(RemoteAccessError::peer(429, "pairing_rate_limited"));
            }
        }
        let claim_secret = (target.mode == AccessMode::Lan).then(generate_device_token);
        let mut payload = json!({ "deviceLabel": device_label });
        if let Some(id) = identity {
            let (proof, issued_at) =
                id.sign_pairing_proof(&target.server_device_id, target.mode, None)?;
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("clientDeviceId".into(), json!(id.device_id));
                obj.insert("clientKeyAlgorithm".into(), json!(id.key_algorithm));
                obj.insert("clientPublicKey".into(), json!(id.public_key));
                obj.insert("clientProof".into(), json!(proof));
                obj.insert("clientProofIssuedAt".into(), json!(issued_at));
            }
        }
        let (body, headers) = self
            .request_json(
                target,
                Method::POST,
                "pairing",
                None,
                claim_secret.as_deref(),
                false,
                false,
                Some(payload),
                DEFAULT_REQUEST_TIMEOUT_SECONDS,
            )
            .await?;
        let ticket = parse_ticket(&body, &target.server_device_id)?;
        if ticket.status != "pending" {
            return Err(RemoteAccessError::peer(502, "invalid_peer_response"));
        }
        let mut cookies = HashMap::new();
        if target.mode == AccessMode::Gate {
            let claim_cookie = extract_cookie_from_headers(&headers, "conflua_claim")
                .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?;
            cookies.insert("conflua_claim".to_string(), claim_cookie);
        }
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                (target.target_id.clone(), ticket.request_id.clone()),
                PairSession {
                    claim_header: claim_secret,
                    cookies,
                    server_device_id: ticket.server_device_id.clone(),
                    expires_at: ticket.expires_at,
                },
            );
        Ok(ticket)
    }

    pub async fn get_pairing_status(
        &self,
        target: &RemotePeerTarget,
        request_id: &str,
    ) -> Result<PeerPairingTicket, RemoteAccessError> {
        let key = (target.target_id.clone(), request_id.to_string());
        let (claim_header, cookie_hdr, expected_sid) = {
            let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let Some(session) = map.get(&key) else {
                return Err(RemoteAccessError::peer(410, "pairing_expired"));
            };
            if session.expires_at <= Utc::now() {
                map.remove(&key);
                return Err(RemoteAccessError::peer(410, "pairing_expired"));
            }
            let cookie = session
                .cookies
                .get("conflua_claim")
                .map(|v| format!("conflua_claim={v}"));
            (
                session.claim_header.clone(),
                cookie,
                session.server_device_id.clone(),
            )
        };
        let (body, _headers) = self
            .request_json(
                target,
                Method::GET,
                &format!("pairing/{request_id}"),
                cookie_hdr.as_deref(),
                claim_header.as_deref(),
                false,
                false,
                None,
                DEFAULT_REQUEST_TIMEOUT_SECONDS,
            )
            .await?;
        let ticket = parse_ticket(&body, &expected_sid)?;
        if ticket.request_id != request_id {
            return Err(RemoteAccessError::peer(502, "invalid_peer_response"));
        }
        if matches!(ticket.status.as_str(), "expired" | "rejected") {
            let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            map.remove(&key);
        }
        Ok(ticket)
    }

    pub async fn claim_pairing(
        &self,
        target: &RemotePeerTarget,
        request_id: &str,
    ) -> Result<PeerGrant, RemoteAccessError> {
        let key = (target.target_id.clone(), request_id.to_string());
        let (claim_header, cookie_hdr, expected_sid) = {
            let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let session = map
                .remove(&key)
                .ok_or_else(|| RemoteAccessError::peer(410, "pairing_expired"))?;
            if session.expires_at <= Utc::now() {
                return Err(RemoteAccessError::peer(410, "pairing_expired"));
            }
            let cookie = session
                .cookies
                .get("conflua_claim")
                .map(|v| format!("conflua_claim={v}"));
            (session.claim_header, cookie, session.server_device_id)
        };
        let (body, headers) = self
            .request_json(
                target,
                Method::POST,
                &format!("pairing/{request_id}/claim"),
                cookie_hdr.as_deref(),
                claim_header.as_deref(),
                true,
                false,
                None,
                DEFAULT_REQUEST_TIMEOUT_SECONDS,
            )
            .await?;
        if body.get("status").and_then(Value::as_str) != Some("claimed") {
            return Err(RemoteAccessError::peer(502, "invalid_peer_response"));
        }
        let sid = parse_server_device_id(&body, &expected_sid)?;
        let grant_id = body
            .get("grantId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?
            .to_string();
        let token = match target.mode {
            AccessMode::Gate => {
                extract_cookie_from_headers(&headers, &format!("conflua_grant_{sid}"))
                    .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?
            }
            AccessMode::Lan => body
                .get("grantToken")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?
                .to_string(),
        };
        Ok(PeerGrant {
            server_device_id: sid,
            grant_id,
            token,
        })
    }

    pub async fn authenticate_device(
        &self,
        target: &RemotePeerTarget,
        server_device_id: &str,
        identity: &DeviceIdentity,
    ) -> Result<PeerGrant, RemoteAccessError> {
        if server_device_id.is_empty() {
            return Err(RemoteAccessError::peer(400, "invalid_device_auth"));
        }
        let timeout = match target.mode {
            AccessMode::Lan => LAN_ACCESS_TIMEOUT_SECONDS,
            AccessMode::Gate => GATE_ACCESS_TIMEOUT_SECONDS,
        };
        let (chl_body, _) = self
            .request_json(
                target,
                Method::POST,
                "auth/challenge",
                None,
                None,
                false,
                false,
                Some(json!({ "clientDeviceId": identity.device_id })),
                timeout,
            )
            .await?;
        let chl_id = chl_body
            .get("challengeId")
            .and_then(Value::as_str)
            .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?;
        let nonce = chl_body
            .get("nonce")
            .and_then(Value::as_str)
            .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?;
        let sid = parse_server_device_id(&chl_body, server_device_id)?;
        let signature = identity.sign_auth_challenge(chl_id, nonce, &sid, target.mode)?;

        let (ex_body, headers) = self
            .request_json(
                target,
                Method::POST,
                "auth/exchange",
                None,
                None,
                true,
                false,
                Some(json!({
                    "challengeId": chl_id,
                    "clientDeviceId": identity.device_id,
                    "signature": signature,
                })),
                timeout,
            )
            .await?;
        if ex_body.get("status").and_then(Value::as_str) != Some("authorized") {
            return Err(RemoteAccessError::peer(502, "invalid_peer_response"));
        }
        let auth_sid = parse_server_device_id(&ex_body, &sid)?;
        let grant_id = ex_body
            .get("grantId")
            .and_then(Value::as_str)
            .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?
            .to_string();
        let token = match target.mode {
            AccessMode::Gate => {
                extract_cookie_from_headers(&headers, &format!("conflua_grant_{auth_sid}"))
                    .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?
            }
            AccessMode::Lan => ex_body
                .get("grantToken")
                .and_then(Value::as_str)
                .ok_or_else(|| RemoteAccessError::peer(502, "invalid_peer_response"))?
                .to_string(),
        };
        Ok(PeerGrant {
            server_device_id: auth_sid,
            grant_id,
            token,
        })
    }

    pub fn clear(&self, target_id: Option<&str>) {
        let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        match target_id {
            Some(tid) => map.retain(|(id, _), _| id != tid),
            None => map.clear(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum PeerWsFrame {
    Text(String),
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Pong(Vec<u8>),
    Close { code: u16, reason: String },
}

pub struct PeerWebSocket {
    inner: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
}

impl PeerWebSocket {
    pub async fn send_text(&mut self, text: String) -> Result<(), String> {
        self.inner
            .send(TungsteniteMessage::Text(text.into()))
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn send_binary(&mut self, data: Vec<u8>) -> Result<(), String> {
        self.inner
            .send(TungsteniteMessage::Binary(data.into()))
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn send_pong(&mut self, data: Vec<u8>) -> Result<(), String> {
        self.inner
            .send(TungsteniteMessage::Pong(data.into()))
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn close(&mut self, code: u16, reason: String) {
        let frame = WsCloseFrame {
            code: CloseCode::from(code),
            reason: reason.into(),
        };
        let _ = self
            .inner
            .send(TungsteniteMessage::Close(Some(frame)))
            .await;
    }

    pub async fn recv(&mut self) -> Option<Result<PeerWsFrame, String>> {
        let item = self.inner.next().await?;
        Some(match item {
            Ok(TungsteniteMessage::Text(s)) => Ok(PeerWsFrame::Text(s.to_string())),
            Ok(TungsteniteMessage::Binary(b)) => Ok(PeerWsFrame::Binary(b.to_vec())),
            Ok(TungsteniteMessage::Ping(b)) => Ok(PeerWsFrame::Ping(b.to_vec())),
            Ok(TungsteniteMessage::Pong(b)) => Ok(PeerWsFrame::Pong(b.to_vec())),
            Ok(TungsteniteMessage::Close(frame)) => {
                let (code, reason) = match frame {
                    Some(f) => (u16::from(f.code), f.reason.to_string()),
                    None => (1000, String::new()),
                };
                Ok(PeerWsFrame::Close { code, reason })
            }
            Ok(TungsteniteMessage::Frame(_)) => Ok(PeerWsFrame::Pong(Vec::new())),
            Err(e) => Err(e.to_string()),
        })
    }
}

#[derive(Debug, Clone)]
pub struct ProxiedResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

pub struct ProxiedStreamResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: AxumBody,
    pub revoked: bool,
}

/// Multi-machine peer HTTP proxy forwarding requests and marking revoked grants automatically.
#[derive(Clone)]
pub struct RemotePeerProxy {
    store: RemoteAccessStore,
    client: reqwest::Client,
    closing: Arc<AtomicBool>,
}

impl RemotePeerProxy {
    pub fn new(store: RemoteAccessStore) -> Result<Self, RemoteAccessError> {
        Ok(Self {
            store,
            client: build_streaming_http_client()?,
            closing: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn close(&self) {
        self.closing.store(true, Ordering::SeqCst);
    }

    pub fn is_closing(&self) -> bool {
        self.closing.load(Ordering::SeqCst)
    }

    fn ensure_open(&self) -> Result<(), RemoteAccessError> {
        if self.closing.load(Ordering::SeqCst) {
            return Err(RemoteAccessError::peer(503, "peer_proxy_closing"));
        }
        Ok(())
    }

    pub async fn forward_http(
        &self,
        target: &RemotePeerTarget,
        method: Method,
        path: &str,
        query: &str,
        headers: &[(String, String)],
        body: Vec<u8>,
    ) -> Result<ProxiedResponse, RemoteAccessError> {
        let has_body = !body.is_empty();
        let streamed = self
            .forward_http_stream(
                target,
                method,
                path,
                query,
                headers,
                AxumBody::from(body),
                has_body,
            )
            .await?;
        let bytes = axum::body::to_bytes(streamed.body, usize::MAX)
            .await
            .map_err(|_| RemoteAccessError::peer(502, "peer_unavailable"))?;
        Ok(ProxiedResponse {
            status: streamed.status,
            headers: streamed.headers,
            body: bytes.to_vec(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn forward_http_stream(
        &self,
        target: &RemotePeerTarget,
        method: Method,
        path: &str,
        query: &str,
        headers: &[(String, String)],
        body: AxumBody,
        has_body: bool,
    ) -> Result<ProxiedStreamResponse, RemoteAccessError> {
        self.ensure_open()?;
        let url = peer_url(target, path, query, false)?;
        let cookie = credential_cookie(target)?;
        let mut req = self.client.request(method, url);
        for (name, val) in relay_headers(headers, false) {
            req = req.header(name, val);
        }
        let accepts_gzip = headers.iter().any(|(name, val)| {
            name.eq_ignore_ascii_case("accept-encoding")
                && val.split(',').any(|part| {
                    let mut segs = part.split(';');
                    let Some(enc) = segs.next().map(|s| s.trim().to_ascii_lowercase()) else {
                        return false;
                    };
                    if enc != "gzip" && enc != "x-gzip" {
                        return false;
                    }
                    let mut q = 1.0f32;
                    for p in segs {
                        if let Some((k, v)) = p.trim().split_once('=') {
                            if k.trim().eq_ignore_ascii_case("q") {
                                if let Ok(parsed) = v.trim().parse::<f32>() {
                                    q = parsed;
                                }
                            }
                        }
                    }
                    q > 0.0
                })
        });
        req = req
            .header("origin", &target.base_url)
            .header("cookie", cookie)
            .header(
                "accept-encoding",
                if accepts_gzip { "gzip" } else { "identity" },
            );
        if target.mode == AccessMode::Gate {
            req = req.header("x-conflua-device", &target.server_device_id);
        }
        if has_body {
            let stream = body
                .into_data_stream()
                .map(|chunk| chunk.map_err(std::io::Error::other));
            req = req.body(reqwest::Body::wrap_stream(stream));
        }
        let resp = req.send().await.map_err(|err| {
            if err.is_timeout() {
                RemoteAccessError::peer(504, "peer_timeout")
            } else {
                RemoteAccessError::peer(502, "peer_unavailable")
            }
        })?;
        let status = resp.status().as_u16();
        let content_encoding = resp
            .headers()
            .get(reqwest::header::CONTENT_ENCODING)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("identity")
            .to_ascii_lowercase();
        let raw_headers: Vec<(String, String)> = resp
            .headers()
            .iter()
            .filter_map(|(k, v)| {
                v.to_str()
                    .ok()
                    .map(|s| (k.as_str().to_string(), s.to_string()))
            })
            .collect();
        let resp_headers = relay_headers(&raw_headers, true);
        let mut byte_stream = resp.bytes_stream();

        if status == 401 {
            let mut prefix: Vec<u8> = Vec::new();
            let mut overflow: Option<Bytes> = None;
            while let Some(chunk_res) = byte_stream.next().await {
                let chunk = chunk_res.map_err(|err| {
                    if err.is_timeout() {
                        RemoteAccessError::peer(504, "peer_timeout")
                    } else {
                        RemoteAccessError::peer(502, "peer_unavailable")
                    }
                })?;
                if prefix.len() + chunk.len() <= ERROR_BODY_LIMIT {
                    prefix.extend_from_slice(&chunk);
                } else {
                    overflow = Some(chunk);
                    break;
                }
            }
            let mut revoked = false;
            if overflow.is_none() && is_grant_error_body_with_encoding(&prefix, &content_encoding) {
                let _ = self
                    .store
                    .save_peer_access(
                        target,
                        &target.server_device_id,
                        PeerStatus::Revoked,
                        target.grant_id.as_deref(),
                        None,
                        None,
                    )
                    .await;
                revoked = true;
            }
            let mut leading: Vec<Result<Bytes, std::io::Error>> = Vec::new();
            if !prefix.is_empty() {
                leading.push(Ok(Bytes::from(prefix)));
            }
            if let Some(extra) = overflow {
                leading.push(Ok(extra));
            }
            let combined = futures_util::stream::iter(leading)
                .chain(byte_stream.map(|item| item.map_err(std::io::Error::other)));
            return Ok(ProxiedStreamResponse {
                status,
                headers: resp_headers,
                body: AxumBody::from_stream(combined),
                revoked,
            });
        }

        let streamed_body =
            AxumBody::from_stream(byte_stream.map(|item| item.map_err(std::io::Error::other)));
        Ok(ProxiedStreamResponse {
            status,
            headers: resp_headers,
            body: streamed_body,
            revoked: false,
        })
    }

    pub fn websocket_url(
        &self,
        target: &RemotePeerTarget,
        path: &str,
        query: &str,
    ) -> Result<Url, RemoteAccessError> {
        peer_url(target, path, query, true)
    }

    pub async fn connect_websocket(
        &self,
        target: &RemotePeerTarget,
        path: &str,
        query: &str,
    ) -> Result<PeerWebSocket, RemoteAccessError> {
        self.ensure_open()?;
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let url = self.websocket_url(target, path, query)?;
        let cookie = credential_cookie(target)?;
        let mut req = url
            .as_str()
            .into_client_request()
            .map_err(|_| RemoteAccessError::peer(400, "invalid_proxy_path"))?;
        let headers = req.headers_mut();
        if let Ok(origin) = WsHeaderValue::from_str(&target.base_url) {
            headers.insert("origin", origin);
        }
        if let Ok(ck) = WsHeaderValue::from_str(&cookie) {
            headers.insert("cookie", ck);
        }
        if target.mode == AccessMode::Gate {
            if let Ok(dev) = WsHeaderValue::from_str(&target.server_device_id) {
                headers.insert("x-conflua-device", dev);
            }
        }
        let connect_fut = tokio_tungstenite::connect_async(req);
        match tokio::time::timeout(Duration::from_secs(10), connect_fut).await {
            Ok(Ok((ws_stream, _))) => Ok(PeerWebSocket { inner: ws_stream }),
            Ok(Err(tokio_tungstenite::tungstenite::Error::Http(resp))) => {
                let status = resp.status().as_u16();
                if status == 401 {
                    let encoding = resp
                        .headers()
                        .get("content-encoding")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("identity");
                    let body = resp.body().as_deref().unwrap_or(&[]);
                    if is_grant_error_body_with_encoding(body, encoding) {
                        let _ = self
                            .store
                            .save_peer_access(
                                target,
                                &target.server_device_id,
                                PeerStatus::Revoked,
                                target.grant_id.as_deref(),
                                None,
                                None,
                            )
                            .await;
                    }
                    return Err(RemoteAccessError::peer(401, "peer_unauthorized"));
                }
                Err(RemoteAccessError::peer(502, "peer_handshake_failed"))
            }
            Ok(Err(_)) => Err(RemoteAccessError::peer(502, "peer_unavailable")),
            Err(_) => Err(RemoteAccessError::peer(504, "peer_timeout")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CreatePeerRequest;
    use axum::body::Body;
    use axum::http::{header, HeaderMap};
    use axum::routing::get;
    use axum::Router;
    use flate2::write::{GzEncoder, ZlibEncoder};
    use flate2::Compression;
    use std::io::Write;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tempfile::tempdir;
    use tokio::net::TcpListener;

    #[test]
    fn grant_error_body_decodes_gzip_and_deflate() {
        let raw = br#"{"code":"grant_revoked","error":"Unauthorized"}"#;
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(raw).unwrap();
        let gz_bytes = gz.finish().unwrap();
        assert!(is_grant_error_body_with_encoding(&gz_bytes, "gzip"));
        assert!(!is_grant_error_body_with_encoding(&gz_bytes, "identity"));

        let mut def = ZlibEncoder::new(Vec::new(), Compression::default());
        def.write_all(raw).unwrap();
        let def_bytes = def.finish().unwrap();
        assert!(is_grant_error_body_with_encoding(&def_bytes, "deflate"));
    }

    #[tokio::test]
    async fn probe_access_lan_two_phase_aborts_before_sending_bearer_on_device_mismatch() {
        let auth_seen = Arc::new(AtomicBool::new(false));
        let auth_seen_clone = Arc::clone(&auth_seen);
        let app = Router::new().route(
            "/lan/access",
            get(move |headers: HeaderMap| {
                let flag = Arc::clone(&auth_seen_clone);
                async move {
                    if headers.contains_key(header::AUTHORIZATION) {
                        flag.store(true, Ordering::SeqCst);
                    }
                    axum::Json(json!({
                        "mode": "lan",
                        "serverDeviceId": "srv_different_host",
                        "state": "unpaired",
                        "label": "Other Host"
                    }))
                }
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = RemotePeerClient::new(16);
        let target = RemotePeerTarget {
            target_id: "peer_1".into(),
            mode: AccessMode::Lan,
            base_url: format!("http://{addr}"),
            server_device_id: "srv_expected_host".into(),
            label: "Expected".into(),
            status: PeerStatus::Authorized,
            grant_id: Some("g1".into()),
            grant_token: Some("super-secret-token".into()),
            created_at: Utc::now().to_rfc3339(),
            updated_at: Utc::now().to_rfc3339(),
            last_used_at: None,
        };
        let err = client.probe_access(&target, None).await.unwrap_err();
        assert_eq!(err.http_status(), 409);
        assert_eq!(err.code(), "peer_device_changed");
        assert!(
            !auth_seen.load(Ordering::SeqCst),
            "bearer token must NOT be leaked when anonymous phase detects device mismatch"
        );
        server.abort();
    }

    #[tokio::test]
    async fn forward_http_stream_handles_gzip_401_revoke_and_503_after_close() {
        let app = Router::new().route(
            "/api/test",
            get(|| async {
                let mut gz = GzEncoder::new(Vec::new(), Compression::default());
                gz.write_all(br#"{"code":"grant_revoked"}"#).unwrap();
                let bytes = gz.finish().unwrap();
                (
                    axum::http::StatusCode::UNAUTHORIZED,
                    [
                        ("content-encoding", "gzip"),
                        ("content-type", "application/json"),
                    ],
                    bytes,
                )
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let dir = tempdir().unwrap();
        let store = RemoteAccessStore::open(dir.path().join("ra.db"), None, None)
            .await
            .unwrap();
        let req =
            CreatePeerRequest::new(AccessMode::Lan, &format!("http://{addr}"), "", "P1").unwrap();
        let peer = store.upsert_peer(&req, "srv_1", None).await.unwrap();
        let peer = store
            .save_peer_access(
                &peer,
                "srv_1",
                PeerStatus::Authorized,
                Some("g1"),
                Some("tok1"),
                None,
            )
            .await
            .unwrap();

        let proxy = RemotePeerProxy::new(store.clone()).unwrap();
        let resp = proxy
            .forward_http_stream(
                &peer,
                reqwest::Method::GET,
                "test",
                "",
                &[],
                Body::empty(),
                false,
            )
            .await
            .unwrap();
        assert_eq!(resp.status, 401);
        assert!(
            resp.revoked,
            "gzip-encoded 401 grant_revoked must mark peer revoked"
        );
        let reloaded = store.get_peer(&peer.target_id).await.unwrap();
        assert_eq!(reloaded.status, PeerStatus::Revoked);

        // After close(), proxy must return 503 peer_proxy_closing
        proxy.close();
        let err = proxy
            .forward_http_stream(
                &peer,
                reqwest::Method::GET,
                "test",
                "",
                &[],
                Body::empty(),
                false,
            )
            .await
            .err()
            .expect("must fail after close()");
        assert_eq!(err.http_status(), 503);
        assert_eq!(err.code(), "peer_proxy_closing");
        server.abort();
    }
}
