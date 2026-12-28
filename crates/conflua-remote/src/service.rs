use crate::crypto::{generate_device_secret, generate_server_device_id};
use crate::lan::{
    active_lan_interfaces, build_lan_router, LanGateState, LanListener, LanPairingBroker,
    LanServiceHooks, SlidingWindowRateLimiter, AUTH_ATTEMPT_LIMIT, PAIRING_ATTEMPT_LIMIT,
    RATE_WINDOW_SECONDS,
};
use crate::peer::{RemotePeerClient, RemotePeerProxy};
use crate::store::{DeviceAuthCoordinator, PairingCoordinator, RemoteAccessStore};
use crate::stream_mux::{InProcessHttpHandler, StreamGrantVerifier, TowerHttpHandler};
use crate::tunnel::{TunnelOptions, TunnelServiceHooks};
use crate::tunnel_pool::RemoteAccessTunnelPool;
use crate::types::{
    aggregate_tunnel_statuses, ensure_gateway_for_url, generate_gateway_id,
    normalize_gateway_label, normalize_lan_interfaces, validate_gate_url,
    validate_server_device_id, AccessMode, AddGatewayRequest, ConnectionStatus, CreatePeerRequest,
    DeviceAuthChallenge, DeviceGrant, LanInterface, PairingApprovalResult, PeerStatus,
    PendingPairing, RemoteAccessError, RemoteAccessSnapshot, RemoteGateway, RemoteInstanceConfig,
    RemotePeerTarget, SaveLanConfigRequest, SaveRemoteConfigRequest, TunnelStatus,
    UpdateGatewayRequest,
};
use axum::Router;
use chrono::Utc;
use conflua_storage::files::preferences::PreferencesStore;
use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

pub type StateChangedCallback = Arc<dyn Fn() + Send + Sync>;

struct Inner {
    store: RemoteAccessStore,
    pairing: PairingCoordinator,
    device_auth: DeviceAuthCoordinator,
    broker: LanPairingBroker,
    lan_gate_state: Mutex<Option<LanGateState>>,
    lan_listener: Mutex<Option<LanListener>>,
    tunnel_pool: Mutex<Option<RemoteAccessTunnelPool>>,
    peer_client: RemotePeerClient,
    peer_proxy: Option<RemotePeerProxy>,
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
                lan_gate_state: Mutex::new(None),
                lan_listener: Mutex::new(None),
                tunnel_pool: Mutex::new(None),
                peer_client: RemotePeerClient::default(),
                peer_proxy,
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

    pub fn peer_client(&self) -> &RemotePeerClient {
        &self.inner.peer_client
    }

    pub fn peer_proxy(&self) -> Option<&RemotePeerProxy> {
        self.inner.peer_proxy.as_ref()
    }

    pub fn lan_broker(&self) -> &LanPairingBroker {
        &self.inner.broker
    }

    pub async fn start(&self) -> Result<(), RemoteAccessError> {
        let mut config = self.inner.store.get_config();
        if config.lan_enabled {
            if config.server_device_id.is_empty() {
                config.server_device_id = generate_server_device_id(None);
                config = self.inner.store.save_config(config)?;
            }
            if let Some(listener) = self.lan_listener() {
                listener.apply_config(&config, None).await;
            }
        }
        if config.enabled {
            if let Some(pool) = self.tunnel_pool() {
                pool.apply_config(&config);
            }
        }
        Ok(())
    }

    pub async fn close(&self) {
        if let Some(pool) = self.tunnel_pool() {
            pool.close();
        }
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
        let mut next = existing.clone();
        next.gateways[idx] = RemoteGateway {
            id: target.id.clone(),
            label: next_label,
            url: next_url,
            enabled: next_enabled,
        };
        if next_enabled {
            let (sid, secret) = Self::resolve_identity(&existing, None, None)?;
            next.server_device_id = sid;
            next.device_secret = secret;
        }
        next.updated_at = Some(Utc::now());
        let saved = self.inner.store.save_config(next)?;
        if target.enabled && !next_enabled {
            if !saved.enabled {
                self.clear_mode(AccessMode::Gate);
            } else {
                self.inner.pairing.clear_gateway(&target.id);
            }
        }
        if let Some(pool) = self.tunnel_pool() {
            pool.apply_config(&saved);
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
        if let Some(host) = req.host {
            next.lan_host = host;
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
        }
        if next.lan_enabled && next.server_device_id.is_empty() {
            next.server_device_id = generate_server_device_id(None);
        }
        next.updated_at = Some(Utc::now());
        let saved = self.inner.store.save_config(next)?;
        if !saved.lan_enabled {
            self.clear_mode(AccessMode::Lan);
            self.inner.broker.clear();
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
        self.inner.store.rename_peer(target_id, label).await
    }

    pub async fn delete_peer_scope(
        &self,
        target_id: &str,
        scope: &str,
    ) -> Result<Vec<String>, RemoteAccessError> {
        self.inner.store.delete_peer_scope(target_id, scope).await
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
