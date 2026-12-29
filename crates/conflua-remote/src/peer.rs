use crate::crypto::generate_device_token;
use crate::device_identity::DeviceIdentity;
use crate::store::RemoteAccessStore;
use crate::types::{
    is_valid_server_device_id, normalize_peer_origin, sanitize_printable_label, AccessMode,
    AccessState, PeerGrant, PeerPairingTicket, PeerProjectRoomView, PeerStatus, RemoteAccessError,
    RemotePeerTarget,
};
use axum::http::Method;
use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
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

fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, RemoteAccessError> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(timeout_secs))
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
    if body.len() > ERROR_BODY_LIMIT {
        return false;
    }
    let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(body) else {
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
        Self {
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
        let client = build_http_client(timeout_secs)?;
        let url = format!(
            "{}/{}/{}",
            target.base_url.trim_end_matches('/'),
            target.mode.as_str(),
            path
        );
        let mut req = client
            .request(method, &url)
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

    pub async fn probe_access(
        &self,
        target: &RemotePeerTarget,
        timeout_secs: Option<u64>,
    ) -> Result<(AccessState, String, Option<String>), RemoteAccessError> {
        let timeout = timeout_secs.unwrap_or(match target.mode {
            AccessMode::Lan => LAN_ACCESS_TIMEOUT_SECONDS,
            AccessMode::Gate => GATE_ACCESS_TIMEOUT_SECONDS,
        });
        let send_access = target.grant_token.as_deref().is_some_and(|s| !s.is_empty());
        let body = match self
            .request_json(
                target,
                Method::GET,
                "access",
                None,
                None,
                false,
                send_access,
                None,
                timeout,
            )
            .await
        {
            Ok((b, _)) => b,
            Err(RemoteAccessError::Peer {
                status: 404 | 502 | 503,
                ..
            }) => {
                return Ok((AccessState::Offline, target.server_device_id.clone(), None));
            }
            Err(err) => return Err(err),
        };
        let state = match body.get("state").and_then(Value::as_str) {
            Some("authorized") if send_access => AccessState::Authorized,
            Some("unpaired") => AccessState::Unpaired,
            Some("revoked") => AccessState::Revoked,
            Some("offline") => AccessState::Offline,
            _ => return Err(RemoteAccessError::peer(502, "invalid_peer_response")),
        };
        let sid = parse_server_device_id(&body, &target.server_device_id)?;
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

    pub async fn fetch_rooms(
        &self,
        target: &RemotePeerTarget,
        timeout_secs: Option<u64>,
    ) -> Result<Vec<PeerProjectRoomView>, RemoteAccessError> {
        let timeout = timeout_secs.unwrap_or(match target.mode {
            AccessMode::Lan => LAN_ACCESS_TIMEOUT_SECONDS,
            AccessMode::Gate => GATE_ACCESS_TIMEOUT_SECONDS,
        });
        let client = build_http_client(timeout)?;
        let cookie = credential_cookie(target)?;
        let url = peer_url(target, "room", "", false)?;
        let mut req = client
            .get(url)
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

/// Multi-machine peer HTTP proxy forwarding requests and marking revoked grants automatically.
#[derive(Clone)]
pub struct RemotePeerProxy {
    store: RemoteAccessStore,
    client: reqwest::Client,
}

impl RemotePeerProxy {
    pub fn new(store: RemoteAccessStore) -> Result<Self, RemoteAccessError> {
        Ok(Self {
            store,
            client: build_http_client(30)?,
        })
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
        let url = peer_url(target, path, query, false)?;
        let cookie = credential_cookie(target)?;
        let mut req = self.client.request(method, url);
        for (name, val) in relay_headers(headers, false) {
            req = req.header(name, val);
        }
        req = req
            .header("origin", &target.base_url)
            .header("cookie", cookie)
            .header("accept-encoding", "identity");
        if target.mode == AccessMode::Gate {
            req = req.header("x-conflua-device", &target.server_device_id);
        }
        if !body.is_empty() {
            req = req.body(body);
        }
        let resp = req.send().await.map_err(|err| {
            if err.is_timeout() {
                RemoteAccessError::peer(504, "peer_timeout")
            } else {
                RemoteAccessError::peer(502, "peer_unavailable")
            }
        })?;
        let status = resp.status().as_u16();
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
        let resp_bytes = resp.bytes().await.map_err(|err| {
            if err.is_timeout() {
                RemoteAccessError::peer(504, "peer_timeout")
            } else {
                RemoteAccessError::peer(502, "peer_unavailable")
            }
        })?;
        if status == 401 && is_grant_error_body(&resp_bytes) {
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
        Ok(ProxiedResponse {
            status,
            headers: resp_headers,
            body: resp_bytes.to_vec(),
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
                    let body = resp.body().as_deref().unwrap_or(&[]);
                    if is_grant_error_body(body) {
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
