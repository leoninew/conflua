pub mod adapter;
pub mod antigravity;
pub mod dialect;
pub mod grok;
pub mod models;
pub mod rpc;
pub mod terminal;

pub use adapter::{AcpLaunchConfig, AcpRuntimeAdapter, AcpTerminalEventHandler};
pub use antigravity::{permission_launch_options, AntigravityDialect, ANTIGRAVITY_CHILD_ENV};
pub use dialect::{apply_config_option_mode, AcpDialect, AcpOpenState};
pub use grok::GrokDialect;
pub use models::{
    merge_model_options, parse_config_options, sort_efforts, AcpConfigOptionsSnapshot,
    AcpModelOption, AcpSessionSummary,
};
pub use rpc::{AcpNotificationHandler, AcpRpcClient};
pub use terminal::AcpEventNormalizer;
