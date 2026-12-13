from __future__ import annotations

import json
import struct
from collections.abc import Mapping
from dataclasses import dataclass
from enum import IntEnum
from typing import Any

VERSION = 1
HEADER_STRUCT = struct.Struct("!BBIH")
HEADER_SIZE_BYTES = HEADER_STRUCT.size

MAX_CHUNK_BYTES = 65536
STREAM_WINDOW_BYTES = 524288
MAX_CONCURRENT_STREAMS = 64
HEARTBEAT_INTERVAL_SECONDS = 20
HEARTBEAT_TIMEOUT_SECONDS = 10

FLAG_NONE = 0
FLAG_FIN = 1
FLAG_BINARY = 2


class FrameType(IntEnum):
    AUTH_HELLO = 1
    AUTH_OK = 2
    AUTH_ERROR = 3
    PING = 4
    PONG = 5
    PAIR_REQUEST = 10
    PAIR_DECISION = 11
    GRANT_REVOKED = 12
    GRANT_REVOKED_ACK = 13
    ACCESS_CHECK = 14
    ACCESS_RESULT = 15
    DEVICE_AUTH_CHALLENGE = 16
    DEVICE_AUTH_CHALLENGE_RESULT = 17
    DEVICE_AUTH_EXCHANGE = 18
    DEVICE_AUTH_EXCHANGE_RESULT = 19
    HTTP_REQ_HEAD = 20
    HTTP_REQ_BODY = 21
    HTTP_RESP_HEAD = 22
    HTTP_RESP_BODY = 23
    WS_OPEN = 30
    WS_OPENED = 31
    WS_MSG = 32
    WS_CLOSE = 33
    STREAM_WINDOW = 40
    STREAM_RESET = 41


class ProtocolError(ValueError):
    """Raised when a remote tunnel v1 frame violates the binary or JSON wire contract."""


@dataclass(frozen=True)
class Frame:
    version: int
    frame_type: FrameType
    stream_id: int
    flags: int
    payload: bytes

    @property
    def is_fin(self) -> bool:
        return bool(self.flags & FLAG_FIN)

    @property
    def is_binary(self) -> bool:
        return bool(self.flags & FLAG_BINARY)


def encode_frame(
    frame_type: FrameType | int,
    stream_id: int = 0,
    payload: bytes | Mapping[str, Any] = b"",
    *,
    flags: int = FLAG_NONE,
    version: int = VERSION,
) -> bytes:
    if version != VERSION:
        raise ProtocolError(f"Unsupported frame version: {version}")
    try:
        resolved_type = FrameType(int(frame_type))
    except ValueError as exc:
        raise ProtocolError(f"Unknown frame type: {frame_type}") from exc
    if stream_id < 0 or stream_id > 0xFFFFFFFF:
        raise ProtocolError(f"streamId out of range: {stream_id}")
    if flags < 0 or flags > 0xFFFF:
        raise ProtocolError(f"flags out of range: {flags}")

    if isinstance(payload, Mapping):
        raw_payload = json.dumps(payload, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    elif isinstance(payload, (bytes, bytearray, memoryview)):
        raw_payload = bytes(payload)
    else:
        raise ProtocolError(f"Unsupported frame payload type: {type(payload).__name__}")

    header = HEADER_STRUCT.pack(version, int(resolved_type), stream_id, flags)
    return header + raw_payload


def extract_stream_id(data: bytes | bytearray | memoryview) -> int:
    if len(data) < HEADER_SIZE_BYTES:
        raise ProtocolError(f"Frame shorter than {HEADER_SIZE_BYTES} bytes")
    return int(HEADER_STRUCT.unpack_from(data, 0)[2])


def decode_frame(data: bytes | bytearray | memoryview) -> Frame:
    raw = bytes(data)
    if len(raw) < HEADER_SIZE_BYTES:
        raise ProtocolError(f"Frame shorter than {HEADER_SIZE_BYTES} bytes")
    version, raw_type, stream_id, flags = HEADER_STRUCT.unpack_from(raw, 0)
    if version != VERSION:
        raise ProtocolError(f"Unsupported frame version: {version}")
    try:
        frame_type = FrameType(raw_type)
    except ValueError as exc:
        raise ProtocolError(f"Unknown frame type: {raw_type}") from exc
    return Frame(
        version=version,
        frame_type=frame_type,
        stream_id=stream_id,
        flags=flags,
        payload=raw[HEADER_SIZE_BYTES:],
    )


def decode_json_payload(frame: Frame) -> dict[str, Any]:
    try:
        parsed = json.loads(frame.payload.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise ProtocolError(f"Invalid JSON payload for {frame.frame_type.name}") from exc
    if not isinstance(parsed, dict):
        raise ProtocolError(f"Expected JSON object payload for {frame.frame_type.name}")
    return parsed


def build_auth_hello(*, server_device_id: str, device_secret: str) -> bytes:
    return encode_frame(
        FrameType.AUTH_HELLO,
        0,
        {"serverDeviceId": server_device_id, "deviceSecret": device_secret},
        flags=FLAG_FIN,
    )


def build_ping(payload: Mapping[str, Any] | bytes = b"") -> bytes:
    return encode_frame(FrameType.PING, 0, payload, flags=FLAG_FIN)


def build_pong(payload: Mapping[str, Any] | bytes = b"") -> bytes:
    return encode_frame(FrameType.PONG, 0, payload, flags=FLAG_FIN)


def build_pair_decision(
    *,
    request_id: str,
    approved: bool,
    grant_id: str | None = None,
    device_token: str | None = None,
) -> bytes:
    body: dict[str, Any] = {
        "requestId": request_id,
        "approved": approved,
    }
    if approved and grant_id and device_token:
        body["grantId"] = grant_id
        body["deviceToken"] = device_token
    return encode_frame(FrameType.PAIR_DECISION, 0, body, flags=FLAG_FIN)


def build_grant_revoked(grant_id: str) -> bytes:
    return encode_frame(FrameType.GRANT_REVOKED, 0, {"grantId": grant_id}, flags=FLAG_FIN)


def build_access_result(
    *,
    request_id: str,
    authorized: bool,
    grant_id: str | None = None,
) -> bytes:
    body: dict[str, Any] = {
        "requestId": request_id,
        "authorized": authorized,
    }
    if authorized and grant_id:
        body["grantId"] = grant_id
    return encode_frame(FrameType.ACCESS_RESULT, 0, body, flags=FLAG_FIN)


def build_device_auth_challenge_result(
    *,
    request_id: str,
    ok: bool,
    error_code: str | None = None,
    challenge_id: str | None = None,
    nonce: str | None = None,
    server_device_id: str | None = None,
    expires_at: str | None = None,
) -> bytes:
    body: dict[str, Any] = {
        "requestId": request_id,
        "ok": ok,
    }
    if ok:
        if challenge_id:
            body["challengeId"] = challenge_id
        if nonce:
            body["nonce"] = nonce
        if server_device_id:
            body["serverDeviceId"] = server_device_id
        if expires_at:
            body["expiresAt"] = expires_at
    elif error_code:
        body["errorCode"] = error_code
    return encode_frame(FrameType.DEVICE_AUTH_CHALLENGE_RESULT, 0, body, flags=FLAG_FIN)


def build_device_auth_exchange_result(
    *,
    request_id: str,
    ok: bool,
    error_code: str | None = None,
    grant_id: str | None = None,
    device_token: str | None = None,
    server_device_id: str | None = None,
) -> bytes:
    body: dict[str, Any] = {
        "requestId": request_id,
        "ok": ok,
    }
    if ok:
        if grant_id:
            body["grantId"] = grant_id
        if device_token:
            body["deviceToken"] = device_token
        if server_device_id:
            body["serverDeviceId"] = server_device_id
    elif error_code:
        body["errorCode"] = error_code
    return encode_frame(FrameType.DEVICE_AUTH_EXCHANGE_RESULT, 0, body, flags=FLAG_FIN)


def build_http_resp_head(
    stream_id: int,
    *,
    status: int,
    grant_id: str,
    headers: list[list[str]],
) -> bytes:
    return encode_frame(
        FrameType.HTTP_RESP_HEAD,
        stream_id,
        {"status": status, "grantId": grant_id, "headers": headers},
        flags=FLAG_NONE,
    )


def build_http_resp_body(stream_id: int, chunk: bytes, *, fin: bool) -> bytes:
    return encode_frame(
        FrameType.HTTP_RESP_BODY,
        stream_id,
        chunk,
        flags=FLAG_FIN if fin else FLAG_NONE,
    )


def build_ws_opened(stream_id: int, *, grant_id: str) -> bytes:
    return encode_frame(FrameType.WS_OPENED, stream_id, {"grantId": grant_id}, flags=FLAG_NONE)


def build_ws_msg(stream_id: int, data: bytes | str, *, binary: bool) -> bytes:
    payload = data if isinstance(data, bytes) else data.encode("utf-8")
    return encode_frame(
        FrameType.WS_MSG,
        stream_id,
        payload,
        flags=FLAG_BINARY if binary else FLAG_NONE,
    )


def build_ws_close(stream_id: int, *, code: int = 1000, reason: str = "") -> bytes:
    return encode_frame(
        FrameType.WS_CLOSE,
        stream_id,
        {"code": code, "reason": reason},
        flags=FLAG_FIN,
    )


def build_stream_window(stream_id: int, delta_bytes: int) -> bytes:
    return encode_frame(
        FrameType.STREAM_WINDOW,
        stream_id,
        {"deltaBytes": delta_bytes},
        flags=FLAG_NONE,
    )


def build_stream_reset(stream_id: int, *, code: str, reason: str = "") -> bytes:
    return encode_frame(
        FrameType.STREAM_RESET,
        stream_id,
        {"code": code, "reason": reason},
        flags=FLAG_FIN,
    )
