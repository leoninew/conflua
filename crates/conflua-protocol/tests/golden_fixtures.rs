use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use conflua_protocol::{
    build_access_result, build_auth_hello, build_device_auth_challenge_result,
    build_device_auth_exchange_result, build_grant_revoked, build_http_resp_body,
    build_http_resp_head, build_pair_decision, build_ping, build_pong, build_stream_reset,
    build_stream_window, build_ws_close, build_ws_msg, build_ws_opened, decode_frame,
    decode_json_object, decode_json_payload, encode_frame, encode_json_frame,
    extract_device_query_values, extract_stream_id, is_valid_client_device_id,
    is_valid_server_device_id, raw_request_path, resolve_target_device, AccessCheckPayload,
    AccessResponse, AccessResultPayload, AuthErrorPayload, AuthHelloPayload, AuthOkPayload,
    ClaimPairingResponse, CreatePairingRequest, DeviceAuthChallengePayload,
    DeviceAuthChallengeRequest, DeviceAuthChallengeResponse, DeviceAuthChallengeResultPayload,
    DeviceAuthExchangePayload, DeviceAuthExchangeRequest, DeviceAuthExchangeResponse,
    DeviceAuthExchangeResultPayload, ErrorBody, ErrorCode, FrameType, GrantRevokedPayload,
    HttpReqHeadPayload, HttpRespHeadPayload, PairDecisionPayload, PairRequestPayload,
    PairingTicket, ProtocolError, StreamResetPayload, StreamWindowPayload, WsClosePayload,
    WsOpenPayload, WsOpenedPayload, CLAIM_COOKIE_NAME, CLAIM_MEMORY_TTL_SECONDS, DEVICE_HEADER,
    DEVICE_QUERY_PARAM, FLAG_BINARY, FLAG_FIN, FLAG_NONE, GRANT_COOKIE_PREFIX,
    GRANT_MAX_AGE_SECONDS, HEADER_SIZE_BYTES, HEARTBEAT_INTERVAL_SECONDS,
    HEARTBEAT_TIMEOUT_SECONDS, MAX_BODY_BYTES, MAX_CHUNK_BYTES, MAX_CONCURRENT_STREAMS,
    MAX_PAIRING_TTL_SECONDS, MAX_UPLOAD_BYTES, PAIRING_TTL_SECONDS, REQUEST_ID_HEADER,
    SERVER_DEVICE_ID_PATTERN, STREAM_WINDOW_BYTES, VERSION,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

fn crate_fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("v1")
}

fn go_fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("workspace root")
        .join("gate")
        .join("protocol")
        .join("v1")
        .join("fixtures")
}

fn read_fixture<T: DeserializeOwned>(name: &str) -> T {
    let path = crate_fixtures_dir().join(name);
    let raw = std::fs::read(&path)
        .unwrap_or_else(|err| panic!("failed to read fixture {}: {err}", path.display()));
    serde_json::from_slice(&raw)
        .unwrap_or_else(|err| panic!("failed to parse fixture {}: {err}", path.display()))
}

fn assert_typed_sample_roundtrip<T: Serialize + DeserializeOwned>(
    frame: &conflua_protocol::Frame,
    expected_json: &Value,
) {
    let typed: T = decode_json_payload(frame).expect("typed decode");
    let reencoded = serde_json::to_value(&typed).expect("typed serialize");
    assert_eq!(
        &reencoded, expected_json,
        "typed roundtrip mismatch for {:?}",
        frame.frame_type
    );
}

#[test]
fn golden_fixtures_match_go_gate_fixtures_byte_for_byte() {
    for name in ["errors.json", "frames.json", "pairing.json"] {
        let rust_path = crate_fixtures_dir().join(name);
        let go_path = go_fixtures_dir().join(name);
        let rust_bytes = std::fs::read(&rust_path)
            .unwrap_or_else(|err| panic!("read {}: {err}", rust_path.display()));
        let go_bytes = std::fs::read(&go_path)
            .unwrap_or_else(|err| panic!("read {}: {err}", go_path.display()));
        assert_eq!(
            rust_bytes,
            go_bytes,
            "golden fixture {name} drifted between {} and {}",
            rust_path.display(),
            go_path.display()
        );
    }
}

#[test]
fn frames_fixture_contract_and_all_18_samples_roundtrip() {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct FrameSample {
        name: String,
        version: u8,
        #[serde(rename = "type")]
        frame_type: u8,
        stream_id: u32,
        flags: u16,
        payload: Value,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct FramesFixture {
        version: u8,
        header_size_bytes: usize,
        limits: BTreeMap<String, usize>,
        flags: BTreeMap<String, u16>,
        frame_types: BTreeMap<String, u8>,
        samples: Vec<FrameSample>,
    }

    let fx: FramesFixture = read_fixture("frames.json");
    assert_eq!(fx.version, VERSION);
    assert_eq!(fx.header_size_bytes, HEADER_SIZE_BYTES);
    assert_eq!(fx.limits["maxChunkBytes"], MAX_CHUNK_BYTES);
    assert_eq!(fx.limits["streamWindowBytes"], STREAM_WINDOW_BYTES);
    assert_eq!(fx.limits["maxConcurrentStreams"], MAX_CONCURRENT_STREAMS);
    assert_eq!(fx.limits["maxBodyBytes"], MAX_BODY_BYTES);
    assert_eq!(fx.limits["maxUploadBytes"], MAX_UPLOAD_BYTES);
    assert_eq!(
        fx.limits["heartbeatIntervalSeconds"],
        HEARTBEAT_INTERVAL_SECONDS as usize
    );
    assert_eq!(
        fx.limits["heartbeatTimeoutSeconds"],
        HEARTBEAT_TIMEOUT_SECONDS as usize
    );
    assert_eq!(fx.flags["none"], FLAG_NONE);
    assert_eq!(fx.flags["fin"], FLAG_FIN);
    assert_eq!(fx.flags["binary"], FLAG_BINARY);

    let expected_types: &[(&str, FrameType)] = &[
        ("authHello", FrameType::AuthHello),
        ("authOk", FrameType::AuthOk),
        ("authError", FrameType::AuthError),
        ("ping", FrameType::Ping),
        ("pong", FrameType::Pong),
        ("pairRequest", FrameType::PairRequest),
        ("pairDecision", FrameType::PairDecision),
        ("grantRevoked", FrameType::GrantRevoked),
        ("grantRevokedAck", FrameType::GrantRevokedAck),
        ("accessCheck", FrameType::AccessCheck),
        ("accessResult", FrameType::AccessResult),
        ("deviceAuthChallenge", FrameType::DeviceAuthChallenge),
        (
            "deviceAuthChallengeResult",
            FrameType::DeviceAuthChallengeResult,
        ),
        ("deviceAuthExchange", FrameType::DeviceAuthExchange),
        (
            "deviceAuthExchangeResult",
            FrameType::DeviceAuthExchangeResult,
        ),
        ("httpReqHead", FrameType::HttpReqHead),
        ("httpReqBody", FrameType::HttpReqBody),
        ("httpRespHead", FrameType::HttpRespHead),
        ("httpRespBody", FrameType::HttpRespBody),
        ("wsOpen", FrameType::WsOpen),
        ("wsOpened", FrameType::WsOpened),
        ("wsMsg", FrameType::WsMsg),
        ("wsClose", FrameType::WsClose),
        ("streamWindow", FrameType::StreamWindow),
        ("streamReset", FrameType::StreamReset),
    ];
    assert_eq!(expected_types.len(), 25);
    assert_eq!(fx.frame_types.len(), 25);
    assert_eq!(FrameType::ALL.len(), 25);

    let mut valid_raw_types = HashSet::new();
    for &(name, want) in expected_types {
        let got = *fx
            .frame_types
            .get(name)
            .unwrap_or_else(|| panic!("missing frame type {name} in frames.json"));
        assert_eq!(got, want.as_u8(), "frame type {name} mismatch");
        assert_eq!(FrameType::from_u8(got), Some(want));
        assert!(FrameType::is_valid(got));
        valid_raw_types.insert(got);
    }
    for raw in 0u8..=u8::MAX {
        assert_eq!(
            FrameType::is_valid(raw),
            valid_raw_types.contains(&raw),
            "unexpected validity for raw frame type {raw}"
        );
    }

    assert_eq!(fx.samples.len(), 18);
    for sample in &fx.samples {
        let ft = FrameType::from_u8(sample.frame_type)
            .unwrap_or_else(|| panic!("unknown sample frame type for {}", sample.name));
        let payload_bytes = serde_json::to_vec(&sample.payload).expect("serialize sample payload");
        let wire = encode_frame(ft, sample.stream_id, sample.flags, &payload_bytes);

        // Exact big-endian 8-byte header: [version:1B][type:1B][streamId:4B][flags:2B]
        assert_eq!(wire[0], sample.version);
        assert_eq!(wire[1], sample.frame_type);
        assert_eq!(
            u32::from_be_bytes([wire[2], wire[3], wire[4], wire[5]]),
            sample.stream_id
        );
        assert_eq!(u16::from_be_bytes([wire[6], wire[7]]), sample.flags);
        assert_eq!(extract_stream_id(&wire).unwrap(), sample.stream_id);

        let decoded = decode_frame(&wire).expect("decode_frame");
        assert_eq!(decoded.version, sample.version);
        assert_eq!(decoded.frame_type, ft);
        assert_eq!(decoded.stream_id, sample.stream_id);
        assert_eq!(decoded.flags, sample.flags);
        assert_eq!(decoded.is_fin(), (sample.flags & FLAG_FIN) != 0);
        assert_eq!(decoded.is_binary(), (sample.flags & FLAG_BINARY) != 0);

        let got_obj: Value = decode_json_payload(&decoded).expect("decode Value");
        assert_eq!(
            got_obj, sample.payload,
            "sample {} Value mismatch",
            sample.name
        );
        let obj_map = decode_json_object(&decoded).expect("decode_json_object");
        assert_eq!(Value::Object(obj_map), sample.payload);

        match ft {
            FrameType::AuthHello => {
                assert_typed_sample_roundtrip::<AuthHelloPayload>(&decoded, &sample.payload)
            }
            FrameType::AuthOk => {
                assert_typed_sample_roundtrip::<AuthOkPayload>(&decoded, &sample.payload)
            }
            FrameType::AuthError => {
                assert_typed_sample_roundtrip::<AuthErrorPayload>(&decoded, &sample.payload)
            }
            FrameType::PairRequest => {
                assert_typed_sample_roundtrip::<PairRequestPayload>(&decoded, &sample.payload)
            }
            FrameType::PairDecision => {
                assert_typed_sample_roundtrip::<PairDecisionPayload>(&decoded, &sample.payload)
            }
            FrameType::GrantRevoked => {
                assert_typed_sample_roundtrip::<GrantRevokedPayload>(&decoded, &sample.payload)
            }
            FrameType::AccessCheck => {
                assert_typed_sample_roundtrip::<AccessCheckPayload>(&decoded, &sample.payload)
            }
            FrameType::AccessResult => {
                assert_typed_sample_roundtrip::<AccessResultPayload>(&decoded, &sample.payload)
            }
            FrameType::DeviceAuthChallenge => assert_typed_sample_roundtrip::<
                DeviceAuthChallengePayload,
            >(&decoded, &sample.payload),
            FrameType::DeviceAuthChallengeResult => assert_typed_sample_roundtrip::<
                DeviceAuthChallengeResultPayload,
            >(&decoded, &sample.payload),
            FrameType::DeviceAuthExchange => assert_typed_sample_roundtrip::<
                DeviceAuthExchangePayload,
            >(&decoded, &sample.payload),
            FrameType::DeviceAuthExchangeResult => assert_typed_sample_roundtrip::<
                DeviceAuthExchangeResultPayload,
            >(&decoded, &sample.payload),
            FrameType::HttpReqHead => {
                assert_typed_sample_roundtrip::<HttpReqHeadPayload>(&decoded, &sample.payload)
            }
            FrameType::HttpRespHead => {
                assert_typed_sample_roundtrip::<HttpRespHeadPayload>(&decoded, &sample.payload)
            }
            FrameType::WsOpen => {
                assert_typed_sample_roundtrip::<WsOpenPayload>(&decoded, &sample.payload)
            }
            FrameType::WsOpened => {
                assert_typed_sample_roundtrip::<WsOpenedPayload>(&decoded, &sample.payload)
            }
            FrameType::StreamWindow => {
                assert_typed_sample_roundtrip::<StreamWindowPayload>(&decoded, &sample.payload)
            }
            FrameType::StreamReset => {
                assert_typed_sample_roundtrip::<StreamResetPayload>(&decoded, &sample.payload)
            }
            other => panic!("unexpected sample frame type {other:?}"),
        }
    }
}

#[test]
fn errors_fixture_contract_covers_all_13_codes() {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ErrorEntry {
        code: ErrorCode,
        http_status: u16,
        #[serde(default)]
        headers: BTreeMap<String, String>,
        body: ErrorBody,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ErrorsFixture {
        request_id_header: String,
        device_header: String,
        device_query_param: String,
        server_device_id_pattern: String,
        cookie_name_prefix: String,
        errors: Vec<ErrorEntry>,
    }

    let fx: ErrorsFixture = read_fixture("errors.json");
    assert_eq!(fx.request_id_header, REQUEST_ID_HEADER);
    assert_eq!(fx.device_header, DEVICE_HEADER);
    assert_eq!(fx.device_query_param, DEVICE_QUERY_PARAM);
    assert_eq!(fx.server_device_id_pattern, SERVER_DEVICE_ID_PATTERN);
    assert_eq!(fx.cookie_name_prefix, GRANT_COOKIE_PREFIX);
    assert_eq!(fx.errors.len(), ErrorCode::ALL.len());

    let mut seen = HashSet::new();
    for item in &fx.errors {
        seen.insert(item.code);
        let spec = item.code.spec();
        assert_eq!(spec.http_status, item.http_status);
        assert_eq!(item.code.http_status(), item.http_status);
        assert_eq!(spec.default_message, item.body.error);
        assert_eq!(item.code.default_message(), item.body.error);
        assert_eq!(ErrorCode::from_str(item.code.as_str()).unwrap(), item.code);
        assert_eq!(item.code.to_string(), item.code.as_str());

        let built = ErrorBody::for_code(item.code, item.body.request_id.clone());
        assert_eq!(built, item.body);
        let serialized = serde_json::to_value(&built).expect("serialize ErrorBody");
        assert_eq!(serialized["code"], item.code.as_str());
        assert_eq!(serialized["error"], item.body.error);
        assert_eq!(serialized["requestId"], item.body.request_id);

        if item.code == ErrorCode::PairingRateLimited {
            assert_eq!(
                item.headers.get("Retry-After").map(String::as_str),
                Some("30")
            );
        }
    }
    assert_eq!(seen.len(), ErrorCode::ALL.len());
    assert!(ErrorCode::from_str("nonexistent_error_code").is_err());
}

#[test]
fn pairing_fixture_contract_and_roundtrips() {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct CookiePolicy {
        grant_prefix: String,
        claim_cookie: String,
        grant_max_age_seconds: u64,
        pairing_ttl_seconds: u64,
        claim_memory_ttl_seconds: u64,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct PairingFixture {
        cookie_policy: CookiePolicy,
        access_responses: Vec<AccessResponse>,
        create_pairing_request: CreatePairingRequest,
        create_pairing_response: PairingTicket,
        pairing_status_samples: Vec<PairingTicket>,
        claim_pairing_response: ClaimPairingResponse,
        device_auth_challenge_request: DeviceAuthChallengeRequest,
        device_auth_challenge_response: DeviceAuthChallengeResponse,
        device_auth_exchange_request: DeviceAuthExchangeRequest,
        device_auth_exchange_response: DeviceAuthExchangeResponse,
    }

    let fx: PairingFixture = read_fixture("pairing.json");
    assert_eq!(fx.cookie_policy.grant_prefix, GRANT_COOKIE_PREFIX);
    assert_eq!(fx.cookie_policy.claim_cookie, CLAIM_COOKIE_NAME);
    assert_eq!(
        fx.cookie_policy.grant_max_age_seconds,
        GRANT_MAX_AGE_SECONDS
    );
    assert_eq!(fx.cookie_policy.pairing_ttl_seconds, PAIRING_TTL_SECONDS);
    assert_eq!(
        fx.cookie_policy.claim_memory_ttl_seconds,
        CLAIM_MEMORY_TTL_SECONDS
    );
    assert_eq!(MAX_PAIRING_TTL_SECONDS, 180);

    assert_eq!(fx.access_responses.len(), 4);
    assert_eq!(fx.pairing_status_samples.len(), 5);
    assert_eq!(fx.claim_pairing_response.status, "claimed");
    assert!(!fx.device_auth_challenge_request.client_device_id.is_empty());
    assert!(!fx.device_auth_challenge_response.challenge_id.is_empty());
    assert!(!fx.device_auth_exchange_request.signature.is_empty());
    assert_eq!(fx.device_auth_exchange_response.status, "authorized");

    // Verify optional device identity fields are omitted on legacy CreatePairingRequest.
    let raw_create = serde_json::to_value(&fx.create_pairing_request).expect("serialize");
    assert_eq!(raw_create, json!({ "deviceLabel": "iPhone Safari" }));

    // Verify raw JSON equality against fixture sections after round-trip serialization.
    let raw_fx: Value = read_fixture("pairing.json");
    assert_eq!(
        serde_json::to_value(&fx.access_responses).unwrap(),
        raw_fx["accessResponses"]
    );
    assert_eq!(
        serde_json::to_value(&fx.create_pairing_response).unwrap(),
        raw_fx["createPairingResponse"]
    );
    assert_eq!(
        serde_json::to_value(&fx.pairing_status_samples).unwrap(),
        raw_fx["pairingStatusSamples"]
    );
    assert_eq!(
        serde_json::to_value(&fx.claim_pairing_response).unwrap(),
        raw_fx["claimPairingResponse"]
    );
    assert_eq!(
        serde_json::to_value(&fx.device_auth_challenge_request).unwrap(),
        raw_fx["deviceAuthChallengeRequest"]
    );
    assert_eq!(
        serde_json::to_value(&fx.device_auth_challenge_response).unwrap(),
        raw_fx["deviceAuthChallengeResponse"]
    );
    assert_eq!(
        serde_json::to_value(&fx.device_auth_exchange_request).unwrap(),
        raw_fx["deviceAuthExchangeRequest"]
    );
    assert_eq!(
        serde_json::to_value(&fx.device_auth_exchange_response).unwrap(),
        raw_fx["deviceAuthExchangeResponse"]
    );
}

#[test]
fn pair_request_payload_optional_device_identity_omitempty() {
    let legacy = PairRequestPayload {
        request_id: "pair_1".into(),
        server_device_id: "pc-home-01".into(),
        device_label: "Web Browser".into(),
        fingerprint: "abcd1234".into(),
        confirm_code: "123456".into(),
        expires_at: "2026-12-12T12:00:00Z".into(),
        client_device_id: None,
        client_key_algorithm: None,
        client_public_key: None,
        client_proof: None,
        client_proof_issued_at: None,
    };
    let raw = encode_json_frame(FrameType::PairRequest, 0, FLAG_FIN, &legacy).unwrap();
    let frame = decode_frame(&raw).unwrap();
    let obj = decode_json_object(&frame).unwrap();
    for omitted in [
        "clientDeviceId",
        "clientKeyAlgorithm",
        "clientPublicKey",
        "clientProof",
        "clientProofIssuedAt",
    ] {
        assert!(
            !obj.contains_key(omitted),
            "expected optional field {omitted:?} to be omitted, got {obj:?}"
        );
    }

    let with_identity = PairRequestPayload {
        client_device_id: Some("and-9f8e7d6c5b4a3210".into()),
        client_key_algorithm: Some("ecdsa-p256".into()),
        client_public_key: Some("spki-key-b64url".into()),
        client_proof: Some("sig-proof-b64url".into()),
        client_proof_issued_at: Some("2026-12-12T11:45:00Z".into()),
        ..legacy
    };
    let raw_id = encode_json_frame(FrameType::PairRequest, 0, FLAG_FIN, &with_identity).unwrap();
    let frame_id = decode_frame(&raw_id).unwrap();
    let decoded: PairRequestPayload = decode_json_payload(&frame_id).unwrap();
    assert_eq!(decoded, with_identity);
}

#[test]
fn device_auth_frames_typed_roundtrip_and_convenience_builders() {
    let chal = DeviceAuthChallengePayload {
        request_id: "req-1".into(),
        client_device_id: "and-9f8e7d6c5b4a3210".into(),
        access_mode: "gate".into(),
    };
    let f_chal = decode_frame(
        &encode_json_frame(FrameType::DeviceAuthChallenge, 0, FLAG_FIN, &chal).unwrap(),
    )
    .unwrap();
    assert_eq!(
        decode_json_payload::<DeviceAuthChallengePayload>(&f_chal).unwrap(),
        chal
    );

    let f_chal_err = decode_frame(&build_device_auth_challenge_result(
        "req-1",
        false,
        Some(ErrorCode::DeviceNotTrusted.as_str()),
        Some("ignored-when-err"),
        None,
        None,
        None,
    ))
    .unwrap();
    let chal_err_obj = decode_json_object(&f_chal_err).unwrap();
    assert_eq!(chal_err_obj.get("ok"), Some(&json!(false)));
    assert_eq!(
        chal_err_obj.get("errorCode"),
        Some(&json!("device_not_trusted"))
    );
    assert!(!chal_err_obj.contains_key("challengeId"));

    let exch = DeviceAuthExchangePayload {
        request_id: "req-2".into(),
        challenge_id: "chl_123".into(),
        client_device_id: "and-9f8e7d6c5b4a3210".into(),
        signature: "sig_abc".into(),
        access_mode: "gate".into(),
    };
    let f_exch = decode_frame(
        &encode_json_frame(FrameType::DeviceAuthExchange, 0, FLAG_FIN, &exch).unwrap(),
    )
    .unwrap();
    assert_eq!(
        decode_json_payload::<DeviceAuthExchangePayload>(&f_exch).unwrap(),
        exch
    );

    let f_exch_ok = decode_frame(&build_device_auth_exchange_result(
        "req-2",
        true,
        Some("ignored-when-ok"),
        Some("grant-99"),
        Some("tok-99"),
        Some("pc-home-01"),
    ))
    .unwrap();
    let exch_ok: DeviceAuthExchangeResultPayload = decode_json_payload(&f_exch_ok).unwrap();
    assert_eq!(
        exch_ok,
        DeviceAuthExchangeResultPayload {
            request_id: "req-2".into(),
            ok: true,
            error_code: None,
            grant_id: Some("grant-99".into()),
            device_token: Some("tok-99".into()),
            server_device_id: Some("pc-home-01".into()),
        }
    );

    // Verify all remaining builders produce valid frames matching typed structs.
    let hello: AuthHelloPayload =
        decode_json_payload(&decode_frame(&build_auth_hello("pc-01", "sec")).unwrap()).unwrap();
    assert_eq!(hello.server_device_id, "pc-01");
    assert_eq!(hello.device_secret, "sec");

    assert_eq!(decode_frame(&build_ping(b"hi")).unwrap().payload, b"hi");
    assert_eq!(decode_frame(&build_pong(b"ok")).unwrap().payload, b"ok");

    let denied = decode_frame(&build_pair_decision("r1", false, Some("g1"), Some("t1"))).unwrap();
    assert_eq!(
        decode_json_object(&denied).unwrap(),
        json!({"requestId": "r1", "approved": false})
            .as_object()
            .unwrap()
            .clone()
    );

    let revoked: GrantRevokedPayload =
        decode_json_payload(&decode_frame(&build_grant_revoked("g1")).unwrap()).unwrap();
    assert_eq!(revoked.grant_id, "g1");

    let access_denied = decode_frame(&build_access_result("r2", false, Some("g1"))).unwrap();
    assert!(!decode_json_object(&access_denied)
        .unwrap()
        .contains_key("grantId"));

    let resp_head: HttpRespHeadPayload = decode_json_payload(
        &decode_frame(&build_http_resp_head(
            7,
            200,
            "g1",
            &[vec!["content-type".into(), "application/json".into()]],
        ))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(resp_head.status, 200);
    assert_eq!(resp_head.grant_id, "g1");

    let resp_body = decode_frame(&build_http_resp_body(7, b"abc", true)).unwrap();
    assert!(resp_body.is_fin());
    assert_eq!(resp_body.payload, b"abc");

    let ws_opened: WsOpenedPayload =
        decode_json_payload(&decode_frame(&build_ws_opened(9, "g2")).unwrap()).unwrap();
    assert_eq!(ws_opened.grant_id, "g2");

    let ws_msg = decode_frame(&build_ws_msg(9, b"\x01\x02", true)).unwrap();
    assert!(ws_msg.is_binary());
    assert!(!ws_msg.is_fin());

    let ws_close: WsClosePayload =
        decode_json_payload(&decode_frame(&build_ws_close(9, 1000, "bye")).unwrap()).unwrap();
    assert_eq!(ws_close.code, 1000);
    assert_eq!(ws_close.reason, "bye");

    let win: StreamWindowPayload =
        decode_json_payload(&decode_frame(&build_stream_window(9, 65536)).unwrap()).unwrap();
    assert_eq!(win.delta_bytes, 65536);

    let reset_no_reason = decode_frame(&build_stream_reset(9, "grant_revoked", "")).unwrap();
    assert!(!decode_json_object(&reset_no_reason)
        .unwrap()
        .contains_key("reason"));
}

#[test]
fn rejects_malformed_frames_and_non_object_json() {
    assert_eq!(decode_frame(&[]), Err(ProtocolError::FrameTooShort(0)));
    assert_eq!(
        decode_frame(&[1, 1, 0, 0, 0, 0, 0]),
        Err(ProtocolError::FrameTooShort(7))
    );
    assert_eq!(
        extract_stream_id(&[1, 2, 3]),
        Err(ProtocolError::FrameTooShort(3))
    );

    assert_eq!(
        decode_frame(&[0, 1, 0, 0, 0, 0, 0, 0]),
        Err(ProtocolError::UnsupportedVersion(0))
    );
    assert_eq!(
        decode_frame(&[2, 1, 0, 0, 0, 0, 0, 0]),
        Err(ProtocolError::UnsupportedVersion(2))
    );

    for bad_type in [0u8, 6, 9, 24, 29, 34, 42, 255] {
        assert_eq!(
            decode_frame(&[VERSION, bad_type, 0, 0, 0, 0, 0, 0]),
            Err(ProtocolError::UnknownFrameType(bad_type))
        );
    }

    let array_frame =
        decode_frame(&encode_frame(FrameType::AuthHello, 0, FLAG_FIN, b"[1,2]")).unwrap();
    assert_eq!(
        decode_json_object(&array_frame),
        Err(ProtocolError::ExpectedJsonObject(FrameType::AuthHello))
    );

    let bad_json = decode_frame(&encode_frame(FrameType::AuthHello, 0, FLAG_FIN, b"{bad")).unwrap();
    assert!(matches!(
        decode_json_object(&bad_json),
        Err(ProtocolError::Json(_))
    ));
}

#[test]
fn device_id_validators_and_target_routing_boundaries() {
    // serverDeviceId: ^[a-zA-Z0-9_-]{4,32}$
    for valid in [
        "abcd",
        "pc-home-01",
        "Work_PC_09",
        "a2345678901234567890123456789012", // 32 bytes
    ] {
        assert!(
            is_valid_server_device_id(valid),
            "expected valid: {valid:?}"
        );
    }
    for invalid in [
        "",
        "abc",
        "a23456789012345678901234567890123", // 33 bytes
        "bad id",
        "bad/id",
        "bad.id",
        "设备01",
    ] {
        assert!(
            !is_valid_server_device_id(invalid),
            "expected invalid: {invalid:?}"
        );
    }

    // clientDeviceId: ^[a-zA-Z0-9_-]{4,64}$
    for valid in [
        "abcd",
        "and-9f8e7d6c5b4a3210",
        "workpc_01-AZ",
        "a234567890123456789012345678901234567890123456789012345678901234", // 64 bytes
    ] {
        assert!(
            is_valid_client_device_id(valid),
            "expected valid: {valid:?}"
        );
    }
    for invalid in [
        "",
        "abc",
        "bad id",
        "bad/id",
        "a2345678901234567890123456789012345678901234567890123456789012345", // 65 bytes
    ] {
        assert!(
            !is_valid_client_device_id(invalid),
            "expected invalid: {invalid:?}"
        );
    }

    // resolve_target_device parity with Go ResolveTargetDevice
    assert_eq!(
        resolve_target_device(&["pc-home-01"], &[]),
        Ok("pc-home-01".to_string())
    );
    assert_eq!(
        resolve_target_device(&["  pc-home-01 \t "], &[]),
        Ok("pc-home-01".to_string())
    );
    assert_eq!(
        resolve_target_device(&[], &["pc-home-01"]),
        Ok("pc-home-01".to_string())
    );
    assert_eq!(
        resolve_target_device(&["pc-home-01"], &["pc-home-01"]),
        Ok("pc-home-01".to_string())
    );

    // Rejection cases
    assert_eq!(
        resolve_target_device(&[], &[]),
        Err(ErrorCode::InvalidDeviceRouting)
    );
    assert_eq!(
        resolve_target_device(&["   "], &["pc-home-01"]),
        Err(ErrorCode::InvalidDeviceRouting)
    );
    assert_eq!(
        resolve_target_device(&["pc-home-01", "pc-home-01"], &[]),
        Err(ErrorCode::InvalidDeviceRouting)
    );
    assert_eq!(
        resolve_target_device(&[], &["pc-home-01", "pc-home-01"]),
        Err(ErrorCode::InvalidDeviceRouting)
    );
    assert_eq!(
        resolve_target_device(&["pc-home-01"], &["pc-work-02"]),
        Err(ErrorCode::InvalidDeviceRouting)
    );
    assert_eq!(
        resolve_target_device(&["bad/id"], &[]),
        Err(ErrorCode::InvalidDeviceRouting)
    );
    assert_eq!(
        resolve_target_device(&[], &["abc"]),
        Err(ErrorCode::InvalidDeviceRouting)
    );

    // Query extraction & raw request path helpers
    assert_eq!(
        extract_device_query_values("?foo=1&device=pc%2Dhome_01&bar=2"),
        vec!["pc-home_01".to_string()]
    );
    assert_eq!(
        extract_device_query_values("device=pc-a&device=pc-b"),
        vec!["pc-a".to_string(), "pc-b".to_string()]
    );
    assert_eq!(
        extract_device_query_values("device=bad+id&x=%ZZ"),
        vec!["bad id".to_string()]
    );
    assert!(extract_device_query_values("other=1").is_empty());

    assert_eq!(raw_request_path("/api/room?device=pc-01"), "/api/room");
    assert_eq!(
        raw_request_path("/api/files/foo%2Fbar%20baz?x=1"),
        "/api/files/foo%2Fbar%20baz"
    );
    assert_eq!(raw_request_path(""), "/");
    assert_eq!(raw_request_path("?device=pc-01"), "/");
}
