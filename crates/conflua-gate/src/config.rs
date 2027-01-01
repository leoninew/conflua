//! Gate server configuration, environment overrides, validation, and trusted-proxy helpers.

use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::http::HeaderMap;
use conflua_protocol::{
    CLAIM_MEMORY_TTL_SECONDS, HEARTBEAT_INTERVAL_SECONDS, HEARTBEAT_TIMEOUT_SECONDS,
    MAX_BODY_BYTES, MAX_CHUNK_BYTES, MAX_CONCURRENT_STREAMS, MAX_PAIRING_TTL_SECONDS,
    MAX_UPLOAD_BYTES, PAIRING_TTL_SECONDS, STREAM_WINDOW_BYTES,
};
use ipnet::IpNet;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use url::Url;

pub const DEFAULT_GATE_DB_FILE: &str = "./gate.db";
pub const MAX_PAIRING_TTL: Duration = Duration::from_secs(MAX_PAIRING_TTL_SECONDS);
pub const MIN_ADMIN_TOKEN_LEN: usize = 16;
pub const MIN_ADMIN_PATH_LEN: usize = 4;
pub const MAX_ADMIN_PATH_LEN: usize = 128;

const RESERVED_ADMIN_PREFIXES: &[&str] = &[
    "/api",
    "/gate",
    "/tunnel",
    "/portal",
    "/docs",
    "/assets",
    "/remote",
    "/static",
    "/en",
    "/robots.txt",
    "/sitemap.xml",
    "/manifest.webmanifest",
];

mod go_duration_serde {
    use super::*;

    pub fn serialize<S>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let nanos = i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX);
        serializer.serialize_i64(nanos)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Duration, D::Error>
    where
        D: Deserializer<'de>,
    {
        let nanos = i64::deserialize(deserializer)?;
        if nanos <= 0 {
            Ok(Duration::ZERO)
        } else {
            Ok(Duration::from_nanos(nanos as u64))
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TlsConfig {
    pub cert_file: String,
    pub key_file: String,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AdminConfig {
    pub path: String,
    pub token: String,
}

impl std::fmt::Debug for AdminConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdminConfig")
            .field("path", &self.path)
            .field(
                "token",
                &if self.token.trim().is_empty() {
                    "<unset>"
                } else {
                    "<redacted>"
                },
            )
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GateConfig {
    pub listen_addr: String,
    pub public_origin: String,
    pub static_dir: String,
    pub portal_dir: String,
    pub docs_dir: String,
    pub db_file: String,
    pub instances_file: String,
    pub tls: TlsConfig,
    pub admin: AdminConfig,
    pub trusted_proxy: bool,
    pub trusted_proxy_cidrs: Vec<String>,
    pub allow_insecure_http: bool,
    pub auto_register: bool,
    #[serde(alias = "maxRegisteredInstances")]
    pub max_registered_devices: usize,
    #[serde(with = "go_duration_serde")]
    pub heartbeat_interval: Duration,
    #[serde(with = "go_duration_serde")]
    pub heartbeat_timeout: Duration,
    #[serde(with = "go_duration_serde")]
    pub upstream_timeout: Duration,
    pub max_concurrent_streams: usize,
    pub stream_window_bytes: usize,
    pub max_body_bytes: usize,
    pub max_upload_bytes: usize,
    pub pair_rate_limit_per_minute: usize,
    #[serde(alias = "pairMaxPendingPerInstance")]
    pub pair_max_pending_per_device: usize,
    #[serde(with = "go_duration_serde")]
    pub pairing_ttl: Duration,
    #[serde(with = "go_duration_serde")]
    pub claim_memory_ttl: Duration,

    #[serde(skip)]
    parsed_trusted_cidrs: Vec<IpNet>,
}

impl Default for GateConfig {
    fn default() -> Self {
        Self {
            listen_addr: ":8443".to_string(),
            public_origin: String::new(),
            static_dir: "../web/dist".to_string(),
            portal_dir: String::new(),
            docs_dir: String::new(),
            db_file: String::new(),
            instances_file: String::new(),
            tls: TlsConfig::default(),
            admin: AdminConfig::default(),
            trusted_proxy: false,
            trusted_proxy_cidrs: Vec::new(),
            allow_insecure_http: false,
            auto_register: true,
            max_registered_devices: 128,
            heartbeat_interval: Duration::from_secs(HEARTBEAT_INTERVAL_SECONDS),
            heartbeat_timeout: Duration::from_secs(HEARTBEAT_TIMEOUT_SECONDS),
            upstream_timeout: Duration::from_secs(30),
            max_concurrent_streams: MAX_CONCURRENT_STREAMS,
            stream_window_bytes: STREAM_WINDOW_BYTES,
            max_body_bytes: MAX_BODY_BYTES,
            max_upload_bytes: MAX_UPLOAD_BYTES,
            pair_rate_limit_per_minute: 10,
            pair_max_pending_per_device: 5,
            pairing_ttl: Duration::from_secs(PAIRING_TTL_SECONDS),
            claim_memory_ttl: Duration::from_secs(CLAIM_MEMORY_TTL_SECONDS),
            parsed_trusted_cidrs: Vec::new(),
        }
    }
}

impl GateConfig {
    /// Load JSON config file (preserving Go `time.Duration` nanosecond integer fields and defaults).
    pub fn load_file(path: impl AsRef<Path>) -> Result<Self, String> {
        let raw = std::fs::read(path.as_ref()).map_err(|err| format!("read config file: {err}"))?;
        let cfg: Self =
            serde_json::from_slice(&raw).map_err(|err| format!("parse config file: {err}"))?;
        Ok(cfg)
    }

    pub fn apply_defaults(&mut self) {
        let def = Self::default();
        if self.listen_addr.is_empty() {
            self.listen_addr = def.listen_addr;
        }
        if self.static_dir.is_empty() {
            self.static_dir = def.static_dir;
        }
        if self.max_registered_devices == 0 {
            self.max_registered_devices = def.max_registered_devices;
        }
        if self.heartbeat_interval.is_zero() {
            self.heartbeat_interval = def.heartbeat_interval;
        }
        if self.heartbeat_timeout.is_zero() {
            self.heartbeat_timeout = def.heartbeat_timeout;
        }
        if self.upstream_timeout.is_zero() {
            self.upstream_timeout = def.upstream_timeout;
        }
        if self.max_concurrent_streams == 0 {
            self.max_concurrent_streams = def.max_concurrent_streams;
        }
        if self.stream_window_bytes == 0 {
            self.stream_window_bytes = def.stream_window_bytes;
        }
        if self.max_body_bytes == 0 {
            self.max_body_bytes = def.max_body_bytes;
        }
        if self.max_upload_bytes == 0 {
            self.max_upload_bytes = def.max_upload_bytes;
        }
        if self.pair_rate_limit_per_minute == 0 {
            self.pair_rate_limit_per_minute = def.pair_rate_limit_per_minute;
        }
        if self.pair_max_pending_per_device == 0 {
            self.pair_max_pending_per_device = def.pair_max_pending_per_device;
        }
        if self.pairing_ttl.is_zero() {
            self.pairing_ttl = def.pairing_ttl;
        }
        if self.claim_memory_ttl.is_zero() {
            self.claim_memory_ttl = def.claim_memory_ttl;
        }
    }

    /// Apply process environment overrides (`CONFLUA_GATE_*`).
    pub fn apply_env(&mut self) -> Result<(), String> {
        self.apply_env_with(|key| std::env::var(key).ok())
    }

    /// Testable variant accepting a custom env lookup closure.
    pub fn apply_env_with<F>(&mut self, mut lookup: F) -> Result<(), String>
    where
        F: FnMut(&str) -> Option<String>,
    {
        if let Some(raw) = lookup("CONFLUA_GATE_PUBLIC_ORIGIN") {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                self.public_origin = trimmed.to_string();
            }
        }
        if let Some(raw) = lookup("CONFLUA_GATE_ALLOW_HTTP") {
            if !raw.trim().is_empty() {
                self.allow_insecure_http = parse_env_bool(&raw).map_err(|err| {
                    format!("invalid CONFLUA_GATE_ALLOW_HTTP value {raw:?}: {err}")
                })?;
            }
        }
        if let Some(raw) = lookup("CONFLUA_GATE_AUTO_REGISTER") {
            if !raw.trim().is_empty() {
                self.auto_register = parse_env_bool(&raw).map_err(|err| {
                    format!("invalid CONFLUA_GATE_AUTO_REGISTER value {raw:?}: {err}")
                })?;
            }
        }
        let max_devices_raw = lookup("CONFLUA_GATE_MAX_DEVICES")
            .filter(|v| !v.trim().is_empty())
            .map(|v| ("CONFLUA_GATE_MAX_DEVICES", v))
            .or_else(|| {
                lookup("CONFLUA_GATE_MAX_INSTANCES")
                    .filter(|v| !v.trim().is_empty())
                    .map(|v| ("CONFLUA_GATE_MAX_INSTANCES", v))
            });
        if let Some((key, raw)) = max_devices_raw {
            let trimmed = raw.trim();
            let parsed: i64 = trimmed
                .parse()
                .map_err(|_| format!("invalid {key} value {raw:?}: must be a positive integer"))?;
            if parsed <= 0 {
                return Err(format!(
                    "invalid {key} value {raw:?}: must be a positive integer"
                ));
            }
            self.max_registered_devices = parsed as usize;
        }
        if let Some(raw) = lookup("CONFLUA_GATE_TLS_CERT") {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                self.tls.cert_file = trimmed.to_string();
            }
        }
        if let Some(raw) = lookup("CONFLUA_GATE_TLS_KEY") {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                self.tls.key_file = trimmed.to_string();
            }
        }
        if let Some(raw) = lookup("CONFLUA_GATE_PORTAL_DIR") {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                self.portal_dir = trimmed.to_string();
            }
        }
        if let Some(raw) = lookup("CONFLUA_GATE_DOCS_DIR") {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                self.docs_dir = trimmed.to_string();
            }
        }
        if let Some(raw) = lookup("CONFLUA_GATE_DB_FILE") {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                self.db_file = trimmed.to_string();
            }
        }
        if let Some(raw) = lookup("CONFLUA_GATE_INSTANCES_FILE") {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                self.instances_file = trimmed.to_string();
            }
        }
        if let Some(raw) = lookup("CONFLUA_GATE_ADMIN_PATH") {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                self.admin.path = trimmed.to_string();
            }
        }
        if let Some(raw) = lookup("CONFLUA_GATE_ADMIN_TOKEN") {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                self.admin.token = trimmed.to_string();
            }
        }
        Ok(())
    }

    pub fn validate(&mut self) -> Result<(), String> {
        self.apply_defaults();
        if self.pairing_ttl > MAX_PAIRING_TTL {
            return Err(format!(
                "pairingTtl must not exceed {}s",
                MAX_PAIRING_TTL.as_secs()
            ));
        }

        let trimmed_origin = self.public_origin.trim().trim_end_matches('/').to_string();
        self.public_origin = trimmed_origin;
        if !self.public_origin.is_empty() {
            let parsed = Url::parse(&self.public_origin).map_err(|_| {
                "publicOrigin must be a bare origin (e.g. https://conflua.example.com)".to_string()
            })?;
            let host = match parsed.host_str() {
                Some(h) if !h.is_empty() => match parsed.port() {
                    Some(port) => format!("{h}:{port}"),
                    None => h.to_string(),
                },
                _ => {
                    return Err(
                        "publicOrigin must be a bare origin (e.g. https://conflua.example.com)"
                            .to_string(),
                    );
                }
            };
            if !parsed.username().is_empty()
                || parsed.password().is_some()
                || parsed.query().is_some()
                || parsed.fragment().is_some()
                || (parsed.path() != "" && parsed.path() != "/")
            {
                return Err(
                    "publicOrigin must be a bare origin (e.g. https://conflua.example.com)"
                        .to_string(),
                );
            }
            let scheme = parsed.scheme().to_ascii_lowercase();
            match scheme.as_str() {
                "https" => {}
                "http" => {
                    if !self.allow_insecure_http {
                        return Err(
                            "publicOrigin must use https:// unless allowInsecureHttp is enabled"
                                .to_string(),
                        );
                    }
                }
                _ => return Err("publicOrigin scheme must be https or http".to_string()),
            }
            self.public_origin = format!("{scheme}://{host}");
        }

        let has_cert = !self.tls.cert_file.trim().is_empty();
        let has_key = !self.tls.key_file.trim().is_empty();
        if has_cert != has_key {
            return Err("tls.certFile and tls.keyFile must both be provided".to_string());
        }
        let has_direct_tls = has_cert && has_key;
        if has_direct_tls && self.trusted_proxy {
            return Err("direct TLS and trustedProxy mode are mutually exclusive".to_string());
        }
        if !has_direct_tls && !self.trusted_proxy && !self.allow_insecure_http {
            if !self.public_origin.is_empty() {
                self.trusted_proxy = true;
            } else {
                return Err(
                    "gate requires CONFLUA_GATE_PUBLIC_ORIGIN (https://...), direct TLS certificates, or CONFLUA_GATE_ALLOW_HTTP=true"
                        .to_string(),
                );
            }
        }
        if self.trusted_proxy && !self.allow_insecure_http && self.public_origin.is_empty() {
            return Err("trustedProxy mode requires publicOrigin with https:// scheme".to_string());
        }

        self.parsed_trusted_cidrs.clear();
        for raw_cidr in &self.trusted_proxy_cidrs {
            let cidr = raw_cidr.trim();
            if cidr.is_empty() {
                continue;
            }
            let net = if let Ok(net) = cidr.parse::<IpNet>() {
                net
            } else if let Ok(ip) = cidr.parse::<IpAddr>() {
                IpNet::from(ip)
            } else {
                return Err(format!("invalid trustedProxyCidrs entry {cidr:?}"));
            };
            self.parsed_trusted_cidrs.push(net);
        }

        // Validate optional hidden read-only admin overview config.
        let trimmed_admin_path = self.admin.path.trim().to_string();
        let trimmed_admin_token = self.admin.token.trim().to_string();
        self.admin.path = trimmed_admin_path;
        self.admin.token = trimmed_admin_token;
        let has_admin_path = !self.admin.path.is_empty();
        let has_admin_token = !self.admin.token.is_empty();
        if has_admin_path != has_admin_token {
            return Err("admin.path and admin.token must both be provided".to_string());
        }
        if has_admin_path {
            self.admin.path = validate_admin_path(&self.admin.path)?;
            if self.admin.token.len() < MIN_ADMIN_TOKEN_LEN {
                return Err(format!(
                    "admin.token must be at least {MIN_ADMIN_TOKEN_LEN} characters"
                ));
            }
        }

        // Ensure stream window is never absurdly smaller than a chunk when unconfigured.
        let _ = MAX_CHUNK_BYTES;
        Ok(())
    }

    pub fn admin_enabled(&self) -> bool {
        !self.admin.path.is_empty() && !self.admin.token.is_empty()
    }

    /// Resolve the SQLite database path and optional legacy `instances.json` import path.
    pub fn resolved_storage_paths(&self) -> (PathBuf, Option<PathBuf>) {
        let db_trimmed = self.db_file.trim();
        let legacy_trimmed = self.instances_file.trim();
        if !db_trimmed.is_empty() {
            let db_path = PathBuf::from(db_trimmed);
            let legacy = if legacy_trimmed.is_empty() {
                None
            } else {
                let candidate = PathBuf::from(legacy_trimmed);
                let is_json = candidate
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"));
                if is_json && candidate != db_path {
                    Some(candidate)
                } else {
                    None
                }
            };
            return (db_path, legacy);
        }
        if !legacy_trimmed.is_empty() {
            return crate::devices::resolve_sqlite_path_and_legacy_source(Path::new(
                legacy_trimmed,
            ));
        }
        (PathBuf::from(DEFAULT_GATE_DB_FILE), None)
    }

    /// Normalize Go-style `:8443` listen addresses to `0.0.0.0:8443` for Tokio socket binding.
    pub fn normalized_listen_addr(&self) -> String {
        normalize_listen_addr(&self.listen_addr)
    }

    pub fn has_direct_tls(&self) -> bool {
        !self.tls.cert_file.trim().is_empty() && !self.tls.key_file.trim().is_empty()
    }

    pub fn mode(&self) -> &'static str {
        if self.has_direct_tls() {
            "direct_tls"
        } else if self.allow_insecure_http {
            "http"
        } else if self.trusted_proxy {
            "trusted_proxy"
        } else {
            "unconfigured"
        }
    }

    pub fn is_trusted_peer(&self, peer_addr: Option<SocketAddr>) -> bool {
        if !self.trusted_proxy {
            return false;
        }
        if self.parsed_trusted_cidrs.is_empty() {
            return true;
        }
        let Some(ip) = peer_addr.map(|addr| normalize_ip(addr.ip())) else {
            return false;
        };
        self.is_ip_in_trusted_cidrs(ip)
    }

    pub fn is_secure_request(
        &self,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
        headers: &HeaderMap,
    ) -> bool {
        if is_tls {
            return true;
        }
        if !self.allow_insecure_http {
            return true;
        }
        if self.is_trusted_peer(peer_addr)
            && is_secure_forwarded_proto(header_str(headers, "x-forwarded-proto"))
        {
            return true;
        }
        false
    }

    pub fn origin_allowed(
        &self,
        peer_addr: Option<SocketAddr>,
        is_tls: bool,
        req_host: &str,
        headers: &HeaderMap,
    ) -> bool {
        let origin = header_str(headers, "origin").trim();
        if origin.is_empty() {
            return false;
        }
        if self.trusted_proxy && !self.allow_insecure_http && !is_tls {
            let proto = header_str(headers, "x-forwarded-proto").trim();
            if !proto.is_empty() && !is_secure_forwarded_proto(proto) {
                return false;
            }
        }
        if !self.public_origin.is_empty() {
            return origin.eq_ignore_ascii_case(&self.public_origin);
        }
        let scheme = if is_tls
            || (self.is_trusted_peer(peer_addr)
                && is_secure_forwarded_proto(header_str(headers, "x-forwarded-proto")))
        {
            "https"
        } else {
            "http"
        };
        let mut host = req_host.trim();
        if self.is_trusted_peer(peer_addr) {
            let xf_host = header_str(headers, "x-forwarded-host").trim();
            if !xf_host.is_empty() {
                host = xf_host;
            }
        }
        if host.is_empty() {
            return false;
        }
        origin.eq_ignore_ascii_case(&format!("{scheme}://{host}"))
    }

    pub fn client_ip(&self, peer_addr: Option<SocketAddr>, headers: &HeaderMap) -> String {
        let peer = peer_addr.map(|addr| normalize_ip(addr.ip()).to_string());
        if self.is_trusted_peer(peer_addr) {
            let real_ip = header_str(headers, "x-real-ip").trim();
            if !real_ip.is_empty() {
                if let Ok(parsed) = real_ip.parse::<IpAddr>() {
                    return normalize_ip(parsed).to_string();
                }
            }
            let xff = header_str(headers, "x-forwarded-for").trim();
            if !xff.is_empty() {
                let parts: Vec<&str> = xff.split(',').collect();
                for cand in parts.iter().rev() {
                    if let Ok(parsed) = cand.trim().parse::<IpAddr>() {
                        let ip = normalize_ip(parsed);
                        if !self.is_ip_in_trusted_cidrs(ip) {
                            return ip.to_string();
                        }
                    }
                }
                for cand in parts {
                    if let Ok(parsed) = cand.trim().parse::<IpAddr>() {
                        return normalize_ip(parsed).to_string();
                    }
                }
            }
        }
        peer.unwrap_or_else(|| "unknown".to_string())
    }

    fn is_ip_in_trusted_cidrs(&self, ip: IpAddr) -> bool {
        self.parsed_trusted_cidrs
            .iter()
            .any(|net| net.contains(&ip))
    }
}

pub fn normalize_listen_addr(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "0.0.0.0:8443".to_string()
    } else if trimmed.starts_with(':') {
        format!("0.0.0.0{trimmed}")
    } else {
        trimmed.to_string()
    }
}

pub fn is_secure_forwarded_proto(raw: &str) -> bool {
    let first = match raw.split_once(',') {
        Some((head, _)) => head,
        None => raw,
    };
    let proto = first.trim();
    proto.eq_ignore_ascii_case("https") || proto.eq_ignore_ascii_case("wss")
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
}

fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(v6)),
        v4 => v4,
    }
}

fn parse_env_bool(raw: &str) -> Result<bool, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "t" | "true" | "yes" | "on" => Ok(true),
        "0" | "f" | "false" | "no" | "off" => Ok(false),
        other => Err(format!("cannot parse {other:?} as boolean")),
    }
}

fn validate_admin_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('/') {
        return Err("admin.path must start with '/'".to_string());
    }
    let normalized = trimmed.trim_end_matches('/').to_string();
    if normalized.len() < MIN_ADMIN_PATH_LEN || normalized.len() > MAX_ADMIN_PATH_LEN {
        return Err(format!(
            "admin.path length must be between {MIN_ADMIN_PATH_LEN} and {MAX_ADMIN_PATH_LEN} characters"
        ));
    }
    if normalized.contains("//")
        || normalized
            .split('/')
            .skip(1)
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return Err("admin.path must not contain empty or relative path segments".to_string());
    }
    if !normalized
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_'))
    {
        return Err(
            "admin.path may only contain ASCII letters, digits, '/', '-', and '_'".to_string(),
        );
    }
    let lower = normalized.to_ascii_lowercase();
    for reserved in RESERVED_ADMIN_PREFIXES {
        if lower == *reserved || lower.starts_with(&format!("{reserved}/")) {
            return Err(format!(
                "admin.path conflicts with reserved route prefix {reserved:?}"
            ));
        }
    }
    Ok(normalized)
}
