//! Pure-Rust Conflua public relay Gate service (`axum` + `rustls` + `conflua-protocol`).

pub mod admin;
pub mod config;
pub mod http_error;
pub mod instances;
pub mod pairing;
pub mod proxy;
pub mod registry;
pub mod server;
pub mod static_files;
pub mod tls;

pub use admin::{
    AdminHandler, AdminInstanceView, AdminOverviewResponse, AdminOverviewSummary, PlatformBucket,
    VersionBucket,
};
pub use config::{AdminConfig, GateConfig, TlsConfig, MAX_PAIRING_TTL};
pub use instances::{
    ClientConnectConfig, InstanceRecord, InstanceStore, InstanceSummary, TunnelClientMetadata,
};
pub use pairing::Broker;
pub use proxy::ProxyHandler;
pub use registry::{
    ActiveTunnelSnapshot, Registry, RegistryConfig, StreamError, StreamHandle, StreamMessage,
    TunnelSession,
};
pub use server::GateServer;
pub use static_files::{StaticHandler, StaticOptions};
pub use tls::DirectTlsMarker;
