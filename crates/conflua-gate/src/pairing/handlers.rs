//! HTTP handlers for `/gate/access`, `/gate/pairing`, `/gate/pairing/{id}`, and `/gate/pairing/{id}/claim`.

use std::net::SocketAddr;

use axum::body::Body;
use axum::http::header::CACHE_CONTROL;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::Response;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{Duration as ChronoDuration, SecondsFormat};
use conflua_protocol::{
    is_valid_client_device_id, AccessResponse, AccessState, ClaimPairingResponse, ErrorCode,
    PairRequestPayload, PairingStatus, CLAIM_COOKIE_NAME, GRANT_COOKIE_PREFIX,
    GRANT_MAX_AGE_SECONDS,
};
use rand::rngs::OsRng;
use rand::Rng;
use sha2::{Digest, Sha256};

use crate::http_error::{write_error, write_json};
use crate::pairing::{
    extract_cookie, find_authorized_record, parse_optional_string_field, read_json_object, Broker,
    PairRecord, MAX_GLOBAL_PAIRINGS,
};
use crate::registry::StreamError;

const MAX_PAIRING_JSON_BYTES: usize = 16 * 1024;

impl Broker {
    pub async fn handle_access(
        &self,
        method: &Method,
        headers: &HeaderMap,
        query: &str,
        req_host: &str,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
    ) -> Response {
        let (server_device_id, tunnel) = match self.resolve_target(
            method,
            &Method::GET,
            headers,
            query,
            req_host,
            peer_addr,
            is_tls,
            false,
            false,
            "",
        ) {
            Ok(v) => v,
            Err(resp) => return resp,
        };

        let cookie_name = format!("{GRANT_COOKIE_PREFIX}{server_device_id}");
        let token = extract_cookie(headers, &cookie_name).unwrap_or_default();

        let state = match tunnel {
            None => AccessState::Offline,
            Some(_) if token.is_empty() => AccessState::Unpaired,
            Some(tunnel) => {
                let check_res = if let Some(override_fn) = self.check_access_override() {
                    override_fn(tunnel, token).await
                } else {
                    tunnel.check_access(&token, self.cfg.upstream_timeout).await
                };
                match check_res {
                    Ok(res) if res.authorized => AccessState::Authorized,
                    Ok(_) => AccessState::Revoked,
                    Err(StreamError::InstanceOffline) => AccessState::Offline,
                    Err(_) => return write_error(headers, ErrorCode::UpstreamTimeout, &[]),
                }
            }
        };

        let mut resp = write_json(
            StatusCode::OK,
            &AccessResponse {
                state,
                server_device_id,
            },
        );
        resp.headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        if state == AccessState::Revoked {
            self.append_cookie(&mut resp, peer_addr, is_tls, headers, &cookie_name, "", -1);
        }
        resp
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn handle_create_pairing(
        &self,
        method: &Method,
        headers: &HeaderMap,
        query: &str,
        req_host: &str,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
        body: Body,
    ) -> Response {
        let (server_device_id, tunnel_opt) = match self.resolve_target(
            method,
            &Method::POST,
            headers,
            query,
            req_host,
            peer_addr,
            is_tls,
            true,
            true,
            "pairing rejected",
        ) {
            Ok(v) => v,
            Err(resp) => return resp,
        };
        let Some(tunnel) = tunnel_opt else {
            return write_error(headers, ErrorCode::DeviceOffline, &[]);
        };

        let raw_map = match read_json_object(body, MAX_PAIRING_JSON_BYTES, true).await {
            Ok(map) => map,
            Err(()) => return write_error(headers, ErrorCode::InvalidDeviceRouting, &[]),
        };

        let mut label = "Web Browser".to_string();
        let mut client_device_id: Option<String> = None;
        let mut client_key_algorithm: Option<String> = None;
        let mut client_public_key: Option<String> = None;
        let mut client_proof: Option<String> = None;
        let mut client_proof_issued_at: Option<String> = None;

        if let Some(ref map) = raw_map {
            if let Some(raw_label) = map.get("deviceLabel") {
                if !raw_label.is_null() {
                    let Some(s) = raw_label.as_str() else {
                        return write_error(headers, ErrorCode::InvalidDeviceRouting, &[]);
                    };
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        label = trimmed.chars().take(128).collect();
                    }
                }
            }
            match parse_optional_string_field(map, "clientDeviceId", 64) {
                Ok(Some(id)) if is_valid_client_device_id(&id) => client_device_id = Some(id),
                Ok(None) => {}
                _ => return write_error(headers, ErrorCode::InvalidDeviceAuth, &[]),
            }
            match parse_optional_string_field(map, "clientKeyAlgorithm", 64) {
                Ok(val) => client_key_algorithm = val,
                Err(()) => return write_error(headers, ErrorCode::InvalidDeviceAuth, &[]),
            }
            match parse_optional_string_field(map, "clientPublicKey", 2048) {
                Ok(val) => client_public_key = val,
                Err(()) => return write_error(headers, ErrorCode::InvalidDeviceAuth, &[]),
            }
            match parse_optional_string_field(map, "clientProof", 2048) {
                Ok(val) => client_proof = val,
                Err(()) => return write_error(headers, ErrorCode::InvalidDeviceAuth, &[]),
            }
            match parse_optional_string_field(map, "clientProofIssuedAt", 64) {
                Ok(val) => client_proof_issued_at = val,
                Err(()) => return write_error(headers, ErrorCode::InvalidDeviceAuth, &[]),
            }
        }

        let now = self.now();
        let client_ip = self.cfg.client_ip(peer_addr, headers);
        let Ok((req_id, confirm_code, claim_secret)) = generate_pairing_tokens() else {
            return write_error(headers, ErrorCode::UpstreamTimeout, &[]);
        };
        let pairing_ttl = self.effective_pairing_ttl();
        let ttl_chrono =
            ChronoDuration::from_std(pairing_ttl).unwrap_or_else(|_| ChronoDuration::seconds(120));
        let expires_at = now + ttl_chrono;
        let rec = PairRecord {
            request_id: req_id.clone(),
            server_device_id: server_device_id.clone(),
            confirm_code: confirm_code.clone(),
            claim_secret: claim_secret.clone(),
            status: PairingStatus::Pending,
            expires_at,
            claim_expires_at: None,
            grant_id: String::new(),
            token_bytes: Vec::new(),
        };
        let ticket = rec.to_ticket(now, true);

        {
            let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
            self.prune_locked(&mut guard, now);
            let attempts_len = guard.ip_attempts.get(&client_ip).map_or(0, Vec::len);
            let pending_count = guard
                .pairings
                .values()
                .filter(|existing| {
                    existing.server_device_id == server_device_id
                        && existing.state(now, true) == PairingStatus::Pending
                })
                .count();
            if attempts_len >= self.cfg.pair_rate_limit_per_minute
                || pending_count >= self.cfg.pair_max_pending_per_instance
                || guard.pairings.len() >= MAX_GLOBAL_PAIRINGS
            {
                let total_pairings = guard.pairings.len();
                drop(guard);
                tracing::warn!(
                    serverDeviceId = %server_device_id,
                    clientIP = %client_ip,
                    ipAttempts = attempts_len,
                    pendingCount = pending_count,
                    totalPairings = total_pairings,
                    "pairing rate limited"
                );
                return write_error(
                    headers,
                    ErrorCode::PairingRateLimited,
                    &[("Retry-After", "30")],
                );
            }
            guard
                .ip_attempts
                .entry(client_ip.clone())
                .or_default()
                .push(now);
            guard.pairings.insert(req_id.clone(), rec);
        }

        let fp_digest = Sha256::digest(claim_secret.as_bytes());
        let fingerprint = hex::encode(fp_digest)[..16].to_string();

        let send_res = tunnel
            .send_pair_request(
                PairRequestPayload {
                    request_id: req_id.clone(),
                    server_device_id: server_device_id.clone(),
                    device_label: label,
                    fingerprint,
                    confirm_code,
                    expires_at: expires_at.to_rfc3339_opts(SecondsFormat::Secs, true),
                    client_device_id,
                    client_key_algorithm,
                    client_public_key,
                    client_proof,
                    client_proof_issued_at,
                },
                self.cfg.upstream_timeout,
            )
            .await;

        if let Err(err) = send_res {
            let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(mut current) = guard.pairings.remove(&req_id) {
                current.wipe();
            }
            drop(guard);
            tracing::warn!(
                serverDeviceId = %server_device_id,
                requestId = %req_id,
                error = %err,
                "pairing dispatch failed"
            );
            return write_error(headers, ErrorCode::DeviceOffline, &[]);
        }

        tracing::info!(
            serverDeviceId = %server_device_id,
            requestId = %req_id,
            clientIP = %client_ip,
            "pairing created"
        );
        let mut resp = write_json(StatusCode::OK, &ticket);
        resp.headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        self.append_cookie(
            &mut resp,
            peer_addr,
            is_tls,
            headers,
            CLAIM_COOKIE_NAME,
            &claim_secret,
            pairing_ttl.as_secs() as i64,
        );
        resp
    }

    #[allow(clippy::too_many_arguments)]
    pub fn handle_pairing_status(
        &self,
        method: &Method,
        headers: &HeaderMap,
        query: &str,
        req_host: &str,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
        request_id: &str,
    ) -> Response {
        let (target_id, tunnel) = match self.resolve_target(
            method,
            &Method::GET,
            headers,
            query,
            req_host,
            peer_addr,
            is_tls,
            false,
            false,
            "",
        ) {
            Ok(v) => v,
            Err(resp) => return resp,
        };
        let online = tunnel.is_some();
        let claim_cookie = extract_cookie(headers, CLAIM_COOKIE_NAME);
        let now = self.now();

        let ticket = {
            let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
            self.prune_locked(&mut guard, now);
            let Some(rec) =
                find_authorized_record(&guard.pairings, request_id, claim_cookie.as_deref())
            else {
                return write_error(headers, ErrorCode::PairingExpired, &[]);
            };
            if target_id != rec.server_device_id {
                return write_error(headers, ErrorCode::InvalidDeviceRouting, &[]);
            }
            rec.to_ticket(now, online)
        };

        let mut resp = write_json(StatusCode::OK, &ticket);
        resp.headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        resp
    }

    #[allow(clippy::too_many_arguments)]
    pub fn handle_claim_pairing(
        &self,
        method: &Method,
        headers: &HeaderMap,
        query: &str,
        req_host: &str,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
        request_id: &str,
    ) -> Response {
        let (target_id, tunnel) = match self.resolve_target(
            method,
            &Method::POST,
            headers,
            query,
            req_host,
            peer_addr,
            is_tls,
            true,
            false,
            "pairing rejected",
        ) {
            Ok(v) => v,
            Err(resp) => return resp,
        };
        let online = tunnel.is_some();
        let claim_cookie = extract_cookie(headers, CLAIM_COOKIE_NAME);
        let now = self.now();

        let (grant_id, device_token) = {
            let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
            self.prune_locked(&mut guard, now);
            let Some(rec) =
                find_authorized_record(&guard.pairings, request_id, claim_cookie.as_deref())
            else {
                return write_error(headers, ErrorCode::PairingExpired, &[]);
            };
            if target_id != rec.server_device_id {
                return write_error(headers, ErrorCode::InvalidDeviceRouting, &[]);
            }
            let state = rec.state(now, online);
            if state == PairingStatus::Offline {
                return write_error(headers, ErrorCode::DeviceOffline, &[]);
            }
            if state != PairingStatus::Approved
                || rec.token_bytes.is_empty()
                || rec.grant_id.is_empty()
            {
                return write_error(headers, ErrorCode::PairingExpired, &[]);
            }
            let mut owned = guard.pairings.remove(request_id).expect("checked present");
            let grant_id = owned.grant_id.clone();
            let device_token = String::from_utf8_lossy(&owned.token_bytes).to_string();
            owned.wipe();
            (grant_id, device_token)
        };

        tracing::info!(
            serverDeviceId = %target_id,
            requestId = request_id,
            grantId = %grant_id,
            clientIP = %self.cfg.client_ip(peer_addr, headers),
            "pairing claimed"
        );
        let mut resp = write_json(
            StatusCode::OK,
            &ClaimPairingResponse {
                status: "claimed".to_string(),
                server_device_id: target_id.clone(),
                grant_id,
            },
        );
        resp.headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        self.append_cookie(
            &mut resp,
            peer_addr,
            is_tls,
            headers,
            CLAIM_COOKIE_NAME,
            "",
            -1,
        );
        self.append_cookie(
            &mut resp,
            peer_addr,
            is_tls,
            headers,
            &format!("{GRANT_COOKIE_PREFIX}{target_id}"),
            &device_token,
            GRANT_MAX_AGE_SECONDS as i64,
        );
        resp
    }
}

fn generate_pairing_tokens() -> Result<(String, String, String), ()> {
    let mut raw_id = [0u8; 16];
    getrandom::getrandom(&mut raw_id).map_err(|_| ())?;
    let code_num: u32 = OsRng.gen_range(0..1_000_000);
    let mut raw_claim = [0u8; 32];
    getrandom::getrandom(&mut raw_claim).map_err(|_| ())?;
    Ok((
        format!("pair_{}", hex::encode(raw_id)),
        format!("{code_num:06}"),
        URL_SAFE_NO_PAD.encode(raw_claim),
    ))
}
