import json
import struct
from pathlib import Path

import pytest

from conflua.infrastructure.remote_access import protocol

FRAMES_FIXTURE = Path(__file__).parents[4] / "gate" / "protocol" / "v1" / "fixtures" / "frames.json"


def test_protocol_constants_match_frozen_frames_fixture() -> None:
    fixture = json.loads(FRAMES_FIXTURE.read_text(encoding="utf-8"))

    assert fixture["version"] == protocol.VERSION
    assert fixture["headerSizeBytes"] == protocol.HEADER_SIZE_BYTES

    limits = fixture["limits"]
    assert limits["maxChunkBytes"] == protocol.MAX_CHUNK_BYTES
    assert limits["streamWindowBytes"] == protocol.STREAM_WINDOW_BYTES
    assert limits["maxConcurrentStreams"] == protocol.MAX_CONCURRENT_STREAMS
    assert limits["maxBodyBytes"] == protocol.MAX_BODY_BYTES
    assert limits["maxUploadBytes"] == protocol.MAX_UPLOAD_BYTES
    assert limits["heartbeatIntervalSeconds"] == protocol.HEARTBEAT_INTERVAL_SECONDS
    assert limits["heartbeatTimeoutSeconds"] == protocol.HEARTBEAT_TIMEOUT_SECONDS

    flags = fixture["flags"]
    assert flags["none"] == protocol.FLAG_NONE
    assert flags["fin"] == protocol.FLAG_FIN
    assert flags["binary"] == protocol.FLAG_BINARY

    frame_types = fixture["frameTypes"]
    assert frame_types["authHello"] == protocol.FrameType.AUTH_HELLO
    assert frame_types["authOk"] == protocol.FrameType.AUTH_OK
    assert frame_types["authError"] == protocol.FrameType.AUTH_ERROR
    assert frame_types["ping"] == protocol.FrameType.PING
    assert frame_types["pong"] == protocol.FrameType.PONG
    assert frame_types["pairRequest"] == protocol.FrameType.PAIR_REQUEST
    assert frame_types["pairDecision"] == protocol.FrameType.PAIR_DECISION
    assert frame_types["grantRevoked"] == protocol.FrameType.GRANT_REVOKED
    assert frame_types["grantRevokedAck"] == protocol.FrameType.GRANT_REVOKED_ACK
    assert frame_types["accessCheck"] == protocol.FrameType.ACCESS_CHECK
    assert frame_types["accessResult"] == protocol.FrameType.ACCESS_RESULT
    assert frame_types["httpReqHead"] == protocol.FrameType.HTTP_REQ_HEAD
    assert frame_types["httpReqBody"] == protocol.FrameType.HTTP_REQ_BODY
    assert frame_types["httpRespHead"] == protocol.FrameType.HTTP_RESP_HEAD
    assert frame_types["httpRespBody"] == protocol.FrameType.HTTP_RESP_BODY
    assert frame_types["wsOpen"] == protocol.FrameType.WS_OPEN
    assert frame_types["wsOpened"] == protocol.FrameType.WS_OPENED
    assert frame_types["wsMsg"] == protocol.FrameType.WS_MSG
    assert frame_types["wsClose"] == protocol.FrameType.WS_CLOSE
    assert frame_types["streamWindow"] == protocol.FrameType.STREAM_WINDOW
    assert frame_types["streamReset"] == protocol.FrameType.STREAM_RESET


def test_encode_and_decode_all_fixture_samples() -> None:
    fixture = json.loads(FRAMES_FIXTURE.read_text(encoding="utf-8"))
    for sample in fixture["samples"]:
        encoded = protocol.encode_frame(
            sample["type"],
            sample["streamId"],
            sample["payload"],
            flags=sample["flags"],
            version=sample["version"],
        )
        ver, ftype, sid, flags = struct.unpack("!BBIH", encoded[:8])
        assert (ver, ftype, sid, flags) == (
            sample["version"],
            sample["type"],
            sample["streamId"],
            sample["flags"],
        )

        decoded = protocol.decode_frame(encoded)
        assert decoded.version == sample["version"]
        assert int(decoded.frame_type) == sample["type"]
        assert decoded.stream_id == sample["streamId"]
        assert decoded.flags == sample["flags"]
        assert decoded.is_control == (sample["streamId"] == 0)
        assert protocol.decode_json_payload(decoded) == sample["payload"]


def test_decode_rejects_invalid_headers_and_payloads() -> None:
    with pytest.raises(protocol.ProtocolError, match="shorter than 8"):
        protocol.decode_frame(b"\x01\x02\x00")

    bad_version = struct.pack("!BBIH", 9, 1, 0, 0)
    with pytest.raises(protocol.ProtocolError, match="Unsupported frame version"):
        protocol.decode_frame(bad_version)

    bad_type = struct.pack("!BBIH", 1, 250, 0, 0)
    with pytest.raises(protocol.ProtocolError, match="Unknown frame type"):
        protocol.decode_frame(bad_type)

    bad_json_frame = protocol.decode_frame(
        protocol.encode_frame(protocol.FrameType.PING, 0, b"not-json")
    )
    with pytest.raises(protocol.ProtocolError, match="Invalid JSON"):
        protocol.decode_json_payload(bad_json_frame)


def test_device_auth_frames_16_to_19_round_trip() -> None:
    assert int(protocol.FrameType.DEVICE_AUTH_CHALLENGE) == 16
    assert int(protocol.FrameType.DEVICE_AUTH_CHALLENGE_RESULT) == 17
    assert int(protocol.FrameType.DEVICE_AUTH_EXCHANGE) == 18
    assert int(protocol.FrameType.DEVICE_AUTH_EXCHANGE_RESULT) == 19

    challenge_ok = protocol.decode_frame(
        protocol.build_device_auth_challenge_result(
            request_id="req_1",
            ok=True,
            challenge_id="chl_123",
            nonce="nonce_abc",
            server_device_id="pc-home-01",
            expires_at="2026-12-12T12:00:30Z",
        )
    )
    assert challenge_ok.frame_type == protocol.FrameType.DEVICE_AUTH_CHALLENGE_RESULT
    assert challenge_ok.is_control and challenge_ok.is_fin
    assert protocol.decode_json_payload(challenge_ok) == {
        "requestId": "req_1",
        "ok": True,
        "challengeId": "chl_123",
        "nonce": "nonce_abc",
        "serverDeviceId": "pc-home-01",
        "expiresAt": "2026-12-12T12:00:30Z",
    }

    challenge_err = protocol.decode_frame(
        protocol.build_device_auth_challenge_result(
            request_id="req_2",
            ok=False,
            error_code="device_not_trusted",
        )
    )
    assert protocol.decode_json_payload(challenge_err) == {
        "requestId": "req_2",
        "ok": False,
        "errorCode": "device_not_trusted",
    }

    exchange_ok = protocol.decode_frame(
        protocol.build_device_auth_exchange_result(
            request_id="req_3",
            ok=True,
            grant_id="grant_1",
            device_token="tok_xyz",
            server_device_id="pc-home-01",
        )
    )
    assert exchange_ok.frame_type == protocol.FrameType.DEVICE_AUTH_EXCHANGE_RESULT
    assert protocol.decode_json_payload(exchange_ok) == {
        "requestId": "req_3",
        "ok": True,
        "grantId": "grant_1",
        "deviceToken": "tok_xyz",
        "serverDeviceId": "pc-home-01",
    }

    exchange_err = protocol.decode_frame(
        protocol.build_device_auth_exchange_result(
            request_id="req_4",
            ok=False,
            error_code="auth_challenge_expired",
        )
    )
    assert protocol.decode_json_payload(exchange_err) == {
        "requestId": "req_4",
        "ok": False,
        "errorCode": "auth_challenge_expired",
    }
