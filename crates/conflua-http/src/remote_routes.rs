use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::ws::{CloseFrame, Message as AxumWsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, FromRequestParts, Path as AxumPath, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, patch, post, put};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use conflua_desktop_host::{is_loopback_host, is_loopback_origin};
use conflua_remote::{
    active_lan_interfaces, format_rfc3339_utc, pairing_url_for, AccessMode, AccessState,
    AddGatewayRequest, CreatePeerRequest, DeviceGrant, LanInterface, PeerStatus, PeerWebSocket,
    PeerWsFrame, PendingPairing, RemoteAccessError, RemoteAccessManager, RemoteAccessSnapshot,
    RemotePeerTarget, RemotePeerTargetView, RemoteRequestContext, SaveLanConfigRequest,
    SaveRemoteConfigRequest, TunnelOptions, UpdateGatewayRequest,
};
use conflua_storage::files::preferences::PreferencesStore;
use futures_util::future::join_all;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::ports::RemoteAccessPort;
use crate::state::AppState;

const DOCUMENT_POLICY: &str = "sandbox; default-src 'none'; frame-ancestors 'none'";
const MAX_PROXY_BODY_BYTES: usize = 16 * 1024 * 1024;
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
    dt.map(|d| d.to_rfc3339())
}

fn serialize_pending(item: &PendingPairing) -> Value {
    json!({
        "requestId": item.request_id,
        "accessMode": item.access_mode.as_str(),
        "serverDeviceId": item.server_device_id,
        "deviceLabel": item.device_label,
        "fingerprint": item.fingerprint,
        "confirmCode": item.confirm_code,
        "receivedAt": item.received_at.to_rfc3339(),
        "expiresAt": item.expires_at.to_rfc3339(),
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
        "createdAt": grant.created_at.to_rfc3339(),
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

fn map_remote_error(err: RemoteAccessError) -> Response {
    let status = StatusCode::from_u16(err.http_status()).unwrap_or(StatusCode::BAD_REQUEST);
    (
        status,
        Json(json!({
            "code": err.code(),
            "detail": err.to_string(),
        })),
    )
        .into_response()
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
    if request.extensions().get::<RemoteRequestContext>().is_some() {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "code": "local_only", "detail": "Remote access to /local/* is forbidden." })),
        )
            .into_response();
    }
    if let Some(ConnectInfo(peer)) = request.extensions().get::<ConnectInfo<SocketAddr>>() {
        if !is_loopback_host(&peer.ip().to_string()) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "detail": "Local administration requires a loopback connection." })),
            )
                .into_response();
        }
    }
    for origin_val in request.headers().get_all(header::ORIGIN) {
        let Ok(origin_str) = origin_val.to_str() else {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "detail": "Cross-origin local administration is forbidden." })),
            )
                .into_response();
        };
        if !is_loopback_origin(origin_str) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "detail": "Cross-origin local administration is forbidden." })),
            )
                .into_response();
        }
    }
    next.run(request).await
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
    Query(query): Query<StateQuery>,
    headers: HeaderMap,
) -> Response {
    if query.refresh {
        let _ = mgr.reconcile_lan_listener().await;
    }
    let snapshot = match mgr.get_snapshot().await {
        Ok(s) => s,
        Err(err) => return map_remote_error(err),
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
    Json(body): Json<SaveRemoteConfigRequest>,
) -> Response {
    match mgr.save_config(body).await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &active_lan_interfaces())).into_response(),
        Err(err) => map_remote_error(err),
    }
}

async fn post_remote_access_enabled(
    State(mgr): State<RemoteAccessManager>,
    Json(body): Json<SetEnabledBody>,
) -> Response {
    match mgr.set_enabled(body.enabled).await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &active_lan_interfaces())).into_response(),
        Err(err) => map_remote_error(err),
    }
}

async fn put_lan_config(
    State(mgr): State<RemoteAccessManager>,
    Json(body): Json<SaveLanConfigRequest>,
) -> Response {
    let ifaces = active_lan_interfaces();
    match mgr.save_lan_config(body, Some(&ifaces)).await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &ifaces)).into_response(),
        Err(err) => map_remote_error(err),
    }
}

async fn post_lan_enabled(
    State(mgr): State<RemoteAccessManager>,
    Json(body): Json<SetEnabledBody>,
) -> Response {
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
        Err(err) => map_remote_error(err),
    }
}

async fn post_approve_pairing(
    State(mgr): State<RemoteAccessManager>,
    AxumPath(request_id): AxumPath<String>,
) -> Response {
    match mgr.approve_pairing(&request_id).await {
        Ok(result) => Json(json!({
            "requestId": result.request_id,
            "approved": result.approved,
            "grant": result.grant.as_ref().map(serialize_grant),
        }))
        .into_response(),
        Err(err) => map_remote_error(err),
    }
}

async fn post_reject_pairing(
    State(mgr): State<RemoteAccessManager>,
    AxumPath(request_id): AxumPath<String>,
) -> Response {
    match mgr.reject_pairing(&request_id) {
        Ok(result) => Json(json!({
            "requestId": result.request_id,
            "approved": result.approved,
        }))
        .into_response(),
        Err(err) => map_remote_error(err),
    }
}

async fn post_revoke_grant(
    State(mgr): State<RemoteAccessManager>,
    AxumPath(grant_id): AxumPath<String>,
) -> Response {
    match mgr.revoke_grant(&grant_id).await {
        Ok(grant) => Json(serialize_grant(&grant)).into_response(),
        Err(err) => map_remote_error(err),
    }
}

async fn get_remote_grants(State(mgr): State<RemoteAccessManager>) -> Response {
    match mgr.store().list_grants(None, true).await {
        Ok(grants) => Json(grants.iter().map(serialize_grant).collect::<Vec<_>>()).into_response(),
        Err(err) => map_remote_error(err),
    }
}

async fn post_add_gateway(
    State(mgr): State<RemoteAccessManager>,
    Json(body): Json<AddGatewayRequest>,
) -> Response {
    match mgr.add_gateway(body).await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &active_lan_interfaces())).into_response(),
        Err(err) => map_remote_error(err),
    }
}

async fn patch_update_gateway(
    State(mgr): State<RemoteAccessManager>,
    AxumPath(gateway_id): AxumPath<String>,
    Json(body): Json<UpdateGatewayBody>,
) -> Response {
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
        Err(err) => map_remote_error(err),
    }
}

async fn post_select_gateway(
    State(mgr): State<RemoteAccessManager>,
    AxumPath(gateway_id): AxumPath<String>,
) -> Response {
    match mgr.select_gateway(&gateway_id).await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &active_lan_interfaces())).into_response(),
        Err(err) => map_remote_error(err),
    }
}

async fn delete_gateway(
    State(mgr): State<RemoteAccessManager>,
    AxumPath(gateway_id): AxumPath<String>,
) -> Response {
    match mgr.delete_gateway(&gateway_id).await {
        Ok(snap) => Json(snapshot_to_bridge_json(&snap, &active_lan_interfaces())).into_response(),
        Err(err) => map_remote_error(err),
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

#[derive(Debug, Deserialize)]
struct DeletePeerQuery {
    #[serde(default = "default_endpoint_scope")]
    scope: String,
}

fn default_endpoint_scope() -> String {
    "endpoint".to_string()
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PairPeerBody {
    #[serde(default)]
    device_label: String,
}

async fn list_peers(State(mgr): State<RemoteAccessManager>) -> Response {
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
        Err(err) => map_remote_error(err),
    }
}

async fn prepare_peer(
    State(mgr): State<RemoteAccessManager>,
    Json(body): Json<CreatePeerBody>,
) -> Response {
    let req = match CreatePeerRequest::new(
        body.mode,
        &body.base_url,
        &body.server_device_id,
        &body.label,
    ) {
        Ok(r) => r,
        Err(err) => return map_remote_error(err),
    };
    let target = match mgr.upsert_peer(&req, "", None).await {
        Ok(t) => t,
        Err(err) => return map_remote_error(err),
    };
    let (state, probed_id, remote_label) = match mgr.peer_client().probe_access(&target, None).await
    {
        Ok(res) => res,
        Err(err) => return map_remote_error(err),
    };
    let updated = if !probed_id.is_empty() && probed_id != target.server_device_id {
        mgr.store()
            .upsert_peer(&req, &probed_id, remote_label.as_deref())
            .await
            .unwrap_or(target)
    } else {
        target
    };
    Json(json!({
        "state": state,
        "target": RemotePeerTargetView::from(&updated),
    }))
    .into_response()
}

fn peer_device_key(target: &RemotePeerTarget) -> String {
    if !target.server_device_id.is_empty() {
        format!("device:{}", target.server_device_id)
    } else {
        format!("target:{}", target.target_id)
    }
}

async fn list_peer_projects(State(app_state): State<AppState>) -> Response {
    let Some(ref mgr) = app_state.remote_manager else {
        return Json(json!({
            "localDevice": { "serverDeviceId": "", "label": local_hostname(), "rooms": [] },
            "peers": []
        }))
        .into_response();
    };
    let rooms = match app_state.storage.list_rooms().await {
        Ok(list) => list
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.id,
                    "name": r.name,
                    "workspacePath": r.workspace_path,
                    "rawWorkspacePath": r.raw_workspace_path,
                    "repositoryKey": r.repository_key,
                })
            })
            .collect::<Vec<_>>(),
        Err(_) => Vec::new(),
    };
    let cfg = mgr.get_config();
    let raw_targets = mgr.list_peers().await.unwrap_or_default();
    let mut grouped: BTreeMap<String, Vec<RemotePeerTarget>> = BTreeMap::new();
    for target in raw_targets {
        grouped
            .entry(peer_device_key(&target))
            .or_default()
            .push(target);
    }

    let device_futs = grouped.into_iter().map(|(device_key, mut targets)| {
        let mgr = mgr.clone();
        async move {
            targets.sort_by_key(|t| if t.mode == AccessMode::Lan { 0 } else { 1 });
            let target_ids: Vec<String> = targets.iter().map(|t| t.target_id.clone()).collect();
            let server_device_id = targets[0].server_device_id.clone();
            let label = targets
                .iter()
                .find_map(|t| {
                    let trimmed = t.label.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_string())
                })
                .unwrap_or_else(|| server_device_id.clone());

            let authorized: Vec<RemotePeerTarget> = targets
                .iter()
                .filter(|t| {
                    t.status == PeerStatus::Authorized
                        && t.grant_token.as_deref().is_some_and(|s| !s.is_empty())
                })
                .cloned()
                .collect();

            let probe_futs = authorized.into_iter().map(|target| {
                let client = mgr.peer_client();
                async move {
                    let res = client.fetch_rooms(&target, None).await;
                    (target, res)
                }
            });
            let results = join_all(probe_futs).await;

            let mut online_choice: Option<(String, Vec<Value>)> = None;
            let mut offline_choice: Option<String> = None;
            let mut revoked_targets: Vec<RemotePeerTarget> = Vec::new();
            for (target, res) in results {
                match res {
                    Ok(peer_rooms) => {
                        if online_choice.is_none() {
                            let serialized: Vec<Value> = peer_rooms
                                .into_iter()
                                .map(|r| {
                                    json!({
                                        "id": r.id,
                                        "name": r.name,
                                        "workspacePath": r.workspace_path,
                                        "rawWorkspacePath": r.raw_workspace_path,
                                        "repositoryKey": r.repository_key,
                                    })
                                })
                                .collect();
                            online_choice = Some((target.target_id, serialized));
                        }
                    }
                    Err(RemoteAccessError::Peer {
                        status: 401,
                        ref code,
                    }) if code == "grant_revoked" || code == "grant_missing" => {
                        revoked_targets.push(target);
                    }
                    Err(_) => {
                        if offline_choice.is_none() {
                            offline_choice = Some(target.target_id);
                        }
                    }
                }
            }
            for target in revoked_targets {
                let _ = mgr
                    .save_peer_access(
                        &target,
                        &target.server_device_id,
                        PeerStatus::Revoked,
                        target.grant_id.as_deref(),
                        None,
                        None,
                    )
                    .await;
            }

            let (live_status, preferred_target_id, peer_rooms, synced_at) =
                if let Some((tid, peer_rooms)) = online_choice {
                    (
                        "online",
                        tid,
                        peer_rooms,
                        Some(format_rfc3339_utc(Utc::now())),
                    )
                } else if let Some(tid) = offline_choice {
                    ("offline", tid, Vec::new(), None)
                } else {
                    (
                        "unauthorized",
                        targets[0].target_id.clone(),
                        Vec::new(),
                        None,
                    )
                };

            json!({
                "deviceKey": device_key,
                "serverDeviceId": server_device_id,
                "label": label,
                "liveStatus": live_status,
                "preferredTargetId": preferred_target_id,
                "targetIds": target_ids,
                "rooms": peer_rooms,
                "syncedAt": synced_at,
            })
        }
    });
    let peers = join_all(device_futs).await;

    Json(json!({
        "localDevice": {
            "serverDeviceId": cfg.server_device_id,
            "label": local_hostname(),
            "rooms": rooms,
        },
        "peers": peers,
    }))
    .into_response()
}

async fn rename_peer(
    State(mgr): State<RemoteAccessManager>,
    AxumPath(target_id): AxumPath<String>,
    Json(body): Json<RenamePeerBody>,
) -> Response {
    match mgr.rename_peer(&target_id, body.label.trim()).await {
        Ok(t) => Json(RemotePeerTargetView::from(&t)).into_response(),
        Err(err) => map_remote_error(err),
    }
}

async fn delete_peer(
    State(mgr): State<RemoteAccessManager>,
    AxumPath(target_id): AxumPath<String>,
    Query(query): Query<DeletePeerQuery>,
) -> Response {
    match mgr.delete_peer_scope(&target_id, &query.scope).await {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => map_remote_error(err),
    }
}

async fn check_peer_access(
    State(mgr): State<RemoteAccessManager>,
    AxumPath(target_id): AxumPath<String>,
) -> Response {
    let target = match mgr.store().get_peer(&target_id).await {
        Ok(t) => t,
        Err(err) => return map_remote_error(err),
    };
    let (state, _sid, _label) = mgr
        .peer_client()
        .probe_access(&target, None)
        .await
        .unwrap_or((AccessState::Offline, target.server_device_id.clone(), None));
    Json(json!({
        "state": state,
        "target": RemotePeerTargetView::from(&target),
    }))
    .into_response()
}

async fn create_peer_pairing(
    State(mgr): State<RemoteAccessManager>,
    AxumPath(target_id): AxumPath<String>,
    body: Option<Json<PairPeerBody>>,
) -> Response {
    let target = match mgr.store().get_peer(&target_id).await {
        Ok(t) => t,
        Err(err) => return map_remote_error(err),
    };
    let label = body
        .map(|b| b.0.device_label.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(default_device_label);
    let identity = mgr.store().device_identity_store().get_or_create(None).ok();
    match mgr
        .peer_client()
        .create_pairing(&target, &label, identity.as_ref())
        .await
    {
        Ok(ticket) => (StatusCode::CREATED, Json(ticket)).into_response(),
        Err(err) => map_remote_error(err),
    }
}

async fn get_peer_pairing_status(
    State(mgr): State<RemoteAccessManager>,
    AxumPath((target_id, request_id)): AxumPath<(String, String)>,
) -> Response {
    let target = match mgr.store().get_peer(&target_id).await {
        Ok(t) => t,
        Err(err) => return map_remote_error(err),
    };
    match mgr
        .peer_client()
        .get_pairing_status(&target, &request_id)
        .await
    {
        Ok(ticket) => Json(ticket).into_response(),
        Err(err) => map_remote_error(err),
    }
}

async fn claim_peer_pairing(
    State(mgr): State<RemoteAccessManager>,
    AxumPath((target_id, request_id)): AxumPath<(String, String)>,
) -> Response {
    let target = match mgr.store().get_peer(&target_id).await {
        Ok(t) => t,
        Err(err) => return map_remote_error(err),
    };
    let grant = match mgr.peer_client().claim_pairing(&target, &request_id).await {
        Ok(g) => g,
        Err(err) => return map_remote_error(err),
    };
    match mgr
        .save_peer_access(
            &target,
            &grant.server_device_id,
            conflua_remote::PeerStatus::Authorized,
            Some(&grant.grant_id),
            Some(&grant.token),
            None,
        )
        .await
    {
        Ok(updated) => Json(json!({
            "status": "claimed",
            "target": RemotePeerTargetView::from(&updated),
        }))
        .into_response(),
        Err(err) => map_remote_error(err),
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
                            let _ = mgr
                                .save_peer_access(
                                    &target,
                                    &target.server_device_id,
                                    PeerStatus::Revoked,
                                    target.grant_id.as_deref(),
                                    None,
                                    None,
                                )
                                .await;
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

async fn proxy_peer_route(
    State(mgr): State<RemoteAccessManager>,
    AxumPath((target_id, path)): AxumPath<(String, String)>,
    req: Request<Body>,
) -> Response {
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
                Err(err) => return map_remote_error(err),
            };
            let Some(proxy) = mgr.peer_proxy() else {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({ "code": "peer_proxy_unavailable" })),
                )
                    .into_response();
            };
            let query = parts.uri.query().unwrap_or("").to_string();
            return match proxy.connect_websocket(&target, &path, &query).await {
                Ok(upstream) => ws_upgrade
                    .on_upgrade(move |socket| pump_peer_websocket(socket, upstream, mgr, target))
                    .into_response(),
                Err(err) => map_remote_error(err),
            };
        }
    }

    let headers = &parts.headers;
    if headers.contains_key("service-worker") {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "code": "peer_resource_forbidden" })),
        )
            .into_response();
    }
    if let Some(dest) = headers.get("sec-fetch-dest").and_then(|v| v.to_str().ok()) {
        if FORBIDDEN_FETCH_DESTS.contains(&dest.to_ascii_lowercase().as_str()) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "code": "peer_resource_forbidden" })),
            )
                .into_response();
        }
    }
    let target = match mgr.store().get_peer(&target_id).await {
        Ok(t) => t,
        Err(err) => return map_remote_error(err),
    };
    let Some(proxy) = mgr.peer_proxy() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "code": "peer_proxy_unavailable" })),
        )
            .into_response();
    };
    let method = parts.method.clone();
    if !matches!(
        method,
        Method::GET | Method::HEAD | Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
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
    let body_bytes = match axum::body::to_bytes(body, MAX_PROXY_BODY_BYTES).await {
        Ok(b) => b.to_vec(),
        Err(_) => {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(json!({ "code": "payload_too_large" })),
            )
                .into_response();
        }
    };
    match proxy
        .forward_http(&target, method, &path, &query, &raw_headers, body_bytes)
        .await
    {
        Ok(proxied) => {
            let status = StatusCode::from_u16(proxied.status).unwrap_or(StatusCode::BAD_GATEWAY);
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
                .body(Body::from(proxied.body))
                .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response());
            resp.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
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
        Err(err) => map_remote_error(err),
    }
}

pub fn local_remote_proxy_router(manager: RemoteAccessManager) -> Router {
    Router::new()
        .route("/{target_id}/api/{*path}", any(proxy_peer_route))
        .with_state(manager)
        .layer(middleware::from_fn(reject_remote_local_access))
}
