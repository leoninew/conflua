//! Silent device authentication HTTP handlers (`/gate/auth/challenge` and `/gate/auth/exchange`).

use std::net::SocketAddr;

use axum::body::Body;
use axum::http::header::CACHE_CONTROL;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::Response;
use conflua_protocol::{
    is_valid_client_device_id, DeviceAuthChallengeResponse, DeviceAuthExchangeResponse, ErrorCode,
    GRANT_COOKIE_PREFIX, GRANT_MAX_AGE_SECONDS,
};

use crate::http_error::{write_error, write_json};
use crate::pairing::{parse_required_string_field, read_json_object, Broker};
use crate::registry::StreamError;

const MAX_DEVICE_AUTH_JSON_BYTES: usize = 16 * 1024;

impl Broker {
    #[allow(clippy::too_many_arguments)]
    pub async fn handle_device_auth_challenge(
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
            "device auth challenge rejected",
        ) {
            Ok(v) => v,
            Err(resp) => return resp,
        };
        let Some(tunnel) = tunnel_opt else {
            return write_error(headers, ErrorCode::DeviceOffline, &[]);
        };

        let Ok(Some(raw_map)) = read_json_object(body, MAX_DEVICE_AUTH_JSON_BYTES, false).await
        else {
            return write_error(headers, ErrorCode::InvalidDeviceAuth, &[]);
        };
        let Ok(client_device_id) = parse_required_string_field(&raw_map, "clientDeviceId", 64)
        else {
            return write_error(headers, ErrorCode::InvalidDeviceAuth, &[]);
        };
        if !is_valid_client_device_id(&client_device_id) {
            return write_error(headers, ErrorCode::InvalidDeviceAuth, &[]);
        }

        let client_ip = self.cfg.client_ip(peer_addr, headers);
        if !self.allow_auth_challenge_attempt(&client_ip, self.now()) {
            tracing::warn!(
                serverDeviceId = %server_device_id,
                clientIP = %client_ip,
                "device auth challenge rate limited"
            );
            return write_error(
                headers,
                ErrorCode::PairingRateLimited,
                &[("Retry-After", "30")],
            );
        }

        let res = match tunnel
            .request_device_auth_challenge(&client_device_id, "gate", self.cfg.upstream_timeout)
            .await
        {
            Ok(r) => r,
            Err(StreamError::InstanceOffline) => {
                return write_error(headers, ErrorCode::DeviceOffline, &[]);
            }
            Err(_) => return write_error(headers, ErrorCode::UpstreamTimeout, &[]),
        };

        if !res.ok {
            return write_device_auth_error(
                headers,
                res.error_code.as_deref().unwrap_or(""),
                ErrorCode::DeviceNotTrusted,
            );
        }

        let challenge_id = res.challenge_id.unwrap_or_default();
        let nonce = res.nonce.unwrap_or_default();
        let expires_at = res.expires_at.unwrap_or_default();
        let resp_server_id = res.server_device_id.unwrap_or_default();
        if challenge_id.is_empty()
            || nonce.is_empty()
            || expires_at.is_empty()
            || (!resp_server_id.is_empty() && resp_server_id != server_device_id)
        {
            return write_error(headers, ErrorCode::UpstreamTimeout, &[]);
        }

        let mut resp = write_json(
            StatusCode::OK,
            &DeviceAuthChallengeResponse {
                challenge_id,
                nonce,
                server_device_id,
                expires_at,
            },
        );
        resp.headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        resp
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn handle_device_auth_exchange(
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
            "device auth exchange rejected",
        ) {
            Ok(v) => v,
            Err(resp) => return resp,
        };
        let Some(tunnel) = tunnel_opt else {
            return write_error(headers, ErrorCode::DeviceOffline, &[]);
        };

        let Ok(Some(raw_map)) = read_json_object(body, MAX_DEVICE_AUTH_JSON_BYTES, false).await
        else {
            return write_error(headers, ErrorCode::InvalidDeviceAuth, &[]);
        };
        let Ok(challenge_id) = parse_required_string_field(&raw_map, "challengeId", 128) else {
            return write_error(headers, ErrorCode::InvalidDeviceAuth, &[]);
        };
        let Ok(client_device_id) = parse_required_string_field(&raw_map, "clientDeviceId", 64)
        else {
            return write_error(headers, ErrorCode::InvalidDeviceAuth, &[]);
        };
        if !is_valid_client_device_id(&client_device_id) {
            return write_error(headers, ErrorCode::InvalidDeviceAuth, &[]);
        }
        let Ok(signature) = parse_required_string_field(&raw_map, "signature", 2048) else {
            return write_error(headers, ErrorCode::InvalidDeviceAuth, &[]);
        };

        let client_ip = self.cfg.client_ip(peer_addr, headers);
        if !self.allow_auth_exchange_attempt(&client_ip, self.now()) {
            tracing::warn!(
                serverDeviceId = %server_device_id,
                clientIP = %client_ip,
                "device auth exchange rate limited"
            );
            return write_error(
                headers,
                ErrorCode::PairingRateLimited,
                &[("Retry-After", "30")],
            );
        }

        let res = match tunnel
            .request_device_auth_exchange(
                &challenge_id,
                &client_device_id,
                &signature,
                "gate",
                self.cfg.upstream_timeout,
            )
            .await
        {
            Ok(r) => r,
            Err(StreamError::InstanceOffline) => {
                return write_error(headers, ErrorCode::DeviceOffline, &[]);
            }
            Err(_) => return write_error(headers, ErrorCode::UpstreamTimeout, &[]),
        };

        if !res.ok {
            return write_device_auth_error(
                headers,
                res.error_code.as_deref().unwrap_or(""),
                ErrorCode::InvalidDeviceSignature,
            );
        }

        let grant_id = res.grant_id.unwrap_or_default();
        let device_token = res.device_token.unwrap_or_default();
        let resp_server_id = res.server_device_id.unwrap_or_default();
        if grant_id.is_empty()
            || device_token.is_empty()
            || (!resp_server_id.is_empty() && resp_server_id != server_device_id)
        {
            return write_error(headers, ErrorCode::UpstreamTimeout, &[]);
        }

        tracing::info!(
            serverDeviceId = %server_device_id,
            clientDeviceId = %client_device_id,
            grantId = %grant_id,
            clientIP = %client_ip,
            "device auth exchanged"
        );
        let mut resp = write_json(
            StatusCode::OK,
            &DeviceAuthExchangeResponse {
                status: "authorized".to_string(),
                server_device_id: server_device_id.clone(),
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
            &format!("{GRANT_COOKIE_PREFIX}{server_device_id}"),
            &device_token,
            GRANT_MAX_AGE_SECONDS as i64,
        );
        resp
    }
}

fn write_device_auth_error(headers: &HeaderMap, raw_code: &str, fallback: ErrorCode) -> Response {
    let trimmed = raw_code.trim();
    if trimmed == ErrorCode::PairingRateLimited.as_str() {
        return write_error(
            headers,
            ErrorCode::PairingRateLimited,
            &[("Retry-After", "30")],
        );
    }
    let code = ErrorCode::parse(trimmed).unwrap_or(fallback);
    write_error(headers, code, &[])
}
