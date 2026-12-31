//! Remote access: ECDSA P-256 identity, remote_access.db, LAN pairing, Gate tunnel, and peer proxy.

pub mod crypto;
pub mod device_identity;
pub mod lan;
pub mod peer;
pub mod protocol;
pub mod service;
pub mod store;
pub mod stream_mux;
pub mod tunnel;
pub mod tunnel_pool;
pub mod types;

pub use crypto::{
    b64url_decode, b64url_encode, build_device_auth_message, build_pairing_proof_message,
    constant_time_eq, format_iso_utc, format_rfc3339_utc, generate_device_secret,
    generate_device_token, generate_ecdsa_p256_keypair, generate_grant_id,
    generate_server_device_id, hash_token, private_key_from_pkcs8_pem, private_key_to_pkcs8_pem,
    public_key_fingerprint, public_key_matches_private_key, read_local_hostname, sanitize_hostname,
    sign_payload, verify_device_auth_signature, verify_pairing_proof, verify_signature,
};
pub use device_identity::{DeviceIdentity, DeviceIdentityStore};
pub use lan::{
    active_lan_interfaces, build_lan_router, is_virtual_interface_name, LanConnectionRegistry,
    LanGateState, LanListener, LanPairingBroker, LanServiceHooks, SlidingWindowRateLimiter,
};
pub use peer::{
    credential_cookie, is_grant_error_body, is_grant_error_body_with_encoding, peer_url,
    relay_headers, PeerWebSocket, PeerWsFrame, ProxiedResponse, ProxiedStreamResponse,
    RemotePeerClient, RemotePeerProxy,
};
pub use protocol::{
    build_access_result, build_auth_hello, build_device_auth_challenge_result,
    build_device_auth_exchange_result, build_grant_revoked, build_http_resp_body,
    build_http_resp_head, build_pair_decision, build_ping, build_pong, build_stream_reset,
    build_stream_window, build_ws_close, build_ws_msg, build_ws_opened, decode_frame,
    decode_json_payload, encode_frame, encode_json_frame, extract_stream_id, Frame, FrameType,
    ProtocolError, FLAG_BINARY, FLAG_FIN, FLAG_NONE, HEADER_SIZE_BYTES, HEARTBEAT_INTERVAL_SECONDS,
    HEARTBEAT_TIMEOUT_SECONDS, MAX_BODY_BYTES, MAX_CHUNK_BYTES, MAX_CONCURRENT_STREAMS,
    MAX_UPLOAD_BYTES, STREAM_WINDOW_BYTES, VERSION,
};
pub use service::{
    PeerDeviceProjectsView, RemoteAccessManager, StateChangedCallback,
    DEFAULT_PEER_PROJECTS_CACHE_TTL_SECONDS, DRAFT_ID_PREFIX, DRAFT_TTL_SECONDS, MAX_DRAFTS,
};
pub use store::{
    DeviceAuthCoordinator, PairingCoordinator, RemoteAccessStore,
    DEVICE_AUTH_CHALLENGE_TTL_SECONDS, MAX_PAIRING_TTL_SECONDS, REMOTE_ACCESS_SCHEMA_VERSION,
};
pub use stream_mux::{
    InProcessHttpHandler, RemoteRequestContext, StreamFlowWindow, StreamGrantVerifier,
    TowerHttpHandler, TunnelStreamMux,
};
pub use tunnel::{RemoteAccessTunnelClient, TunnelOptions, TunnelServiceHooks};
pub use tunnel_pool::RemoteAccessTunnelPool;
pub use types::{
    aggregate_tunnel_statuses, is_lan_host, is_lan_ipv4, is_valid_client_device_id,
    is_valid_server_device_id, lan_ipv4_subnet_key, normalize_peer_origin, pairing_url_for,
    validate_gate_url, validate_server_device_id, ws_tunnel_url, AccessMode, AccessState,
    AddGatewayRequest, ConnectionStatus, CreatePeerRequest, DeviceAuthChallenge, DeviceGrant,
    GrantStatus, LanInterface, LanListenerStatus, PairingApprovalResult, PeerGrant, PeerLiveStatus,
    PeerPairingTicket, PeerProjectRoomView, PeerStatus, PendingPairing, RemoteAccessError,
    RemoteAccessSnapshot, RemoteGateway, RemoteInstanceConfig, RemotePeerTarget,
    RemotePeerTargetView, SaveLanConfigRequest, SaveRemoteConfigRequest, TrustedDevice,
    TunnelStatus, UpdateGatewayRequest, DEFAULT_LAN_PORT, DEVICE_IDENTITY_VERSION, KEY_ALGORITHM,
    PAIRING_PROOF_CLOCK_SKEW_SECONDS,
};
