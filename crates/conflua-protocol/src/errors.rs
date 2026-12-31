//! Gateway error codes, HTTP status mappings, response envelopes, and zero-regex device ID validation.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

pub const REQUEST_ID_HEADER: &str = "X-Request-Id";
pub const DEVICE_HEADER: &str = "X-Conflua-Device";
pub const DEVICE_QUERY_PARAM: &str = "device";
pub const CONTENT_TYPE_JSON: &str = "application/json; charset=utf-8";
pub const SERVER_DEVICE_ID_PATTERN: &str = "^[a-zA-Z0-9_-]{4,32}$";
pub const CLIENT_DEVICE_ID_PATTERN: &str = "^[a-zA-Z0-9_-]{4,64}$";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidDeviceRouting,
    GrantMissing,
    GrantRevoked,
    OriginForbidden,
    DeviceNotFound,
    PairingExpired,
    PairingRateLimited,
    DeviceOffline,
    UpstreamTimeout,
    DeviceNotTrusted,
    InvalidDeviceSignature,
    AuthChallengeExpired,
    InvalidDeviceAuth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErrorSpec {
    pub http_status: u16,
    pub default_message: &'static str,
}

impl ErrorCode {
    pub const ALL: [Self; 13] = [
        Self::InvalidDeviceRouting,
        Self::GrantMissing,
        Self::GrantRevoked,
        Self::OriginForbidden,
        Self::DeviceNotFound,
        Self::PairingExpired,
        Self::PairingRateLimited,
        Self::DeviceOffline,
        Self::UpstreamTimeout,
        Self::DeviceNotTrusted,
        Self::InvalidDeviceSignature,
        Self::AuthChallengeExpired,
        Self::InvalidDeviceAuth,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidDeviceRouting => "invalid_device_routing",
            Self::GrantMissing => "grant_missing",
            Self::GrantRevoked => "grant_revoked",
            Self::OriginForbidden => "origin_forbidden",
            Self::DeviceNotFound => "device_not_found",
            Self::PairingExpired => "pairing_expired",
            Self::PairingRateLimited => "pairing_rate_limited",
            Self::DeviceOffline => "device_offline",
            Self::UpstreamTimeout => "upstream_timeout",
            Self::DeviceNotTrusted => "device_not_trusted",
            Self::InvalidDeviceSignature => "invalid_device_signature",
            Self::AuthChallengeExpired => "auth_challenge_expired",
            Self::InvalidDeviceAuth => "invalid_device_auth",
        }
    }

    pub const fn spec(self) -> ErrorSpec {
        match self {
            Self::InvalidDeviceRouting => ErrorSpec {
                http_status: 400,
                default_message: "Conflicting or invalid target instance identifier.",
            },
            Self::GrantMissing => ErrorSpec {
                http_status: 401,
                default_message: "Device authorization cookie is missing.",
            },
            Self::GrantRevoked => ErrorSpec {
                http_status: 401,
                default_message: "Device authorization has been revoked or is invalid.",
            },
            Self::OriginForbidden => ErrorSpec {
                http_status: 403,
                default_message: "Cross-origin request is not permitted.",
            },
            Self::DeviceNotFound => ErrorSpec {
                http_status: 404,
                default_message: "Target instance does not exist.",
            },
            Self::PairingExpired => ErrorSpec {
                http_status: 410,
                default_message: "Pairing request has expired.",
            },
            Self::PairingRateLimited => ErrorSpec {
                http_status: 429,
                default_message: "Too many pairing requests; retry later.",
            },
            Self::DeviceOffline => ErrorSpec {
                http_status: 503,
                default_message: "Target PC instance is currently offline.",
            },
            Self::UpstreamTimeout => ErrorSpec {
                http_status: 504,
                default_message: "Target PC instance timed out before responding.",
            },
            Self::DeviceNotTrusted => ErrorSpec {
                http_status: 401,
                default_message: "Device is not trusted or has been revoked.",
            },
            Self::InvalidDeviceSignature => ErrorSpec {
                http_status: 401,
                default_message: "Device authentication signature is invalid.",
            },
            Self::AuthChallengeExpired => ErrorSpec {
                http_status: 410,
                default_message: "Device authentication challenge has expired or was already used.",
            },
            Self::InvalidDeviceAuth => ErrorSpec {
                http_status: 400,
                default_message: "Invalid device authentication request.",
            },
        }
    }

    pub const fn http_status(self) -> u16 {
        self.spec().http_status
    }

    pub const fn default_message(self) -> &'static str {
        self.spec().default_message
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "invalid_device_routing" => Some(Self::InvalidDeviceRouting),
            "grant_missing" => Some(Self::GrantMissing),
            "grant_revoked" => Some(Self::GrantRevoked),
            "origin_forbidden" => Some(Self::OriginForbidden),
            "device_not_found" => Some(Self::DeviceNotFound),
            "pairing_expired" => Some(Self::PairingExpired),
            "pairing_rate_limited" => Some(Self::PairingRateLimited),
            "device_offline" => Some(Self::DeviceOffline),
            "upstream_timeout" => Some(Self::UpstreamTimeout),
            "device_not_trusted" => Some(Self::DeviceNotTrusted),
            "invalid_device_signature" => Some(Self::InvalidDeviceSignature),
            "auth_challenge_expired" => Some(Self::AuthChallengeExpired),
            "invalid_device_auth" => Some(Self::InvalidDeviceAuth),
            _ => None,
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ErrorCode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s).ok_or_else(|| format!("unknown protocol error code: {s:?}"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    pub code: ErrorCode,
    pub error: String,
    pub request_id: String,
}

impl ErrorBody {
    pub fn for_code(code: ErrorCode, request_id: impl Into<String>) -> Self {
        Self {
            code,
            error: code.default_message().to_string(),
            request_id: request_id.into(),
        }
    }
}

const fn is_device_id_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

/// Validate `serverDeviceId` against `^[a-zA-Z0-9_-]{4,32}$` using pure ASCII byte iteration.
pub fn is_valid_server_device_id(id: &str) -> bool {
    (4..=32).contains(&id.len()) && id.bytes().all(is_device_id_byte)
}

/// Validate `clientDeviceId` against `^[a-zA-Z0-9_-]{4,64}$` using pure ASCII byte iteration.
pub fn is_valid_client_device_id(id: &str) -> bool {
    (4..=64).contains(&id.len()) && id.bytes().all(is_device_id_byte)
}
