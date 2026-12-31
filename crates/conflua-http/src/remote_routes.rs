use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::ws::{CloseFrame, Message as AxumWsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Extension, FromRequestParts, Path as AxumPath, Request, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, patch, post, put};
use axum::{Json, Router};
use chrono::{DateTime, SecondsFormat, Utc};
use conflua_desktop_host::{is_loopback_host, is_loopback_origin};
use conflua_remote::{
    active_lan_interfaces, is_lan_host, pairing_url_for, AccessMode, AddGatewayRequest,
    CreatePeerRequest, DeviceGrant, LanInterface, PeerWebSocket, PeerWsFrame, PendingPairing,
    RemoteAccessError, RemoteAccessManager, RemoteAccessSnapshot, RemotePeerTarget,
    RemotePeerTargetView, RemoteRequestContext, SaveLanConfigRequest, SaveRemoteConfigRequest,
    TunnelOptions, UpdateGatewayRequest,
};
use conflua_storage::files::preferences::PreferencesStore;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::error::{
    extract_request_id, get_req_id, http_error_json, JsonBody, OptionalJsonBody, QueryParams,
    RequestId,
};
use crate::ports::RemoteAccessPort;
use crate::state::AppState;

const DOCUMENT_POLICY: &str = "sandbox; default-src 'none'; frame-ancestors 'none'";
const FORBIDDEN_FETCH_DESTS: &[&str] = &[
    "script",
    "serviceworker",
    "sharedworker",
    "worker",
    "document",
    "iframe",
    "frame",
    "object",
    "embed",
];

/// Live `RemoteAccessPort` implementation backed by `conflua_remote::RemoteAccessManager`.
pub struct LiveRemoteAccessPort {
    manager: RemoteAccessManager,
}

impl LiveRemoteAccessPort {
    pub fn new(manager: RemoteAccessManager) -> Self {
        Self { manager }
    }

    pub fn manager(&self) -> &RemoteAccessManager {
        &self.manager
    }
}

impl RemoteAccessPort for LiveRemoteAccessPort {
    fn is_enabled(&self) -> bool {
        let cfg = self.manager.get_config();
        cfg.enabled || cfg.lan_enabled
    }

    fn state(&self) -> Value {
        let cfg = self.manager.get_config();
        json!({
            "enabled": cfg.enabled,
            "lanEnabled": cfg.lan_enabled,
            "serverDeviceId": cfg.server_device_id,
            "gateUrl": cfg.gate_url,
        })
    }
}

/// Handle managing the lifecycle of `RemoteAccessManager` in `conflua-server` and `conflua-cli`.
#[derive(Clone)]
pub struct RemoteAccessHandle {
    manager: RemoteAccessManager,
    auto_enable_gate: bool,
}

impl RemoteAccessHandle {
    pub fn manager(&self) -> &RemoteAccessManager {
        &self.manager
    }

    pub fn port(&self) -> Arc<dyn RemoteAccessPort> {
        Arc::new(LiveRemoteAccessPort::new(self.manager.clone()))
    }

    /// Attach the fully assembled `axum::Router` for Gate tunnel & LAN dispatch, then start services.
    pub async fn attach_and_start(&self, router: Router) -> Result<(), RemoteAccessError> {
        self.attach_and_start_with_local_url(router, None).await
    }

    /// Attach `router` with an optional loopback base URL (e.g. `http://127.0.0.1:PORT`) for Gate WebSocket tunneling.
    pub async fn attach_and_start_with_local_url(
        &self,
        router: Router,
        local_url: Option<String>,
    ) -> Result<(), RemoteAccessError> {
        let opts = TunnelOptions {
            local_ws_base_url: local_url,
            ..TunnelOptions::default()
        };
        self.manager.attach_router(router, opts);
        if self.auto_enable_gate {
            let cfg = self.manager.get_config();
            if !cfg.enabled && !cfg.gate_url.is_empty() && !cfg.server_device_id.is_empty() {
                let _ = self.manager.set_enabled(true).await;
            }
        }
        self.manager.start().await
    }

    pub async fn shutdown(&self) {
        self.manager.close().await;
    }
}

/// Open `RemoteAccessManager` against `<user_root>/remote_access.db` and `device.json`.
pub async fn prepare_remote_access(
    user_root: impl AsRef<Path>,
    preferences: Arc<PreferencesStore>,
    auto_enable_gate: bool,
) -> Result<RemoteAccessHandle, RemoteAccessError> {
    let manager = RemoteAccessManager::open(user_root, Some(preferences), 60.0).await?;
    Ok(RemoteAccessHandle {
        manager,
        auto_enable_gate,
    })
}

fn format_dt(dt: Option<DateTime<Utc>>) -> Option<String> {
    dt.map(|d| d.to_rfc3339_opts(SecondsFormat::AutoSi, true))
}

fn serialize_pending(item: &PendingPairing) -> Value {
    json!({
        "requestId": item.request_id,
        "accessMode": item.access_mode.as_str(),
        "serverDeviceId": item.server_device_id,
        "deviceLabel": item.device_label,
        "fingerprint": item.fingerprint,
        "confirmCode": item.confirm_code,
        "receivedAt": item.received_at.to_rfc3339_opts(SecondsFormat::AutoSi, true),
        "expiresAt": item.expires_at.to_rfc3339_opts(SecondsFormat::AutoSi, true),
    })
}

fn serialize_grant(grant: &DeviceGrant) -> Value {
    json!({
        "grantId": grant.grant_id,
        "accessMode": grant.access_mode.as_str(),
        "serverDeviceId": grant.server_device_id,
        "clientDeviceId": grant.client_device_id,
        "deviceLabel": grant.device_label,
        "fingerprint": grant.fingerprint,
        "createdAt": grant.created_at.to_rfc3339_opts(SecondsFormat::AutoSi, true),
        "firstUsedAt": format_dt(grant.first_used_at),
        "lastSeenAt": format_dt(grant.last_seen_at),
        "revokedAt": format_dt(grant.revoked_at),
        "status": grant.status(),
    })
}

pub fn snapshot_to_bridge_json(
    snapshot: &RemoteAccessSnapshot,
    interfaces: &[LanInterface],
) -> Value {
    let config = &snapshot.config;
    let lan_status = &snapshot.lan_status;
    let listening_hosts: std::collections::HashSet<&str> = lan_status
        .listening_hosts
        .iter()
        .map(String::as_str)
        .collect();

    let (enabled_interfaces, enabled_keys): (Vec<String>, std::collections::HashSet<String>) =
        if !config.lan_enabled {
            (Vec::new(), std::collections::HashSet::new())
        } else if let Some(ref explicit) = config.lan_interfaces {
            (
                explicit.clone(),
                explicit.iter().map(|s| s.to_lowercase()).collect(),
            )
        } else {
            let legacy = interfaces
                .iter()
                .find(|i| !config.lan_host.is_empty() && i.host == config.lan_host)
                .or_else(|| interfaces.first());
            match legacy {
                Some(i) => (
                    vec![i.label.clone()],
                    [i.label.to_lowercase()].into_iter().collect(),
                ),
                None => (Vec::new(), std::collections::HashSet::new()),
            }
        };

    let listening_active: Vec<&str> = interfaces
        .iter()
        .filter(|i| listening_hosts.contains(i.host.as_str()))
        .map(|i| i.host.as_str())
        .collect();
    let enabled_active: Vec<&str> = interfaces
        .iter()
        .filter(|i| enabled_keys.contains(&i.label.to_lowercase()))
        .map(|i| i.host.as_str())
        .collect();

    let selected: Option<&str> = if !config.lan_enabled {
        None
    } else if !listening_active.is_empty() {
        if !config.lan_host.is_empty() && listening_active.contains(&config.lan_host.as_str()) {
            Some(config.lan_host.as_str())
        } else {
            Some(listening_active[0])
        }
    } else if !enabled_active.is_empty() {
        if !config.lan_host.is_empty() && enabled_active.contains(&config.lan_host.as_str()) {
            Some(config.lan_host.as_str())
        } else {
            Some(enabled_active[0])
        }
    } else {
        None
    };

    let addresses: Vec<Value> = interfaces
        .iter()
        .map(|item| {
            json!({
                "host": item.host,
                "label": item.label,
                "url": format!("http://{}:{}", item.host, config.lan_port),
                "preferred": selected == Some(item.host.as_str()),
                "enabled": enabled_keys.contains(&item.label.to_lowercase()),
                "listening": listening_hosts.contains(item.host.as_str()),
                "isVirtual": item.is_virtual,
                "error": lan_status.host_errors.get(&item.host),
            })
        })
        .collect();

    let gateways: Vec<Value> = config
        .gateways
        .iter()
        .map(|gw| {
            let gw_status = if gw.enabled {
                snapshot.gateway_statuses.get(&gw.id)
            } else {
                None
            };
            let conn_status = gw_status
                .map(|s| s.connection_status)
                .unwrap_or(conflua_remote::ConnectionStatus::Disabled);
            let pairing_url = if gw.enabled && !config.server_device_id.is_empty() {
                let u = pairing_url_for(&gw.url, &config.server_device_id);
                (!u.is_empty()).then_some(u)
            } else {
                None
            };
            json!({
                "id": gw.id,
                "label": gw.label,
                "url": gw.url,
                "enabled": gw.enabled,
                "connectionStatus": conn_status,
                "lastError": gw_status.and_then(|s| s.last_error.clone()),
                "connectedAt": gw_status.and_then(|s| format_dt(s.connected_at)),
                "pairingUrl": pairing_url,
            })
        })
        .collect();

    let lan_pairing_url = if config.lan_enabled && lan_status.status == "listening" {
        selected.map(|host| format!("http://{host}:{}", config.lan_port))
    } else {
        None
    };

    let gate_pairing_url = if config.enabled {
        let u = config.pairing_url();
        (!u.is_empty()).then_some(u)
    } else {
        None
    };

    json!({
        "lan": {
            "enabled": config.lan_enabled,
            "port": config.lan_port,
            "status": lan_status.status,
            "lastError": lan_status.last_error,
            "selectedHost": selected,
            "enabledInterfaces": enabled_interfaces,
            "addresses": addresses,
            "pairingUrl": lan_pairing_url,
        },
        "config": {
            "enabled": config.enabled,
            "gateUrl": config.gate_url,
            "serverDeviceId": config.server_device_id,
            "hasDeviceSecret": config.has_device_secret(),
            "pairingUrl": gate_pairing_url,
        },
        "gateways": gateways,
        "connectionStatus": snapshot.connection_status,
        "lastError": snapshot.last_error,
        "connectedAt": format_dt(snapshot.connected_at),
        "pendingPairings": snapshot.pending_pairings.iter().map(serialize_pending).collect::<Vec<_>>(),
        "grants": snapshot.grants.iter().map(serialize_grant).collect::<Vec<_>>(),
    })
}

fn attach_request_id_header(resp: &mut Response, request_id: &str) {
    if let Ok(val) = HeaderValue::from_str(request_id) {
        resp.headers_mut().insert("x-request-id", val);
    }
}

/// Unified JSON error envelope for `/local/remote-access/*`:
/// carries standard `code`/`error`/`requestId` AND `detail` for `remoteAccessBridge.ts` compatibility.
fn map_remote_access_error(err: RemoteAccessError, request_id: &str) -> Response {
    let status = match &err {
        // Python `local_remote_access.py` maps PairingExpiredError -> 409 Conflict
        RemoteAccessError::PairingExpired(_) => StatusCode::CONFLICT,
        _ => StatusCode::from_u16(err.http_status()).unwrap_or(StatusCode::BAD_REQUEST),
    };
    let msg = err.to_string();
    let mut resp = (
        status,
        Json(json!({
            "code": err.code(),
            "error": msg,
            "detail": msg,
            "requestId": request_id,
        })),
    )
        .into_response();
    attach_request_id_header(&mut resp, request_id);
    resp
}

/// Unified JSON error envelope for `/local/remote-peers/*` and `/local/remote-proxy/*`:
/// matches Python `peer_error` -> `{"code", "error", "requestId"}` (keeping 410 for expired drafts).
fn map_peer_error(err: RemoteAccessError, request_id: &str) -> Response {
    let status = StatusCode::from_u16(err.http_status()).unwrap_or(StatusCode::BAD_REQUEST);
    let phrase = status.canonical_reason().unwrap_or("Error");
    let mut resp = (
        status,
        Json(json!({
            "code": err.code(),
            "error": phrase,
            "requestId": request_id,
        })),
    )
        .into_response();
    attach_request_id_header(&mut resp, request_id);
    resp
}

fn local_validation_error(request_id: &str) -> Response {
    let mut resp = (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({
            "code": "validation_error",
            "error": "Validation error",
            "detail": "Validation error",
            "requestId": request_id,
        })),
    )
        .into_response();
    attach_request_id_header(&mut resp, request_id);
    resp
}

fn local_forbidden_response(code: &str, message: &str, request_id: &str) -> Response {
    let mut resp = (
        StatusCode::FORBIDDEN,
        Json(json!({
            "code": code,
            "error": message,
            "detail": message,
            "requestId": request_id,
        })),
    )
        .into_response();
    attach_request_id_header(&mut resp, request_id);
    resp
}

fn etag_matches(if_none_match: Option<&str>, etag: &str) -> bool {
    let Some(header_val) = if_none_match else {
        return false;
    };
    header_val.split(',').any(|part| {
        let tag = part.trim();
        let normalized = tag.strip_prefix("W/").map(str::trim).unwrap_or(tag);
        normalized == "*" || normalized == etag
    })
}

/// Reject any `/local/*` request originating from a remote tunnel/LAN gate or non-loopback peer.
pub async fn reject_remote_local_access(request: Request, next: Next) -> Response {
    let rid = extract_request_id(&request);
    if request.extensions().get::<RemoteRequestContext>().is_some() {
        return local_forbidden_response(
            "local_only",
            "Remote access to /local/* is forbidden.",
            &rid,
        );
    }
    if let Some(ConnectInfo(peer)) = request.extensions().get::<ConnectInfo<SocketAddr>>() {
        if !is_loopback_host(&peer.ip().to_string()) {
            return local_forbidden_response(
                "local_only",
                "Local administration requires a loopback connection.",
                &rid,
            );
        }
    }
    let origins: Vec<_> = request.headers().get_all(header::ORIGIN).iter().collect();
    if origins.len() > 1 {
        return local_forbidden_response(
            "cross_origin_forbidden",
            "Cross-origin local administration is forbidden.",
            &rid,
        );
    }
    if let Some(origin_val) = origins.first() {
        let Ok(origin_str) = origin_val.to_str() else {
            return local_forbidden_response(
                "cross_origin_forbidden",
                "Cross-origin local administration is forbidden.",
                &rid,
            );
        };
        if !is_loopback_origin(origin_str) {
            return local_forbidden_response(
                "cross_origin_forbidden",
                "Cross-origin local administration is forbidden.",
                &rid,
            );
        }
    }
    next.run(request).await
}

async fn add_no_store_header(request: Request, next: Next) -> Response {
    let mut resp = next.run(request).await;
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

fn local_hostname() -> String {
    conflua_remote::read_local_hostname()
}

fn default_device_label() -> String {
    let hostname = local_hostname();
    let prefix = "Conflua Desktop";
    if hostname.is_empty() {
        return prefix.to_string();
    }
    format!("{prefix} from {hostname}")
        .chars()
        .take(128)
        .collect()
}

// --- /local/remote-access/* ---

#[derive(Debug, Deserialize)]
struct StateQuery {
    #[serde(default)]
    refresh: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetEnabledBody {
    enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateGatewayBody {
    label: Option<String>,
    url: Option<String>,
    enabled: Option<bool>,
}

async fn get_remote_access_state(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    QueryParams(query): QueryParams<StateQuery>,
    headers: HeaderMap,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    if query.refresh {
        let _ = mgr.reconcile_lan_listener().await;
    }
    let snapshot = match mgr.get_snapshot().await {
        Ok(s) => s,
        Err(err) => return map_remote_access_error(err, &rid),
    };
    let interfaces = active_lan_interfaces();
    let payload = snapshot_to_bridge_json(&snapshot, &interfaces);
    let body = serde_json::to_vec(&payload).unwrap_or_else(|_| b"{}".to_vec());
    let mut hasher = Sha256::new();
    hasher.update(&body);
    let etag = format!("\"{}\"", &hex::encode(hasher.finalize())[..32]);

    let if_none_match = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok());
    let etag_val =
        HeaderValue::from_str(&etag).unwrap_or_else(|_| HeaderValue::from_static("\"\""));
    let cache_val = HeaderValue::from_static("private, no-cache");

    if etag_matches(if_none_match, &etag) {
        let mut resp = StatusCode::NOT_MODIFIED.into_response();
        resp.headers_mut().insert(header::ETAG, etag_val);
        resp.headers_mut().insert(header::CACHE_CONTROL, cache_val);
        return resp;
    }
    let mut resp = (StatusCode::OK, body).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    resp.headers_mut().insert(header::ETAG, etag_val);
    resp.headers_mut().insert(header::CACHE_CONTROL, cache_val);
    resp
}

async fn put_remote_access_config(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<SaveRemoteConfigRequest>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match mgr.save_config(body).await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &active_lan_interfaces())).into_response(),
        Err(err) => map_remote_access_error(err, &rid),
    }
}

async fn post_remote_access_enabled(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<SetEnabledBody>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match mgr.set_enabled(body.enabled).await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &active_lan_interfaces())).into_response(),
        Err(err) => map_remote_access_error(err, &rid),
    }
}

async fn put_lan_config(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<SaveLanConfigRequest>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    if let Some(port) = body.port {
        if port < 1024 {
            return local_validation_error(&rid);
        }
    }
    if let Some(ref host) = body.host {
        let trimmed = host.trim();
        if !trimmed.is_empty() && !is_lan_host(trimmed) {
            return map_remote_access_error(
                RemoteAccessError::InvalidConfig {
                    message: format!("invalid LAN host: {trimmed}"),
                },
                &rid,
            );
        }
    }
    let ifaces = active_lan_interfaces();
    match mgr.save_lan_config(body, Some(&ifaces)).await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &ifaces)).into_response(),
        Err(err) => map_remote_access_error(err, &rid),
    }
}

async fn post_lan_enabled(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<SetEnabledBody>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    let ifaces = active_lan_interfaces();
    match mgr
        .save_lan_config(
            SaveLanConfigRequest {
                enabled: Some(body.enabled),
                port: None,
                host: None,
                interfaces: None,
            },
            Some(&ifaces),
        )
        .await
    {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &ifaces)).into_response(),
        Err(err) => map_remote_access_error(err, &rid),
    }
}

async fn post_approve_pairing(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    AxumPath(request_id): AxumPath<String>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    if let Err(err) = mgr.approve_pairing(&request_id).await {
        return map_remote_access_error(err, &rid);
    }
    match mgr.get_snapshot().await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &active_lan_interfaces())).into_response(),
        Err(err) => map_remote_access_error(err, &rid),
    }
}

async fn post_reject_pairing(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    AxumPath(request_id): AxumPath<String>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    if let Err(err) = mgr.reject_pairing(&request_id) {
        return map_remote_access_error(err, &rid);
    }
    match mgr.get_snapshot().await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &active_lan_interfaces())).into_response(),
        Err(err) => map_remote_access_error(err, &rid),
    }
}

async fn post_revoke_grant(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    AxumPath(grant_id): AxumPath<String>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    if let Err(err) = mgr.revoke_grant(&grant_id).await {
        return map_remote_access_error(err, &rid);
    }
    match mgr.get_snapshot().await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &active_lan_interfaces())).into_response(),
        Err(err) => map_remote_access_error(err, &rid),
    }
}

async fn get_remote_grants(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match mgr.store().list_grants(None, true).await {
        Ok(grants) => {
            let mut resp =
                Json(grants.iter().map(serialize_grant).collect::<Vec<_>>()).into_response();
            resp.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            resp
        }
        Err(err) => map_remote_access_error(err, &rid),
    }
}

async fn post_add_gateway(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<AddGatewayRequest>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match mgr.add_gateway(body).await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &active_lan_interfaces())).into_response(),
        Err(err) => map_remote_access_error(err, &rid),
    }
}

async fn patch_update_gateway(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    AxumPath(gateway_id): AxumPath<String>,
    JsonBody(body): JsonBody<UpdateGatewayBody>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match mgr
        .update_gateway(UpdateGatewayRequest {
            gateway_id,
            label: body.label,
            url: body.url,
            enabled: body.enabled,
        })
        .await
    {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &active_lan_interfaces())).into_response(),
        Err(err) => map_remote_access_error(err, &rid),
    }
}

async fn post_select_gateway(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    AxumPath(gateway_id): AxumPath<String>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match mgr.select_gateway(&gateway_id).await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &active_lan_interfaces())).into_response(),
        Err(err) => map_remote_access_error(err, &rid),
    }
}

async fn delete_gateway(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    AxumPath(gateway_id): AxumPath<String>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match mgr.delete_gateway(&gateway_id).await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &active_lan_interfaces())).into_response(),
        Err(err) => map_remote_access_error(err, &rid),
    }
}

pub fn local_remote_access_router(manager: RemoteAccessManager) -> Router {
    Router::new()
        .route("/state", get(get_remote_access_state))
        .route("/config", put(put_remote_access_config))
        .route("/enabled", post(post_remote_access_enabled))
        .route("/lan/config", put(put_lan_config))
        .route("/lan/enabled", post(post_lan_enabled))
        .route("/pairings/{request_id}/approve", post(post_approve_pairing))
        .route("/pairings/{request_id}/reject", post(post_reject_pairing))
        .route("/grants", get(get_remote_grants))
        .route("/grants/{grant_id}/revoke", post(post_revoke_grant))
        .route("/gateways", post(post_add_gateway))
        .route(
            "/gateways/{gateway_id}",
            patch(patch_update_gateway).delete(delete_gateway),
        )
        .route("/gateways/{gateway_id}/select", post(post_select_gateway))
        .with_state(manager)
        .layer(middleware::from_fn(reject_remote_local_access))
}

// --- /local/remote-peers/* ---

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreatePeerBody {
    mode: AccessMode,
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    server_device_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RenamePeerBody {
    label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum DeletePeerScope {
    #[default]
    Endpoint,
    Device,
}

impl DeletePeerScope {
    fn as_str(self) -> &'static str {
        match self {
            Self::Endpoint => "endpoint",
            Self::Device => "device",
        }
    }
}

#[derive(Debug, Deserialize)]
struct DeletePeerQuery {
    #[serde(default)]
    scope: DeletePeerScope,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PairPeerBody {
    #[serde(default)]
    device_label: String,
}

async fn list_peers(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match mgr.list_peers().await {
        Ok(targets) => {
            let views: Vec<RemotePeerTargetView> =
                targets.iter().map(RemotePeerTargetView::from).collect();
            Json(json!({
                "targets": views,
                "localLabel": local_hostname(),
            }))
            .into_response()
        }
        Err(err) => map_peer_error(err, &rid),
    }
}

#[derive(Debug, Default, Deserialize)]
struct PeerProjectsQuery {
    #[serde(default)]
    refresh: bool,
}

async fn prepare_peer(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<CreatePeerBody>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    if body.base_url.chars().count() > 2048
        || body.label.chars().count() > 128
        || body.server_device_id.chars().count() > 32
    {
        return http_error_json(StatusCode::UNPROCESSABLE_ENTITY, "validation_error", &rid);
    }
    let req = match CreatePeerRequest::new(
        body.mode,
        &body.base_url,
        &body.server_device_id,
        &body.label,
    ) {
        Ok(r) => r,
        Err(err) => return map_peer_error(err, &rid),
    };
    match mgr.prepare_target(req).await {
        Ok((state, target)) => Json(json!({
            "state": state,
            "target": target,
        }))
        .into_response(),
        Err(err) => map_peer_error(err, &rid),
    }
}

async fn list_peer_projects(
    State(app_state): State<AppState>,
    QueryParams(query): QueryParams<PeerProjectsQuery>,
) -> Response {
    let Some(ref mgr) = app_state.remote_manager else {
        return Json(json!({
            "localDevice": { "serverDeviceId": "", "label": local_hostname(), "rooms": [] },
            "peers": []
        }))
        .into_response();
    };
    let rooms = match app_state.storage.list_rooms().await {
        Ok(mut list) => {
            app_state
                .attach_rooms_repository_keys_async(&mut list)
                .await;
            list.into_iter()
                .map(|r| {
                    json!({
                        "id": r.id,
                        "name": r.name,
                        "workspacePath": r.workspace_path,
                        "rawWorkspacePath": r.raw_workspace_path,
                        "repositoryKey": r.repository_key,
                    })
                })
                .collect::<Vec<_>>()
        }
        Err(_) => Vec::new(),
    };
    let local_server_device_id = mgr.local_server_device_id();
    let peers = mgr.list_peer_projects(query.refresh).await;

    Json(json!({
        "localDevice": {
            "serverDeviceId": local_server_device_id,
            "label": local_hostname(),
            "rooms": rooms,
        },
        "peers": peers,
    }))
    .into_response()
}

async fn rename_peer(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    AxumPath(target_id): AxumPath<String>,
    JsonBody(body): JsonBody<RenamePeerBody>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    if body.label.is_empty() || body.label.chars().count() > 128 {
        return http_error_json(StatusCode::UNPROCESSABLE_ENTITY, "validation_error", &rid);
    }
    match mgr.rename_peer(&target_id, body.label.trim()).await {
        Ok(t) => Json(RemotePeerTargetView::from(&t)).into_response(),
        Err(err) => map_peer_error(err, &rid),
    }
}

async fn delete_peer(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    AxumPath(target_id): AxumPath<String>,
    QueryParams(query): QueryParams<DeletePeerQuery>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match mgr
        .delete_peer_scope(&target_id, query.scope.as_str())
        .await
    {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => map_peer_error(err, &rid),
    }
}

async fn check_peer_access(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    AxumPath(target_id): AxumPath<String>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match mgr.check_peer_access(&target_id).await {
        Ok((state, target)) => Json(json!({
            "state": state,
            "target": target,
        }))
        .into_response(),
        Err(err) => map_peer_error(err, &rid),
    }
}

async fn create_peer_pairing(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    AxumPath(target_id): AxumPath<String>,
    OptionalJsonBody(body): OptionalJsonBody<PairPeerBody>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    if let Some(ref b) = body {
        if b.device_label.chars().count() > 128 {
            return http_error_json(StatusCode::UNPROCESSABLE_ENTITY, "validation_error", &rid);
        }
    }
    let label = body
        .map(|b| b.device_label.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(default_device_label);
    match mgr.create_peer_pairing(&target_id, &label).await {
        Ok(ticket) => (StatusCode::CREATED, Json(ticket)).into_response(),
        Err(err) => map_peer_error(err, &rid),
    }
}

async fn get_peer_pairing_status(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    AxumPath((target_id, request_id)): AxumPath<(String, String)>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match mgr.get_peer_pairing_status(&target_id, &request_id).await {
        Ok(ticket) => Json(ticket).into_response(),
        Err(err) => map_peer_error(err, &rid),
    }
}

async fn claim_peer_pairing(
    State(mgr): State<RemoteAccessManager>,
    req_id: Option<Extension<RequestId>>,
    AxumPath((target_id, request_id)): AxumPath<(String, String)>,
) -> Response {
    let rid = get_req_id(req_id.as_ref());
    match mgr.claim_peer_pairing(&target_id, &request_id).await {
        Ok(updated) => Json(json!({
            "status": "claimed",
            "target": updated,
        }))
        .into_response(),
        Err(err) => map_peer_error(err, &rid),
    }
}

pub fn local_remote_peers_router(manager: RemoteAccessManager, app_state: AppState) -> Router {
    let projects = Router::new()
        .route("/projects", get(list_peer_projects))
        .with_state(app_state);
    Router::new()
        .route("/", get(list_peers))
        .route("/prepare", post(prepare_peer))
        .route("/{target_id}", patch(rename_peer).delete(delete_peer))
        .route("/{target_id}/access", get(check_peer_access))
        .route("/{target_id}/pairing", post(create_peer_pairing))
        .route(
            "/{target_id}/pairing/{request_id}",
            get(get_peer_pairing_status),
        )
        .route(
            "/{target_id}/pairing/{request_id}/claim",
            post(claim_peer_pairing),
        )
        .with_state(manager)
        .merge(projects)
        .layer(middleware::from_fn(add_no_store_header))
        .layer(middleware::from_fn(reject_remote_local_access))
}

// --- /local/remote-proxy/{target_id}/api/{*path} ---

fn wire_close_code(code: u16) -> u16 {
    if matches!(
        code,
        1000 | 1001 | 1002 | 1003 | 1007 | 1008 | 1009 | 1010 | 1011 | 1012 | 1013 | 1014
    ) || (3000..5000).contains(&code)
    {
        code
    } else {
        1011
    }
}

async fn pump_peer_websocket(
    mut local: WebSocket,
    mut upstream: PeerWebSocket,
    mgr: RemoteAccessManager,
    target: RemotePeerTarget,
) {
    loop {
        tokio::select! {
            from_local = local.recv() => {
                match from_local {
                    Some(Ok(AxumWsMessage::Text(text))) => {
                        if upstream.send_text(text.to_string()).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(AxumWsMessage::Binary(bytes))) => {
                        if upstream.send_binary(bytes.to_vec()).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(AxumWsMessage::Ping(bytes))) => {
                        if local.send(AxumWsMessage::Pong(bytes)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(AxumWsMessage::Pong(_))) => {}
                    Some(Ok(AxumWsMessage::Close(frame))) => {
                        let (code, reason) = match frame {
                            Some(f) => (wire_close_code(f.code), f.reason.to_string()),
                            None => (1000, String::new()),
                        };
                        upstream.close(code, reason).await;
                        break;
                    }
                    Some(Err(_)) | None => {
                        upstream.close(1000, String::new()).await;
                        break;
                    }
                }
            }
            from_peer = upstream.recv() => {
                match from_peer {
                    Some(Ok(PeerWsFrame::Text(text))) => {
                        if local.send(AxumWsMessage::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(PeerWsFrame::Binary(bytes))) => {
                        if local.send(AxumWsMessage::Binary(bytes.into())).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(PeerWsFrame::Ping(bytes))) => {
                        if upstream.send_pong(bytes).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(PeerWsFrame::Pong(_))) => {}
                    Some(Ok(PeerWsFrame::Close { code, reason })) => {
                        let clean_code = wire_close_code(code);
                        if clean_code == 4401 {
                            let _ = mgr.mark_peer_revoked(&target).await;
                        }
                        let _ = local
                            .send(AxumWsMessage::Close(Some(CloseFrame {
                                code: clean_code,
                                reason: reason.into(),
                            })))
                            .await;
                        break;
                    }
                    Some(Err(_)) | None => {
                        let _ = local
                            .send(AxumWsMessage::Close(Some(CloseFrame {
                                code: 1011,
                                reason: "peer_disconnected".into(),
                            })))
                            .await;
                        break;
                    }
                }
            }
        }
    }
}

fn should_preserve_proxied_image_cache(status: StatusCode, headers: &[(String, String)]) -> bool {
    if status != StatusCode::OK && status != StatusCode::NOT_MODIFIED {
        return false;
    }
    let has_immutable_cache = headers.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("cache-control") && v.to_ascii_lowercase().contains("immutable")
    });
    if !has_immutable_cache {
        return false;
    }
    if status == StatusCode::NOT_MODIFIED {
        return true;
    }
    headers.iter().any(|(k, v)| {
        if !k.eq_ignore_ascii_case("content-type") {
            return false;
        }
        let media_type = v
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        matches!(
            media_type.as_str(),
            "image/png" | "image/jpeg" | "image/webp" | "image/gif"
        )
    })
}

async fn proxy_peer_route(
    State(mgr): State<RemoteAccessManager>,
    AxumPath((target_id, path)): AxumPath<(String, String)>,
    req: Request<Body>,
) -> Response {
    let rid = extract_request_id(&req);
    let (mut parts, body) = req.into_parts();
    let is_ws_upgrade = parts.method == Method::GET
        && parts
            .headers
            .get(header::UPGRADE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
    if is_ws_upgrade {
        if let Ok(ws_upgrade) = WebSocketUpgrade::from_request_parts(&mut parts, &mgr).await {
            let target = match mgr.store().get_peer(&target_id).await {
                Ok(t) => t,
                Err(err) => return map_peer_error(err, &rid),
            };
            let Some(proxy) = mgr.peer_proxy() else {
                return http_error_json(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "peer_proxy_unavailable",
                    &rid,
                );
            };
            let query = parts.uri.query().unwrap_or("").to_string();
            return match proxy.connect_websocket(&target, &path, &query).await {
                Ok(upstream) => ws_upgrade
                    .on_upgrade(move |socket| pump_peer_websocket(socket, upstream, mgr, target))
                    .into_response(),
                Err(err) => {
                    let status = err.http_status();
                    if status == 404 {
                        return map_peer_error(err, &rid);
                    }
                    if status == 401 {
                        mgr.invalidate_peer_cache_on_revoke(&target);
                    }
                    let ws_code = match status {
                        400 => 4400,
                        401 => 4401,
                        _ => 1011,
                    };
                    let reason = err.code().to_string();
                    ws_upgrade
                        .on_upgrade(move |mut socket| async move {
                            let _ = socket
                                .send(AxumWsMessage::Close(Some(CloseFrame {
                                    code: ws_code,
                                    reason: reason.into(),
                                })))
                                .await;
                        })
                        .into_response()
                }
            };
        }
    }

    let headers = &parts.headers;
    if headers.contains_key("service-worker") {
        return http_error_json(StatusCode::FORBIDDEN, "peer_resource_forbidden", &rid);
    }
    if let Some(dest) = headers.get("sec-fetch-dest").and_then(|v| v.to_str().ok()) {
        if FORBIDDEN_FETCH_DESTS.contains(&dest.to_ascii_lowercase().as_str()) {
            return http_error_json(StatusCode::FORBIDDEN, "peer_resource_forbidden", &rid);
        }
    }
    let target = match mgr.store().get_peer(&target_id).await {
        Ok(t) => t,
        Err(err) => return map_peer_error(err, &rid),
    };
    let Some(proxy) = mgr.peer_proxy() else {
        return http_error_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "peer_proxy_unavailable",
            &rid,
        );
    };
    let method = parts.method.clone();
    if !matches!(
        method,
        Method::GET | Method::HEAD | Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        return http_error_json(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", &rid);
    }
    let query = parts.uri.query().unwrap_or("").to_string();
    let raw_headers: Vec<(String, String)> = parts
        .headers
        .iter()
        .filter_map(|(k, v)| {
            v.to_str()
                .ok()
                .map(|s| (k.as_str().to_string(), s.to_string()))
        })
        .collect();
    let has_body = !matches!(method, Method::GET | Method::HEAD)
        || parts.headers.contains_key(header::CONTENT_LENGTH)
        || parts.headers.contains_key(header::TRANSFER_ENCODING);
    match proxy
        .forward_http_stream(&target, method, &path, &query, &raw_headers, body, has_body)
        .await
    {
        Ok(proxied) => {
            if proxied.revoked {
                mgr.invalidate_peer_cache_on_revoke(&target);
            }
            let status = StatusCode::from_u16(proxied.status).unwrap_or(StatusCode::BAD_GATEWAY);
            let preserve_image_cache =
                should_preserve_proxied_image_cache(status, &proxied.headers);
            let mut builder = Response::builder().status(status);
            for (k, v) in proxied.headers {
                if let (Ok(hn), Ok(hv)) = (
                    HeaderName::from_bytes(k.as_bytes()),
                    HeaderValue::from_str(&v),
                ) {
                    builder = builder.header(hn, hv);
                }
            }
            let mut resp = builder
                .body(proxied.body)
                .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response());
            if !preserve_image_cache {
                resp.headers_mut()
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            }
            resp.headers_mut().insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            resp.headers_mut().insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(DOCUMENT_POLICY),
            );
            resp.headers_mut().insert(
                HeaderName::from_static("cross-origin-resource-policy"),
                HeaderValue::from_static("same-origin"),
            );
            resp
        }
        Err(err) => map_peer_error(err, &rid),
    }
}

pub fn local_remote_proxy_router(manager: RemoteAccessManager) -> Router {
    Router::new()
        .route("/{target_id}/api/{*path}", any(proxy_peer_route))
        .with_state(manager)
        .layer(middleware::from_fn(reject_remote_local_access))
}

#[cfg(test)]
mod tests {
    use super::*;
    use conflua_remote::{AccessMode, PendingPairing};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use tempfile::tempdir;
    use tower::ServiceExt;

    async fn build_test_manager() -> (tempfile::TempDir, RemoteAccessManager, AppState) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("test.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let cfg = crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().to_path_buf());
        let state = AppState::new(cfg, storage).unwrap();
        let mgr = RemoteAccessManager::open(dir.path(), Some(state.preferences.clone()), 60.0)
            .await
            .unwrap();
        (dir, mgr, state)
    }

    #[tokio::test]
    async fn approve_reject_revoke_return_full_bridge_snapshot_and_409_on_expired() {
        let (_dir, mgr, _state) = build_test_manager().await;
        let _ = mgr
            .save_config(SaveRemoteConfigRequest {
                enabled: None,
                gate_url: String::new(),
                server_device_id: Some("srv_test_01".into()),
                device_secret: None,
            })
            .await
            .unwrap();
        let _ = mgr
            .save_lan_config(
                SaveLanConfigRequest {
                    enabled: Some(true),
                    port: Some(19182),
                    host: Some("127.0.0.1".into()),
                    interfaces: None,
                },
                Some(&[]),
            )
            .await
            .unwrap();
        let router = local_remote_access_router(mgr.clone());

        // Seed two pending pairings (one to reject, one to approve)
        let now = Utc::now();
        let cfg = mgr.get_config();
        let mk_pending = |id: &str| PendingPairing {
            request_id: id.into(),
            server_device_id: cfg.server_device_id.clone(),
            device_label: "Test Device".into(),
            fingerprint: "fp123".into(),
            confirm_code: "123456".into(),
            received_at: now,
            expires_at: now + chrono::Duration::seconds(300),
            access_mode: AccessMode::Lan,
            client_device_id: None,
            client_key_algorithm: None,
            client_public_key: None,
            client_proof: None,
            client_proof_issued_at: None,
            gateway_id: None,
        };
        assert!(mgr
            .pairing()
            .register_pair_request(mk_pending("req_rej"), &cfg, false, now));
        assert!(mgr
            .pairing()
            .register_pair_request(mk_pending("req_ok"), &cfg, false, now));

        // Reject returns full bridge snapshot (P0-1)
        let resp_rej = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/pairings/req_rej/reject")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_rej.status(), StatusCode::OK);
        let body_rej: Value = serde_json::from_slice(
            &axum::body::to_bytes(resp_rej.into_body(), 65536)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(body_rej.get("lan").is_some());
        assert!(body_rej.get("config").is_some());
        assert!(body_rej.get("gateways").is_some());
        assert!(body_rej.get("pendingPairings").is_some());
        assert!(body_rej.get("grants").is_some());

        // Approve returns full bridge snapshot with new grant (P0-1)
        let resp_app = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/pairings/req_ok/approve")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_app.status(), StatusCode::OK);
        let body_app: Value = serde_json::from_slice(
            &axum::body::to_bytes(resp_app.into_body(), 65536)
                .await
                .unwrap(),
        )
        .unwrap();
        let grants = body_app["grants"].as_array().unwrap();
        assert_eq!(grants.len(), 1);
        let grant_id = grants[0]["grantId"].as_str().unwrap().to_string();
        assert!(grants[0]["createdAt"].as_str().unwrap().ends_with('Z'));

        // Revoke returns full bridge snapshot (P0-1)
        let resp_rev = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/grants/{grant_id}/revoke"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_rev.status(), StatusCode::OK);
        let body_rev: Value = serde_json::from_slice(
            &axum::body::to_bytes(resp_rev.into_body(), 65536)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(body_rev["grants"][0]["status"], "revoked");

        // Expired pairing maps to 409 Conflict with standard error + detail envelope (P1-1)
        let err_resp = map_remote_access_error(
            RemoteAccessError::PairingExpired("req_old".into()),
            "req_test_1",
        );
        assert_eq!(err_resp.status(), StatusCode::CONFLICT);
        let err_json: Value = serde_json::from_slice(
            &axum::body::to_bytes(err_resp.into_body(), 4096)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(err_json["code"], "pairing_expired");
        assert!(err_json["error"].is_string());
        assert!(err_json["detail"].is_string());
        assert_eq!(err_json["requestId"], "req_test_1");
    }

    #[tokio::test]
    async fn lan_config_peers_validation_no_store_and_origin_guards() {
        let (_dir, mgr, state) = build_test_manager().await;
        let ra_router = local_remote_access_router(mgr.clone());
        let peers_router = local_remote_peers_router(mgr.clone(), state);

        // P1-6: PUT /lan/config rejects loopback host (400), port < 1024 (422), explicit null (422)
        let resp_loop = ra_router
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/lan/config")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"host":"127.0.0.1"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_loop.status(), StatusCode::BAD_REQUEST);

        let resp_port = ra_router
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/lan/config")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"port":80}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_port.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let resp_null = ra_router
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/lan/config")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"port":null}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_null.status(), StatusCode::UNPROCESSABLE_ENTITY);

        // P2-7 & kept optimization: multi-Origin and cross-origin GET rejected with 403
        let resp_multi = ra_router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/state")
                    .header(header::ORIGIN, "http://127.0.0.1:9081")
                    .header(header::ORIGIN, "http://localhost:9081")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_multi.status(), StatusCode::FORBIDDEN);

        // P1-7 & P2-1: /local/remote-peers always sets Cache-Control: no-store and validates scope
        let resp_list = peers_router
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_list.status(), StatusCode::OK);
        assert_eq!(
            resp_list.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );

        let resp_bad_scope = peers_router
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/peer_any?scope=bogus")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_bad_scope.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            resp_bad_scope.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );

        let resp_empty_label = peers_router
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri("/peer_any")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"label":""}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_empty_label.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[test]
    fn proxied_image_cache_preservation_only_allows_immutable_raster_images() {
        let img_headers = vec![
            ("content-type".to_string(), "image/png".to_string()),
            (
                "cache-control".to_string(),
                "private, max-age=31536000, immutable".to_string(),
            ),
            ("etag".to_string(), "\"abc-1\"".to_string()),
        ];
        assert!(should_preserve_proxied_image_cache(
            StatusCode::OK,
            &img_headers
        ));

        let not_modified_headers = vec![(
            "cache-control".to_string(),
            "private, max-age=31536000, immutable".to_string(),
        )];
        assert!(should_preserve_proxied_image_cache(
            StatusCode::NOT_MODIFIED,
            &not_modified_headers
        ));

        let json_headers = vec![
            ("content-type".to_string(), "application/json".to_string()),
            (
                "cache-control".to_string(),
                "private, max-age=31536000, immutable".to_string(),
            ),
        ];
        assert!(!should_preserve_proxied_image_cache(
            StatusCode::OK,
            &json_headers
        ));

        let svg_headers = vec![
            ("content-type".to_string(), "image/svg+xml".to_string()),
            (
                "cache-control".to_string(),
                "private, max-age=31536000, immutable".to_string(),
            ),
        ];
        assert!(!should_preserve_proxied_image_cache(
            StatusCode::OK,
            &svg_headers
        ));

        let non_immutable_png = vec![
            ("content-type".to_string(), "image/png".to_string()),
            ("cache-control".to_string(), "private, no-cache".to_string()),
        ];
        assert!(!should_preserve_proxied_image_cache(
            StatusCode::OK,
            &non_immutable_png
        ));
    }
}
