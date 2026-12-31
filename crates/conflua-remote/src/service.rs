use crate::crypto::{
    format_iso_utc, format_rfc3339_utc, generate_device_secret, generate_server_device_id,
    random_hex_32,
};
use crate::lan::{
    active_lan_interfaces, build_lan_router, LanConnectionRegistry, LanGateState, LanListener,
    LanPairingBroker, LanServiceHooks, SlidingWindowRateLimiter, AUTH_ATTEMPT_LIMIT,
    PAIRING_ATTEMPT_LIMIT, RATE_WINDOW_SECONDS,
};
use crate::peer::{RemotePeerClient, RemotePeerProxy};
use crate::store::{DeviceAuthCoordinator, PairingCoordinator, RemoteAccessStore};
use crate::stream_mux::{InProcessHttpHandler, StreamGrantVerifier, TowerHttpHandler};
use crate::tunnel::{TunnelOptions, TunnelServiceHooks};
use crate::tunnel_pool::RemoteAccessTunnelPool;
use crate::types::{
    aggregate_tunnel_statuses, ensure_gateway_for_url, generate_gateway_id, is_lan_host,
    lan_ipv4_subnet_key, normalize_gateway_label, normalize_lan_interfaces,
    resolve_existing_device_label, validate_gate_url, validate_server_device_id, AccessMode,
    AccessState, AddGatewayRequest, ConnectionStatus, CreatePeerRequest, DeviceAuthChallenge,
    DeviceGrant, LanInterface, PairingApprovalResult, PeerLiveStatus, PeerPairingTicket,
    PeerProjectRoomView, PeerStatus, PendingPairing, RemoteAccessError, RemoteAccessSnapshot,
    RemoteGateway, RemoteInstanceConfig, RemotePeerTarget, RemotePeerTargetView,
    SaveLanConfigRequest, SaveRemoteConfigRequest, TunnelStatus, UpdateGatewayRequest,
};
use axum::Router;
use chrono::Utc;
use conflua_storage::files::preferences::PreferencesStore;
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DRAFT_ID_PREFIX: &str = "draft-";
pub const DRAFT_TTL_SECONDS: u64 = 600;
pub const MAX_DRAFTS: usize = 64;
pub const DEFAULT_PEER_PROJECTS_CACHE_TTL_SECONDS: f64 = 15.0;

pub type StateChangedCallback = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone)]
struct PeerDraft {
    request: CreatePeerRequest,
    probed_server_device_id: String,
    remote_label: Option<String>,
    target: RemotePeerTarget,
    expires_at: Instant,
}

type TargetSignature = Vec<(String, AccessMode, String, PeerStatus, bool)>;

#[derive(Debug, Clone)]
struct PeerDeviceCacheEntry {
    rooms: Vec<PeerProjectRoomView>,
    synced_at: Option<String>,
    live_status: PeerLiveStatus,
    preferred_target_id: String,
    fetched_at: Instant,
    invalidated: bool,
    targets_signature: TargetSignature,
    target_ids: HashSet<String>,
}

struct PeerProjectsCache {
    entries: HashMap<String, PeerDeviceCacheEntry>,
    invalidation_version: u64,
    ttl: Duration,
}

impl PeerProjectsCache {
    fn new(ttl: Duration) -> Self {
        Self {
            entries: HashMap::new(),
            invalidation_version: 0,
            ttl,
        }
    }

    /// Remove cached entries for deleted targets/devices (aligned with Python `invalidate`).
    fn remove_deleted(&mut self, cleared_target_ids: &[String], server_device_id: &str) {
        self.invalidation_version = self.invalidation_version.wrapping_add(1);
        if !server_device_id.is_empty() {
            self.entries.remove(&format!("device:{server_device_id}"));
        }
        if !cleared_target_ids.is_empty() {
            let cleared_set: HashSet<&str> =
                cleared_target_ids.iter().map(String::as_str).collect();
            for tid in &cleared_set {
                self.entries.remove(&format!("target:{tid}"));
            }
            self.entries.retain(|_, entry| {
                !entry
                    .target_ids
                    .iter()
                    .any(|id| cleared_set.contains(id.as_str()))
            });
        }
    }

    /// Force a fresh probe on the next `refresh=false` call while preserving cached rooms/syncedAt
    /// for graceful offline/unauthorized fallback.
    fn expire_freshness(&mut self, target_ids: &[String], server_device_id: &str) {
        self.invalidation_version = self.invalidation_version.wrapping_add(1);
        let id_set: HashSet<&str> = target_ids.iter().map(String::as_str).collect();
        let dev_key = (!server_device_id.is_empty()).then(|| format!("device:{server_device_id}"));
        for (key, entry) in &mut self.entries {
            let matches_dev = dev_key.as_deref() == Some(key.as_str());
            let matches_target = !id_set.is_empty()
                && (id_set
                    .iter()
                    .any(|tid| key == &format!("target:{tid}") || entry.target_ids.contains(*tid)));
            if matches_dev || matches_target {
                entry.invalidated = true;
            }
        }
    }
}

/// Aggregated project view for a single remote peer device (aligned with Python `PeerDeviceProjectsView`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerDeviceProjectsView {
    pub device_key: String,
    pub server_device_id: String,
    pub label: String,
    pub live_status: PeerLiveStatus,
    pub preferred_target_id: String,
    pub target_ids: Vec<String>,
    pub rooms: Vec<PeerProjectRoomView>,
    pub synced_at: Option<String>,
}

fn peer_device_key(target: &RemotePeerTarget) -> String {
    if !target.server_device_id.is_empty() {
        format!("device:{}", target.server_device_id)
    } else {
        format!("target:{}", target.target_id)
    }
}

fn build_targets_signature(
    targets: &[RemotePeerTarget],
    revoked_target_ids: &HashSet<String>,
) -> TargetSignature {
    targets
        .iter()
        .map(|target| {
            let is_revoked = revoked_target_ids.contains(&target.target_id);
            let status = if is_revoked {
                PeerStatus::Revoked
            } else {
                target.status
            };
            let has_token =
                !is_revoked && target.grant_token.as_deref().is_some_and(|s| !s.is_empty());
            (
                target.target_id.clone(),
                target.mode,
                target.base_url.clone(),
                status,
                has_token,
            )
        })
        .collect()
}

fn peer_status_to_access_state(status: PeerStatus) -> AccessState {
    match status {
        PeerStatus::Authorized => AccessState::Authorized,
        PeerStatus::Revoked => AccessState::Revoked,
        PeerStatus::Unpaired => AccessState::Unpaired,
    }
}

fn find_matching_peer(
    peers: &[RemotePeerTarget],
    request: &CreatePeerRequest,
) -> Option<RemotePeerTarget> {
    peers
        .iter()
        .find(|peer| {
            peer.mode == request.mode
                && peer.base_url == request.base_url
                && peer.server_device_id == request.server_device_id
        })
        .cloned()
}

fn find_matching_lan_peer(
    peers: &[RemotePeerTarget],
    base_url: &str,
    server_device_id: &str,
) -> Option<RemotePeerTarget> {
    if !server_device_id.is_empty() {
        if let Some(exact) = peers.iter().find(|peer| {
            peer.mode == AccessMode::Lan
                && peer.base_url == base_url
                && peer.server_device_id == server_device_id
        }) {
            return Some(exact.clone());
        }
        if let Some(subnet_key) = lan_ipv4_subnet_key(base_url) {
            if let Some(same_subnet) = peers.iter().find(|peer| {
                peer.mode == AccessMode::Lan
                    && peer.server_device_id == server_device_id
                    && lan_ipv4_subnet_key(&peer.base_url).as_ref() == Some(&subnet_key)
            }) {
                return Some(same_subnet.clone());
            }
        }
    }
    peers
        .iter()
        .find(|peer| {
            peer.mode == AccessMode::Lan
                && peer.base_url == base_url
                && peer.server_device_id.is_empty()
        })
        .cloned()
}

struct Inner {
    store: RemoteAccessStore,
    pairing: PairingCoordinator,
    device_auth: DeviceAuthCoordinator,
    broker: LanPairingBroker,
    lan_registry: LanConnectionRegistry,
    lan_gate_state: Mutex<Option<LanGateState>>,
    lan_listener: Mutex<Option<LanListener>>,
    lan_watcher_stop: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    tunnel_pool: Mutex<Option<RemoteAccessTunnelPool>>,
    peer_client: RemotePeerClient,
    peer_proxy: Option<RemotePeerProxy>,
    drafts: Mutex<Vec<(String, PeerDraft)>>,
    draft_ttl: Duration,
    max_drafts: usize,
    projects_cache: Mutex<PeerProjectsCache>,
    on_state_changed: Mutex<Option<StateChangedCallback>>,
}

/// High-level facade uniting identity, SQLite store, LAN listener/pairing, Gate tunnel pool, and peer proxy.
/// Designed for `T21` to mount `/local/remote-access/*`, `/api/remote-access/*`, and `/api/peers/*`.
#[derive(Clone)]
pub struct RemoteAccessManager {
    inner: Arc<Inner>,
}

impl RemoteAccessManager {
    pub async fn open(
        user_root: impl AsRef<Path>,
        preferences_store: Option<Arc<PreferencesStore>>,
        last_seen_throttle_seconds: f64,
    ) -> Result<Self, RemoteAccessError> {
        let root = user_root.as_ref();
        let store =
            RemoteAccessStore::open(root.join("remote_access.db"), preferences_store, None).await?;
        let peer_proxy = RemotePeerProxy::new(store.clone()).ok();
        let pairing = PairingCoordinator::new(store.clone());
        let device_auth = DeviceAuthCoordinator::new(store.clone(), last_seen_throttle_seconds);
        Ok(Self {
            inner: Arc::new(Inner {
                store,
                pairing,
                device_auth,
                broker: LanPairingBroker::new(PAIRING_ATTEMPT_LIMIT, RATE_WINDOW_SECONDS),
                lan_registry: LanConnectionRegistry::new(),
                lan_gate_state: Mutex::new(None),
                lan_listener: Mutex::new(None),
                lan_watcher_stop: Mutex::new(None),
                tunnel_pool: Mutex::new(None),
                peer_client: RemotePeerClient::default(),
                peer_proxy,
                drafts: Mutex::new(Vec::new()),
                draft_ttl: Duration::from_secs(DRAFT_TTL_SECONDS),
                max_drafts: MAX_DRAFTS,
                projects_cache: Mutex::new(PeerProjectsCache::new(Duration::from_secs_f64(
                    DEFAULT_PEER_PROJECTS_CACHE_TTL_SECONDS,
                ))),
                on_state_changed: Mutex::new(None),
            }),
        })
    }

    /// Attach the in-process `axum::Router` for both Gate tunnel stream multiplexing and LAN HTTP gate.
    pub fn attach_router(&self, router: Router, tunnel_options: TunnelOptions) {
        self.attach_handler(Arc::new(TowerHttpHandler(router)), tunnel_options);
    }

    /// Attach any custom `InProcessHttpHandler` (useful for tests or non-axum tower services).
    pub fn attach_handler(
        &self,
        handler: Arc<dyn InProcessHttpHandler>,
        tunnel_options: TunnelOptions,
    ) {
        let local_ws_base_url = tunnel_options.local_ws_base_url.clone();
        let pool = RemoteAccessTunnelPool::new(
            Arc::clone(&handler),
            Arc::new(self.clone()),
            tunnel_options,
        );
        *self
            .inner
            .tunnel_pool
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(pool);

        let gate_state = LanGateState {
            app: handler,
            hooks: Arc::new(self.clone()),
            broker: self.inner.broker.clone(),
            registry: self.inner.lan_registry.clone(),
            local_ws_base_url,
            auth_challenge_limiter: SlidingWindowRateLimiter::new(
                AUTH_ATTEMPT_LIMIT,
                RATE_WINDOW_SECONDS,
            ),
            auth_exchange_limiter: SlidingWindowRateLimiter::new(
                AUTH_ATTEMPT_LIMIT,
                RATE_WINDOW_SECONDS,
            ),
        };
        let lan_router = build_lan_router(gate_state.clone());
        *self
            .inner
            .lan_gate_state
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(gate_state);
        *self
            .inner
            .lan_listener
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(LanListener::new(lan_router));
    }

    pub fn lan_router(&self) -> Option<Router> {
        self.inner
            .lan_gate_state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .map(build_lan_router)
    }

    pub fn set_on_state_changed(&self, callback: Option<StateChangedCallback>) {
        *self
            .inner
            .on_state_changed
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = callback;
    }

    pub fn store(&self) -> &RemoteAccessStore {
        &self.inner.store
    }

    pub fn pairing(&self) -> &PairingCoordinator {
        &self.inner.pairing
    }

    pub fn peer_client(&self) -> &RemotePeerClient {
        &self.inner.peer_client
    }

    pub fn peer_proxy(&self) -> Option<&RemotePeerProxy> {
        self.inner.peer_proxy.as_ref()
    }

    pub fn lan_broker(&self) -> &LanPairingBroker {
        &self.inner.broker
    }

    pub fn lan_registry(&self) -> &LanConnectionRegistry {
        &self.inner.lan_registry
    }

    fn seed_initial_config(&self) -> Result<RemoteInstanceConfig, RemoteAccessError> {
        let has_explicit_lan_enabled = self.inner.store.has_explicit_lan_enabled();
        let existing = self.inner.store.get_config();
        let env_gate_url = std::env::var("CONFLUA_REMOTE_ACCESS__GATE_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .and_then(|u| validate_gate_url(&u).ok())
            .unwrap_or_default();
        let env_device_id = std::env::var("CONFLUA_REMOTE_ACCESS__SERVER_DEVICE_ID")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .and_then(|id| validate_server_device_id(&id).ok())
            .unwrap_or_default();
        let env_device_secret = std::env::var("CONFLUA_REMOTE_ACCESS__DEVICE_SECRET")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_default();
        let env_enabled = std::env::var("CONFLUA_REMOTE_ACCESS__ENABLED")
            .ok()
            .map(|s| {
                matches!(
                    s.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                )
            })
            .unwrap_or(false);

        let has_existing_identity = !existing.gate_url.is_empty()
            || !existing.gateways.is_empty()
            || !existing.server_device_id.is_empty()
            || existing.has_device_secret();

        let gate_url = if !existing.gate_url.is_empty() {
            existing.gate_url.clone()
        } else if existing.gateways.is_empty() {
            env_gate_url
        } else {
            String::new()
        };
        let server_device_id = if !existing.server_device_id.is_empty() {
            existing.server_device_id.clone()
        } else if !env_device_id.is_empty() {
            env_device_id
        } else {
            generate_server_device_id(None)
        };
        let device_secret = if !existing.device_secret.is_empty() {
            existing.device_secret.clone()
        } else if !env_device_secret.is_empty() {
            env_device_secret
        } else {
            generate_device_secret()
        };
        let desired_gate_enabled = if has_existing_identity {
            existing.enabled
        } else {
            env_enabled
        };
        let can_enable_gate = desired_gate_enabled
            && !gate_url.is_empty()
            && !server_device_id.is_empty()
            && !device_secret.is_empty();
        let lan_enabled = if has_explicit_lan_enabled {
            existing.lan_enabled
        } else {
            true
        };
        let gateways = ensure_gateway_for_url(&existing.gateways, &gate_url, can_enable_gate);

        let changed = !has_explicit_lan_enabled
            || gate_url != existing.gate_url
            || server_device_id != existing.server_device_id
            || device_secret != existing.device_secret
            || can_enable_gate != existing.enabled
            || lan_enabled != existing.lan_enabled
            || gateways != existing.gateways;
        if !changed {
            return Ok(existing);
        }
        self.inner.store.save_config(RemoteInstanceConfig {
            enabled: can_enable_gate,
            gate_url,
            server_device_id,
            device_secret,
            updated_at: Some(Utc::now()),
            lan_enabled,
            gateways,
            ..existing
        })
    }

    pub async fn start(&self) -> Result<(), RemoteAccessError> {
        let config = self.seed_initial_config()?;
        if config.lan_enabled {
            if let Some(listener) = self.lan_listener() {
                listener.apply_config(&config, None).await;
            }
        }
        if config.enabled {
            if let Some(pool) = self.tunnel_pool() {
                pool.apply_config(&config);
            }
        }
        self.spawn_lan_watcher();
        Ok(())
    }

    fn spawn_lan_watcher(&self) {
        let (tx, mut rx) = tokio::sync::oneshot::channel::<()>();
        {
            let mut slot = self
                .inner
                .lan_watcher_stop
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(prev) = slot.replace(tx) {
                let _ = prev.send(());
            }
        }
        let mgr = self.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(10));
            interval.tick().await;
            let mut last_signature: Option<Vec<(String, String, bool)>> = None;
            loop {
                tokio::select! {
                    _ = &mut rx => break,
                    _ = interval.tick() => {
                        let cfg = mgr.inner.store.get_config();
                        if !cfg.lan_enabled {
                            last_signature = None;
                            continue;
                        }
                        let ifaces = active_lan_interfaces();
                        let sig: Vec<(String, String, bool)> = ifaces
                            .iter()
                            .map(|i| (i.host.clone(), i.label.clone(), i.is_virtual))
                            .collect();
                        if last_signature.as_ref() == Some(&sig) {
                            continue;
                        }
                        last_signature = Some(sig);
                        if let Some(listener) = mgr.lan_listener() {
                            let before = listener.status();
                            let after = listener.apply_config(&cfg, Some(&ifaces)).await;
                            if after != before {
                                mgr.notify_state_changed();
                            }
                        }
                    }
                }
            }
        });
    }

    pub async fn close(&self) {
        if let Some(tx) = self
            .inner
            .lan_watcher_stop
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = tx.send(());
        }
        if let Some(ref proxy) = self.inner.peer_proxy {
            proxy.close();
        }
        if let Some(pool) = self.tunnel_pool() {
            pool.close();
        }
        self.inner.lan_registry.clear();
        if let Some(listener) = self.lan_listener() {
            listener.stop_all().await;
        }
        self.inner.store.close().await;
    }

    pub fn get_config(&self) -> RemoteInstanceConfig {
        self.inner.store.get_config()
    }

    fn resolve_identity(
        existing: &RemoteInstanceConfig,
        requested_id: Option<&str>,
        requested_secret: Option<&str>,
    ) -> Result<(String, String), RemoteAccessError> {
        let sid = match requested_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(req) => validate_server_device_id(req)?,
            None if !existing.server_device_id.is_empty() => {
                validate_server_device_id(&existing.server_device_id)?
            }
            None => generate_server_device_id(None),
        };
        let secret = match requested_secret.map(str::trim).filter(|s| !s.is_empty()) {
            Some(sec) => sec.to_string(),
            None if existing.server_device_id == sid && !existing.device_secret.is_empty() => {
                existing.device_secret.clone()
            }
            None => generate_device_secret(),
        };
        Ok((sid, secret))
    }

    pub async fn save_config(
        &self,
        req: SaveRemoteConfigRequest,
    ) -> Result<RemoteAccessSnapshot, RemoteAccessError> {
        let raw_url = req.gate_url.trim();
        let gate_url = if raw_url.is_empty() {
            String::new()
        } else {
            validate_gate_url(raw_url)?
        };
        let existing = self.inner.store.get_config();
        let (sid, secret) = Self::resolve_identity(
            &existing,
            req.server_device_id.as_deref(),
            req.device_secret.as_deref(),
        )?;
        let next_enabled = if gate_url.is_empty() {
            false
        } else {
            req.enabled.unwrap_or(true)
        };
        let mut gateways = ensure_gateway_for_url(&existing.gateways, &gate_url, next_enabled);
        for gw in &mut gateways {
            gw.enabled = next_enabled && !gate_url.is_empty() && gw.url == gate_url;
        }
        let saved = self.inner.store.save_config(RemoteInstanceConfig {
            enabled: next_enabled,
            gate_url,
            server_device_id: sid.clone(),
            device_secret: secret,
            updated_at: Some(Utc::now()),
            gateways,
            ..existing.clone()
        })?;
        if !existing.server_device_id.is_empty() && existing.server_device_id != sid {
            self.inner.pairing.clear_all();
            self.inner.device_auth.clear_all_challenges();
        } else if !saved.enabled {
            self.clear_mode(AccessMode::Gate);
        }
        if let Some(pool) = self.tunnel_pool() {
            pool.apply_config(&saved);
        }
        self.notify_state_changed();
        self.get_snapshot().await
    }

    pub async fn set_enabled(
        &self,
        enabled: bool,
    ) -> Result<RemoteAccessSnapshot, RemoteAccessError> {
        let existing = self.inner.store.get_config();
        let mut gateways = existing.gateways.clone();
        if enabled {
            if !gateways.iter().any(|g| g.enabled) {
                let target_url = if !existing.gate_url.is_empty() {
                    existing.gate_url.clone()
                } else {
                    gateways.first().map(|g| g.url.clone()).unwrap_or_default()
                };
                validate_gate_url(&target_url)?;
                validate_server_device_id(&existing.server_device_id)?;
                if !existing.has_device_secret() {
                    return Err(RemoteAccessError::invalid_config(
                        "deviceSecret is required before enabling remote access",
                    ));
                }
                gateways = ensure_gateway_for_url(&gateways, &target_url, true);
                if let Some(gw) = gateways.iter_mut().find(|g| g.url == target_url) {
                    gw.enabled = true;
                }
            }
        } else {
            for gw in &mut gateways {
                gw.enabled = false;
            }
        }
        let saved = self.inner.store.save_config(RemoteInstanceConfig {
            enabled,
            gateways,
            updated_at: Some(Utc::now()),
            ..existing
        })?;
        if !saved.enabled {
            self.clear_mode(AccessMode::Gate);
        }
        if let Some(pool) = self.tunnel_pool() {
            pool.apply_config(&saved);
        }
        self.notify_state_changed();
        self.get_snapshot().await
    }

    pub async fn add_gateway(
        &self,
        req: AddGatewayRequest,
    ) -> Result<RemoteAccessSnapshot, RemoteAccessError> {
        let existing = self.inner.store.get_config();
        let norm_url = validate_gate_url(&req.url)?;
        if existing.gateways.iter().any(|g| g.url == norm_url) {
            return Err(RemoteAccessError::GatewayAlreadyExists(norm_url));
        }
        let label = normalize_gateway_label(req.label.as_deref(), &norm_url, true)?;
        let gw = RemoteGateway {
            id: generate_gateway_id(),
            label,
            url: norm_url.clone(),
            enabled: req.activate,
        };
        let mut next = existing.clone();
        next.gateways.push(gw);
        if req.activate {
            let (sid, secret) = Self::resolve_identity(&existing, None, None)?;
            next.server_device_id = sid;
            next.device_secret = secret;
            next.gate_url = norm_url;
            next.enabled = true;
        }
        next.updated_at = Some(Utc::now());
        let saved = self.inner.store.save_config(next)?;
        if req.activate {
            if let Some(pool) = self.tunnel_pool() {
                pool.apply_config(&saved);
            }
        }
        self.notify_state_changed();
        self.get_snapshot().await
    }

    pub async fn update_gateway(
        &self,
        req: UpdateGatewayRequest,
    ) -> Result<RemoteAccessSnapshot, RemoteAccessError> {
        let existing = self.inner.store.get_config();
        let idx = existing
            .gateways
            .iter()
            .position(|g| g.id == req.gateway_id.trim())
            .ok_or_else(|| RemoteAccessError::GatewayNotFound(req.gateway_id.clone()))?;
        if req.label.is_none() && req.url.is_none() && req.enabled.is_none() {
            return Err(RemoteAccessError::invalid_config(
                "At least one of label, url, or enabled must be provided",
            ));
        }
        let target = existing.gateways[idx].clone();
        let next_url = match req.url.as_deref() {
            Some(u) => validate_gate_url(u)?,
            None => target.url.clone(),
        };
        if next_url != target.url
            && existing
                .gateways
                .iter()
                .any(|g| g.id != target.id && g.url == next_url)
        {
            return Err(RemoteAccessError::GatewayAlreadyExists(next_url));
        }
        let next_label = match req.label.as_deref() {
            Some(l) => normalize_gateway_label(Some(l), &next_url, false)?,
            None => target.label.clone(),
        };
        let next_enabled = req.enabled.unwrap_or(target.enabled);
        let url_changed = next_url != target.url;
        let enabled_changed = next_enabled != target.enabled;
        let mut next = existing.clone();
        next.gateways[idx] = RemoteGateway {
            id: target.id.clone(),
            label: next_label,
            url: next_url.clone(),
            enabled: next_enabled,
        };
        let enabled_gateways: Vec<&RemoteGateway> =
            next.gateways.iter().filter(|g| g.enabled).collect();
        if next_enabled {
            let (sid, secret) = Self::resolve_identity(&existing, None, None)?;
            next.server_device_id = sid;
            next.device_secret = secret;
        }
        next.enabled = !enabled_gateways.is_empty();
        if !enabled_gateways.is_empty() {
            if existing.gate_url == target.url && next_enabled {
                next.gate_url = next_url.clone();
            } else if enabled_gateways
                .iter()
                .any(|gw| gw.url == existing.gate_url)
            {
                next.gate_url = existing.gate_url.clone();
            } else {
                next.gate_url = enabled_gateways[0].url.clone();
            }
        } else if target.enabled && !next_enabled {
            next.gate_url.clear();
        } else if existing.gate_url == target.url && url_changed {
            next.gate_url = next_url.clone();
        }
        next.updated_at = Some(Utc::now());
        let saved = self.inner.store.save_config(next)?;
        if target.enabled && !next_enabled {
            if !saved.enabled {
                self.clear_mode(AccessMode::Gate);
            } else {
                self.inner.pairing.clear_gateway(&target.id);
            }
        } else if target.enabled && next_enabled && url_changed {
            self.inner.pairing.clear_gateway(&target.id);
        }
        if enabled_changed || (next_enabled && url_changed) {
            if let Some(pool) = self.tunnel_pool() {
                pool.apply_config(&saved);
            }
        }
        self.notify_state_changed();
        self.get_snapshot().await
    }

    pub async fn select_gateway(
        &self,
        gateway_id: &str,
    ) -> Result<RemoteAccessSnapshot, RemoteAccessError> {
        let existing = self.inner.store.get_config();
        let mut next = existing.clone();
        let gw = next
            .gateways
            .iter_mut()
            .find(|g| g.id == gateway_id.trim())
            .ok_or_else(|| RemoteAccessError::GatewayNotFound(gateway_id.to_string()))?;
        let was_enabled = gw.enabled;
        gw.enabled = true;
        let url = gw.url.clone();
        let (sid, secret) = Self::resolve_identity(&existing, None, None)?;
        next.server_device_id = sid;
        next.device_secret = secret;
        next.gate_url = url;
        next.enabled = true;
        next.updated_at = Some(Utc::now());
        let saved = self.inner.store.save_config(next)?;
        if let Some(pool) = self.tunnel_pool() {
            pool.apply_config(&saved);
            if was_enabled {
                pool.reconnect_gateway(gateway_id.trim());
            }
        }
        self.notify_state_changed();
        self.get_snapshot().await
    }

    pub async fn delete_gateway(
        &self,
        gateway_id: &str,
    ) -> Result<RemoteAccessSnapshot, RemoteAccessError> {
        let existing = self.inner.store.get_config();
        let target = existing
            .gateways
            .iter()
            .find(|g| g.id == gateway_id.trim())
            .ok_or_else(|| RemoteAccessError::GatewayNotFound(gateway_id.to_string()))?;
        if target.enabled {
            return Err(RemoteAccessError::GatewayInUse(target.id.clone()));
        }
        let target_url = target.url.clone();
        let mut next = existing;
        next.gateways.retain(|g| g.id != gateway_id.trim());
        if next.gate_url == target_url {
            next.gate_url.clear();
        }
        next.updated_at = Some(Utc::now());
        self.inner.store.save_config(next)?;
        self.notify_state_changed();
        self.get_snapshot().await
    }

    pub async fn save_lan_config(
        &self,
        req: SaveLanConfigRequest,
        interfaces: Option<&[LanInterface]>,
    ) -> Result<RemoteAccessSnapshot, RemoteAccessError> {
        let mut next = self.inner.store.get_config();
        if let Some(port) = req.port {
            if port < 1024 {
                return Err(RemoteAccessError::invalid_config(
                    "port must be an integer between 1024 and 65535",
                ));
            }
            next.lan_port = port;
        }
        if let Some(ref host) = req.host {
            if !host.is_empty() && !is_lan_host(host) && host != "127.0.0.1" {
                return Err(RemoteAccessError::invalid_config(
                    "host must be a private IPv4 address or empty",
                ));
            }
            next.lan_host = host.clone();
        }
        if let Some(en) = req.enabled {
            next.lan_enabled = en;
        }
        if let Some(ifaces) = req.interfaces {
            let norm = normalize_lan_interfaces(&ifaces)?;
            if norm.is_empty() {
                next.lan_enabled = false;
                next.lan_host.clear();
            } else if req.enabled.is_none() {
                next.lan_enabled = true;
            }
            next.lan_interfaces = Some(norm);
        } else if req.host.as_deref() == Some("") && req.enabled.is_none() {
            next.lan_enabled = false;
            if next.lan_interfaces.is_some() {
                next.lan_interfaces = Some(Vec::new());
            }
        } else if let Some(ref host) = req.host {
            if !host.is_empty() && next.lan_interfaces.is_some() {
                if let Some(iface_list) = interfaces {
                    if let Some(matched) = iface_list.iter().find(|i| i.host == *host) {
                        next.lan_interfaces = Some(vec![matched.label.clone()]);
                    }
                }
            }
        }
        if next.lan_enabled && next.server_device_id.is_empty() {
            next.server_device_id = generate_server_device_id(None);
        }
        next.updated_at = Some(Utc::now());
        let saved = self.inner.store.save_config(next)?;
        if !saved.lan_enabled {
            self.clear_mode(AccessMode::Lan);
            self.inner.broker.clear();
            self.inner.lan_registry.clear();
            if let Some(gs) = self
                .inner
                .lan_gate_state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
            {
                gs.clear_rate_limits();
            }
        }
        if let Some(listener) = self.lan_listener() {
            listener.apply_config(&saved, interfaces).await;
        }
        self.notify_state_changed();
        self.get_snapshot().await
    }

    pub async fn reconcile_lan_listener(&self) -> Result<RemoteAccessSnapshot, RemoteAccessError> {
        let cfg = self.inner.store.get_config();
        let ifaces = active_lan_interfaces();
        if let Some(listener) = self.lan_listener() {
            listener.apply_config(&cfg, Some(&ifaces)).await;
        }
        self.get_snapshot().await
    }

    pub async fn approve_pairing(
        &self,
        request_id: &str,
    ) -> Result<PairingApprovalResult, RemoteAccessError> {
        let now = Utc::now();
        let (pending, result) = self.inner.pairing.approve_pairing(request_id, now).await?;
        if pending.access_mode == AccessMode::Lan {
            self.inner.broker.decide(&result, now);
        } else if let Some(pool) = self.tunnel_pool() {
            pool.send_pair_decision(&result, pending.gateway_id.as_deref());
        }
        self.notify_state_changed();
        Ok(result)
    }

    pub fn reject_pairing(
        &self,
        request_id: &str,
    ) -> Result<PairingApprovalResult, RemoteAccessError> {
        let now = Utc::now();
        let (pending, result, expired) = self.inner.pairing.reject_pairing(request_id, now)?;
        if !expired {
            if pending.access_mode == AccessMode::Lan {
                self.inner.broker.decide(&result, now);
            } else if let Some(pool) = self.tunnel_pool() {
                pool.send_pair_decision(&result, pending.gateway_id.as_deref());
            }
        }
        self.notify_state_changed();
        Ok(result)
    }

    pub async fn revoke_grant(&self, grant_id: &str) -> Result<DeviceGrant, RemoteAccessError> {
        let (revoked_opt, all_revoked) = self
            .inner
            .store
            .revoke_grant_and_device(grant_id, Utc::now())
            .await?;
        let Some(revoked) = revoked_opt else {
            return Err(RemoteAccessError::GrantNotFound(grant_id.to_string()));
        };
        self.inner.device_auth.record_revoked_grants(&all_revoked);
        if let Some(pool) = self.tunnel_pool() {
            for g in &all_revoked {
                if g.access_mode == AccessMode::Gate {
                    pool.revoke_grant_streams(&g.grant_id);
                }
            }
        }
        for g in &all_revoked {
            self.inner.lan_registry.revoke(g);
        }
        self.notify_state_changed();
        Ok(revoked)
    }

    pub async fn verify_grant_token(
        &self,
        server_device_id: &str,
        grant_token: &str,
        access_mode: AccessMode,
    ) -> Option<DeviceGrant> {
        self.inner
            .device_auth
            .verify_grant_token(server_device_id, grant_token, access_mode, Utc::now())
            .await
    }

    pub async fn get_snapshot(&self) -> Result<RemoteAccessSnapshot, RemoteAccessError> {
        let config = self.inner.store.get_config();
        let now = Utc::now();
        let pending_pairings = self.inner.pairing.list_pending(now);
        let active_grants = self.inner.store.list_grants(None, false).await?;
        let active_ids: std::collections::HashSet<&str> =
            active_grants.iter().map(|g| g.grant_id.as_str()).collect();
        let mut grants = active_grants.clone();
        for rev in self.inner.device_auth.snapshot_session_revoked_grants() {
            if !active_ids.contains(rev.grant_id.as_str()) {
                grants.push(rev);
            }
        }
        grants.sort_by(|a, b| (b.created_at, &b.grant_id).cmp(&(a.created_at, &a.grant_id)));

        let mut gateway_statuses = BTreeMap::new();
        let pool_status_map = self
            .tunnel_pool()
            .map(|p| p.status_by_gateway())
            .unwrap_or_default();
        let mut enabled_statuses = Vec::new();
        for gw in &config.gateways {
            let st = if !gw.enabled || !config.enabled {
                TunnelStatus {
                    connection_status: ConnectionStatus::Disabled,
                    last_error: None,
                    connected_at: None,
                }
            } else {
                let s = pool_status_map
                    .get(&gw.id)
                    .cloned()
                    .unwrap_or(TunnelStatus {
                        connection_status: ConnectionStatus::Disconnected,
                        last_error: None,
                        connected_at: None,
                    });
                enabled_statuses.push(s.clone());
                s
            };
            gateway_statuses.insert(gw.id.clone(), st);
        }
        let overall = if !config.enabled {
            TunnelStatus {
                connection_status: ConnectionStatus::Disabled,
                last_error: None,
                connected_at: None,
            }
        } else {
            aggregate_tunnel_statuses(&enabled_statuses)
        };
        let lan_status = self.lan_listener().map(|l| l.status()).unwrap_or_default();

        Ok(RemoteAccessSnapshot {
            config,
            connection_status: overall.connection_status,
            last_error: overall.last_error,
            connected_at: overall.connected_at,
            pending_pairings,
            grants,
            lan_status,
            gateway_statuses,
        })
    }

    // --- Peer helpers ---

    pub fn local_server_device_id(&self) -> String {
        self.inner
            .store
            .device_identity_store()
            .get_or_create(None)
            .map(|id| id.device_id)
            .unwrap_or_default()
    }

    pub async fn list_peers(&self) -> Result<Vec<RemotePeerTarget>, RemoteAccessError> {
        self.inner.store.list_peers().await
    }

    pub async fn upsert_peer(
        &self,
        req: &CreatePeerRequest,
        probed_server_device_id: &str,
        remote_label: Option<&str>,
    ) -> Result<RemotePeerTarget, RemoteAccessError> {
        self.inner
            .store
            .upsert_peer(req, probed_server_device_id, remote_label)
            .await
    }

    pub async fn rename_peer(
        &self,
        target_id: &str,
        label: &str,
    ) -> Result<RemotePeerTarget, RemoteAccessError> {
        let trimmed = label.trim();
        if trimmed.is_empty() {
            return Err(RemoteAccessError::peer(400, "invalid_peer_label"));
        }
        self.inner.store.rename_peer(target_id, trimmed).await
    }

    fn prune_drafts(&self) {
        let now = Instant::now();
        let expired: Vec<String> = {
            let mut drafts = self.inner.drafts.lock().unwrap_or_else(|e| e.into_inner());
            let mut removed = Vec::new();
            drafts.retain(|(id, draft)| {
                if draft.expires_at <= now {
                    removed.push(id.clone());
                    false
                } else {
                    true
                }
            });
            removed
        };
        for draft_id in expired {
            self.inner.peer_client.clear(Some(&draft_id));
        }
    }

    fn get_draft(&self, target_id: &str) -> Result<Option<PeerDraft>, RemoteAccessError> {
        self.prune_drafts();
        let found = {
            let drafts = self.inner.drafts.lock().unwrap_or_else(|e| e.into_inner());
            drafts
                .iter()
                .find(|(id, _)| id == target_id)
                .map(|(_, d)| d.clone())
        };
        if found.is_some() {
            return Ok(found);
        }
        if target_id.starts_with(DRAFT_ID_PREFIX) {
            return Err(RemoteAccessError::peer(410, "pairing_expired"));
        }
        Ok(None)
    }

    fn store_draft(
        &self,
        request: CreatePeerRequest,
        probed_server_device_id: String,
        remote_label: Option<String>,
        status: PeerStatus,
        existing_peers: &[RemotePeerTarget],
    ) -> RemotePeerTarget {
        self.prune_drafts();
        let evicted: Vec<String> = {
            let mut drafts = self.inner.drafts.lock().unwrap_or_else(|e| e.into_inner());
            let mut removed = Vec::new();
            while drafts.len() >= self.inner.max_drafts {
                let (oldest_id, _) = drafts.remove(0);
                removed.push(oldest_id);
            }
            removed
        };
        for oldest_id in evicted {
            self.inner.peer_client.clear(Some(&oldest_id));
        }

        let effective_server_device_id = if !request.server_device_id.is_empty() {
            request.server_device_id.clone()
        } else {
            probed_server_device_id.clone()
        };
        let siblings: Vec<RemotePeerTarget> = if !effective_server_device_id.is_empty() {
            existing_peers
                .iter()
                .filter(|peer| peer.server_device_id == effective_server_device_id)
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let inherited_label = resolve_existing_device_label(&siblings, None);
        let draft_label = if request.has_explicit_label {
            request.label.clone()
        } else if let Some(inh) = inherited_label {
            inh
        } else if request.mode == AccessMode::Lan {
            remote_label
                .clone()
                .unwrap_or_else(|| request.label.clone())
        } else {
            request.label.clone()
        };

        let draft_id = format!("{DRAFT_ID_PREFIX}{}", &random_hex_32()[..16]);
        let now_iso = format_iso_utc(Utc::now());
        let target = RemotePeerTarget {
            target_id: draft_id.clone(),
            label: draft_label,
            mode: request.mode,
            base_url: request.base_url.clone(),
            server_device_id: effective_server_device_id,
            grant_id: None,
            grant_token: None,
            status,
            created_at: now_iso.clone(),
            updated_at: now_iso,
            last_used_at: None,
        };
        let draft = PeerDraft {
            request,
            probed_server_device_id,
            remote_label,
            target: target.clone(),
            expires_at: Instant::now() + self.inner.draft_ttl,
        };
        let mut drafts = self.inner.drafts.lock().unwrap_or_else(|e| e.into_inner());
        drafts.push((draft_id, draft));
        target
    }

    async fn probe_for_prepare(
        &self,
        target: &RemotePeerTarget,
    ) -> Result<(PeerStatus, String, Option<String>), RemoteAccessError> {
        let res = self.inner.peer_client.probe_access(target, None).await;
        let (state, probed_server_device_id, remote_label) = match res {
            Ok(v) => v,
            Err(RemoteAccessError::Peer {
                status: 404 | 503, ..
            }) => return Err(RemoteAccessError::peer(503, "peer_offline")),
            Err(err) => return Err(err),
        };
        let peer_status = match state {
            AccessState::Offline => return Err(RemoteAccessError::peer(503, "peer_offline")),
            AccessState::Authorized => PeerStatus::Authorized,
            AccessState::Unpaired => PeerStatus::Unpaired,
            AccessState::Revoked => PeerStatus::Revoked,
        };
        Ok((peer_status, probed_server_device_id, remote_label))
    }

    async fn reclaim_stale_lan_endpoint(&self, saved: &RemotePeerTarget) {
        if saved.mode != AccessMode::Lan || saved.server_device_id.is_empty() {
            return;
        }
        if let Ok(cleared_ids) = self
            .inner
            .store
            .reclaim_stale_lan_base_url(&saved.base_url, &saved.server_device_id)
            .await
        {
            if !cleared_ids.is_empty() {
                for cleared_id in &cleared_ids {
                    self.inner.peer_client.clear(Some(cleared_id));
                }
                self.inner
                    .projects_cache
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove_deleted(&cleared_ids, "");
            }
        }
    }

    /// Probe-first peer preparation with device-change guard, silent cryptographic reconnect,
    /// and uncommitted `draft-*` staging (aligned with Python `RemotePeerService.prepare_target`).
    pub async fn prepare_target(
        &self,
        request: CreatePeerRequest,
    ) -> Result<(AccessState, RemotePeerTargetView), RemoteAccessError> {
        let existing_peers = self.inner.store.list_peers().await?;
        let now_iso = format_iso_utc(Utc::now());
        let blank_target = RemotePeerTarget {
            target_id: String::new(),
            label: request.label.clone(),
            mode: request.mode,
            base_url: request.base_url.clone(),
            server_device_id: if request.mode == AccessMode::Lan {
                String::new()
            } else {
                request.server_device_id.clone()
            },
            grant_id: None,
            grant_token: None,
            status: PeerStatus::Unpaired,
            created_at: now_iso.clone(),
            updated_at: now_iso,
            last_used_at: None,
        };

        let (mut state, probed_server_device_id, remote_label, existing, probe_target) =
            if request.mode == AccessMode::Lan {
                let (mut st, mut probed_id, mut rem_label) =
                    self.probe_for_prepare(&blank_target).await?;
                if !request.server_device_id.is_empty()
                    && !probed_id.is_empty()
                    && request.server_device_id != probed_id
                {
                    return Err(RemoteAccessError::peer(409, "peer_device_changed"));
                }
                let effective_id = if !request.server_device_id.is_empty() {
                    request.server_device_id.as_str()
                } else {
                    probed_id.as_str()
                };
                let existing =
                    find_matching_lan_peer(&existing_peers, &request.base_url, effective_id);
                let probe_target = match existing.as_ref() {
                    Some(ex) if ex.base_url == request.base_url => {
                        let mut pt = ex.clone();
                        if pt.server_device_id.is_empty() && !effective_id.is_empty() {
                            pt.server_device_id = effective_id.to_string();
                        }
                        if ex.grant_token.as_deref().is_some_and(|s| !s.is_empty()) {
                            let (verified_st, verified_id, verified_label) =
                                self.probe_for_prepare(&pt).await?;
                            st = verified_st;
                            if !verified_id.is_empty() {
                                probed_id = verified_id;
                            }
                            if verified_label.is_some() {
                                rem_label = verified_label;
                            }
                        }
                        pt
                    }
                    // Never send an existing grant_token to a different or unverified LAN address.
                    _ => blank_target.clone(),
                };
                (st, probed_id, rem_label, existing, probe_target)
            } else {
                let existing = find_matching_peer(&existing_peers, &request);
                let probe_target = match existing.as_ref() {
                    Some(ex) => {
                        let mut pt = ex.clone();
                        if pt.server_device_id.is_empty() && !request.server_device_id.is_empty() {
                            pt.server_device_id = request.server_device_id.clone();
                        }
                        pt
                    }
                    None => blank_target.clone(),
                };
                let (st, probed_id, rem_label) = self.probe_for_prepare(&probe_target).await?;
                if !request.server_device_id.is_empty()
                    && !probed_id.is_empty()
                    && request.server_device_id != probed_id
                {
                    return Err(RemoteAccessError::peer(409, "peer_device_changed"));
                }
                (st, probed_id, rem_label, existing, probe_target)
            };

        let same_endpoint = existing
            .as_ref()
            .is_some_and(|e| request.mode != AccessMode::Lan || e.base_url == request.base_url);
        if state == PeerStatus::Unpaired
            && same_endpoint
            && existing.as_ref().is_some_and(|e| {
                e.grant_token.as_deref().is_some_and(|s| !s.is_empty())
                    || e.status == PeerStatus::Revoked
            })
        {
            state = PeerStatus::Revoked;
        }

        if state == PeerStatus::Authorized {
            let upserted = self
                .inner
                .store
                .upsert_peer(&request, &probed_server_device_id, remote_label.as_deref())
                .await?;
            let eff_sid = if !probed_server_device_id.is_empty() {
                probed_server_device_id.as_str()
            } else {
                upserted.server_device_id.as_str()
            };
            let saved = self
                .inner
                .store
                .save_peer_access(
                    &upserted,
                    eff_sid,
                    PeerStatus::Authorized,
                    upserted.grant_id.as_deref(),
                    upserted.grant_token.as_deref(),
                    None,
                )
                .await?;
            self.reclaim_stale_lan_endpoint(&saved).await;
            self.invalidate_peer_cache_on_change(
                std::slice::from_ref(&saved.target_id),
                &saved.server_device_id,
            );
            return Ok((AccessState::Authorized, RemotePeerTargetView::from(&saved)));
        }

        if matches!(state, PeerStatus::Unpaired | PeerStatus::Revoked)
            && !probed_server_device_id.is_empty()
        {
            let identity = self
                .inner
                .store
                .device_identity_store()
                .get_or_create(None)?;
            let grant = match self
                .inner
                .peer_client
                .authenticate_device(&probe_target, &probed_server_device_id, &identity)
                .await
            {
                Ok(g) => Some(g),
                Err(err @ RemoteAccessError::Peer { status: 409, .. }) => return Err(err),
                Err(_) => None,
            };
            if let Some(grant) = grant {
                let upserted = self
                    .inner
                    .store
                    .upsert_peer(&request, &grant.server_device_id, remote_label.as_deref())
                    .await?;
                let saved = self
                    .inner
                    .store
                    .save_peer_access(
                        &upserted,
                        &grant.server_device_id,
                        PeerStatus::Authorized,
                        Some(&grant.grant_id),
                        Some(&grant.token),
                        None,
                    )
                    .await?;
                self.reclaim_stale_lan_endpoint(&saved).await;
                self.invalidate_peer_cache_on_change(
                    std::slice::from_ref(&saved.target_id),
                    &saved.server_device_id,
                );
                return Ok((AccessState::Authorized, RemotePeerTargetView::from(&saved)));
            }
        }

        if existing.is_some() && same_endpoint {
            let mut upserted = self
                .inner
                .store
                .upsert_peer(&request, &probed_server_device_id, remote_label.as_deref())
                .await?;
            let effective_server_id = if !probed_server_device_id.is_empty() {
                probed_server_device_id.as_str()
            } else {
                upserted.server_device_id.as_str()
            };
            if state != upserted.status
                || effective_server_id != upserted.server_device_id
                || upserted.grant_token.is_some()
            {
                upserted = self
                    .inner
                    .store
                    .save_peer_access(
                        &upserted,
                        effective_server_id,
                        state,
                        upserted.grant_id.as_deref(),
                        None,
                        None,
                    )
                    .await?;
                self.invalidate_peer_cache_on_change(
                    std::slice::from_ref(&upserted.target_id),
                    &upserted.server_device_id,
                );
            }
            return Ok((
                peer_status_to_access_state(state),
                RemotePeerTargetView::from(&upserted),
            ));
        }

        let draft_target = self.store_draft(
            request,
            probed_server_device_id,
            remote_label,
            state,
            &existing_peers,
        );
        Ok((
            peer_status_to_access_state(state),
            RemotePeerTargetView::from(&draft_target),
        ))
    }

    /// Probe live access for a saved peer, attempting silent reconnect and persisting any
    /// status/device/label change (aligned with Python `RemotePeerService.check_access`).
    pub async fn check_peer_access(
        &self,
        target_id: &str,
    ) -> Result<(AccessState, RemotePeerTargetView), RemoteAccessError> {
        let mut target = self.inner.store.get_peer(target_id).await?;
        let (mut state, server_device_id, remote_label) =
            self.inner.peer_client.probe_access(&target, None).await?;
        if state == AccessState::Unpaired
            && (target.grant_token.as_deref().is_some_and(|s| !s.is_empty())
                || target.status == PeerStatus::Revoked)
        {
            state = AccessState::Revoked;
        }

        let mut auto_label: Option<String> = None;
        if state != AccessState::Offline
            && target.mode == AccessMode::Lan
            && target.label == target.base_url
        {
            let inherited = if !server_device_id.is_empty() {
                let siblings = self
                    .inner
                    .store
                    .list_peers_by_server_device(&server_device_id)
                    .await?;
                resolve_existing_device_label(&siblings, Some(&target.target_id))
            } else {
                None
            };
            let candidate = inherited.or(remote_label);
            if candidate.as_deref().is_some_and(|c| c != target.label) {
                auto_label = candidate;
            }
        }

        if matches!(state, AccessState::Unpaired | AccessState::Revoked)
            && !server_device_id.is_empty()
        {
            let identity = self
                .inner
                .store
                .device_identity_store()
                .get_or_create(None)?;
            let grant = match self
                .inner
                .peer_client
                .authenticate_device(&target, &server_device_id, &identity)
                .await
            {
                Ok(g) => Some(g),
                Err(err @ RemoteAccessError::Peer { status: 409, .. }) => return Err(err),
                Err(_) => None,
            };
            if let Some(grant) = grant {
                target = self
                    .inner
                    .store
                    .save_peer_access(
                        &target,
                        &grant.server_device_id,
                        PeerStatus::Authorized,
                        Some(&grant.grant_id),
                        Some(&grant.token),
                        auto_label.as_deref(),
                    )
                    .await?;
                self.invalidate_peer_cache_on_change(
                    std::slice::from_ref(&target.target_id),
                    &target.server_device_id,
                );
                return Ok((AccessState::Authorized, RemotePeerTargetView::from(&target)));
            }
        }

        let eff_sid = if !server_device_id.is_empty() {
            server_device_id.as_str()
        } else {
            target.server_device_id.as_str()
        };
        let next_status = match state {
            AccessState::Authorized => PeerStatus::Authorized,
            AccessState::Revoked => PeerStatus::Revoked,
            AccessState::Unpaired => PeerStatus::Unpaired,
            AccessState::Offline => target.status,
        };
        if state != AccessState::Offline
            && (next_status != target.status
                || eff_sid != target.server_device_id
                || state == AccessState::Authorized
                || auto_label.is_some())
        {
            let next_token = (state == AccessState::Authorized)
                .then_some(target.grant_token.as_deref())
                .flatten();
            target = self
                .inner
                .store
                .save_peer_access(
                    &target,
                    eff_sid,
                    next_status,
                    target.grant_id.as_deref(),
                    next_token,
                    auto_label.as_deref(),
                )
                .await?;
            if next_status != PeerStatus::Authorized {
                self.invalidate_peer_cache_on_change(
                    std::slice::from_ref(&target.target_id),
                    &target.server_device_id,
                );
            }
        }
        Ok((state, RemotePeerTargetView::from(&target)))
    }

    pub async fn create_peer_pairing(
        &self,
        target_id: &str,
        device_label: &str,
    ) -> Result<PeerPairingTicket, RemoteAccessError> {
        if let Some(draft) = self.get_draft(target_id)? {
            let identity = self
                .inner
                .store
                .device_identity_store()
                .get_or_create(None)?;
            let ticket = self
                .inner
                .peer_client
                .create_pairing(&draft.target, device_label, Some(&identity))
                .await?;
            if draft.target.server_device_id.is_empty() && !ticket.server_device_id.is_empty() {
                let mut drafts = self.inner.drafts.lock().unwrap_or_else(|e| e.into_inner());
                if let Some((_, entry)) = drafts.iter_mut().find(|(id, _)| id == target_id) {
                    entry.probed_server_device_id = ticket.server_device_id.clone();
                    entry.target.server_device_id = ticket.server_device_id.clone();
                }
            }
            return Ok(ticket);
        }

        let target = self.inner.store.get_peer(target_id).await?;
        let identity = self
            .inner
            .store
            .device_identity_store()
            .get_or_create(None)?;
        let ticket = self
            .inner
            .peer_client
            .create_pairing(&target, device_label, Some(&identity))
            .await?;
        if target.server_device_id.is_empty() && !ticket.server_device_id.is_empty() {
            let _ = self
                .inner
                .store
                .save_peer_access(
                    &target,
                    &ticket.server_device_id,
                    target.status,
                    target.grant_id.as_deref(),
                    target.grant_token.as_deref(),
                    None,
                )
                .await;
        }
        Ok(ticket)
    }

    pub async fn get_peer_pairing_status(
        &self,
        target_id: &str,
        request_id: &str,
    ) -> Result<PeerPairingTicket, RemoteAccessError> {
        let target = match self.get_draft(target_id)? {
            Some(draft) => draft.target,
            None => self.inner.store.get_peer(target_id).await?,
        };
        self.inner
            .peer_client
            .get_pairing_status(&target, request_id)
            .await
    }

    pub async fn claim_peer_pairing(
        &self,
        target_id: &str,
        request_id: &str,
    ) -> Result<RemotePeerTargetView, RemoteAccessError> {
        if let Some(draft) = self.get_draft(target_id)? {
            let grant = self
                .inner
                .peer_client
                .claim_pairing(&draft.target, request_id)
                .await?;
            let upserted = self
                .inner
                .store
                .upsert_peer(
                    &draft.request,
                    &grant.server_device_id,
                    draft.remote_label.as_deref(),
                )
                .await?;
            let saved = self
                .inner
                .store
                .save_peer_access(
                    &upserted,
                    &grant.server_device_id,
                    PeerStatus::Authorized,
                    Some(&grant.grant_id),
                    Some(&grant.token),
                    None,
                )
                .await?;
            self.reclaim_stale_lan_endpoint(&saved).await;
            {
                let mut drafts = self.inner.drafts.lock().unwrap_or_else(|e| e.into_inner());
                drafts.retain(|(id, _)| id != target_id);
            }
            self.inner.peer_client.clear(Some(target_id));
            self.invalidate_peer_cache_on_change(
                &[target_id.to_string(), saved.target_id.clone()],
                &saved.server_device_id,
            );
            return Ok(RemotePeerTargetView::from(&saved));
        }

        let target = self.inner.store.get_peer(target_id).await?;
        let grant = self
            .inner
            .peer_client
            .claim_pairing(&target, request_id)
            .await?;
        let saved = self
            .inner
            .store
            .save_peer_access(
                &target,
                &grant.server_device_id,
                PeerStatus::Authorized,
                Some(&grant.grant_id),
                Some(&grant.token),
                None,
            )
            .await?;
        self.reclaim_stale_lan_endpoint(&saved).await;
        self.invalidate_peer_cache_on_change(
            std::slice::from_ref(&saved.target_id),
            &saved.server_device_id,
        );
        Ok(RemotePeerTargetView::from(&saved))
    }

    pub async fn delete_peer_scope(
        &self,
        target_id: &str,
        scope: &str,
    ) -> Result<Vec<String>, RemoteAccessError> {
        self.prune_drafts();
        let is_draft = {
            let mut drafts = self.inner.drafts.lock().unwrap_or_else(|e| e.into_inner());
            let prev_len = drafts.len();
            drafts.retain(|(id, _)| id != target_id);
            drafts.len() != prev_len || target_id.starts_with(DRAFT_ID_PREFIX)
        };
        if is_draft {
            self.inner.peer_client.clear(Some(target_id));
            return Ok(vec![target_id.to_string()]);
        }

        let target = self.inner.store.get_peer(target_id).await?;
        let cleared_ids = self.inner.store.delete_peer_scope(target_id, scope).await?;
        for cleared_id in &cleared_ids {
            self.inner.peer_client.clear(Some(cleared_id));
        }
        self.inner
            .projects_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove_deleted(&cleared_ids, &target.server_device_id);
        Ok(cleared_ids)
    }

    pub async fn save_peer_access(
        &self,
        previous: &RemotePeerTarget,
        server_device_id: &str,
        status: PeerStatus,
        grant_id: Option<&str>,
        token: Option<&str>,
        label: Option<&str>,
    ) -> Result<RemotePeerTarget, RemoteAccessError> {
        self.inner
            .store
            .save_peer_access(previous, server_device_id, status, grant_id, token, label)
            .await
    }

    pub async fn mark_peer_revoked(
        &self,
        target: &RemotePeerTarget,
    ) -> Result<RemotePeerTarget, RemoteAccessError> {
        let updated = self
            .inner
            .store
            .save_peer_access(
                target,
                &target.server_device_id,
                PeerStatus::Revoked,
                target.grant_id.as_deref(),
                None,
                None,
            )
            .await?;
        self.invalidate_peer_cache_on_change(
            std::slice::from_ref(&target.target_id),
            &target.server_device_id,
        );
        Ok(updated)
    }

    pub fn invalidate_peer_cache_on_revoke(&self, target: &RemotePeerTarget) {
        self.invalidate_peer_cache_on_change(
            std::slice::from_ref(&target.target_id),
            &target.server_device_id,
        );
    }

    fn invalidate_peer_cache_on_change(&self, target_ids: &[String], server_device_id: &str) {
        self.inner
            .projects_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .expire_freshness(target_ids, server_device_id);
    }

    /// Aggregate remote peer device projects with 15s per-device TTL cache and graceful
    /// offline/unauthorized room retention (aligned with Python `RemotePeerProjectsService`).
    pub async fn list_peer_projects(&self, refresh: bool) -> Vec<PeerDeviceProjectsView> {
        let raw_targets = self.inner.store.list_peers().await.unwrap_or_default();
        let mut grouped: BTreeMap<String, Vec<RemotePeerTarget>> = BTreeMap::new();
        for target in raw_targets {
            grouped
                .entry(peer_device_key(&target))
                .or_default()
                .push(target);
        }

        let active_keys: HashSet<String> = grouped.keys().cloned().collect();
        {
            let mut cache = self
                .inner
                .projects_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            cache.entries.retain(|k, _| active_keys.contains(k));
        }

        let device_futs = grouped.into_iter().map(|(device_key, mut targets)| {
            let mgr = self.clone();
            async move {
                targets.sort_by_key(|t| if t.mode == AccessMode::Lan { 0 } else { 1 });
                let target_ids: Vec<String> = targets.iter().map(|t| t.target_id.clone()).collect();
                let server_device_id = targets[0].server_device_id.clone();
                let label = resolve_existing_device_label(&targets, None)
                    .unwrap_or_else(|| targets[0].label.clone());
                let signature = build_targets_signature(&targets, &HashSet::new());

                let (cached, version_at_start, ttl) = {
                    let cache = mgr
                        .inner
                        .projects_cache
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    (
                        cache.entries.get(&device_key).cloned(),
                        cache.invalidation_version,
                        cache.ttl,
                    )
                };

                if !refresh {
                    if let Some(ref entry) = cached {
                        if !entry.invalidated
                            && entry.fetched_at.elapsed() < ttl
                            && entry.targets_signature == signature
                            && target_ids.contains(&entry.preferred_target_id)
                        {
                            return PeerDeviceProjectsView {
                                device_key,
                                server_device_id,
                                label,
                                live_status: entry.live_status,
                                preferred_target_id: entry.preferred_target_id.clone(),
                                target_ids,
                                rooms: entry.rooms.clone(),
                                synced_at: entry.synced_at.clone(),
                            };
                        }
                    }
                }

                let authorized: Vec<RemotePeerTarget> = targets
                    .iter()
                    .filter(|t| {
                        t.status == PeerStatus::Authorized
                            && t.grant_token.as_deref().is_some_and(|s| !s.is_empty())
                    })
                    .cloned()
                    .collect();

                let probe_futs = authorized.into_iter().map(|target| {
                    let client = mgr.inner.peer_client.clone();
                    async move {
                        let res = client.fetch_rooms(&target, None).await;
                        (target, res)
                    }
                });
                let results = join_all(probe_futs).await;

                let mut online_rooms_by_target: HashMap<String, Vec<PeerProjectRoomView>> =
                    HashMap::new();
                let mut offline_ids: HashSet<String> = HashSet::new();
                let mut revoked_targets: Vec<RemotePeerTarget> = Vec::new();
                for (target, res) in results {
                    match res {
                        Ok(rooms) => {
                            online_rooms_by_target.insert(target.target_id, rooms);
                        }
                        Err(RemoteAccessError::Peer {
                            status: 401,
                            ref code,
                        }) if code == "grant_revoked" || code == "grant_missing" => {
                            revoked_targets.push(target);
                        }
                        Err(_) => {
                            offline_ids.insert(target.target_id);
                        }
                    }
                }

                for target in &revoked_targets {
                    let _ = mgr
                        .inner
                        .store
                        .save_peer_access(
                            target,
                            &target.server_device_id,
                            PeerStatus::Revoked,
                            target.grant_id.as_deref(),
                            None,
                            None,
                        )
                        .await;
                }

                let online_target = targets
                    .iter()
                    .find(|t| online_rooms_by_target.contains_key(&t.target_id));
                let offline_target = targets.iter().find(|t| offline_ids.contains(&t.target_id));

                let (live_status, preferred_target_id, resolved_rooms, synced_at) =
                    if let Some(chosen) = online_target {
                        let rooms = online_rooms_by_target
                            .remove(&chosen.target_id)
                            .unwrap_or_default();
                        (
                            PeerLiveStatus::Online,
                            chosen.target_id.clone(),
                            rooms,
                            Some(format_rfc3339_utc(Utc::now())),
                        )
                    } else if let Some(chosen) = offline_target {
                        (
                            PeerLiveStatus::Offline,
                            chosen.target_id.clone(),
                            cached.as_ref().map(|c| c.rooms.clone()).unwrap_or_default(),
                            cached.as_ref().and_then(|c| c.synced_at.clone()),
                        )
                    } else {
                        (
                            PeerLiveStatus::Unauthorized,
                            targets[0].target_id.clone(),
                            cached.as_ref().map(|c| c.rooms.clone()).unwrap_or_default(),
                            cached.as_ref().and_then(|c| c.synced_at.clone()),
                        )
                    };

                let revoked_ids: HashSet<String> = revoked_targets
                    .iter()
                    .map(|t| t.target_id.clone())
                    .collect();
                let next_entry = PeerDeviceCacheEntry {
                    rooms: resolved_rooms.clone(),
                    synced_at: synced_at.clone(),
                    live_status,
                    preferred_target_id: preferred_target_id.clone(),
                    fetched_at: Instant::now(),
                    invalidated: false,
                    targets_signature: build_targets_signature(&targets, &revoked_ids),
                    target_ids: target_ids.iter().cloned().collect(),
                };
                {
                    let mut cache = mgr
                        .inner
                        .projects_cache
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    if cache.invalidation_version == version_at_start {
                        cache.entries.insert(device_key.clone(), next_entry);
                    }
                }

                PeerDeviceProjectsView {
                    device_key,
                    server_device_id,
                    label,
                    live_status,
                    preferred_target_id,
                    target_ids,
                    rooms: resolved_rooms,
                    synced_at,
                }
            }
        });
        join_all(device_futs).await
    }

    fn clear_mode(&self, mode: AccessMode) {
        self.inner.pairing.clear_mode(mode);
        self.inner.device_auth.clear_mode_challenges(mode);
    }

    fn notify_state_changed(&self) {
        let cb = self
            .inner
            .on_state_changed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(cb) = cb {
            cb();
        }
    }

    fn tunnel_pool(&self) -> Option<RemoteAccessTunnelPool> {
        self.inner
            .tunnel_pool
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn lan_listener(&self) -> Option<LanListener> {
        self.inner
            .lan_listener
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl StreamGrantVerifier for RemoteAccessManager {
    fn verify_gate_grant(
        &self,
        server_device_id: String,
        grant_token: String,
    ) -> Pin<Box<dyn Future<Output = Option<DeviceGrant>> + Send + '_>> {
        Box::pin(async move {
            self.verify_grant_token(&server_device_id, &grant_token, AccessMode::Gate)
                .await
        })
    }
}

impl TunnelServiceHooks for RemoteAccessManager {
    fn register_pair_request(&self, pending: PendingPairing) {
        let cfg = self.inner.store.get_config();
        if self
            .inner
            .pairing
            .register_pair_request(pending, &cfg, false, Utc::now())
        {
            self.notify_state_changed();
        }
    }

    fn issue_gate_challenge(
        &self,
        client_device_id: String,
    ) -> Pin<Box<dyn Future<Output = Result<DeviceAuthChallenge, RemoteAccessError>> + Send + '_>>
    {
        Box::pin(async move {
            self.inner
                .device_auth
                .issue_challenge(&client_device_id, AccessMode::Gate, Utc::now())
                .await
        })
    }

    fn exchange_gate_challenge(
        &self,
        challenge_id: String,
        client_device_id: String,
        signature: String,
    ) -> Pin<Box<dyn Future<Output = Result<(DeviceGrant, String), RemoteAccessError>> + Send + '_>>
    {
        Box::pin(async move {
            let res = self
                .inner
                .device_auth
                .exchange_challenge(
                    &challenge_id,
                    &client_device_id,
                    &signature,
                    AccessMode::Gate,
                    Utc::now(),
                )
                .await?;
            self.notify_state_changed();
            Ok(res)
        })
    }

    fn on_state_changed(&self) {
        self.notify_state_changed();
    }
}

impl LanServiceHooks for RemoteAccessManager {
    fn server_device_id(&self) -> String {
        self.inner.store.get_config().server_device_id
    }

    fn validate_lan_pairing_proof(
        &self,
        server_device_id: &str,
        client_device_id: Option<&str>,
        client_key_algorithm: Option<&str>,
        client_public_key: Option<&str>,
        client_proof: Option<&str>,
        client_proof_issued_at: Option<&str>,
    ) -> Result<Option<String>, RemoteAccessError> {
        self.inner.pairing.validate_pairing_proof(
            server_device_id,
            AccessMode::Lan,
            client_device_id,
            client_key_algorithm,
            client_public_key,
            client_proof,
            client_proof_issued_at,
            Utc::now(),
        )
    }

    fn register_pair_request(&self, pending: PendingPairing, verified_proof: bool) -> bool {
        let cfg = self.inner.store.get_config();
        let ok =
            self.inner
                .pairing
                .register_pair_request(pending, &cfg, verified_proof, Utc::now());
        if ok {
            self.notify_state_changed();
        }
        ok
    }

    fn verify_lan_grant(
        &self,
        server_device_id: String,
        token: String,
    ) -> Pin<Box<dyn Future<Output = Option<DeviceGrant>> + Send + '_>> {
        Box::pin(async move {
            self.verify_grant_token(&server_device_id, &token, AccessMode::Lan)
                .await
        })
    }

    fn issue_lan_challenge(
        &self,
        client_device_id: String,
    ) -> Pin<Box<dyn Future<Output = Result<DeviceAuthChallenge, RemoteAccessError>> + Send + '_>>
    {
        Box::pin(async move {
            self.inner
                .device_auth
                .issue_challenge(&client_device_id, AccessMode::Lan, Utc::now())
                .await
        })
    }

    fn exchange_lan_challenge(
        &self,
        challenge_id: String,
        client_device_id: String,
        signature: String,
    ) -> Pin<Box<dyn Future<Output = Result<(DeviceGrant, String), RemoteAccessError>> + Send + '_>>
    {
        Box::pin(async move {
            let res = self
                .inner
                .device_auth
                .exchange_challenge(
                    &challenge_id,
                    &client_device_id,
                    &signature,
                    AccessMode::Lan,
                    Utc::now(),
                )
                .await?;
            self.notify_state_changed();
            Ok(res)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::get;
    use axum::Json;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tempfile::tempdir;
    use tokio::net::TcpListener;

    async fn spawn_lan_peer_server(
        peer_mgr: &RemoteAccessManager,
        room_hits: Arc<AtomicUsize>,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let hits = Arc::clone(&room_hits);
        let app_router = Router::new().route(
            "/api/room",
            get(move || {
                let hits = Arc::clone(&hits);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    Json(json!([
                        {
                            "id": "room-remote-1",
                            "name": "Remote Project",
                            "workspacePath": "/tmp/remote-project",
                            "rawWorkspacePath": "/tmp/remote-project",
                            "repositoryKey": "github.com/org/repo"
                        }
                    ]))
                }
            }),
        );
        peer_mgr.attach_router(app_router, TunnelOptions::default());
        let lan_router = peer_mgr.lan_router().expect("lan router attached");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, lan_router).await;
        });
        (format!("http://127.0.0.1:{}", addr.port()), handle)
    }

    #[tokio::test]
    async fn prepare_draft_silent_reconnect_revoke_and_projects_cache_lifecycle() {
        let dir_a = tempdir().unwrap();
        let dir_b = tempdir().unwrap();

        let peer_a = RemoteAccessManager::open(dir_a.path(), None, 0.0)
            .await
            .unwrap();
        let mut cfg_a = peer_a.get_config();
        cfg_a.lan_enabled = true;
        cfg_a.server_device_id = "peer-a-device-01".to_string();
        peer_a.store().save_config(cfg_a).unwrap();

        let client_b = RemoteAccessManager::open(dir_b.path(), None, 0.0)
            .await
            .unwrap();

        // 1. Offline target returns 503 peer_offline and does NOT pollute DB.
        let closed_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed_port = closed_listener.local_addr().unwrap().port();
        drop(closed_listener);
        let offline_req = CreatePeerRequest::new(
            AccessMode::Lan,
            &format!("http://127.0.0.1:{closed_port}"),
            "",
            "",
        )
        .unwrap();
        let offline_err = client_b.prepare_target(offline_req).await.unwrap_err();
        assert_eq!(offline_err.http_status(), 503);
        assert_eq!(offline_err.code(), "peer_offline");
        assert!(client_b.list_peers().await.unwrap().is_empty());

        // Start Peer A on port 1.
        let room_hits = Arc::new(AtomicUsize::new(0));
        let (url1, handle1) = spawn_lan_peer_server(&peer_a, Arc::clone(&room_hits)).await;

        // 2. Explicit wrong serverDeviceId -> 409 peer_device_changed, no DB write.
        let wrong_id_req =
            CreatePeerRequest::new(AccessMode::Lan, &url1, "wrong-device-id", "").unwrap();
        let mismatch_err = client_b.prepare_target(wrong_id_req).await.unwrap_err();
        assert_eq!(mismatch_err.http_status(), 409);
        assert_eq!(mismatch_err.code(), "peer_device_changed");
        assert!(client_b.list_peers().await.unwrap().is_empty());

        // 3. New endpoint -> uncommitted draft-* target (DB still empty).
        let req1 = CreatePeerRequest::new(AccessMode::Lan, &url1, "", "Peer A").unwrap();
        let (state1, draft_view) = client_b.prepare_target(req1.clone()).await.unwrap();
        assert_eq!(state1, AccessState::Unpaired);
        assert!(draft_view.target_id.starts_with(DRAFT_ID_PREFIX));
        assert_eq!(draft_view.server_device_id, "peer-a-device-01");
        assert!(client_b.list_peers().await.unwrap().is_empty());

        // Unknown/expired draft-* returns 410 pairing_expired.
        let exp_err = client_b
            .get_peer_pairing_status("draft-expired-id", "req-1")
            .await
            .unwrap_err();
        assert_eq!(exp_err.http_status(), 410);
        assert_eq!(exp_err.code(), "pairing_expired");

        // Deleting a draft removes it cleanly without DB error.
        let deleted_draft = client_b
            .delete_peer_scope(&draft_view.target_id, "endpoint")
            .await
            .unwrap();
        assert_eq!(deleted_draft, vec![draft_view.target_id.clone()]);

        // 4. Full draft-* pairing & claim promotes target into DB.
        let (_st, draft2) = client_b.prepare_target(req1).await.unwrap();
        assert!(draft2.target_id.starts_with(DRAFT_ID_PREFIX));
        let ticket = client_b
            .create_peer_pairing(&draft2.target_id, "Client B")
            .await
            .unwrap();
        assert_eq!(ticket.status, "pending");
        let _approved = peer_a.approve_pairing(&ticket.request_id).await.unwrap();
        let status_after = client_b
            .get_peer_pairing_status(&draft2.target_id, &ticket.request_id)
            .await
            .unwrap();
        assert_eq!(status_after.status, "approved");

        let claimed = client_b
            .claim_peer_pairing(&draft2.target_id, &ticket.request_id)
            .await
            .unwrap();
        assert!(!claimed.target_id.starts_with(DRAFT_ID_PREFIX));
        assert_eq!(claimed.status, PeerStatus::Authorized);
        assert!(claimed.has_grant);
        assert_eq!(claimed.server_device_id, "peer-a-device-01");
        let saved_peers = client_b.list_peers().await.unwrap();
        assert_eq!(saved_peers.len(), 1);
        assert_eq!(saved_peers[0].target_id, claimed.target_id);

        // 5. Projects TTL cache: refresh=false hits cache; refresh=true re-fetches; offline retains rooms.
        let first_projects = client_b.list_peer_projects(false).await;
        assert_eq!(first_projects.len(), 1);
        assert_eq!(first_projects[0].live_status, PeerLiveStatus::Online);
        assert_eq!(first_projects[0].rooms.len(), 1);
        assert!(first_projects[0].synced_at.is_some());
        assert_eq!(room_hits.load(Ordering::SeqCst), 1);

        let cached_projects = client_b.list_peer_projects(false).await;
        assert_eq!(cached_projects[0].live_status, PeerLiveStatus::Online);
        assert_eq!(room_hits.load(Ordering::SeqCst), 1);

        let refreshed_projects = client_b.list_peer_projects(true).await;
        assert_eq!(refreshed_projects[0].live_status, PeerLiveStatus::Online);
        assert_eq!(room_hits.load(Ordering::SeqCst), 2);

        // Stop port 1 -> refresh=true reports offline while preserving cached rooms & syncedAt.
        handle1.abort();
        let _ = handle1.await;
        let offline_projects = client_b.list_peer_projects(true).await;
        assert_eq!(offline_projects[0].live_status, PeerLiveStatus::Offline);
        assert_eq!(offline_projects[0].rooms.len(), 1);
        assert_eq!(
            offline_projects[0].synced_at,
            refreshed_projects[0].synced_at
        );

        // 6. Start Peer A on a NEW port -> prepare_target silently reconnects via ECDSA P-256!
        let (url2, handle2) = spawn_lan_peer_server(&peer_a, Arc::clone(&room_hits)).await;
        assert_ne!(url1, url2);
        let req2 = CreatePeerRequest::new(AccessMode::Lan, &url2, "", "").unwrap();
        let (reconn_state, reconn_view) = client_b.prepare_target(req2).await.unwrap();
        assert_eq!(reconn_state, AccessState::Authorized);
        assert_eq!(reconn_view.status, PeerStatus::Authorized);
        assert!(reconn_view.has_grant);
        assert_eq!(reconn_view.server_device_id, "peer-a-device-01");
        assert!(!reconn_view.target_id.starts_with(DRAFT_ID_PREFIX));

        // 7. Revoke grant on Peer A -> check_peer_access persists status=revoked in DB.
        let grant_id = reconn_view.grant_id.clone().expect("grant_id present");
        peer_a.revoke_grant(&grant_id).await.unwrap();
        let (after_rev_state, after_rev_view) = client_b
            .check_peer_access(&reconn_view.target_id)
            .await
            .unwrap();
        assert_eq!(after_rev_state, AccessState::Revoked);
        assert_eq!(after_rev_view.status, PeerStatus::Revoked);
        assert!(!after_rev_view.has_grant);
        let persisted = client_b
            .store()
            .get_peer(&reconn_view.target_id)
            .await
            .unwrap();
        assert_eq!(persisted.status, PeerStatus::Revoked);
        assert!(persisted.grant_token.is_none());

        // 8. Delete device scope clears peers and invalidates cache.
        client_b
            .delete_peer_scope(&reconn_view.target_id, "device")
            .await
            .unwrap();
        assert!(client_b.list_peers().await.unwrap().is_empty());
        assert!(client_b.list_peer_projects(false).await.is_empty());

        handle2.abort();
        let _ = handle2.await;
    }

    #[tokio::test]
    async fn reclaim_stale_lan_base_url_only_removes_when_other_endpoint_exists() {
        let dir = tempdir().unwrap();
        let mgr = RemoteAccessManager::open(dir.path(), None, 0.0)
            .await
            .unwrap();

        let dev_old_lan = mgr
            .upsert_peer(
                &CreatePeerRequest::new(AccessMode::Lan, "http://127.0.0.1:41999", "", "Old")
                    .unwrap(),
                "dev-old-01",
                None,
            )
            .await
            .unwrap();
        let dev_old_gate = mgr
            .upsert_peer(
                &CreatePeerRequest::new(
                    AccessMode::Gate,
                    "https://gate.example.com",
                    "dev-old-01",
                    "Old",
                )
                .unwrap(),
                "dev-old-01",
                None,
            )
            .await
            .unwrap();
        let dev_solo = mgr
            .upsert_peer(
                &CreatePeerRequest::new(AccessMode::Lan, "http://127.0.0.1:41998", "", "Solo")
                    .unwrap(),
                "dev-solo-01",
                None,
            )
            .await
            .unwrap();

        // dev-old-01 has another endpoint (gate), so its stale LAN endpoint at :41999 is reclaimed.
        let reclaimed = mgr
            .store()
            .reclaim_stale_lan_base_url("http://127.0.0.1:41999", "dev-new-01")
            .await
            .unwrap();
        assert_eq!(reclaimed, vec![dev_old_lan.target_id.clone()]);
        assert!(mgr.store().get_peer(&dev_old_gate.target_id).await.is_ok());

        // dev-solo-01 has no other endpoint, so its LAN endpoint at :41998 is preserved.
        let not_reclaimed = mgr
            .store()
            .reclaim_stale_lan_base_url("http://127.0.0.1:41998", "dev-new-01")
            .await
            .unwrap();
        assert!(not_reclaimed.is_empty());
        assert!(mgr.store().get_peer(&dev_solo.target_id).await.is_ok());
    }

    #[tokio::test]
    async fn save_lan_config_request_rejects_unknown_fields_and_explicit_nulls() {
        assert!(serde_json::from_str::<SaveLanConfigRequest>(r#"{"unknownField": 1}"#).is_err());
        assert!(serde_json::from_str::<SaveLanConfigRequest>(r#"{"port": null}"#).is_err());
        assert!(serde_json::from_str::<SaveLanConfigRequest>(r#"{"enabled": null}"#).is_err());
        assert!(serde_json::from_str::<SaveLanConfigRequest>(r#"{"host": null}"#).is_err());
        assert!(serde_json::from_str::<SaveLanConfigRequest>(r#"{"interfaces": null}"#).is_err());
        let ok = serde_json::from_str::<SaveLanConfigRequest>(r#"{"enabled": false}"#).unwrap();
        assert_eq!(ok.enabled, Some(false));
        assert!(ok.port.is_none());
    }

    #[tokio::test]
    async fn update_gateway_clears_gate_url_when_last_disabled_and_syncs_url_change() {
        let dir = tempdir().unwrap();
        let mgr = RemoteAccessManager::open(dir.path(), None, 60.0)
            .await
            .unwrap();
        let snap1 = mgr
            .add_gateway(AddGatewayRequest {
                label: Some("G1".into()),
                url: "https://g1.example.com".into(),
                activate: true,
            })
            .await
            .unwrap();
        let gw_id = snap1.config.gateways[0].id.clone();

        // Update URL -> gateUrl syncs to new URL
        let snap2 = mgr
            .update_gateway(UpdateGatewayRequest {
                gateway_id: gw_id.clone(),
                label: None,
                url: Some("https://g2.example.com".into()),
                enabled: Some(true),
            })
            .await
            .unwrap();
        assert_eq!(snap2.config.gate_url, "https://g2.example.com");
        assert!(snap2.config.enabled);

        // Disable the only enabled gateway -> clears gateUrl & sets enabled = false
        let snap3 = mgr
            .update_gateway(UpdateGatewayRequest {
                gateway_id: gw_id,
                label: None,
                url: None,
                enabled: Some(false),
            })
            .await
            .unwrap();
        assert_eq!(snap3.config.gate_url, "");
        assert!(!snap3.config.enabled);
    }
}
