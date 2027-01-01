//! Bundled Conflua plugin synchronization across Codex, Antigravity (`agy`), Claude, and Grok,
//! plus local `SKILL.md` discovery, SemVer ordering, and deduplication.

mod host_cli;
mod skills;
mod staging;
mod sync;
#[cfg(test)]
mod tests;

pub use host_cli::HostCli;
pub use skills::{
    deduplicate_skills, discover_skills_in_dir, filter_live_skill_aliases, is_newer, parse_semver,
    parse_skill_frontmatter, workspace_skills_dir, DiscoveredSkill, PreToken, SemanticVersion,
};
pub use staging::{
    has_bundled_plugin, resolve_bundled_marketplace_manifests, resolve_bundled_plugin_dir,
    resolve_bundled_resources_root, stage_bundled_plugin, sync_directory_in_place, sync_plugin_dir,
    tree_digest, validate_conflua_marketplace, AGY_PLUGIN_MANIFEST, CLAUDE_MARKETPLACE_FILE,
    CLAUDE_PLUGIN_MANIFEST, CLAUDE_PLUGIN_MCP, CODEX_PLUGIN_MANIFEST, CODEX_PLUGIN_MCP,
    CONFLUA_MARKETPLACE, CONFLUA_MARKETPLACE_FILE, CONFLUA_PLUGIN_DIR, CONFLUA_PLUGIN_MCP_FILES,
};
pub use sync::{
    start_plugin_sync, sync_host_plugin_async, sync_host_plugin_blocking, HostRuntimeResolver,
    PluginSyncConfig, PluginSyncHost, DEFAULT_PLUGIN_SYNC_COMMAND_TIMEOUT,
    DEFAULT_PLUGIN_SYNC_HOST_TIMEOUT,
};
