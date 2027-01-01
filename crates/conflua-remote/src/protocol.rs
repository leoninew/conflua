//! Thin re-export and adapter layer delegating Conflua tunnel v1 framing to `conflua-protocol`.

pub use conflua_protocol::{
    build_access_result, build_auth_hello, build_auth_hello_with_metadata,
    build_device_auth_challenge_result, build_device_auth_exchange_result, build_grant_revoked,
    build_http_resp_body, build_http_resp_head, build_pair_decision, build_ping, build_pong,
    build_stream_reset, build_stream_window, build_ws_close, build_ws_msg, build_ws_opened,
    decode_frame, decode_json_object, encode_frame, encode_json_frame, extract_stream_id, Frame,
    FrameType, ProtocolError, FLAG_BINARY, FLAG_FIN, FLAG_NONE, HEADER_SIZE_BYTES,
    HEARTBEAT_INTERVAL_SECONDS, HEARTBEAT_TIMEOUT_SECONDS, MAX_BODY_BYTES, MAX_CHUNK_BYTES,
    MAX_CONCURRENT_STREAMS, MAX_UPLOAD_BYTES, MAX_WS_MESSAGE_SIZE, STREAM_WINDOW_BYTES, VERSION,
};

use serde_json::{Map, Value};

/// Decode a frame payload into a dynamic JSON object (retaining the existing `conflua-remote`
/// signature while delegating directly to `conflua_protocol::decode_json_object`).
pub fn decode_json_payload(frame: &Frame) -> Result<Map<String, Value>, ProtocolError> {
    decode_json_object(frame)
}
