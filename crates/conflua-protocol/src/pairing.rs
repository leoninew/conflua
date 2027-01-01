//! Pairing, cookie policy, and device authentication HTTP DTOs for Conflua protocol v1.

use serde::{Deserialize, Serialize};

pub const GRANT_COOKIE_PREFIX: &str = "conflua_grant_";
pub const CLAIM_COOKIE_NAME: &str = "conflua_claim";
pub const GRANT_MAX_AGE_SECONDS: u64 = 15_552_000;
pub const PAIRING_TTL_SECONDS: u64 = 120;
pub const MAX_PAIRING_TTL_SECONDS: u64 = 180;
pub const CLAIM_MEMORY_TTL_SECONDS: u64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessState {
    Authorized,
    Unpaired,
    Revoked,
    Offline,
}

impl AccessState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Authorized => "authorized",
            Self::Unpaired => "unpaired",
            Self::Revoked => "revoked",
            Self::Offline => "offline",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessResponse {
    pub state: AccessState,
    pub server_device_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePairingRequest {
    pub device_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_key_algorithm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_public_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_proof: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_proof_issued_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairingStatus {
    Pending,
    Approved,
    Rejected,
    Expired,
    Offline,
}

impl PairingStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Expired => "expired",
            Self::Offline => "offline",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingTicket {
    pub request_id: String,
    pub server_device_id: String,
    pub confirm_code: String,
    pub status: PairingStatus,
    pub expires_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimPairingResponse {
    pub status: String,
    pub server_device_id: String,
    pub grant_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuthChallengeRequest {
    pub client_device_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuthChallengeResponse {
    pub challenge_id: String,
    pub nonce: String,
    pub server_device_id: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuthExchangeRequest {
    pub challenge_id: String,
    pub client_device_id: String,
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuthExchangeResponse {
    pub status: String,
    pub server_device_id: String,
    pub grant_id: String,
}
