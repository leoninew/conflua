use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use serde_json::Value;

use crate::inline_skills::make_local_skill_id;
use crate::plugin_sync::{
    deduplicate_skills, discover_skills_in_dir, is_newer, resolve_bundled_plugin_dir,
    workspace_skills_dir, DiscoveredSkill,
};
use crate::traits::{RuntimeKind, SkillOption};

use super::*;

impl RuntimeManager {
    pub(super) fn canonical_skill_targets(runtimes: &[RuntimeKind]) -> Vec<RuntimeKind> {
        let mut targets: Vec<RuntimeKind> = Vec::new();
        for &rt in runtimes {
            if !targets.contains(&rt) {
                targets.push(rt);
            }
        }
        targets.sort_by_key(|k| k.as_str());
        targets
    }

    pub(super) fn get_cached_skills(&self, key: &SkillsCacheKey) -> Option<Vec<SkillOption>> {
        self.skills_cache.lock().ok().and_then(|cache| {
            cache
                .get(key)
                .filter(|(ts, _)| ts.elapsed() < SKILL_DISCOVERY_CACHE_TTL)
                .map(|(_, skills)| skills.clone())
        })
    }

    pub(super) fn put_cached_skills(&self, key: SkillsCacheKey, skills: &[SkillOption]) {
        if let Ok(mut cache) = self.skills_cache.lock() {
            if cache.len() >= MAX_SKILL_DISCOVERY_CACHE_ENTRIES && !cache.contains_key(&key) {
                cache.clear();
            }
            cache.insert(key, (Instant::now(), skills.to_vec()));
        }
    }

    pub fn list_channel_skills(&self, workspace_path: &str) -> Vec<SkillOption> {
        self.list_channel_skills_for_runtimes(workspace_path, &[], false)
    }

    /// Discover channel skills for the requested target runtimes, matching Python
    /// `RouterAdapter.list_skills` and `infrastructure/runtimes/skills.py`:
    /// - Empty `runtimes`: fallback mode (`.agents/skills` in workspace + bundled Conflua plugin skills).
    /// - Single runtime: skills available to that runtime across workspace, user home, system, and plugins.
    /// - Multiple runtimes: intersection by canonical lowercase skill name across all target runtimes,
    ///   selecting the freshest entry via `is_newer` and sorting `repo` before global then by name.
    pub fn list_channel_skills_for_runtimes(
        &self,
        workspace_path: &str,
        runtimes: &[RuntimeKind],
        force_reload: bool,
    ) -> Vec<SkillOption> {
        let targets = Self::canonical_skill_targets(runtimes);
        let cache_key = (workspace_path.to_string(), targets.clone());
        if !force_reload {
            if let Some(hit) = self.get_cached_skills(&cache_key) {
                return hit;
            }
        }
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        let skills = discover_channel_skills_with_home(workspace_path, &targets, home.as_deref());
        self.put_cached_skills(cache_key, &skills);
        skills
    }

    /// Async variant of [`Self::list_channel_skills_for_runtimes`] that offloads disk `SKILL.md`
    /// scanning to `tokio::task::spawn_blocking` with an 8s TTL cache (`force_reload=true` bypasses
    /// the cache) and queries Codex live `skills/list(forceReload)` when Codex is among target runtimes.
    pub async fn list_channel_skills_for_runtimes_async(
        &self,
        workspace_path: &str,
        runtimes: &[RuntimeKind],
        force_reload: bool,
    ) -> Vec<SkillOption> {
        let targets = Self::canonical_skill_targets(runtimes);
        let cache_key = (workspace_path.to_string(), targets.clone());
        if !force_reload {
            if let Some(hit) = self.get_cached_skills(&cache_key) {
                return hit;
            }
        }

        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        if !targets.contains(&RuntimeKind::Codex) {
            let ws_owned = workspace_path.to_string();
            let targets_owned = targets;
            let skills = tokio::task::spawn_blocking(move || {
                discover_channel_skills_with_home(&ws_owned, &targets_owned, home.as_deref())
            })
            .await
            .unwrap_or_default();
            self.put_cached_skills(cache_key, &skills);
            return skills;
        }

        let cached = self.snapshot_adapters();
        let codex_live = match cached.codex.list_skills(workspace_path, force_reload).await {
            Ok(skills) if !skills.is_empty() => Some(skills),
            Ok(_) => None,
            Err(err) => {
                tracing::warn!(
                    workspace_path,
                    error = %err,
                    "Codex live skills/list unavailable; falling back to local disk discovery"
                );
                None
            }
        };

        let Some(live_skills) = codex_live else {
            let ws_owned = workspace_path.to_string();
            let targets_owned = targets;
            let skills = tokio::task::spawn_blocking(move || {
                discover_channel_skills_with_home(&ws_owned, &targets_owned, home.as_deref())
            })
            .await
            .unwrap_or_default();
            self.put_cached_skills(cache_key, &skills);
            return skills;
        };

        let ws_owned = workspace_path.to_string();
        let targets_owned = targets;
        let skills = tokio::task::spawn_blocking(move || {
            let disk_codex = discover_single_runtime_skills(
                &ws_owned,
                RuntimeKind::Codex,
                home.as_deref(),
                true,
            );
            let mut codex_merged: HashMap<String, DiscoveredSkill> = HashMap::new();
            for option in live_skills {
                if !option.enabled {
                    continue;
                }
                let key = option.name.to_lowercase();
                let meta = disk_codex.get(&key);
                let enriched = DiscoveredSkill {
                    option,
                    version_raw: meta.and_then(|m| m.version_raw.clone()),
                    mtime: meta.and_then(|m| m.mtime),
                    is_bundled: meta.is_some_and(|m| m.is_bundled),
                };
                let replace = match codex_merged.get(&key) {
                    None => true,
                    Some(current) => is_newer(&enriched, current),
                };
                if replace {
                    codex_merged.insert(key, enriched);
                }
            }
            let codex_auth_ids: HashMap<String, String> = codex_merged
                .iter()
                .filter(|(_, item)| item.option.enabled)
                .map(|(k, item)| (k.clone(), item.option.id.clone()))
                .collect();

            if targets_owned.len() == 1 {
                return sort_skill_options(codex_merged.into_values().map(|d| d.option).collect());
            }

            let per_runtime: Vec<HashMap<String, DiscoveredSkill>> = targets_owned
                .iter()
                .map(|&rt| {
                    if rt == RuntimeKind::Codex {
                        codex_merged.clone()
                    } else {
                        discover_single_runtime_skills(&ws_owned, rt, home.as_deref(), true)
                    }
                })
                .collect();
            let Some((first, rest)) = per_runtime.split_first() else {
                return Vec::new();
            };
            let mut intersected = Vec::new();
            for (key, first_item) in first {
                if rest.iter().all(|m| m.contains_key(key)) {
                    let mut winner = first_item;
                    for other in rest {
                        if let Some(cand) = other.get(key) {
                            if is_newer(cand, winner) {
                                winner = cand;
                            }
                        }
                    }
                    let mut opt = winner.option.clone();
                    if let Some(auth_id) = codex_auth_ids.get(key) {
                        opt.id = auth_id.clone();
                    }
                    intersected.push(opt);
                }
            }
            sort_skill_options(intersected)
        })
        .await
        .unwrap_or_default();
        self.put_cached_skills(cache_key, &skills);
        skills
    }
}

pub(super) fn qualify_plugin_skills(
    mut skills: Vec<DiscoveredSkill>,
    plugin_name: &str,
) -> Vec<DiscoveredSkill> {
    let prefix = format!("{plugin_name}:");
    for item in &mut skills {
        if !item.option.name.starts_with(&prefix) {
            item.option.name = format!("{prefix}{}", item.option.name);
            item.option.display_name = item.option.name.clone();
            item.option.id = make_local_skill_id(
                &item.option.scope,
                &item.option.source,
                item.option.plugin_id.as_deref(),
                &item.option.name,
                item.option.path.as_deref(),
            );
        }
    }
    skills
}

pub(super) fn runtime_home_dir(
    base_home: &std::path::Path,
    kind: RuntimeKind,
    use_env: bool,
) -> PathBuf {
    let env_override = |var: &str| -> Option<PathBuf> {
        if !use_env {
            return None;
        }
        let raw = std::env::var(var).ok()?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(rest) = trimmed.strip_prefix("~/") {
            Some(base_home.join(rest))
        } else {
            Some(PathBuf::from(trimmed))
        }
    };
    match kind {
        RuntimeKind::Codex => {
            env_override("CODEX_HOME").unwrap_or_else(|| base_home.join(".codex"))
        }
        RuntimeKind::Claude => {
            env_override("CLAUDE_CONFIG_DIR").unwrap_or_else(|| base_home.join(".claude"))
        }
        RuntimeKind::Grok => env_override("GROK_HOME").unwrap_or_else(|| base_home.join(".grok")),
        RuntimeKind::Antigravity => env_override("AGY_CONFIG_DIR")
            .or_else(|| env_override("GEMINI_CONFIG_DIR"))
            .unwrap_or_else(|| base_home.join(".gemini").join("config")),
    }
}

pub(super) fn discover_antigravity_plugins(agy_home: &std::path::Path) -> Vec<DiscoveredSkill> {
    let mut out = Vec::new();
    let config_plugins = std::fs::read_to_string(agy_home.join("config.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("plugins").cloned());
    let Ok(entries) = std::fs::read_dir(agy_home.join("plugins")) else {
        return out;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().to_string();
        if dir_name.starts_with('.') {
            continue;
        }
        let disabled = config_plugins
            .as_ref()
            .and_then(|p| p.get(&dir_name))
            .and_then(|e| e.get("enabled"))
            .and_then(Value::as_bool)
            == Some(false);
        if disabled {
            continue;
        }
        let skills_dir = dir.join("skills");
        if skills_dir.is_dir() {
            out.extend(qualify_plugin_skills(
                discover_skills_in_dir(&skills_dir, "user", "plugin", Some(&dir_name)),
                &dir_name,
            ));
        }
    }
    out
}

fn resolve_safe_claude_relative_dir(root: &std::path::Path, rel: &str) -> Option<PathBuf> {
    let trimmed = rel.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return None;
    }
    let mut out = root.to_path_buf();
    for seg in trimmed.split(['/', '\\']) {
        match seg {
            "" | "." => continue,
            ".." => return None,
            part => {
                if part.contains(':') {
                    return None;
                }
                out.push(part);
            }
        }
    }
    Some(out)
}

fn resolve_claude_directory_plugin_dir(
    marketplaces: &serde_json::Map<String, Value>,
    marketplace_name: &str,
    plugin_name: &str,
    entry: &Value,
) -> Option<PathBuf> {
    let mp = marketplaces.get(marketplace_name)?.as_object()?;
    let source = mp.get("source")?.as_object()?;
    if source.get("source").and_then(Value::as_str) != Some("directory") {
        return None;
    }
    let raw_root = mp
        .get("installLocation")
        .or_else(|| source.get("path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let mp_root = PathBuf::from(raw_root.strip_prefix(r"\\?\").unwrap_or(raw_root));
    if !mp_root.is_dir() {
        return None;
    }

    let declared_rel = entry
        .get("entryDeclarations")
        .and_then(Value::as_object)
        .and_then(|d| d.get("relativeSource"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let rel = declared_rel.or_else(|| {
        let mp_manifest = mp_root.join(".claude-plugin").join("marketplace.json");
        let parsed: Value =
            serde_json::from_str(&std::fs::read_to_string(mp_manifest).ok()?).ok()?;
        parsed
            .get("plugins")?
            .as_array()?
            .iter()
            .find(|p| p.get("name").and_then(Value::as_str) == Some(plugin_name))
            .and_then(|p| p.get("source"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
    })?;

    let live_dir = resolve_safe_claude_relative_dir(&mp_root, &rel)?;
    live_dir.is_dir().then_some(live_dir)
}

pub(super) fn discover_claude_plugins(claude_home: &std::path::Path) -> Vec<DiscoveredSkill> {
    let mut out = Vec::new();
    let plugins_root = claude_home.join("plugins");
    let installed_path = plugins_root.join("installed_plugins.json");
    let Some(plugins_obj) = std::fs::read_to_string(&installed_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("plugins").and_then(Value::as_object).cloned())
    else {
        return out;
    };
    let known_marketplaces = std::fs::read_to_string(plugins_root.join("known_marketplaces.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let enabled_plugins = std::fs::read_to_string(claude_home.join("settings.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("enabledPlugins").and_then(Value::as_object).cloned())
        .unwrap_or_default();
    let mut keys: Vec<String> = plugins_obj.keys().cloned().collect();
    keys.sort();
    for plugin_key in keys {
        if enabled_plugins.get(&plugin_key).and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let Some(entries) = plugins_obj.get(&plugin_key).and_then(Value::as_array) else {
            continue;
        };
        let (plugin_name, marketplace_name) = match plugin_key.split_once('@') {
            Some((name, mp)) => (name, Some(mp)),
            None => (plugin_key.as_str(), None),
        };
        let install_dir = entries.iter().rev().find_map(|entry| {
            if let Some(mp_name) = marketplace_name {
                if let Some(live_dir) = resolve_claude_directory_plugin_dir(
                    &known_marketplaces,
                    mp_name,
                    plugin_name,
                    entry,
                ) {
                    return Some(live_dir);
                }
            }
            let p = entry
                .get("installPath")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())?;
            let cleaned = p.strip_prefix(r"\\?\").unwrap_or(p);
            let path = PathBuf::from(cleaned);
            path.is_dir().then_some(path)
        });
        let Some(install_dir) = install_dir else {
            continue;
        };
        let skills_dir = install_dir.join("skills");
        if skills_dir.is_dir() {
            out.extend(qualify_plugin_skills(
                discover_skills_in_dir(&skills_dir, "user", "plugin", Some(&plugin_key)),
                plugin_name,
            ));
        }
    }
    out
}

pub(super) fn discover_codex_plugins(codex_home: &std::path::Path) -> Vec<DiscoveredSkill> {
    let mut out = Vec::new();
    let cache_root = codex_home.join("plugins").join("cache");
    let Ok(marketplaces) = std::fs::read_dir(&cache_root) else {
        return out;
    };
    for mp in marketplaces.flatten() {
        let mp_dir = mp.path();
        let mp_name = mp.file_name().to_string_lossy().to_string();
        if !mp_dir.is_dir() || mp_name.starts_with('.') {
            continue;
        }
        let Ok(plugins) = std::fs::read_dir(&mp_dir) else {
            continue;
        };
        for plugin in plugins.flatten() {
            let plugin_dir = plugin.path();
            let plugin_name = plugin.file_name().to_string_lossy().to_string();
            if !plugin_dir.is_dir() || plugin_name.starts_with('.') {
                continue;
            }
            let Ok(versions) = std::fs::read_dir(&plugin_dir) else {
                continue;
            };
            let mut version_dirs: Vec<PathBuf> = versions
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_dir()
                        && !p
                            .file_name()
                            .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                })
                .collect();
            version_dirs.sort();
            if let Some(active) = version_dirs.last() {
                let skills_dir = active.join("skills");
                if skills_dir.is_dir() {
                    let plugin_key = format!("{plugin_name}@{mp_name}");
                    out.extend(qualify_plugin_skills(
                        discover_skills_in_dir(&skills_dir, "user", "plugin", Some(&plugin_key)),
                        &plugin_name,
                    ));
                }
            }
        }
    }
    out
}

pub(super) fn discover_grok_plugins(grok_home: &std::path::Path) -> Vec<DiscoveredSkill> {
    let mut out = Vec::new();
    let registry_path = grok_home.join("installed-plugins").join("registry.json");
    let Some(repos) = std::fs::read_to_string(&registry_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("repos").and_then(Value::as_object).cloned())
    else {
        return out;
    };
    let mut keys: Vec<String> = repos.keys().cloned().collect();
    keys.sort();
    for key in keys {
        let Some(entry) = repos.get(&key).and_then(Value::as_object) else {
            continue;
        };
        let Some(raw_path) = entry
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let root = PathBuf::from(raw_path);
        if !root.is_dir() {
            continue;
        }
        let plugin_name = entry
            .get("plugins")
            .and_then(Value::as_object)
            .and_then(|m| m.keys().next().cloned())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                root.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| key.clone())
            });
        let skills_dir = root.join("skills");
        if skills_dir.is_dir() {
            out.extend(qualify_plugin_skills(
                discover_skills_in_dir(&skills_dir, "user", "plugin", Some(&plugin_name)),
                &plugin_name,
            ));
        }
    }
    out
}

pub(super) fn discover_bundled_skills() -> Vec<DiscoveredSkill> {
    let exe = std::env::current_exe().ok();
    let cwd = std::env::current_dir().ok();
    let Some(plugin_dir) = resolve_bundled_plugin_dir(exe.as_deref(), cwd.as_deref()) else {
        return Vec::new();
    };
    let skills_dir = plugin_dir.join("skills");
    if !skills_dir.is_dir() {
        return Vec::new();
    }
    let mut discovered = qualify_plugin_skills(
        discover_skills_in_dir(&skills_dir, "user", "plugin", Some("conflua")),
        "conflua",
    );
    for item in &mut discovered {
        item.is_bundled = true;
    }
    discovered
}

pub(super) fn discover_single_runtime_skills(
    workspace_path: &str,
    runtime: RuntimeKind,
    home: Option<&std::path::Path>,
    use_env_overrides: bool,
) -> HashMap<String, DiscoveredSkill> {
    let ws = std::path::Path::new(workspace_path);
    let mut candidates = Vec::new();
    if ws.is_dir() {
        candidates.extend(discover_skills_in_dir(
            &ws.join(".agents").join("skills"),
            "repo",
            "repo",
            None,
        ));
        candidates.extend(discover_skills_in_dir(
            &workspace_skills_dir(ws, runtime),
            "repo",
            "repo",
            None,
        ));
    }
    if let Some(base_home) = home {
        candidates.extend(discover_skills_in_dir(
            &base_home.join(".agents").join("skills"),
            "user",
            "user",
            None,
        ));
        let rt_home = runtime_home_dir(base_home, runtime, use_env_overrides);
        candidates.extend(discover_skills_in_dir(
            &rt_home.join("skills"),
            "user",
            "user",
            None,
        ));
        match runtime {
            RuntimeKind::Antigravity => {
                if let Some(parent) = rt_home.parent() {
                    candidates.extend(discover_skills_in_dir(
                        &parent
                            .join("antigravity-cli")
                            .join("builtin")
                            .join("skills"),
                        "system",
                        "system",
                        None,
                    ));
                }
                candidates.extend(discover_antigravity_plugins(&rt_home));
            }
            RuntimeKind::Codex => {
                candidates.extend(discover_skills_in_dir(
                    &rt_home.join("skills").join(".system"),
                    "system",
                    "system",
                    None,
                ));
                candidates.extend(discover_codex_plugins(&rt_home));
            }
            RuntimeKind::Claude => {
                candidates.extend(discover_claude_plugins(&rt_home));
            }
            RuntimeKind::Grok => {
                candidates.extend(discover_grok_plugins(&rt_home));
            }
        }
    }

    let mut selected: HashMap<String, DiscoveredSkill> = HashMap::new();
    for cand in candidates {
        if !cand.option.enabled {
            continue;
        }
        let key = cand.option.name.to_lowercase();
        let replace = match selected.get(&key) {
            None => true,
            Some(current) => is_newer(&cand, current),
        };
        if replace {
            selected.insert(key, cand);
        }
    }
    selected
}

pub(super) fn sort_skill_options(mut skills: Vec<SkillOption>) -> Vec<SkillOption> {
    skills.sort_by(|a, b| {
        let rank = |s: &str| if s == "repo" { 0u8 } else { 1u8 };
        (rank(&a.scope), a.name.to_lowercase()).cmp(&(rank(&b.scope), b.name.to_lowercase()))
    });
    skills
}

pub(super) fn discover_channel_skills_with_home(
    workspace_path: &str,
    runtimes: &[RuntimeKind],
    home: Option<&std::path::Path>,
) -> Vec<SkillOption> {
    discover_channel_skills_impl(workspace_path, runtimes, home, true)
}

pub(super) fn discover_channel_skills_impl(
    workspace_path: &str,
    runtimes: &[RuntimeKind],
    home: Option<&std::path::Path>,
    use_env_overrides: bool,
) -> Vec<SkillOption> {
    if runtimes.is_empty() {
        let ws = std::path::Path::new(workspace_path);
        let mut fallback = Vec::new();
        if ws.is_dir() {
            fallback.extend(discover_skills_in_dir(
                &ws.join(".agents").join("skills"),
                "repo",
                "repo",
                None,
            ));
        }
        fallback.extend(discover_bundled_skills());
        let enabled_only: Vec<DiscoveredSkill> =
            fallback.into_iter().filter(|d| d.option.enabled).collect();
        return deduplicate_skills(enabled_only);
    }

    if runtimes.len() == 1 {
        let map =
            discover_single_runtime_skills(workspace_path, runtimes[0], home, use_env_overrides);
        return sort_skill_options(map.into_values().map(|d| d.option).collect());
    }

    let mut ordered = runtimes.to_vec();
    ordered.sort_by_key(|k| k.as_str());
    ordered.dedup();

    let per_runtime: Vec<HashMap<String, DiscoveredSkill>> = ordered
        .iter()
        .map(|&rt| discover_single_runtime_skills(workspace_path, rt, home, use_env_overrides))
        .collect();

    let Some((first, rest)) = per_runtime.split_first() else {
        return Vec::new();
    };
    let mut intersected = Vec::new();
    for (key, first_item) in first {
        if rest.iter().all(|m| m.contains_key(key)) {
            let mut winner = first_item;
            for other in rest {
                if let Some(cand) = other.get(key) {
                    if is_newer(cand, winner) {
                        winner = cand;
                    }
                }
            }
            intersected.push(winner.option.clone());
        }
    }
    sort_skill_options(intersected)
}
