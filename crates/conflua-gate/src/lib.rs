//! Pure-Rust Conflua public relay Gate service (`axum` + `rustls` + `conflua-protocol`).

pub mod admin;
pub mod config;
pub mod devices;
pub mod http_error;
pub mod pairing;
pub mod proxy;
pub mod registry;
pub mod server;
pub mod static_files;
pub mod tls;

pub use admin::{
    AdminDeviceView, AdminHandler, AdminOverviewPagination, AdminOverviewResponse,
    AdminOverviewSummary, PlatformBucket, VersionBucket,
};
pub use config::{AdminConfig, GateConfig, TlsConfig, DEFAULT_GATE_DB_FILE, MAX_PAIRING_TTL};
pub use devices::{
    ClientConnectConfig, DevicePage, DeviceRecord, DeviceStore, DeviceStoreError, DeviceSummary,
    OverviewAggregates, OverviewFilter, OverviewStatusFilter, TunnelClientMetadata,
};
pub use pairing::Broker;
pub use proxy::ProxyHandler;
pub use registry::{
    ActiveTunnelSnapshot, DeviceVerifier, Registry, RegistryConfig, StreamError, StreamHandle,
    StreamMessage, TunnelSession,
};
pub use server::GateServer;
pub use static_files::{StaticHandler, StaticOptions};
pub use tls::DirectTlsMarker;
