//! Conflua v1 public tunnel wire protocol, pairing/device-auth payloads,
//! gateway error specifications, and target device routing rules.
//!
//! This crate intentionally avoids heavy dependencies (`tokio`, `axum`, `sqlx`,
//! `reqwest`, `regex`, `tauri`) so it can be shared cleanly by `conflua-remote`,
//! `conflua-gate`, and protocol verification tests.

pub mod errors;
pub mod frames;
pub mod pairing;
pub mod routing;

pub use errors::{
    is_valid_client_device_id, is_valid_server_device_id, ErrorBody, ErrorCode, ErrorSpec,
    CLIENT_DEVICE_ID_PATTERN, CONTENT_TYPE_JSON, DEVICE_HEADER, DEVICE_QUERY_PARAM,
    REQUEST_ID_HEADER, SERVER_DEVICE_ID_PATTERN,
};
pub use frames::{
    build_access_result, build_auth_hello, build_auth_hello_with_metadata,
    build_device_auth_challenge_result, build_device_auth_exchange_result, build_grant_revoked,
    build_http_resp_body, build_http_resp_head, build_pair_decision, build_ping, build_pong,
    build_stream_reset, build_stream_window, build_ws_close, build_ws_msg, build_ws_opened,
    decode_frame, decode_json_object, decode_json_payload, encode_frame, encode_json_frame,
    extract_stream_id, AccessCheckPayload, AccessResultPayload, AuthErrorPayload, AuthHelloPayload,
    AuthOkPayload, DeviceAuthChallengePayload, DeviceAuthChallengeResultPayload,
    DeviceAuthExchangePayload, DeviceAuthExchangeResultPayload, Frame, FrameType,
    GrantRevokedAckPayload, GrantRevokedPayload, HttpReqHeadPayload, HttpRespHeadPayload,
    PairDecisionPayload, PairRequestPayload, ProtocolError, StreamResetPayload,
    StreamWindowPayload, WsClosePayload, WsOpenPayload, WsOpenedPayload, FLAG_BINARY, FLAG_FIN,
    FLAG_NONE, HEADER_SIZE_BYTES, HEARTBEAT_INTERVAL_SECONDS, HEARTBEAT_TIMEOUT_SECONDS,
    MAX_BODY_BYTES, MAX_CHUNK_BYTES, MAX_CONCURRENT_STREAMS, MAX_UPLOAD_BYTES, MAX_WS_MESSAGE_SIZE,
    STREAM_WINDOW_BYTES, VERSION,
};
pub use pairing::{
    AccessResponse, AccessState, ClaimPairingResponse, CreatePairingRequest,
    DeviceAuthChallengeRequest, DeviceAuthChallengeResponse, DeviceAuthExchangeRequest,
    DeviceAuthExchangeResponse, PairingStatus, PairingTicket, CLAIM_COOKIE_NAME,
    CLAIM_MEMORY_TTL_SECONDS, GRANT_COOKIE_PREFIX, GRANT_MAX_AGE_SECONDS, MAX_PAIRING_TTL_SECONDS,
    PAIRING_TTL_SECONDS,
};
pub use routing::{extract_device_query_values, raw_request_path, resolve_target_device};
