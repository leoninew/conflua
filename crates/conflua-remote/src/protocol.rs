use serde_json::{json, Value};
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
    pub fn from_u8(raw: u8) -> Option<Self> {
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
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct ProtocolError(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub version: u8,
    pub frame_type: FrameType,
    pub stream_id: u32,
    pub flags: u16,
    pub payload: Vec<u8>,
}

impl Frame {
    pub fn is_fin(&self) -> bool {
        (self.flags & FLAG_FIN) != 0
    }

    pub fn is_binary(&self) -> bool {
        (self.flags & FLAG_BINARY) != 0
    }
}

pub fn encode_frame(frame_type: FrameType, stream_id: u32, flags: u16, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_SIZE_BYTES + payload.len());
    out.push(VERSION);
    out.push(frame_type as u8);
    out.extend_from_slice(&stream_id.to_be_bytes());
    out.extend_from_slice(&flags.to_be_bytes());
    out.extend_from_slice(payload);
    out
}

pub fn encode_json_frame(
    frame_type: FrameType,
    stream_id: u32,
    flags: u16,
    payload: &Value,
) -> Result<Vec<u8>, ProtocolError> {
    let raw = serde_json::to_vec(payload)
        .map_err(|e| ProtocolError(format!("Failed to encode JSON payload: {e}")))?;
    Ok(encode_frame(frame_type, stream_id, flags, &raw))
}

pub fn extract_stream_id(data: &[u8]) -> Result<u32, ProtocolError> {
    if data.len() < HEADER_SIZE_BYTES {
        return Err(ProtocolError(format!(
            "Frame shorter than {HEADER_SIZE_BYTES} bytes"
        )));
    }
    Ok(u32::from_be_bytes([data[2], data[3], data[4], data[5]]))
}

pub fn decode_frame(data: &[u8]) -> Result<Frame, ProtocolError> {
    if data.len() < HEADER_SIZE_BYTES {
        return Err(ProtocolError(format!(
            "Frame shorter than {HEADER_SIZE_BYTES} bytes"
        )));
    }
    let version = data[0];
    if version != VERSION {
        return Err(ProtocolError(format!(
            "Unsupported frame version: {version}"
        )));
    }
    let frame_type = FrameType::from_u8(data[1])
        .ok_or_else(|| ProtocolError(format!("Unknown frame type: {}", data[1])))?;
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

pub fn decode_json_payload(frame: &Frame) -> Result<serde_json::Map<String, Value>, ProtocolError> {
    let val: Value = serde_json::from_slice(&frame.payload)
        .map_err(|_| ProtocolError(format!("Invalid JSON payload for {:?}", frame.frame_type)))?;
    match val {
        Value::Object(map) => Ok(map),
        _ => Err(ProtocolError(format!(
            "Expected JSON object payload for {:?}",
            frame.frame_type
        ))),
    }
}

pub fn build_auth_hello(server_device_id: &str, device_secret: &str) -> Vec<u8> {
    let payload = json!({
        "serverDeviceId": server_device_id,
        "deviceSecret": device_secret,
    });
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
    let mut body = serde_json::Map::new();
    body.insert("requestId".into(), json!(request_id));
    body.insert("approved".into(), json!(approved));
    if approved {
        if let (Some(gid), Some(tok)) = (grant_id, device_token) {
            if !gid.is_empty() && !tok.is_empty() {
                body.insert("grantId".into(), json!(gid));
                body.insert("deviceToken".into(), json!(tok));
            }
        }
    }
    encode_json_frame(FrameType::PairDecision, 0, FLAG_FIN, &Value::Object(body))
        .expect("static json")
}

pub fn build_grant_revoked(grant_id: &str) -> Vec<u8> {
    let payload = json!({ "grantId": grant_id });
    encode_json_frame(FrameType::GrantRevoked, 0, FLAG_FIN, &payload).expect("static json")
}

pub fn build_access_result(request_id: &str, authorized: bool, grant_id: Option<&str>) -> Vec<u8> {
    let mut body = serde_json::Map::new();
    body.insert("requestId".into(), json!(request_id));
    body.insert("authorized".into(), json!(authorized));
    if authorized {
        if let Some(gid) = grant_id.filter(|s| !s.is_empty()) {
            body.insert("grantId".into(), json!(gid));
        }
    }
    encode_json_frame(FrameType::AccessResult, 0, FLAG_FIN, &Value::Object(body))
        .expect("static json")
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
    let mut body = serde_json::Map::new();
    body.insert("requestId".into(), json!(request_id));
    body.insert("ok".into(), json!(ok));
    if ok {
        if let Some(v) = challenge_id.filter(|s| !s.is_empty()) {
            body.insert("challengeId".into(), json!(v));
        }
        if let Some(v) = nonce.filter(|s| !s.is_empty()) {
            body.insert("nonce".into(), json!(v));
        }
        if let Some(v) = server_device_id.filter(|s| !s.is_empty()) {
            body.insert("serverDeviceId".into(), json!(v));
        }
        if let Some(v) = expires_at.filter(|s| !s.is_empty()) {
            body.insert("expiresAt".into(), json!(v));
        }
    } else if let Some(code) = error_code.filter(|s| !s.is_empty()) {
        body.insert("errorCode".into(), json!(code));
    }
    encode_json_frame(
        FrameType::DeviceAuthChallengeResult,
        0,
        FLAG_FIN,
        &Value::Object(body),
    )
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
    let mut body = serde_json::Map::new();
    body.insert("requestId".into(), json!(request_id));
    body.insert("ok".into(), json!(ok));
    if ok {
        if let Some(v) = grant_id.filter(|s| !s.is_empty()) {
            body.insert("grantId".into(), json!(v));
        }
        if let Some(v) = device_token.filter(|s| !s.is_empty()) {
            body.insert("deviceToken".into(), json!(v));
        }
        if let Some(v) = server_device_id.filter(|s| !s.is_empty()) {
            body.insert("serverDeviceId".into(), json!(v));
        }
    } else if let Some(code) = error_code.filter(|s| !s.is_empty()) {
        body.insert("errorCode".into(), json!(code));
    }
    encode_json_frame(
        FrameType::DeviceAuthExchangeResult,
        0,
        FLAG_FIN,
        &Value::Object(body),
    )
    .expect("static json")
}

pub fn build_http_resp_head(
    stream_id: u32,
    status: u16,
    grant_id: &str,
    headers: &[Vec<String>],
) -> Vec<u8> {
    let payload = json!({
        "status": status,
        "grantId": grant_id,
        "headers": headers,
    });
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
    let payload = json!({ "grantId": grant_id });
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
    let payload = json!({ "code": code, "reason": reason });
    encode_json_frame(FrameType::WsClose, stream_id, FLAG_FIN, &payload).expect("static json")
}

pub fn build_stream_window(stream_id: u32, delta_bytes: usize) -> Vec<u8> {
    let payload = json!({ "deltaBytes": delta_bytes });
    encode_json_frame(FrameType::StreamWindow, stream_id, FLAG_NONE, &payload).expect("static json")
}

pub fn build_stream_reset(stream_id: u32, code: &str, reason: &str) -> Vec<u8> {
    let payload = json!({ "code": code, "reason": reason });
    encode_json_frame(FrameType::StreamReset, stream_id, FLAG_FIN, &payload).expect("static json")
}
