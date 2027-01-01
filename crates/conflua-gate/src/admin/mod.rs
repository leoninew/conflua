//! Hidden read-only Gate device & version overview dashboard and JSON API.
//!
//! Disabled by default unless both `admin.path` (`CONFLUA_GATE_ADMIN_PATH`) and
//! `admin.token` (`CONFLUA_GATE_ADMIN_TOKEN`) are configured. Never linked from
//! public portal/docs/app routes and protected by constant-time token verification,
//! per-IP login rate limiting, same-origin POST checks, and `HttpOnly; SameSite=Strict`
//! session cookies.

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::header::{
    ALLOW, AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE, COOKIE, SET_COOKIE, WWW_AUTHENTICATE,
};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use conflua_protocol::{ErrorCode, CONTENT_TYPE_JSON};
use http_body_util::BodyExt;
use regex::bytes::Regex as BytesRegex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::config::GateConfig;
use crate::devices::{
    DeviceRecord, DeviceStore, DeviceStoreError, OverviewFilter, OverviewStatusFilter,
};
use crate::http_error::{request_id_for, write_error};
use crate::registry::{ActiveTunnelSnapshot, Registry};

const ADMIN_PAGE_HTML: &str = include_str!("page.html");
const ADMIN_SESSION_COOKIE: &str = "conflua_gate_admin";
const ADMIN_SESSION_TTL_SECS: i64 = 12 * 60 * 60;
const MAX_ADMIN_SESSIONS: usize = 64;
const LOGIN_RATE_WINDOW_SECS: i64 = 60;
const LOGIN_MAX_FAILED_ATTEMPTS: usize = 10;
const MAX_FAILED_IP_BUCKETS: usize = 4096;
const MAX_LOGIN_BODY_BYTES: usize = 4 * 1024;
const DEFAULT_OVERVIEW_LIMIT: usize = 100;
const MAX_OVERVIEW_LIMIT: usize = 500;
const UNKNOWN_LABEL: &str = "unknown";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminLoginRequest {
    token: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AdminErrorEnvelope {
    code: &'static str,
    error: &'static str,
    request_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminOverviewSummary {
    pub total_devices: usize,
    pub active_devices: usize,
    pub revoked_devices: usize,
    pub online_devices: usize,
    pub offline_devices: usize,
    pub unknown_version_online: usize,
    pub unknown_version_total: usize,
    pub total_active_streams: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminOverviewPagination {
    pub total: usize,
    pub limit: usize,
    pub offset: usize,
    pub has_more: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionBucket {
    pub version: String,
    pub online_count: usize,
    pub total_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformBucket {
    pub platform: String,
    pub arch: String,
    pub online_count: usize,
    pub total_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminDeviceView {
    pub server_device_id: String,
    pub status: String,
    pub online: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arch: Option<String>,
    pub generation: u64,
    pub active_streams: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connected_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_connected_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_disconnected_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminOverviewResponse {
    pub generated_at: DateTime<Utc>,
    pub gate_version: String,
    pub summary: AdminOverviewSummary,
    pub pagination: AdminOverviewPagination,
    pub versions: Vec<VersionBucket>,
    pub platforms: Vec<PlatformBucket>,
    pub devices: Vec<AdminDeviceView>,
}

struct OverviewQueryParams {
    filter: OverviewFilter,
    limit: usize,
    offset: usize,
}

struct AdminState {
    sessions: HashMap<String, DateTime<Utc>>,
    failed_attempts: HashMap<String, Vec<DateTime<Utc>>>,
}

pub struct AdminHandler {
    cfg: GateConfig,
    store: Arc<DeviceStore>,
    registry: Arc<Registry>,
    token_hash: [u8; 32],
    page_csp: String,
    state: Mutex<AdminState>,
}

impl AdminHandler {
    pub fn new(
        cfg: GateConfig,
        store: Arc<DeviceStore>,
        registry: Arc<Registry>,
    ) -> Option<Arc<Self>> {
        if !cfg.admin_enabled() {
            return None;
        }
        let digest = Sha256::digest(cfg.admin.token.trim().as_bytes());
        let mut token_hash = [0u8; 32];
        token_hash.copy_from_slice(&digest);
        let page_csp = compute_admin_page_csp(ADMIN_PAGE_HTML);
        Some(Arc::new(Self {
            cfg,
            store,
            registry,
            token_hash,
            page_csp,
            state: Mutex::new(AdminState {
                sessions: HashMap::new(),
                failed_attempts: HashMap::new(),
            }),
        }))
    }

    pub fn base_path(&self) -> &str {
        &self.cfg.admin.path
    }

    pub fn matches_path(&self, raw_path: &str) -> bool {
        match_admin_subpath(raw_path, self.cfg.admin.path.as_str()).is_some()
    }

    /// Handle a matched request under `<admin_path>` or `<admin_path>/*`.
    pub async fn handle(
        &self,
        raw_path: &str,
        raw_query: &str,
        req: Request<Body>,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
        req_host: &str,
    ) -> Response {
        let base = self.cfg.admin.path.as_str();
        let (parts, body) = req.into_parts();
        let Some(subpath) = match_admin_subpath(raw_path, base) else {
            return admin_error_response(
                &parts.headers,
                StatusCode::NOT_FOUND,
                "not_found",
                "Resource not found.",
                &[],
            );
        };

        match subpath {
            "" | "/" => self.handle_page(&parts.method, &parts.headers),
            "/api/login" => {
                self.handle_login(
                    &parts.method,
                    &parts.headers,
                    body,
                    peer_addr,
                    is_tls,
                    req_host,
                )
                .await
            }
            "/api/logout" => {
                self.handle_logout(&parts.method, &parts.headers, peer_addr, is_tls, req_host)
            }
            "/api/overview" => {
                self.handle_overview(&parts.method, &parts.headers, raw_query, peer_addr)
                    .await
            }
            _ => admin_error_response(
                &parts.headers,
                StatusCode::NOT_FOUND,
                "not_found",
                "Resource not found.",
                &[],
            ),
        }
    }

    fn handle_page(&self, method: &Method, headers: &HeaderMap) -> Response {
        if *method != Method::GET && *method != Method::HEAD {
            return admin_error_response(
                headers,
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "Method not allowed.",
                &[(ALLOW.as_str(), "GET, HEAD")],
            );
        }
        let body = if *method == Method::HEAD {
            Body::empty()
        } else {
            let now = Utc::now();
            let authenticated = extract_cookie(headers, ADMIN_SESSION_COOKIE)
                .is_some_and(|sid| self.verify_session(&sid, now));
            let html =
                ADMIN_PAGE_HTML.replace("__GATE_AUTH__", if authenticated { "1" } else { "0" });
            Body::from(html)
        };
        let mut resp = Response::new(body);
        *resp.status_mut() = StatusCode::OK;
        let hdrs = resp.headers_mut();
        hdrs.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        );
        apply_admin_security_headers(hdrs, Some(&self.page_csp));
        resp
    }

    async fn handle_login(
        &self,
        method: &Method,
        headers: &HeaderMap,
        body: Body,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
        req_host: &str,
    ) -> Response {
        if *method != Method::POST {
            return admin_error_response(
                headers,
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "Method not allowed.",
                &[(ALLOW.as_str(), "POST")],
            );
        }
        if !self
            .cfg
            .origin_allowed(peer_addr, is_tls, req_host, headers)
        {
            let mut resp = write_error(headers, ErrorCode::OriginForbidden, &[]);
            apply_admin_security_headers(resp.headers_mut(), None);
            return resp;
        }

        let client_ip = self.cfg.client_ip(peer_addr, headers);
        let now = Utc::now();
        if self.is_rate_limited(&client_ip, now) {
            return admin_error_response(
                headers,
                StatusCode::TOO_MANY_REQUESTS,
                "admin_rate_limited",
                "Too many failed login attempts; retry later.",
                &[("retry-after", "60")],
            );
        }

        let raw_bytes = match read_capped_body(body, MAX_LOGIN_BODY_BYTES).await {
            Ok(bytes) => bytes,
            Err(_) => {
                return admin_error_response(
                    headers,
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "Invalid login request payload.",
                    &[],
                );
            }
        };
        let parsed: AdminLoginRequest = match serde_json::from_slice(&raw_bytes) {
            Ok(v) => v,
            Err(_) => {
                return admin_error_response(
                    headers,
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "Invalid login request payload.",
                    &[],
                );
            }
        };

        if !self.verify_token(&parsed.token) {
            self.record_failed_attempt(&client_ip, now);
            tracing::warn!(clientIp = %client_ip, "gate admin login rejected");
            return admin_error_response(
                headers,
                StatusCode::UNAUTHORIZED,
                "admin_unauthorized",
                "Invalid administrator token.",
                &[],
            );
        }

        let Some(sid) = generate_session_id() else {
            return admin_error_response(
                headers,
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "Failed to allocate administrator session.",
                &[],
            );
        };

        {
            let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
            guard.failed_attempts.remove(&client_ip);
            prune_sessions_locked(&mut guard.sessions, now);
            while guard.sessions.len() >= MAX_ADMIN_SESSIONS {
                if let Some(oldest_key) = guard
                    .sessions
                    .iter()
                    .min_by_key(|(_, exp)| *exp)
                    .map(|(k, _)| k.clone())
                {
                    guard.sessions.remove(&oldest_key);
                } else {
                    break;
                }
            }
            guard.sessions.insert(
                sid.clone(),
                now + ChronoDuration::seconds(ADMIN_SESSION_TTL_SECS),
            );
        }

        tracing::info!(clientIp = %client_ip, "gate admin session created");

        let secure = self.cfg.is_secure_request(peer_addr, is_tls, headers);
        let cookie =
            build_session_cookie(&self.cfg.admin.path, &sid, ADMIN_SESSION_TTL_SECS, secure);
        let mut resp = admin_json_response(
            StatusCode::OK,
            &serde_json::json!({ "authenticated": true }),
        );
        if let Ok(val) = HeaderValue::from_str(&cookie) {
            resp.headers_mut().insert(SET_COOKIE, val);
        }
        resp
    }

    fn handle_logout(
        &self,
        method: &Method,
        headers: &HeaderMap,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
        req_host: &str,
    ) -> Response {
        if *method != Method::POST {
            return admin_error_response(
                headers,
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "Method not allowed.",
                &[(ALLOW.as_str(), "POST")],
            );
        }
        if !self
            .cfg
            .origin_allowed(peer_addr, is_tls, req_host, headers)
        {
            let mut resp = write_error(headers, ErrorCode::OriginForbidden, &[]);
            apply_admin_security_headers(resp.headers_mut(), None);
            return resp;
        }
        if let Some(sid) = extract_cookie(headers, ADMIN_SESSION_COOKIE) {
            let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
            guard.sessions.remove(&sid);
        }
        let secure = self.cfg.is_secure_request(peer_addr, is_tls, headers);
        let clear_cookie = build_session_cookie(&self.cfg.admin.path, "", 0, secure);
        let mut resp = admin_json_response(
            StatusCode::OK,
            &serde_json::json!({ "authenticated": false }),
        );
        if let Ok(val) = HeaderValue::from_str(&clear_cookie) {
            resp.headers_mut().insert(SET_COOKIE, val);
        }
        resp
    }

    async fn handle_overview(
        &self,
        method: &Method,
        headers: &HeaderMap,
        raw_query: &str,
        peer_addr: Option<SocketAddr>,
    ) -> Response {
        if *method != Method::GET {
            return admin_error_response(
                headers,
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "Method not allowed.",
                &[(ALLOW.as_str(), "GET")],
            );
        }

        let now = Utc::now();
        let client_ip = self.cfg.client_ip(peer_addr, headers);

        let authorized = if let Some(bearer) = extract_bearer_token(headers) {
            if self.is_rate_limited(&client_ip, now) {
                return admin_error_response(
                    headers,
                    StatusCode::TOO_MANY_REQUESTS,
                    "admin_rate_limited",
                    "Too many failed authentication attempts; retry later.",
                    &[("retry-after", "60")],
                );
            }
            if self.verify_token(&bearer) {
                let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
                guard.failed_attempts.remove(&client_ip);
                true
            } else {
                self.record_failed_attempt(&client_ip, now);
                tracing::warn!(clientIp = %client_ip, "gate admin bearer auth rejected");
                false
            }
        } else if let Some(sid) = extract_cookie(headers, ADMIN_SESSION_COOKIE) {
            self.verify_session(&sid, now)
        } else {
            false
        };

        if !authorized {
            return admin_error_response(
                headers,
                StatusCode::UNAUTHORIZED,
                "admin_unauthorized",
                "Administrator authentication required.",
                &[(WWW_AUTHENTICATE.as_str(), "Bearer")],
            );
        }

        let params = parse_overview_query(raw_query);
        match self.build_overview(now, params).await {
            Ok(payload) => admin_json_response(StatusCode::OK, &payload),
            Err(err) => {
                tracing::error!(error = %err, "build gate admin overview failed");
                admin_error_response(
                    headers,
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    "Failed to query device overview.",
                    &[],
                )
            }
        }
    }

    async fn build_overview(
        &self,
        now: DateTime<Utc>,
        params: OverviewQueryParams,
    ) -> Result<AdminOverviewResponse, DeviceStoreError> {
        let agg = self.store.aggregate_overview().await?;

        // Active live tunnels from Registry (filtering out any revoked IDs via O(1) active set),
        // hydrated once with SQLite records so summary, buckets, filters, and rows share identical
        // effective metadata even when a previously versioned device reconnects from an older client.
        let active_snaps: Vec<ActiveTunnelSnapshot> = self
            .registry
            .active_snapshots()
            .into_iter()
            .filter(|snap| self.store.has_active_device(&snap.server_device_id))
            .collect();

        let online_ids: Vec<String> = active_snaps
            .iter()
            .map(|snap| snap.server_device_id.clone())
            .collect();
        let mut online_records = self.store.fetch_records_by_ids(&online_ids).await?;

        let mut online_devices_effective: Vec<EffectiveOnlineDevice> =
            Vec::with_capacity(active_snaps.len());
        let mut online_version_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut online_platform_counts: BTreeMap<(String, String), usize> = BTreeMap::new();
        let mut unknown_version_online = 0usize;
        let mut total_active_streams = 0usize;

        for snap in active_snaps {
            let record = online_records.remove(&snap.server_device_id);
            let app_version = snap
                .app_version
                .clone()
                .or_else(|| record.as_ref().and_then(|r| r.last_app_version.clone()));
            let platform = snap
                .platform
                .clone()
                .or_else(|| record.as_ref().and_then(|r| r.last_platform.clone()));
            let arch = snap
                .arch
                .clone()
                .or_else(|| record.as_ref().and_then(|r| r.last_arch.clone()));

            total_active_streams += snap.active_streams;
            if app_version.is_none() {
                unknown_version_online += 1;
            }
            let ver_key = app_version
                .clone()
                .unwrap_or_else(|| UNKNOWN_LABEL.to_string());
            *online_version_counts.entry(ver_key).or_insert(0) += 1;

            let plat_key = (
                platform
                    .clone()
                    .unwrap_or_else(|| UNKNOWN_LABEL.to_string()),
                arch.clone().unwrap_or_else(|| UNKNOWN_LABEL.to_string()),
            );
            *online_platform_counts.entry(plat_key).or_insert(0) += 1;

            online_devices_effective.push(EffectiveOnlineDevice {
                snap,
                record,
                app_version,
                platform,
                arch,
            });
        }

        // Merge SQL GROUP BY totals with live online counts.
        let mut version_map: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for (ver, total) in agg.version_totals {
            version_map.entry(ver).or_insert((0, 0)).1 = total;
        }
        for (ver, online) in online_version_counts {
            let entry = version_map.entry(ver).or_insert((0, 0));
            entry.0 = online;
            if entry.1 < online {
                entry.1 = online;
            }
        }
        let mut versions: Vec<VersionBucket> = version_map
            .into_iter()
            .map(|(version, (online_count, total_count))| VersionBucket {
                version,
                online_count,
                total_count,
            })
            .collect();
        versions.sort_by(|a, b| {
            (a.version == UNKNOWN_LABEL)
                .cmp(&(b.version == UNKNOWN_LABEL))
                .then_with(|| b.online_count.cmp(&a.online_count))
                .then_with(|| b.total_count.cmp(&a.total_count))
                .then_with(|| b.version.cmp(&a.version))
        });

        let mut platform_map: BTreeMap<(String, String), (usize, usize)> = BTreeMap::new();
        for (key, total) in agg.platform_totals {
            platform_map.entry(key).or_insert((0, 0)).1 = total;
        }
        for (key, online) in online_platform_counts {
            let entry = platform_map.entry(key).or_insert((0, 0));
            entry.0 = online;
            if entry.1 < online {
                entry.1 = online;
            }
        }
        let mut platforms: Vec<PlatformBucket> = platform_map
            .into_iter()
            .map(
                |((platform, arch), (online_count, total_count))| PlatformBucket {
                    platform,
                    arch,
                    online_count,
                    total_count,
                },
            )
            .collect();
        platforms.sort_by(|a, b| {
            (a.platform == UNKNOWN_LABEL)
                .cmp(&(b.platform == UNKNOWN_LABEL))
                .then_with(|| b.online_count.cmp(&a.online_count))
                .then_with(|| b.total_count.cmp(&a.total_count))
                .then_with(|| a.platform.cmp(&b.platform))
                .then_with(|| a.arch.cmp(&b.arch))
        });

        // Two-part exact SQL-pushed pagination: matching live online tunnels first, then SQL page.
        let mut matching_online: Vec<&EffectiveOnlineDevice> = if matches!(
            params.filter.status,
            OverviewStatusFilter::Offline | OverviewStatusFilter::Revoked
        ) {
            Vec::new()
        } else {
            online_devices_effective
                .iter()
                .filter(|dev| effective_online_matches_filter(dev, &params.filter))
                .collect()
        };
        matching_online.sort_by(|a, b| {
            b.snap
                .connected_at
                .cmp(&a.snap.connected_at)
                .then_with(|| a.snap.server_device_id.cmp(&b.snap.server_device_id))
        });

        let (filtered_total, devices) = match params.filter.status {
            OverviewStatusFilter::Online => {
                let total = matching_online.len();
                let start = params.offset.min(total);
                let end = params.offset.saturating_add(params.limit).min(total);
                let views = matching_online[start..end]
                    .iter()
                    .map(|dev| effective_online_to_view(dev))
                    .collect();
                (total, views)
            }
            OverviewStatusFilter::Offline | OverviewStatusFilter::Revoked => {
                let exclude: &[String] = if params.filter.status == OverviewStatusFilter::Offline {
                    &online_ids
                } else {
                    &[]
                };
                let page = self
                    .store
                    .query_filtered_page(&params.filter, exclude, params.limit, params.offset)
                    .await?;
                let views = page
                    .records
                    .into_iter()
                    .map(record_to_offline_view)
                    .collect();
                (page.total, views)
            }
            OverviewStatusFilter::All | OverviewStatusFilter::Unknown => {
                let online_total = matching_online.len();
                let start = params.offset.min(online_total);
                let end = params.offset.saturating_add(params.limit).min(online_total);
                let mut views: Vec<AdminDeviceView> = matching_online[start..end]
                    .iter()
                    .map(|dev| effective_online_to_view(dev))
                    .collect();

                let remaining_limit = params.limit.saturating_sub(views.len());
                let sql_offset = params.offset.saturating_sub(online_total);
                let sql_page = self
                    .store
                    .query_filtered_page(&params.filter, &online_ids, remaining_limit, sql_offset)
                    .await?;
                views.extend(sql_page.records.into_iter().map(record_to_offline_view));
                (online_total + sql_page.total, views)
            }
        };

        let online_devices = online_devices_effective.len();
        let active_devices = agg.active_devices.max(online_devices);
        let offline_devices = active_devices.saturating_sub(online_devices);
        let total_devices = agg.total_devices.max(active_devices + agg.revoked_devices);
        let has_more = params.offset.saturating_add(devices.len()) < filtered_total;

        Ok(AdminOverviewResponse {
            generated_at: now,
            gate_version: env!("CARGO_PKG_VERSION").to_string(),
            summary: AdminOverviewSummary {
                total_devices,
                active_devices,
                revoked_devices: agg.revoked_devices,
                online_devices,
                offline_devices,
                unknown_version_online,
                unknown_version_total: agg.unknown_version_total.max(unknown_version_online),
                total_active_streams,
            },
            pagination: AdminOverviewPagination {
                total: filtered_total,
                limit: params.limit,
                offset: params.offset,
                has_more,
            },
            versions,
            platforms,
            devices,
        })
    }

    fn verify_token(&self, candidate: &str) -> bool {
        let trimmed = candidate.trim();
        let digest = Sha256::digest(trimmed.as_bytes());
        bool::from(digest.as_slice().ct_eq(&self.token_hash))
    }

    fn verify_session(&self, sid: &str, now: DateTime<Utc>) -> bool {
        let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
        prune_sessions_locked(&mut guard.sessions, now);
        guard.sessions.get(sid).is_some_and(|exp| *exp > now)
    }

    fn is_rate_limited(&self, client_ip: &str, now: DateTime<Utc>) -> bool {
        let cutoff = now - ChronoDuration::seconds(LOGIN_RATE_WINDOW_SECS);
        let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let Some(entries) = guard.failed_attempts.get_mut(client_ip) else {
            return false;
        };
        entries.retain(|ts| *ts > cutoff);
        let limited = entries.len() >= LOGIN_MAX_FAILED_ATTEMPTS;
        if entries.is_empty() {
            guard.failed_attempts.remove(client_ip);
        }
        limited
    }

    fn record_failed_attempt(&self, client_ip: &str, now: DateTime<Utc>) {
        let cutoff = now - ChronoDuration::seconds(LOGIN_RATE_WINDOW_SECS);
        let mut guard = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if guard.failed_attempts.len() >= MAX_FAILED_IP_BUCKETS
            && !guard.failed_attempts.contains_key(client_ip)
        {
            guard.failed_attempts.retain(|_, entries| {
                entries.retain(|ts| *ts > cutoff);
                !entries.is_empty()
            });
            while guard.failed_attempts.len() >= MAX_FAILED_IP_BUCKETS {
                let oldest_ip = guard
                    .failed_attempts
                    .iter()
                    .filter_map(|(ip, entries)| entries.last().map(|ts| (*ts, ip.clone())))
                    .min_by_key(|(ts, _)| *ts)
                    .map(|(_, ip)| ip);
                let Some(ip) = oldest_ip else {
                    break;
                };
                guard.failed_attempts.remove(&ip);
            }
        }
        let entries = guard
            .failed_attempts
            .entry(client_ip.to_string())
            .or_default();
        entries.retain(|ts| *ts > cutoff);
        entries.push(now);
    }
}

struct EffectiveOnlineDevice {
    snap: ActiveTunnelSnapshot,
    record: Option<DeviceRecord>,
    app_version: Option<String>,
    platform: Option<String>,
    arch: Option<String>,
}

fn effective_online_matches_filter(dev: &EffectiveOnlineDevice, filter: &OverviewFilter) -> bool {
    if filter.status == OverviewStatusFilter::Unknown && dev.app_version.is_some() {
        return false;
    }
    if let Some(ref ver) = filter.version {
        let actual = dev.app_version.as_deref().unwrap_or(UNKNOWN_LABEL);
        if actual != ver {
            return false;
        }
    }
    if let Some(ref plat) = filter.platform {
        let actual = dev.platform.as_deref().unwrap_or(UNKNOWN_LABEL);
        if actual != plat {
            return false;
        }
    }
    if let Some(ref arch) = filter.arch {
        let actual = dev.arch.as_deref().unwrap_or(UNKNOWN_LABEL);
        if actual != arch {
            return false;
        }
    }
    if let Some(ref q) = filter.query {
        let needle = q.trim().to_lowercase();
        if !needle.is_empty() && !dev.snap.server_device_id.to_lowercase().contains(&needle) {
            return false;
        }
    }
    true
}

fn effective_online_to_view(dev: &EffectiveOnlineDevice) -> AdminDeviceView {
    AdminDeviceView {
        server_device_id: dev.snap.server_device_id.clone(),
        status: "active".to_string(),
        online: true,
        app_version: dev.app_version.clone(),
        platform: dev.platform.clone(),
        arch: dev.arch.clone(),
        generation: dev.snap.generation,
        active_streams: dev.snap.active_streams,
        connected_at: Some(dev.snap.connected_at),
        last_connected_at: Some(dev.snap.connected_at),
        last_disconnected_at: dev.record.as_ref().and_then(|r| r.last_disconnected_at),
        created_at: dev.record.as_ref().map(|r| r.created_at),
        updated_at: dev.record.as_ref().map(|r| r.updated_at),
        revoked_at: None,
    }
}

fn record_to_offline_view(rec: DeviceRecord) -> AdminDeviceView {
    AdminDeviceView {
        server_device_id: rec.server_device_id,
        status: if rec.revoked {
            "revoked".to_string()
        } else {
            "active".to_string()
        },
        online: false,
        app_version: rec.last_app_version,
        platform: rec.last_platform,
        arch: rec.last_arch,
        generation: 0,
        active_streams: 0,
        connected_at: None,
        last_connected_at: rec.last_connected_at,
        last_disconnected_at: rec.last_disconnected_at,
        created_at: Some(rec.created_at),
        updated_at: Some(rec.updated_at),
        revoked_at: rec.revoked_at,
    }
}

fn parse_overview_query(raw_query: &str) -> OverviewQueryParams {
    let mut filter = OverviewFilter::default();
    let mut limit = DEFAULT_OVERVIEW_LIMIT;
    let mut offset = 0usize;

    for (k, v) in url::form_urlencoded::parse(raw_query.as_bytes()) {
        let val = v.trim();
        match k.as_ref() {
            "status" => filter.status = OverviewStatusFilter::parse(Some(val)),
            "version" if !val.is_empty() => filter.version = Some(val.to_string()),
            "platform" if !val.is_empty() => filter.platform = Some(val.to_string()),
            "arch" if !val.is_empty() => filter.arch = Some(val.to_string()),
            "q" if !val.is_empty() => filter.query = Some(val.to_string()),
            "limit" => {
                if let Ok(parsed) = val.parse::<usize>() {
                    limit = parsed.clamp(1, MAX_OVERVIEW_LIMIT);
                }
            }
            "offset" => {
                if let Ok(parsed) = val.parse::<usize>() {
                    offset = parsed;
                }
            }
            _ => {}
        }
    }

    OverviewQueryParams {
        filter,
        limit,
        offset,
    }
}

fn match_admin_subpath<'a>(raw_path: &'a str, base: &str) -> Option<&'a str> {
    if raw_path == base {
        return Some("");
    }
    let rest = raw_path.strip_prefix(base)?;
    if rest.starts_with('/') {
        Some(rest)
    } else {
        None
    }
}

fn prune_sessions_locked(sessions: &mut HashMap<String, DateTime<Utc>>, now: DateTime<Utc>) {
    sessions.retain(|_, exp| *exp > now);
}

fn generate_session_id() -> Option<String> {
    let mut raw = [0u8; 32];
    getrandom::getrandom(&mut raw).ok()?;
    Some(hex::encode(raw))
}

fn build_session_cookie(path: &str, value: &str, max_age: i64, secure: bool) -> String {
    let mut cookie = format!(
        "{ADMIN_SESSION_COOKIE}={value}; Path={path}; HttpOnly; SameSite=Strict; Max-Age={max_age}"
    );
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    for raw in headers.get_all(COOKIE) {
        let Ok(text) = raw.to_str() else {
            continue;
        };
        for part in text.split(';') {
            let trimmed = part.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim() == name {
                    let val = v.trim();
                    if !val.is_empty() {
                        return Some(val.to_string());
                    }
                }
            }
        }
    }
    None
}

fn extract_bearer_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(AUTHORIZATION)?.to_str().ok()?.trim();
    let (scheme, token) = raw.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let trimmed = token.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

async fn read_capped_body(body: Body, max_bytes: usize) -> Result<Vec<u8>, ()> {
    let mut collected = Vec::new();
    let mut stream = body;
    while let Some(frame_res) = stream.frame().await {
        let frame = frame_res.map_err(|_| ())?;
        if let Some(chunk) = frame.data_ref() {
            if collected.len().saturating_add(chunk.len()) > max_bytes {
                return Err(());
            }
            collected.extend_from_slice(chunk);
        }
    }
    Ok(collected)
}

fn compute_admin_page_csp(html: &str) -> String {
    let script_re = BytesRegex::new(r"(?is)<script[^>]*>(.*?)</script>").expect("script regex");
    let mut hashes = Vec::new();
    for caps in script_re.captures_iter(html.as_bytes()) {
        if let Some(body) = caps.get(1) {
            if !body.as_bytes().is_empty() {
                let sum = Sha256::digest(body.as_bytes());
                hashes.push(format!("'sha256-{}'", STANDARD.encode(sum)));
            }
        }
    }
    let script_src = if hashes.is_empty() {
        "script-src 'none'".to_string()
    } else {
        format!("script-src {}", hashes.join(" "))
    };
    [
        "default-src 'self'",
        &script_src,
        "style-src 'unsafe-inline'",
        "img-src 'self' data:",
        "font-src 'self' data:",
        "connect-src 'self'",
        "object-src 'none'",
        "base-uri 'none'",
        "form-action 'self'",
        "frame-ancestors 'none'",
    ]
    .join("; ")
}

fn apply_admin_security_headers(headers: &mut HeaderMap, csp: Option<&str>) {
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        HeaderName::from_static("x-robots-tag"),
        HeaderValue::from_static("noindex, nofollow"),
    );
    headers.insert(
        HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static("DENY"),
    );
    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    );
    if let Some(csp_val) = csp {
        if let Ok(val) = HeaderValue::from_str(csp_val) {
            headers.insert(HeaderName::from_static("content-security-policy"), val);
        }
    }
}

fn admin_json_response<T: Serialize>(status: StatusCode, payload: &T) -> Response {
    let mut raw = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    raw.push(b'\n');
    let mut resp = (status, raw).into_response();
    let hdrs = resp.headers_mut();
    hdrs.insert(CONTENT_TYPE, HeaderValue::from_static(CONTENT_TYPE_JSON));
    apply_admin_security_headers(hdrs, None);
    resp
}

fn admin_error_response(
    req_headers: &HeaderMap,
    status: StatusCode,
    code: &'static str,
    error: &'static str,
    extra_headers: &[(&str, &str)],
) -> Response {
    let request_id = request_id_for(req_headers);
    let body = AdminErrorEnvelope {
        code,
        error,
        request_id: request_id.clone(),
    };
    let mut resp = admin_json_response(status, &body);
    let hdrs = resp.headers_mut();
    if let Ok(val) = HeaderValue::from_str(&request_id) {
        hdrs.insert(HeaderName::from_static("x-request-id"), val);
    }
    for &(name, value) in extra_headers {
        if let (Ok(hn), Ok(hv)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(value),
        ) {
            hdrs.insert(hn, hv);
        }
    }
    resp
}
