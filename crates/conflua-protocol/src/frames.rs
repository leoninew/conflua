//! Conflua tunnel v1 binary framing and typed JSON payloads.
//!
//! Wire header format (8 bytes, big-endian):
//! `[version:1B][type:1B][streamId:4B][flags:2B][payload:bytes]`

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

pub const VERSION: u8 = 1;
pub const HEADER_SIZE_BYTES: usize = 8;

pub const MAX_CHUNK_BYTES: usize = 65_536;
pub const STREAM_WINDOW_BYTES: usize = 524_288;
pub const MAX_CONCURRENT_STREAMS: usize = 64;
pub const MAX_BODY_BYTES: usize = 262_144;
pub const MAX_UPLOAD_BYTES: usize = 10_485_760;
pub const MAX_WS_MESSAGE_SIZE: usize = 16 * 1024 * 1024;
pub const HEARTBEAT_INTERVAL_SECONDS: u64 = 20;
pub const HEARTBEAT_TIMEOUT_SECONDS: u64 = 10;

pub const FLAG_NONE: u16 = 0;
pub const FLAG_FIN: u16 = 1;
pub const FLAG_BINARY: u16 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FrameType {
    AuthHello = 1,
    AuthOk = 2,
    AuthError = 3,
    Ping = 4,
    Pong = 5,
    PairRequest = 10,
    PairDecision = 11,
    GrantRevoked = 12,
    GrantRevokedAck = 13,
    AccessCheck = 14,
    AccessResult = 15,
    DeviceAuthChallenge = 16,
    DeviceAuthChallengeResult = 17,
    DeviceAuthExchange = 18,
    DeviceAuthExchangeResult = 19,
    HttpReqHead = 20,
    HttpReqBody = 21,
    HttpRespHead = 22,
    HttpRespBody = 23,
    WsOpen = 30,
    WsOpened = 31,
    WsMsg = 32,
    WsClose = 33,
    StreamWindow = 40,
    StreamReset = 41,
}

impl FrameType {
    pub const ALL: [Self; 25] = [
        Self::AuthHello,
        Self::AuthOk,
        Self::AuthError,
        Self::Ping,
        Self::Pong,
        Self::PairRequest,
        Self::PairDecision,
        Self::GrantRevoked,
        Self::GrantRevokedAck,
        Self::AccessCheck,
        Self::AccessResult,
        Self::DeviceAuthChallenge,
        Self::DeviceAuthChallengeResult,
        Self::DeviceAuthExchange,
        Self::DeviceAuthExchangeResult,
        Self::HttpReqHead,
        Self::HttpReqBody,
        Self::HttpRespHead,
        Self::HttpRespBody,
        Self::WsOpen,
        Self::WsOpened,
        Self::WsMsg,
        Self::WsClose,
        Self::StreamWindow,
        Self::StreamReset,
    ];

    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            1 => Some(Self::AuthHello),
            2 => Some(Self::AuthOk),
            3 => Some(Self::AuthError),
            4 => Some(Self::Ping),
            5 => Some(Self::Pong),
            10 => Some(Self::PairRequest),
            11 => Some(Self::PairDecision),
            12 => Some(Self::GrantRevoked),
            13 => Some(Self::GrantRevokedAck),
            14 => Some(Self::AccessCheck),
            15 => Some(Self::AccessResult),
            16 => Some(Self::DeviceAuthChallenge),
            17 => Some(Self::DeviceAuthChallengeResult),
            18 => Some(Self::DeviceAuthExchange),
            19 => Some(Self::DeviceAuthExchangeResult),
            20 => Some(Self::HttpReqHead),
            21 => Some(Self::HttpReqBody),
            22 => Some(Self::HttpRespHead),
            23 => Some(Self::HttpRespBody),
            30 => Some(Self::WsOpen),
            31 => Some(Self::WsOpened),
            32 => Some(Self::WsMsg),
            33 => Some(Self::WsClose),
            40 => Some(Self::StreamWindow),
            41 => Some(Self::StreamReset),
            _ => None,
        }
    }

    pub const fn is_valid(raw: u8) -> bool {
        Self::from_u8(raw).is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProtocolError {
    #[error("protocol v1: frame shorter than {HEADER_SIZE_BYTES} bytes (got {0})")]
    FrameTooShort(usize),
    #[error("protocol v1: unsupported frame version: {0}")]
    UnsupportedVersion(u8),
    #[error("protocol v1: unknown frame type: {0}")]
    UnknownFrameType(u8),
    #[error("protocol v1: json error: {0}")]
    Json(String),
    #[error("protocol v1: expected JSON object payload for {0:?}")]
    ExpectedJsonObject(FrameType),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub version: u8,
    pub frame_type: FrameType,
    pub stream_id: u32,
    pub flags: u16,
    pub payload: Vec<u8>,
}

impl Frame {
    pub const fn is_fin(&self) -> bool {
        (self.flags & FLAG_FIN) != 0
    }

    pub const fn is_binary(&self) -> bool {
        (self.flags & FLAG_BINARY) != 0
    }
}

pub fn encode_frame(frame_type: FrameType, stream_id: u32, flags: u16, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_SIZE_BYTES + payload.len());
    out.push(VERSION);
    out.push(frame_type.as_u8());
    out.extend_from_slice(&stream_id.to_be_bytes());
    out.extend_from_slice(&flags.to_be_bytes());
    out.extend_from_slice(payload);
    out
}

pub fn encode_json_frame<T: Serialize + ?Sized>(
    frame_type: FrameType,
    stream_id: u32,
    flags: u16,
    payload: &T,
) -> Result<Vec<u8>, ProtocolError> {
    let raw = serde_json::to_vec(payload)
        .map_err(|err| ProtocolError::Json(format!("marshal json payload: {err}")))?;
    Ok(encode_frame(frame_type, stream_id, flags, &raw))
}

pub fn extract_stream_id(data: &[u8]) -> Result<u32, ProtocolError> {
    if data.len() < HEADER_SIZE_BYTES {
        return Err(ProtocolError::FrameTooShort(data.len()));
    }
    Ok(u32::from_be_bytes([data[2], data[3], data[4], data[5]]))
}

pub fn decode_frame(data: &[u8]) -> Result<Frame, ProtocolError> {
    if data.len() < HEADER_SIZE_BYTES {
        return Err(ProtocolError::FrameTooShort(data.len()));
    }
    let version = data[0];
    if version != VERSION {
        return Err(ProtocolError::UnsupportedVersion(version));
    }
    let frame_type = FrameType::from_u8(data[1]).ok_or(ProtocolError::UnknownFrameType(data[1]))?;
    let stream_id = u32::from_be_bytes([data[2], data[3], data[4], data[5]]);
    let flags = u16::from_be_bytes([data[6], data[7]]);
    Ok(Frame {
        version,
        frame_type,
        stream_id,
        flags,
        payload: data[HEADER_SIZE_BYTES..].to_vec(),
    })
}

pub fn decode_json_payload<T: DeserializeOwned>(frame: &Frame) -> Result<T, ProtocolError> {
    serde_json::from_slice(&frame.payload).map_err(|err| {
        ProtocolError::Json(format!(
            "unmarshal payload for {:?} ({}): {err}",
            frame.frame_type,
            frame.frame_type.as_u8()
        ))
    })
}

pub fn decode_json_object(frame: &Frame) -> Result<serde_json::Map<String, Value>, ProtocolError> {
    let val: Value = decode_json_payload(frame)?;
    match val {
        Value::Object(map) => Ok(map),
        _ => Err(ProtocolError::ExpectedJsonObject(frame.frame_type)),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthHelloPayload {
    pub server_device_id: String,
    pub device_secret: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthOkPayload {
    pub server_device_id: String,
    pub generation: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthErrorPayload {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairRequestPayload {
    pub request_id: String,
    pub server_device_id: String,
    pub device_label: String,
    pub fingerprint: String,
    pub confirm_code: String,
    pub expires_at: String,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairDecisionPayload {
    pub request_id: String,
    pub approved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantRevokedPayload {
    pub grant_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantRevokedAckPayload {
    pub grant_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessCheckPayload {
    pub request_id: String,
    pub grant_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessResultPayload {
    pub request_id: String,
    pub authorized: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuthChallengePayload {
    pub request_id: String,
    pub client_device_id: String,
    pub access_mode: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuthChallengeResultPayload {
    pub request_id: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub challenge_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuthExchangePayload {
    pub request_id: String,
    pub challenge_id: String,
    pub client_device_id: String,
    pub signature: String,
    pub access_mode: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAuthExchangeResultPayload {
    pub request_id: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_device_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpReqHeadPayload {
    pub request_id: String,
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub headers: Vec<Vec<String>>,
    pub grant_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpRespHeadPayload {
    pub status: u16,
    pub grant_id: String,
    #[serde(default)]
    pub headers: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WsOpenPayload {
    pub request_id: String,
    pub path: String,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub headers: Vec<Vec<String>>,
    pub grant_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WsOpenedPayload {
    pub grant_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WsClosePayload {
    pub code: u16,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamWindowPayload {
    pub delta_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamResetPayload {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn non_empty_owned(value: Option<&str>) -> Option<String> {
    value.filter(|s| !s.is_empty()).map(str::to_string)
}

pub fn build_auth_hello(server_device_id: &str, device_secret: &str) -> Vec<u8> {
    build_auth_hello_with_metadata(server_device_id, device_secret, None, None, None)
}

pub fn build_auth_hello_with_metadata(
    server_device_id: &str,
    device_secret: &str,
    app_version: Option<&str>,
    platform: Option<&str>,
    arch: Option<&str>,
) -> Vec<u8> {
    let payload = AuthHelloPayload {
        server_device_id: server_device_id.to_string(),
        device_secret: device_secret.to_string(),
        app_version: non_empty_owned(app_version),
        platform: non_empty_owned(platform),
        arch: non_empty_owned(arch),
    };
    encode_json_frame(FrameType::AuthHello, 0, FLAG_FIN, &payload).expect("static json")
}

pub fn build_ping(payload: &[u8]) -> Vec<u8> {
    encode_frame(FrameType::Ping, 0, FLAG_FIN, payload)
}

pub fn build_pong(payload: &[u8]) -> Vec<u8> {
    encode_frame(FrameType::Pong, 0, FLAG_FIN, payload)
}

pub fn build_pair_decision(
    request_id: &str,
    approved: bool,
    grant_id: Option<&str>,
    device_token: Option<&str>,
) -> Vec<u8> {
    let (grant_id, device_token) = if approved {
        match (non_empty_owned(grant_id), non_empty_owned(device_token)) {
            (Some(gid), Some(tok)) => (Some(gid), Some(tok)),
            _ => (None, None),
        }
    } else {
        (None, None)
    };
    let payload = PairDecisionPayload {
        request_id: request_id.to_string(),
        approved,
        grant_id,
        device_token,
    };
    encode_json_frame(FrameType::PairDecision, 0, FLAG_FIN, &payload).expect("static json")
}

pub fn build_grant_revoked(grant_id: &str) -> Vec<u8> {
    let payload = GrantRevokedPayload {
        grant_id: grant_id.to_string(),
    };
    encode_json_frame(FrameType::GrantRevoked, 0, FLAG_FIN, &payload).expect("static json")
}

pub fn build_access_result(request_id: &str, authorized: bool, grant_id: Option<&str>) -> Vec<u8> {
    let payload = AccessResultPayload {
        request_id: request_id.to_string(),
        authorized,
        grant_id: if authorized {
            non_empty_owned(grant_id)
        } else {
            None
        },
    };
    encode_json_frame(FrameType::AccessResult, 0, FLAG_FIN, &payload).expect("static json")
}

#[allow(clippy::too_many_arguments)]
pub fn build_device_auth_challenge_result(
    request_id: &str,
    ok: bool,
    error_code: Option<&str>,
    challenge_id: Option<&str>,
    nonce: Option<&str>,
    server_device_id: Option<&str>,
    expires_at: Option<&str>,
) -> Vec<u8> {
    let payload = if ok {
        DeviceAuthChallengeResultPayload {
            request_id: request_id.to_string(),
            ok: true,
            error_code: None,
            challenge_id: non_empty_owned(challenge_id),
            nonce: non_empty_owned(nonce),
            server_device_id: non_empty_owned(server_device_id),
            expires_at: non_empty_owned(expires_at),
        }
    } else {
        DeviceAuthChallengeResultPayload {
            request_id: request_id.to_string(),
            ok: false,
            error_code: non_empty_owned(error_code),
            challenge_id: None,
            nonce: None,
            server_device_id: None,
            expires_at: None,
        }
    };
    encode_json_frame(FrameType::DeviceAuthChallengeResult, 0, FLAG_FIN, &payload)
        .expect("static json")
}

pub fn build_device_auth_exchange_result(
    request_id: &str,
    ok: bool,
    error_code: Option<&str>,
    grant_id: Option<&str>,
    device_token: Option<&str>,
    server_device_id: Option<&str>,
) -> Vec<u8> {
    let payload = if ok {
        DeviceAuthExchangeResultPayload {
            request_id: request_id.to_string(),
            ok: true,
            error_code: None,
            grant_id: non_empty_owned(grant_id),
            device_token: non_empty_owned(device_token),
            server_device_id: non_empty_owned(server_device_id),
        }
    } else {
        DeviceAuthExchangeResultPayload {
            request_id: request_id.to_string(),
            ok: false,
            error_code: non_empty_owned(error_code),
            grant_id: None,
            device_token: None,
            server_device_id: None,
        }
    };
    encode_json_frame(FrameType::DeviceAuthExchangeResult, 0, FLAG_FIN, &payload)
        .expect("static json")
}

pub fn build_http_resp_head(
    stream_id: u32,
    status: u16,
    grant_id: &str,
    headers: &[Vec<String>],
) -> Vec<u8> {
    let payload = HttpRespHeadPayload {
        status,
        grant_id: grant_id.to_string(),
        headers: headers.to_vec(),
    };
    encode_json_frame(FrameType::HttpRespHead, stream_id, FLAG_NONE, &payload).expect("static json")
}

pub fn build_http_resp_body(stream_id: u32, chunk: &[u8], fin: bool) -> Vec<u8> {
    encode_frame(
        FrameType::HttpRespBody,
        stream_id,
        if fin { FLAG_FIN } else { FLAG_NONE },
        chunk,
    )
}

pub fn build_ws_opened(stream_id: u32, grant_id: &str) -> Vec<u8> {
    let payload = WsOpenedPayload {
        grant_id: grant_id.to_string(),
    };
    encode_json_frame(FrameType::WsOpened, stream_id, FLAG_NONE, &payload).expect("static json")
}

pub fn build_ws_msg(stream_id: u32, data: &[u8], binary: bool) -> Vec<u8> {
    encode_frame(
        FrameType::WsMsg,
        stream_id,
        if binary { FLAG_BINARY } else { FLAG_NONE },
        data,
    )
}

pub fn build_ws_close(stream_id: u32, code: u16, reason: &str) -> Vec<u8> {
    let payload = WsClosePayload {
        code,
        reason: reason.to_string(),
    };
    encode_json_frame(FrameType::WsClose, stream_id, FLAG_FIN, &payload).expect("static json")
}

pub fn build_stream_window(stream_id: u32, delta_bytes: usize) -> Vec<u8> {
    let payload = StreamWindowPayload { delta_bytes };
    encode_json_frame(FrameType::StreamWindow, stream_id, FLAG_NONE, &payload).expect("static json")
}

pub fn build_stream_reset(stream_id: u32, code: &str, reason: &str) -> Vec<u8> {
    let payload = StreamResetPayload {
        code: code.to_string(),
        reason: non_empty_owned(Some(reason)),
    };
    encode_json_frame(FrameType::StreamReset, stream_id, FLAG_FIN, &payload).expect("static json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_hello_omits_optional_metadata_when_unset_and_roundtrips_when_set() {
        let legacy_raw = build_auth_hello("pc-legacy-01", "sec_1234567890abcdef");
        let legacy_frame = decode_frame(&legacy_raw).expect("decode legacy");
        let legacy_obj = decode_json_object(&legacy_frame).expect("legacy json obj");
        assert!(!legacy_obj.contains_key("appVersion"));
        assert!(!legacy_obj.contains_key("platform"));
        assert!(!legacy_obj.contains_key("arch"));
        let legacy_typed: AuthHelloPayload =
            decode_json_payload(&legacy_frame).expect("legacy typed");
        assert_eq!(legacy_typed.app_version, None);
        assert_eq!(legacy_typed.platform, None);
        assert_eq!(legacy_typed.arch, None);

        let modern_raw = build_auth_hello_with_metadata(
            "pc-modern-01",
            "sec_1234567890abcdef",
            Some("0.280.1"),
            Some("macos"),
            Some("aarch64"),
        );
        let modern_frame = decode_frame(&modern_raw).expect("decode modern");
        let modern_typed: AuthHelloPayload =
            decode_json_payload(&modern_frame).expect("modern typed");
        assert_eq!(modern_typed.app_version.as_deref(), Some("0.280.1"));
        assert_eq!(modern_typed.platform.as_deref(), Some("macos"));
        assert_eq!(modern_typed.arch.as_deref(), Some("aarch64"));
    }
}
