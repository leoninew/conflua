//! Agent runtimes (Codex, ACP/Antigravity/Grok, Claude), delivery dispatcher, terminal hub, and agent setup.

pub mod acp;
pub mod agent_setup;
pub mod claude;
pub mod codex;
pub mod dispatch;
pub mod inline_skills;
pub mod manager;
pub mod plugin_sync;
pub mod process;
pub mod shell_env;
pub mod terminal;
pub mod traits;

pub use manager::{
    domain_to_runtime, resolve_cli_executable, runtime_to_domain, PreferencesSnapshotFn,
    RuntimeManager, RuntimeManagerConfig,
};
