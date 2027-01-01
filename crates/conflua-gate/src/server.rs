//! `GateServer` router assembly, request dispatch, and HTTP / direct-TLS lifecycle management.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{ConnectInfo, FromRequestParts, WebSocketUpgrade};
use axum::http::{HeaderMap, Request, Uri};
use axum::response::Response;
use axum::Router;
use conflua_protocol::{raw_request_path, ErrorCode};
use tokio::net::TcpListener;

use crate::admin::AdminHandler;
use crate::config::GateConfig;
use crate::http_error::write_error;
use crate::instances::InstanceStore;
use crate::pairing::Broker;
use crate::proxy::ProxyHandler;
use crate::registry::{Registry, RegistryConfig};
use crate::static_files::{StaticHandler, StaticOptions};
use crate::tls::{build_tls_acceptor, serve_tls, DirectTlsMarker};

pub struct GateServer {
    cfg: GateConfig,
    store: Arc<InstanceStore>,
    registry: Arc<Registry>,
    broker: Arc<Broker>,
    proxy: Arc<ProxyHandler>,
    admin: Option<Arc<AdminHandler>>,
    static_handler: Arc<StaticHandler>,
}

impl GateServer {
    pub fn new(mut cfg: GateConfig, store: Arc<InstanceStore>) -> Result<Arc<Self>, String> {
        cfg.validate()?;
        let static_handler = Arc::new(StaticHandler::new_with_options(StaticOptions {
            static_dir: cfg.static_dir.clone(),
            portal_dir: cfg.portal_dir.clone(),
            docs_dir: cfg.docs_dir.clone(),
        })?);

        let registry = Registry::new(
            Arc::clone(&store) as Arc<dyn crate::registry::InstanceVerifier>,
            RegistryConfig {
                heartbeat_interval: cfg.heartbeat_interval,
                heartbeat_timeout: cfg.heartbeat_timeout,
                max_concurrent_streams: cfg.max_concurrent_streams,
                stream_window_bytes: cfg.stream_window_bytes,
                auto_register: cfg.auto_register,
                max_registered_instances: cfg.max_registered_instances,
            },
            None,
        );
        let broker = Broker::new(cfg.clone(), Arc::clone(&registry));
        let broker_for_cb = Arc::clone(&broker);
        registry.set_pair_decision_handler(Some(Arc::new(move |server_id, decision| {
            broker_for_cb.handle_pair_decision(server_id, decision);
        })));
        let proxy = Arc::new(ProxyHandler::new(cfg.clone(), Arc::clone(&registry)));
        let admin = AdminHandler::new(cfg.clone(), Arc::clone(&store), Arc::clone(&registry));

        Ok(Arc::new(Self {
            cfg,
            store,
            registry,
            broker,
            proxy,
            admin,
            static_handler,
        }))
    }

    pub fn config(&self) -> &GateConfig {
        &self.cfg
    }

    pub fn store(&self) -> &Arc<InstanceStore> {
        &self.store
    }

    pub fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }

    pub fn broker(&self) -> &Arc<Broker> {
        &self.broker
    }

    pub fn static_handler(&self) -> &Arc<StaticHandler> {
        &self.static_handler
    }

    pub fn close(&self) {
        self.broker.close();
        self.registry.close_all();
    }

    /// Build an Axum `Router` that dispatches on the exact raw URI path (matching Go `server.go`).
    pub fn router(self: &Arc<Self>) -> Router {
        let server = Arc::clone(self);
        Router::new().fallback(move |req: Request<Body>| {
            let server = Arc::clone(&server);
            async move { server.dispatch(req).await }
        })
    }

    /// Bind `cfg.listen_addr` (normalizing `:8443` -> `0.0.0.0:8443`) and serve until `shutdown` resolves.
    pub async fn listen_and_serve<F>(self: &Arc<Self>, shutdown: F) -> Result<(), String>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let bind_addr = self.cfg.normalized_listen_addr();
        let listener = TcpListener::bind(&bind_addr)
            .await
            .map_err(|err| format!("bind {bind_addr}: {err}"))?;
        self.serve_listener(listener, shutdown).await
    }

    /// Serve on an already-bound `TcpListener` (ideal for tests with port `0` and CLI `serve`).
    pub async fn serve_listener<F>(
        self: &Arc<Self>,
        listener: TcpListener,
        shutdown: F,
    ) -> Result<(), String>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let router = self.router();
        let res = if self.cfg.has_direct_tls() {
            let acceptor = build_tls_acceptor(&self.cfg.tls.cert_file, &self.cfg.tls.key_file)?;
            serve_tls(listener, acceptor, router, shutdown).await
        } else {
            axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(shutdown)
            .await
            .map_err(|err| format!("HTTP server error: {err}"))
        };
        self.close();
        res
    }

    async fn dispatch(&self, req: Request<Body>) -> Response {
        let peer_addr = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(addr)| *addr);
        let is_tls = req.extensions().get::<DirectTlsMarker>().is_some();
        let req_host = extract_request_host(req.headers(), req.uri());
        let raw_uri = req
            .uri()
            .path_and_query()
            .map(|pq| pq.as_str())
            .unwrap_or("/");
        let raw_path = raw_request_path(raw_uri).to_string();
        let raw_query = req.uri().query().unwrap_or("").to_string();

        if raw_path == "/tunnel/v1" {
            let (mut parts, _body) = req.into_parts();
            return match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
                Ok(ws) => self.registry.handle_tunnel(ws, peer_addr),
                Err(_) => write_error(&parts.headers, ErrorCode::InvalidDeviceRouting, &[]),
            };
        }

        if raw_path == "/gate/access" {
            return self
                .broker
                .handle_access(
                    req.method(),
                    req.headers(),
                    &raw_query,
                    &req_host,
                    peer_addr,
                    is_tls,
                )
                .await;
        }

        if raw_path == "/gate/auth/challenge" {
            let (parts, body) = req.into_parts();
            return self
                .broker
                .handle_device_auth_challenge(
                    &parts.method,
                    &parts.headers,
                    &raw_query,
                    &req_host,
                    peer_addr,
                    is_tls,
                    body,
                )
                .await;
        }

        if raw_path == "/gate/auth/exchange" {
            let (parts, body) = req.into_parts();
            return self
                .broker
                .handle_device_auth_exchange(
                    &parts.method,
                    &parts.headers,
                    &raw_query,
                    &req_host,
                    peer_addr,
                    is_tls,
                    body,
                )
                .await;
        }

        if raw_path == "/gate/pairing" {
            let (parts, body) = req.into_parts();
            return self
                .broker
                .handle_create_pairing(
                    &parts.method,
                    &parts.headers,
                    &raw_query,
                    &req_host,
                    peer_addr,
                    is_tls,
                    body,
                )
                .await;
        }

        if let Some(rest) = raw_path.strip_prefix("/gate/pairing/") {
            if let Some(req_id) = rest.strip_suffix("/claim") {
                if req_id.is_empty() || req_id.contains('/') {
                    return write_error(req.headers(), ErrorCode::PairingExpired, &[]);
                }
                return self.broker.handle_claim_pairing(
                    req.method(),
                    req.headers(),
                    &raw_query,
                    &req_host,
                    peer_addr,
                    is_tls,
                    req_id,
                );
            }
            if rest.is_empty() || rest.contains('/') {
                return write_error(req.headers(), ErrorCode::PairingExpired, &[]);
            }
            return self.broker.handle_pairing_status(
                req.method(),
                req.headers(),
                &raw_query,
                &req_host,
                peer_addr,
                is_tls,
                rest,
            );
        }

        if raw_path == "/api" || raw_path.starts_with("/api/") {
            return self.proxy.handle(req, peer_addr, is_tls, &req_host).await;
        }

        if let Some(ref admin) = self.admin {
            if admin.matches_path(&raw_path) {
                return admin
                    .handle(&raw_path, req, peer_addr, is_tls, &req_host)
                    .await;
            }
        }

        self.static_handler
            .handle(req.method(), &raw_path, &raw_query)
    }
}

fn extract_request_host(headers: &HeaderMap, uri: &Uri) -> String {
    if let Some(host) = headers
        .get("host")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return host.to_string();
    }
    uri.authority()
        .map(|a| a.as_str().to_string())
        .unwrap_or_default()
}
