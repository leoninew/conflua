use crate::stream_mux::InProcessHttpHandler;
use crate::tunnel::{RemoteAccessTunnelClient, TunnelOptions, TunnelServiceHooks};
use crate::types::{
    aggregate_tunnel_statuses, default_gateway_label, stable_gateway_id, validate_gate_url,
    PairingApprovalResult, RemoteGateway, RemoteInstanceConfig, TunnelStatus,
};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

struct PoolEntry {
    url: String,
    server_device_id: String,
    device_secret: String,
    client: RemoteAccessTunnelClient,
}

/// Manages one independent outbound `RemoteAccessTunnelClient` per enabled gateway.
#[derive(Clone)]
pub struct RemoteAccessTunnelPool {
    app: Arc<dyn InProcessHttpHandler>,
    hooks: Arc<dyn TunnelServiceHooks>,
    options: TunnelOptions,
    state: Arc<Mutex<PoolState>>,
}

struct PoolState {
    closed: bool,
    desired_gate_url: String,
    entries: BTreeMap<String, PoolEntry>,
}

impl RemoteAccessTunnelPool {
    pub fn new(
        app: Arc<dyn InProcessHttpHandler>,
        hooks: Arc<dyn TunnelServiceHooks>,
        options: TunnelOptions,
    ) -> Self {
        Self {
            app,
            hooks,
            options,
            state: Arc::new(Mutex::new(PoolState {
                closed: false,
                desired_gate_url: String::new(),
                entries: BTreeMap::new(),
            })),
        }
    }

    fn resolve_desired_gateways(config: &RemoteInstanceConfig) -> Vec<RemoteGateway> {
        let enabled: Vec<RemoteGateway> = config
            .gateways
            .iter()
            .filter(|g| g.enabled)
            .cloned()
            .collect();
        if !enabled.is_empty() {
            return enabled;
        }
        if config.enabled && !config.gate_url.is_empty() {
            let norm =
                validate_gate_url(&config.gate_url).unwrap_or_else(|_| config.gate_url.clone());
            return vec![RemoteGateway {
                id: stable_gateway_id(&norm),
                label: default_gateway_label(&norm),
                url: norm,
                enabled: true,
            }];
        }
        Vec::new()
    }

    fn single_gateway_config(
        config: &RemoteInstanceConfig,
        gw: &RemoteGateway,
    ) -> RemoteInstanceConfig {
        RemoteInstanceConfig {
            enabled: true,
            gate_url: gw.url.clone(),
            server_device_id: config.server_device_id.clone(),
            device_secret: config.device_secret.clone(),
            updated_at: config.updated_at,
            lan_enabled: false,
            lan_port: config.lan_port,
            lan_host: String::new(),
            lan_interfaces: None,
            gateways: vec![gw.clone()],
        }
    }

    pub fn apply_config(&self, config: &RemoteInstanceConfig) {
        let desired = Self::resolve_desired_gateways(config);
        let desired_ids: std::collections::HashSet<&str> =
            desired.iter().map(|g| g.id.as_str()).collect();

        let mut to_retire = Vec::new();
        let mut to_apply = Vec::new();
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.closed {
                return;
            }
            st.desired_gate_url = config.gate_url.clone();
            let stale: Vec<String> = st
                .entries
                .keys()
                .filter(|id| !desired_ids.contains(id.as_str()))
                .cloned()
                .collect();
            for id in stale {
                if let Some(entry) = st.entries.remove(&id) {
                    to_retire.push(entry.client);
                }
            }
            for gw in &desired {
                let single_cfg = Self::single_gateway_config(config, gw);
                if let Some(existing) = st.entries.get_mut(&gw.id) {
                    if existing.url != gw.url
                        || existing.server_device_id != config.server_device_id
                        || existing.device_secret != config.device_secret
                    {
                        existing.url = gw.url.clone();
                        existing.server_device_id = config.server_device_id.clone();
                        existing.device_secret = config.device_secret.clone();
                        to_apply.push((existing.client.clone(), single_cfg));
                    }
                } else {
                    let client = RemoteAccessTunnelClient::new(
                        Arc::clone(&self.app),
                        Arc::clone(&self.hooks),
                        Some(gw.id.clone()),
                        self.options.clone(),
                    );
                    st.entries.insert(
                        gw.id.clone(),
                        PoolEntry {
                            url: gw.url.clone(),
                            server_device_id: config.server_device_id.clone(),
                            device_secret: config.device_secret.clone(),
                            client: client.clone(),
                        },
                    );
                    to_apply.push((client, single_cfg));
                }
            }
        }

        for client in to_retire {
            client.close();
        }
        for (client, cfg) in to_apply {
            client.apply_config(cfg);
        }
    }

    pub fn status_by_gateway(&self) -> BTreeMap<String, TunnelStatus> {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.entries
            .iter()
            .map(|(id, entry)| (id.clone(), entry.client.status()))
            .collect()
    }

    pub fn status(&self) -> TunnelStatus {
        let statuses: Vec<TunnelStatus> = self.status_by_gateway().into_values().collect();
        aggregate_tunnel_statuses(&statuses)
    }

    pub fn reconnect_gateway(&self, gateway_id: &str) {
        let client = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entries
            .get(gateway_id)
            .map(|e| e.client.clone());
        if let Some(c) = client {
            c.reconnect();
        }
    }

    pub fn send_pair_decision(&self, result: &PairingApprovalResult, gateway_id: Option<&str>) {
        let target = {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.closed {
                return;
            }
            if let Some(gid) = gateway_id {
                st.entries.get(gid).map(|e| e.client.clone())
            } else if st.entries.len() == 1 {
                st.entries.values().next().map(|e| e.client.clone())
            } else {
                st.entries
                    .values()
                    .find(|e| !st.desired_gate_url.is_empty() && e.url == st.desired_gate_url)
                    .map(|e| e.client.clone())
            }
        };
        if let Some(client) = target {
            client.send_pair_decision(result);
        }
    }

    pub fn revoke_grant_streams(&self, grant_id: &str) {
        let clients: Vec<RemoteAccessTunnelClient> = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entries
            .values()
            .map(|e| e.client.clone())
            .collect();
        for c in clients {
            c.revoke_grant_streams(grant_id);
        }
    }

    pub fn close(&self) {
        let clients: Vec<RemoteAccessTunnelClient> = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.closed = true;
            std::mem::take(&mut st.entries)
                .into_values()
                .map(|e| e.client)
                .collect()
        };
        for c in clients {
            c.close();
        }
    }
}
