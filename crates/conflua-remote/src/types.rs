use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use thiserror::Error;
use url::Url;

pub const KEY_ALGORITHM: &str = "ecdsa-p256";
pub const DEVICE_IDENTITY_VERSION: u32 = 1;
pub const PAIRING_PROOF_CLOCK_SKEW_SECONDS: i64 = 300;
pub const DEFAULT_LAN_PORT: u16 = 9082;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccessMode {
    #[default]
    Gate,
    Lan,
}

impl AccessMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gate => "gate",
            Self::Lan => "lan",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "gate" => Some(Self::Gate),
            "lan" => Some(Self::Lan),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionStatus {
    #[default]
    Disabled,
    Disconnected,
    Connecting,
    Connected,
    AuthError,
    Error,
}

impl ConnectionStatus {
    pub fn priority(self) -> u8 {
        match self {
            Self::Connected => 0,
            Self::Connecting => 1,
            Self::AuthError => 2,
            Self::Error => 3,
            Self::Disconnected => 4,
            Self::Disabled => 5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GrantStatus {
    Active,
    Revoked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PeerStatus {
    #[default]
    Unpaired,
    Authorized,
    Revoked,
}

impl PeerStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unpaired => "unpaired",
            Self::Authorized => "authorized",
            Self::Revoked => "revoked",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "unpaired" => Some(Self::Unpaired),
            "authorized" => Some(Self::Authorized),
            "revoked" => Some(Self::Revoked),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccessState {
    Unpaired,
    Authorized,
    Revoked,
    Offline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PeerLiveStatus {
    Online,
    Offline,
    Unauthorized,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RemoteAccessError {
    #[error("{message}")]
    InvalidConfig { message: String },
    #[error("Pairing request not found: {0}")]
    PairingNotFound(String),
    #[error("Pairing request expired: {0}")]
    PairingExpired(String),
    #[error("Pairing request already decided: {0}")]
    PairingAlreadyDecided(String),
    #[error("Device grant not found: {0}")]
    GrantNotFound(String),
    #[error("Gateway not found: {0}")]
    GatewayNotFound(String),
    #[error("Gateway already exists: {0}")]
    GatewayAlreadyExists(String),
    #[error("Active gateway cannot be deleted: {0}")]
    GatewayInUse(String),
    #[error("{message}")]
    DeviceAuth {
        status: u16,
        code: String,
        message: String,
    },
    #[error("Peer error ({status}): {code}")]
    Peer { status: u16, code: String },
    #[error("Peer not found: {0}")]
    PeerNotFound(String),
    #[error("Peer conflict: {0}")]
    PeerConflict(String),
    #[error("Remote access storage error: {0}")]
    Storage(String),
}

impl RemoteAccessError {
    pub fn code(&self) -> &str {
        match self {
            Self::InvalidConfig { .. } => "invalid_remote_config",
            Self::PairingNotFound(_) => "pairing_not_found",
            Self::PairingExpired(_) => "pairing_expired",
            Self::PairingAlreadyDecided(_) => "pairing_already_decided",
            Self::GrantNotFound(_) => "grant_not_found",
            Self::GatewayNotFound(_) => "gateway_not_found",
            Self::GatewayAlreadyExists(_) => "gateway_already_exists",
            Self::GatewayInUse(_) => "gateway_in_use",
            Self::DeviceAuth { code, .. } => code.as_str(),
            Self::Peer { code, .. } => code.as_str(),
            Self::PeerNotFound(_) => "peer_not_found",
            Self::PeerConflict(_) => "peer_credentials_changed",
            Self::Storage(_) => "remote_storage_error",
        }
    }

    pub fn http_status(&self) -> u16 {
        match self {
            Self::InvalidConfig { .. } => 400,
            Self::PairingNotFound(_) | Self::GrantNotFound(_) | Self::GatewayNotFound(_) => 404,
            Self::PeerNotFound(_) => 404,
            Self::PairingExpired(_) => 410,
            Self::PairingAlreadyDecided(_)
            | Self::GatewayAlreadyExists(_)
            | Self::GatewayInUse(_)
            | Self::PeerConflict(_) => 409,
            Self::DeviceAuth { status, .. } | Self::Peer { status, .. } => *status,
            Self::Storage(_) => 500,
        }
    }

    pub fn invalid_config(message: impl Into<String>) -> Self {
        Self::InvalidConfig {
            message: message.into(),
        }
    }

    pub fn device_auth(status: u16, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::DeviceAuth {
            status,
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn peer(status: u16, code: impl Into<String>) -> Self {
        Self::Peer {
            status,
            code: code.into(),
        }
    }
}

pub fn is_valid_server_device_id(raw: &str) -> bool {
    let len = raw.len();
    (4..=32).contains(&len)
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn is_valid_client_device_id(raw: &str) -> bool {
    let len = raw.len();
    (4..=64).contains(&len)
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn validate_server_device_id(raw: &str) -> Result<String, RemoteAccessError> {
    let value = raw.trim();
    if !is_valid_server_device_id(value) {
        return Err(RemoteAccessError::invalid_config(
            "serverDeviceId must be 4-32 characters matching ^[a-zA-Z0-9_-]{4,32}$",
        ));
    }
    Ok(value.to_string())
}

pub fn sanitize_printable_label(raw: &str, max_length: usize) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(max_length)
        .collect()
}

pub fn is_lan_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 192 && o[1] == 168)
}

pub fn is_lan_host(host: &str) -> bool {
    host.parse::<Ipv4Addr>().is_ok_and(is_lan_ipv4)
}

pub fn validate_gate_url(raw: &str) -> Result<String, RemoteAccessError> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(RemoteAccessError::invalid_config("gateUrl cannot be empty"));
    }
    if value.chars().any(|c| c.is_whitespace() || (c as u32) < 32) {
        return Err(RemoteAccessError::invalid_config(
            "gateUrl cannot contain whitespace or control characters",
        ));
    }
    let parsed = Url::parse(value)
        .map_err(|_| RemoteAccessError::invalid_config("gateUrl must be a valid URL"))?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return Err(RemoteAccessError::invalid_config(
            "gateUrl must use https:// or http://",
        ));
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err(RemoteAccessError::invalid_config(
            "gateUrl must include a valid host",
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(RemoteAccessError::invalid_config(
            "gateUrl cannot include credentials",
        ));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(RemoteAccessError::invalid_config(
            "gateUrl cannot include query parameters or fragments",
        ));
    }
    let host = parsed.host_str().unwrap();
    let netloc = match parsed.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    };
    let path = parsed.path().trim_end_matches('/');
    Ok(format!("{scheme}://{netloc}{path}"))
}

pub fn ws_tunnel_url(gate_url: &str) -> Result<String, RemoteAccessError> {
    let normalized = validate_gate_url(gate_url)?;
    let parsed = Url::parse(&normalized)
        .map_err(|_| RemoteAccessError::invalid_config("gateUrl must be a valid URL"))?;
    let ws_scheme = if parsed.scheme() == "https" {
        "wss"
    } else {
        "ws"
    };
    let host = parsed.host_str().unwrap();
    let netloc = match parsed.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    };
    let base_path = parsed.path().trim_end_matches('/');
    let tunnel_path = if base_path.is_empty() {
        "/tunnel/v1".to_string()
    } else {
        format!("{base_path}/tunnel/v1")
    };
    Ok(format!("{ws_scheme}://{netloc}{tunnel_path}"))
}

pub fn pairing_url_for(gate_url: &str, server_device_id: &str) -> String {
    if gate_url.is_empty() || server_device_id.is_empty() {
        return String::new();
    }
    format!(
        "{}/remote/pair?device={server_device_id}",
        gate_url.trim_end_matches('/')
    )
}

pub fn default_gateway_label(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|u| {
            u.host_str().map(|h| match u.port() {
                Some(p) => format!("{h}:{p}"),
                None => h.to_string(),
            })
        })
        .unwrap_or_else(|| url.to_string())
}

pub fn stable_gateway_id(url: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    let hex_str = hex::encode(hasher.finalize());
    format!("gw_{}", &hex_str[..16])
}

pub fn generate_gateway_id() -> String {
    let hex_str = crate::crypto::random_hex_32();
    format!("gw_{}", &hex_str[..16])
}

pub fn normalize_gateway_label(
    raw: Option<&str>,
    url: &str,
    allow_fallback: bool,
) -> Result<String, RemoteAccessError> {
    let value = raw.unwrap_or("");
    if value.chars().any(|c| (c as u32) < 32) {
        return Err(RemoteAccessError::invalid_config(
            "Gateway label cannot contain control characters",
        ));
    }
    let cleaned = value.trim();
    if cleaned.chars().count() > 128 {
        return Err(RemoteAccessError::invalid_config(
            "Gateway label cannot exceed 128 characters",
        ));
    }
    if cleaned.is_empty() {
        if allow_fallback {
            return Ok(default_gateway_label(url));
        }
        return Err(RemoteAccessError::invalid_config(
            "Gateway label cannot be empty",
        ));
    }
    Ok(cleaned.to_string())
}

pub fn normalize_lan_interfaces(raw: &[String]) -> Result<Vec<String>, RemoteAccessError> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in raw {
        if item.chars().any(char::is_control) {
            return Err(RemoteAccessError::invalid_config(
                "interface name contains invalid characters",
            ));
        }
        let cleaned = item.trim();
        if cleaned.is_empty() || cleaned.chars().count() > 128 {
            return Err(RemoteAccessError::invalid_config(
                "interface name must be between 1 and 128 characters",
            ));
        }
        let key = cleaned.to_lowercase();
        if seen.insert(key) {
            out.push(cleaned.to_string());
        }
    }
    Ok(out)
}

pub fn ensure_gateway_for_url(
    gateways: &[RemoteGateway],
    gate_url: &str,
    enabled: bool,
) -> Vec<RemoteGateway> {
    let mut out = gateways.to_vec();
    if !gate_url.is_empty() && !out.iter().any(|gw| gw.url == gate_url) {
        out.push(RemoteGateway {
            id: stable_gateway_id(gate_url),
            label: default_gateway_label(gate_url),
            url: gate_url.to_string(),
            enabled,
        });
    }
    out
}

pub fn normalize_peer_origin(mode: AccessMode, raw: &str) -> Result<String, RemoteAccessError> {
    let value = raw.trim();
    let invalid = || RemoteAccessError::peer(400, "invalid_peer_origin");
    if value.is_empty()
        || value
            .chars()
            .any(|c| matches!(c, '?' | '#' | '\\') || c.is_control() || c.is_whitespace())
    {
        return Err(invalid());
    }
    let parsed = Url::parse(value).map_err(|_| invalid())?;
    let scheme = parsed.scheme();
    let scheme_ok = match mode {
        AccessMode::Gate => scheme == "https",
        AccessMode::Lan => scheme == "http" || scheme == "https",
    };
    if !scheme_ok
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || !matches!(parsed.path(), "" | "/")
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.port() == Some(0)
    {
        return Err(invalid());
    }
    let raw_host = parsed.host_str().ok_or_else(invalid)?;
    let stripped_host = raw_host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(raw_host);

    let (formatted_host, is_local) = if let Ok(addr) = stripped_host.parse::<IpAddr>() {
        let local = match addr {
            IpAddr::V4(v4) => v4.is_loopback() || is_lan_ipv4(v4),
            IpAddr::V6(v6) => {
                if let Some(mapped) = v6.to_ipv4_mapped() {
                    mapped.is_loopback() || is_lan_ipv4(mapped)
                } else {
                    v6.is_loopback()
                        || (v6.segments()[0] & 0xffc0) == 0xfe80
                        || (v6.segments()[0] & 0xfe00) == 0xfc00
                }
            }
        };
        let host_fmt = match addr {
            IpAddr::V4(v4) => v4.to_string(),
            IpAddr::V6(v6) => format!("[{v6}]"),
        };
        (host_fmt, local)
    } else {
        let lower = stripped_host.to_ascii_lowercase();
        let trimmed = lower.trim_end_matches('.');
        if trimmed.is_empty() || trimmed.len() > 253 {
            return Err(invalid());
        }
        let labels: Vec<&str> = trimmed.split('.').collect();
        let labels_ok = labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        });
        if !labels_ok {
            return Err(invalid());
        }
        let last = labels[labels.len() - 1];
        if last.bytes().all(|b| b.is_ascii_digit())
            || last
                .strip_prefix("0x")
                .is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(invalid());
        }
        let local = labels == ["localhost"] || (labels.len() > 1 && last == "local");
        (lower, local)
    };

    if mode == AccessMode::Lan && !is_local {
        return Err(invalid());
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    let port_suffix = match parsed.port() {
        Some(p) if p != default_port => format!(":{p}"),
        _ => String::new(),
    };
    Ok(format!("{scheme}://{formatted_host}{port_suffix}"))
}

/// Return `(scheme, [a, b, c], port)` for IPv4 LAN URLs so same-/24 DHCP drift merges.
pub fn lan_ipv4_subnet_key(base_url: &str) -> Option<(String, [u8; 3], u16)> {
    let parsed = Url::parse(base_url).ok()?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    let raw_host = parsed.host_str()?;
    let stripped = raw_host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(raw_host);
    let addr: IpAddr = stripped.parse().ok()?;
    let v4 = match addr {
        IpAddr::V4(v4) => v4,
        IpAddr::V6(v6) => v6.to_ipv4_mapped()?,
    };
    let o = v4.octets();
    let port = parsed
        .port()
        .unwrap_or(if scheme == "https" { 443 } else { 80 });
    Some((scheme, [o[0], o[1], o[2]], port))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanInterface {
    pub host: String,
    pub label: String,
    #[serde(default)]
    pub is_virtual: bool,
}

fn deserialize_non_null_option<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveLanConfigRequest {
    #[serde(default, deserialize_with = "deserialize_non_null_option")]
    pub enabled: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_non_null_option")]
    pub port: Option<u16>,
    #[serde(default, deserialize_with = "deserialize_non_null_option")]
    pub host: Option<String>,
    #[serde(default, deserialize_with = "deserialize_non_null_option")]
    pub interfaces: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteGateway {
    pub id: String,
    pub label: String,
    pub url: String,
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddGatewayRequest {
    pub url: String,
    pub label: Option<String>,
    #[serde(default)]
    pub activate: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateGatewayRequest {
    pub gateway_id: String,
    pub label: Option<String>,
    pub url: Option<String>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveRemoteConfigRequest {
    pub gate_url: String,
    pub server_device_id: Option<String>,
    pub device_secret: Option<String>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInstanceConfig {
    pub enabled: bool,
    pub gate_url: String,
    pub server_device_id: String,
    #[serde(skip_serializing)]
    pub device_secret: String,
    pub updated_at: Option<DateTime<Utc>>,
    pub lan_enabled: bool,
    pub lan_port: u16,
    pub lan_host: String,
    pub lan_interfaces: Option<Vec<String>>,
    pub gateways: Vec<RemoteGateway>,
}

impl Default for RemoteInstanceConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            gate_url: String::new(),
            server_device_id: String::new(),
            device_secret: String::new(),
            updated_at: None,
            lan_enabled: false,
            lan_port: DEFAULT_LAN_PORT,
            lan_host: String::new(),
            lan_interfaces: None,
            gateways: Vec::new(),
        }
    }
}

impl RemoteInstanceConfig {
    pub fn enabled_gateways(&self) -> Vec<&RemoteGateway> {
        self.gateways.iter().filter(|gw| gw.enabled).collect()
    }

    pub fn gateway_enabled(&self, gateway_id: &str) -> bool {
        self.gateways
            .iter()
            .any(|gw| gw.id == gateway_id && gw.enabled)
    }

    pub fn mode_enabled(&self, mode: AccessMode) -> bool {
        match mode {
            AccessMode::Lan => self.lan_enabled,
            AccessMode::Gate => self.enabled || self.gateways.iter().any(|gw| gw.enabled),
        }
    }

    pub fn has_device_secret(&self) -> bool {
        !self.device_secret.is_empty()
    }

    pub fn pairing_url(&self) -> String {
        pairing_url_for(&self.gate_url, &self.server_device_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceGrant {
    pub grant_id: String,
    pub server_device_id: String,
    pub access_mode: AccessMode,
    pub device_label: String,
    pub fingerprint: String,
    pub created_at: DateTime<Utc>,
    pub first_used_at: Option<DateTime<Utc>>,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub client_device_id: Option<String>,
}

impl DeviceGrant {
    pub fn status(&self) -> GrantStatus {
        if self.revoked_at.is_some() {
            GrantStatus::Revoked
        } else {
            GrantStatus::Active
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPairing {
    pub request_id: String,
    pub server_device_id: String,
    pub device_label: String,
    pub fingerprint: String,
    pub confirm_code: String,
    pub received_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub access_mode: AccessMode,
    pub client_device_id: Option<String>,
    pub client_key_algorithm: Option<String>,
    pub client_public_key: Option<String>,
    pub client_proof: Option<String>,
    pub client_proof_issued_at: Option<String>,
    pub gateway_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedDevice {
    pub client_device_id: String,
    pub server_device_id: String,
    pub device_label: String,
    pub key_algorithm: String,
    pub public_key: String,
    pub fingerprint: String,
    pub created_at: DateTime<Utc>,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
}

impl TrustedDevice {
    pub fn status(&self) -> GrantStatus {
        if self.revoked_at.is_some() {
            GrantStatus::Revoked
        } else {
            GrantStatus::Active
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuthChallenge {
    pub challenge_id: String,
    pub nonce: String,
    pub server_device_id: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingApprovalResult {
    pub request_id: String,
    pub approved: bool,
    pub grant: Option<DeviceGrant>,
    pub device_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelStatus {
    pub connection_status: ConnectionStatus,
    pub last_error: Option<String>,
    pub connected_at: Option<DateTime<Utc>>,
}

pub fn aggregate_tunnel_statuses(statuses: &[TunnelStatus]) -> TunnelStatus {
    statuses
        .iter()
        .min_by_key(|item| item.connection_status.priority())
        .cloned()
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanListenerStatus {
    pub status: String,
    pub last_error: Option<String>,
    pub listening_hosts: Vec<String>,
    pub host_errors: BTreeMap<String, String>,
}

impl Default for LanListenerStatus {
    fn default() -> Self {
        Self {
            status: "disabled".to_string(),
            last_error: None,
            listening_hosts: Vec::new(),
            host_errors: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteAccessSnapshot {
    pub config: RemoteInstanceConfig,
    pub connection_status: ConnectionStatus,
    pub last_error: Option<String>,
    pub connected_at: Option<DateTime<Utc>>,
    pub pending_pairings: Vec<PendingPairing>,
    pub grants: Vec<DeviceGrant>,
    pub lan_status: LanListenerStatus,
    pub gateway_statuses: BTreeMap<String, TunnelStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatePeerRequest {
    pub mode: AccessMode,
    pub base_url: String,
    pub server_device_id: String,
    pub label: String,
    pub has_explicit_label: bool,
}

impl CreatePeerRequest {
    pub fn new(
        mode: AccessMode,
        base_url: &str,
        server_device_id: &str,
        label: &str,
    ) -> Result<Self, RemoteAccessError> {
        let trimmed_id = server_device_id.trim();
        if (mode == AccessMode::Gate || !trimmed_id.is_empty())
            && !is_valid_server_device_id(trimmed_id)
        {
            return Err(RemoteAccessError::peer(400, "invalid_peer_instance"));
        }
        let normalized_url = normalize_peer_origin(mode, base_url)?;
        let explicit = label.trim();
        let has_explicit_label = !explicit.is_empty();
        let final_label = if has_explicit_label {
            explicit.to_string()
        } else if mode == AccessMode::Gate {
            trimmed_id.to_string()
        } else {
            normalized_url.clone()
        };
        Ok(Self {
            mode,
            base_url: normalized_url,
            server_device_id: trimmed_id.to_string(),
            label: final_label,
            has_explicit_label,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemotePeerTarget {
    pub target_id: String,
    pub label: String,
    pub mode: AccessMode,
    pub base_url: String,
    pub server_device_id: String,
    pub grant_id: Option<String>,
    pub grant_token: Option<String>,
    pub status: PeerStatus,
    pub created_at: String,
    pub updated_at: String,
    pub last_used_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePeerTargetView {
    pub target_id: String,
    pub label: String,
    pub mode: AccessMode,
    pub base_url: String,
    pub server_device_id: String,
    pub grant_id: Option<String>,
    pub has_grant: bool,
    pub status: PeerStatus,
    pub created_at: String,
    pub updated_at: String,
    pub last_used_at: Option<String>,
}

impl From<&RemotePeerTarget> for RemotePeerTargetView {
    fn from(t: &RemotePeerTarget) -> Self {
        Self {
            target_id: t.target_id.clone(),
            label: t.label.clone(),
            mode: t.mode,
            base_url: t.base_url.clone(),
            server_device_id: t.server_device_id.clone(),
            grant_id: t.grant_id.clone(),
            has_grant: t.grant_token.as_deref().is_some_and(|s| !s.is_empty()),
            status: t.status,
            created_at: t.created_at.clone(),
            updated_at: t.updated_at.clone(),
            last_used_at: t.last_used_at.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerPairingTicket {
    pub request_id: String,
    pub confirm_code: String,
    pub status: String,
    pub expires_at: DateTime<Utc>,
    pub server_device_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerGrant {
    pub server_device_id: String,
    pub grant_id: String,
    pub token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerProjectRoomView {
    pub id: String,
    pub name: String,
    pub workspace_path: String,
    pub raw_workspace_path: String,
    pub repository_key: Option<String>,
}

pub fn resolve_existing_device_label(
    peers: &[RemotePeerTarget],
    exclude_target_id: Option<&str>,
) -> Option<String> {
    let candidates: Vec<&RemotePeerTarget> = peers
        .iter()
        .filter(|p| exclude_target_id.is_none_or(|ex| p.target_id != ex))
        .collect();
    if candidates.is_empty() {
        return None;
    }
    for peer in &candidates {
        if !peer.label.is_empty()
            && peer.label != peer.base_url
            && peer.label != peer.server_device_id
        {
            return Some(peer.label.clone());
        }
    }
    let first = &candidates[0].label;
    (!first.is_empty()).then(|| first.clone())
}
