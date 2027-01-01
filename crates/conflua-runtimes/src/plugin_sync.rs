use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::inline_skills::make_local_skill_id;
use crate::traits::{RuntimeKind, SkillOption};

const MAX_SKILL_READ_BYTES: u64 = 128 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum PreToken {
    Numeric(u64),
    Alpha(String),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemanticVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// `1` for release, `0` for prerelease so release sorts after prerelease.
    pub is_release: u8,
    pub prerelease: Vec<PreToken>,
}

/// Parse strict SemVer (`v` prefix allowed), returning `None` for non-SemVer strings.
pub fn parse_semver(raw: &str) -> Option<SemanticVersion> {
    let cleaned = raw.trim();
    if cleaned.is_empty() {
        return None;
    }
    let without_v = cleaned.strip_prefix('v').unwrap_or(cleaned);
    let without_build = without_v.split('+').next()?;
    let (core, pre_opt) = match without_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parse_no_leading_zero(parts.next()?)?;
    let minor = parse_no_leading_zero(parts.next()?)?;
    let patch = parse_no_leading_zero(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }

    let Some(pre) = pre_opt else {
        return Some(SemanticVersion {
            major,
            minor,
            patch,
            is_release: 1,
            prerelease: Vec::new(),
        });
    };
    let mut tokens = Vec::new();
    for part in pre.split('.') {
        if part.is_empty() {
            return None;
        }
        if part.chars().all(|c| c.is_ascii_digit()) {
            tokens.push(PreToken::Numeric(parse_no_leading_zero(part)?));
        } else if part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            tokens.push(PreToken::Alpha(part.to_string()));
        } else {
            return None;
        }
    }
    Some(SemanticVersion {
        major,
        minor,
        patch,
        is_release: 0,
        prerelease: tokens,
    })
}

fn parse_no_leading_zero(s: &str) -> Option<u64> {
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if s.len() > 1 && s.starts_with('0') {
        return None;
    }
    s.parse().ok()
}

#[derive(Debug, Clone)]
pub struct DiscoveredSkill {
    pub option: SkillOption,
    pub version_raw: Option<String>,
    pub mtime: Option<f64>,
    pub is_bundled: bool,
}

/// Return `true` when `candidate` should replace `current` for the same skill name.
pub fn is_newer(candidate: &DiscoveredSkill, current: &DiscoveredSkill) -> bool {
    if candidate.option.enabled != current.option.enabled {
        return candidate.option.enabled;
    }
    let cand_ver = candidate.version_raw.as_deref().and_then(parse_semver);
    let curr_ver = current.version_raw.as_deref().and_then(parse_semver);
    if let (Some(cv), Some(cur)) = (cand_ver, curr_ver) {
        if cv != cur {
            return cv > cur;
        }
    }
    match (candidate.mtime, current.mtime) {
        (Some(cm), Some(cur)) if (cm - cur).abs() > f64::EPSILON => return cm > cur,
        (Some(_), None) => return true,
        (None, Some(_)) => return false,
        _ => {}
    }
    let cand_repo = candidate.option.scope == "repo";
    let curr_repo = current.option.scope == "repo";
    if cand_repo != curr_repo {
        return cand_repo;
    }
    false
}

/// Drop bare live skill names that alias a disk plugin skill without a standalone match.
pub fn filter_live_skill_aliases(
    live_skills: &[DiscoveredSkill],
    disk_skills: &[DiscoveredSkill],
) -> Vec<DiscoveredSkill> {
    let standalone: HashSet<String> = disk_skills
        .iter()
        .filter(|s| !s.option.name.contains(':'))
        .map(|s| s.option.name.to_lowercase())
        .collect();
    let plugin_bare: HashSet<String> = disk_skills
        .iter()
        .filter(|s| s.option.source == "plugin" && s.option.name.contains(':'))
        .filter_map(|s| s.option.name.split_once(':').map(|(_, r)| r.to_lowercase()))
        .collect();

    live_skills
        .iter()
        .filter(|cand| {
            let name = &cand.option.name;
            if !name.contains(':') {
                let bare = name.to_lowercase();
                if !standalone.contains(&bare) && plugin_bare.contains(&bare) {
                    return false;
                }
            }
            true
        })
        .cloned()
        .collect()
}

pub fn deduplicate_skills(
    candidates: impl IntoIterator<Item = DiscoveredSkill>,
) -> Vec<SkillOption> {
    let mut selected: BTreeMap<String, DiscoveredSkill> = BTreeMap::new();
    for cand in candidates {
        let key = cand.option.name.to_lowercase();
        let replace = match selected.get(&key) {
            None => true,
            Some(current) => is_newer(&cand, current),
        };
        if replace {
            selected.insert(key, cand);
        }
    }
    let mut out: Vec<SkillOption> = selected.into_values().map(|d| d.option).collect();
    out.sort_by(|a, b| {
        let scope_rank = |s: &str| if s == "repo" { 0u8 } else { 1u8 };
        (scope_rank(&a.scope), a.name.to_lowercase())
            .cmp(&(scope_rank(&b.scope), b.name.to_lowercase()))
    });
    out
}

pub fn workspace_skills_dir(workspace_path: &Path, runtime: RuntimeKind) -> PathBuf {
    match runtime {
        RuntimeKind::Codex => workspace_path.join(".codex").join("skills"),
        RuntimeKind::Claude => workspace_path.join(".claude").join("skills"),
        RuntimeKind::Grok => workspace_path.join(".grok").join("skills"),
        RuntimeKind::Antigravity => workspace_path.join(".gemini").join("skills"),
    }
}

/// Resolve the bundled `plugins/conflua` resources root (packaged `_internal/resources` first,
/// then optional dev repository root fallback).
pub fn resolve_bundled_resources_root(
    exe_path: Option<&Path>,
    repo_root: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(exe) = exe_path {
        if let Some(exe_dir) = exe.parent() {
            let packaged = exe_dir.join("_internal").join("resources");
            if packaged.join("plugins").join("conflua").is_dir() {
                return Some(packaged);
            }
            if let Some(contents_dir) = exe_dir.parent() {
                let macos_packaged = contents_dir
                    .join("Resources")
                    .join("backend")
                    .join("_internal")
                    .join("resources");
                if macos_packaged.join("plugins").join("conflua").is_dir() {
                    return Some(macos_packaged);
                }
            }
        }
    }
    if let Some(root) = repo_root {
        if root.join("plugins").join("conflua").is_dir() {
            return Some(root.to_path_buf());
        }
    }
    None
}

/// Resolve the bundled `conflua` plugin directory (`plugins/conflua`).
pub fn resolve_bundled_plugin_dir(
    exe_path: Option<&Path>,
    repo_root: Option<&Path>,
) -> Option<PathBuf> {
    resolve_bundled_resources_root(exe_path, repo_root)
        .map(|root| root.join("plugins").join("conflua"))
}

/// Resolve bundled marketplace manifest files next to `plugins/conflua` when present.
pub fn resolve_bundled_marketplace_manifests(
    exe_path: Option<&Path>,
    repo_root: Option<&Path>,
) -> Vec<PathBuf> {
    let Some(root) = resolve_bundled_resources_root(exe_path, repo_root) else {
        return Vec::new();
    };
    [
        root.join(".agents")
            .join("plugins")
            .join("marketplace.json"),
        root.join(".claude-plugin").join("marketplace.json"),
    ]
    .into_iter()
    .filter(|p| p.is_file())
    .collect()
}

/// Parse YAML frontmatter fields (`name`, `description`, `version`, `disable-slash-command`).
pub fn parse_skill_frontmatter(skill_md: &Path) -> (Option<String>, String, Option<String>, bool) {
    let Ok(meta) = fs::metadata(skill_md) else {
        return (None, String::new(), None, false);
    };
    if meta.len() > MAX_SKILL_READ_BYTES {
        return (None, String::new(), None, false);
    }
    let Ok(bytes) = fs::read(skill_md) else {
        return (None, String::new(), None, false);
    };
    let text = String::from_utf8_lossy(&bytes);
    let trimmed = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let Some(rest) = trimmed.strip_prefix("---") else {
        return (None, String::new(), None, false);
    };
    let rest = rest
        .strip_prefix("\r\n")
        .or_else(|| rest.strip_prefix('\n'))
        .unwrap_or("");
    let Some(end_idx) = rest.find("\n---").or_else(|| rest.find("\r\n---")) else {
        return (None, String::new(), None, false);
    };
    let block = &rest[..end_idx];

    let mut name = None;
    let mut description = String::new();
    let mut version = None;
    let mut disable_slash = false;
    for line in block.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim().trim_matches('\'').trim_matches('"').trim();
        match key {
            "name" if !val.is_empty() => name = Some(val.to_string()),
            "description" => {
                if !matches!(val, "|" | ">" | "|-" | ">-") {
                    description = val.split_whitespace().collect::<Vec<_>>().join(" ");
                }
            }
            "version" if !val.is_empty() => version = Some(val.to_string()),
            "disable-slash-command" => disable_slash = val.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    (name, description, version, disable_slash)
}

/// Discover standalone `SKILL.md` skills inside a directory.
pub fn discover_skills_in_dir(
    dir: &Path,
    scope: &str,
    source: &str,
    plugin_id: Option<&str>,
) -> Vec<DiscoveredSkill> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let skill_md = path.join("SKILL.md");
        if !skill_md.is_file() {
            continue;
        }
        let folder_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        let (parsed_name, description, version_raw, disable_slash) =
            parse_skill_frontmatter(&skill_md);
        let name = parsed_name.unwrap_or(folder_name);
        if name.is_empty() {
            continue;
        }
        let mtime = fs::metadata(&skill_md)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs_f64());
        let normalized_scope = if scope == "global" { "user" } else { scope };
        let normalized_source = if source == "standalone" {
            normalized_scope
        } else {
            source
        };
        let id = make_local_skill_id(
            normalized_scope,
            normalized_source,
            plugin_id,
            &name,
            Some(&skill_md),
        );
        let display_name = name.clone();
        out.push(DiscoveredSkill {
            option: SkillOption {
                kind: "skill".into(),
                id,
                name,
                display_name,
                description,
                enabled: !disable_slash,
                scope: normalized_scope.to_string(),
                source: normalized_source.to_string(),
                plugin_id: plugin_id.map(ToOwned::to_owned),
                path: Some(skill_md),
            },
            version_raw,
            mtime,
            is_bundled: false,
        });
    }
    out
}

/// Recursively sync a source plugin directory into `dest` atomically per file,
/// skipping unchanged files and returning the number of copied files.
pub fn sync_plugin_dir(src: &Path, dest: &Path) -> std::io::Result<usize> {
    if !src.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("plugin source directory not found: {}", src.display()),
        ));
    }
    fs::create_dir_all(dest)?;
    let mut copied = 0usize;
    copy_dir_recursive(src, dest, &mut copied)?;
    Ok(copied)
}

fn copy_dir_recursive(src: &Path, dest: &Path, copied: &mut usize) -> std::io::Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let src_path = entry.path();
        let dest_path = dest.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&src_path, &dest_path, copied)?;
        } else if file_type.is_file() {
            let src_bytes = fs::read(&src_path)?;
            let needs_write = match fs::read(&dest_path) {
                Ok(existing) => existing != src_bytes,
                Err(_) => true,
            };
            if needs_write {
                let tmp_path = dest.join(format!(".{}.tmp", entry.file_name().to_string_lossy()));
                fs::write(&tmp_path, &src_bytes)?;
                fs::rename(&tmp_path, &dest_path)?;
                *copied += 1;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn semver_parsing_and_ordering() {
        let alpha = parse_semver("1.0.0-alpha.1").unwrap();
        let release = parse_semver("1.0.0").unwrap();
        let v_next = parse_semver("v1.0.1").unwrap();
        assert!(alpha < release);
        assert!(release < v_next);
        assert!(parse_semver("01.2.3").is_none());
        assert!(parse_semver("not-a-ver").is_none());
    }

    #[test]
    fn discover_dedup_and_sync_plugin_dir() {
        let dir = tempdir().unwrap();
        let global_skill = dir.path().join("global").join("demo");
        let repo_skill = dir.path().join("repo").join("demo");
        fs::create_dir_all(&global_skill).unwrap();
        fs::create_dir_all(&repo_skill).unwrap();
        fs::write(
            global_skill.join("SKILL.md"),
            "---\nname: demo\ndescription: old global\nversion: 1.0.0\n---\nbody",
        )
        .unwrap();
        fs::write(
            repo_skill.join("SKILL.md"),
            "---\nname: demo\ndescription: new repo\nversion: 1.2.0\n---\nbody",
        )
        .unwrap();

        let mut all =
            discover_skills_in_dir(&dir.path().join("global"), "global", "standalone", None);
        all.extend(discover_skills_in_dir(
            &dir.path().join("repo"),
            "repo",
            "standalone",
            None,
        ));
        let deduped = deduplicate_skills(all);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].description, "new repo");
        assert_eq!(deduped[0].scope, "repo");
        assert!(deduped[0].id.starts_with("skill-"));
        assert!(crate::inline_skills::is_valid_capability_id(&deduped[0].id));

        let dest = dir.path().join("plugin-out");
        assert_eq!(sync_plugin_dir(&dir.path().join("repo"), &dest).unwrap(), 1);
        // Second sync is idempotent (0 files rewritten).
        assert_eq!(sync_plugin_dir(&dir.path().join("repo"), &dest).unwrap(), 0);
    }

    #[test]
    fn live_alias_filtering_drops_plugin_bare_duplicate() {
        let disk = vec![DiscoveredSkill {
            option: SkillOption {
                kind: "skill".into(),
                id: "1".into(),
                name: "conflua:conflua".into(),
                display_name: "conflua:conflua".into(),
                description: String::new(),
                enabled: true,
                scope: "user".into(),
                source: "plugin".into(),
                plugin_id: Some("conflua@conflua-local".into()),
                path: None,
            },
            version_raw: None,
            mtime: None,
            is_bundled: false,
        }];
        let live = vec![DiscoveredSkill {
            option: SkillOption {
                kind: "skill".into(),
                id: "2".into(),
                name: "conflua".into(),
                display_name: "conflua".into(),
                description: String::new(),
                enabled: true,
                scope: "user".into(),
                source: "live".into(),
                plugin_id: None,
                path: None,
            },
            version_raw: None,
            mtime: None,
            is_bundled: false,
        }];
        assert!(filter_live_skill_aliases(&live, &disk).is_empty());
    }

    #[test]
    fn resolves_bundled_plugin_and_marketplaces_from_packaged_or_repo_root() {
        let dir = tempdir().unwrap();
        let exe = dir.path().join("backend").join("conflua-cli");
        let packaged_res = dir
            .path()
            .join("backend")
            .join("_internal")
            .join("resources");
        let packaged_plugin = packaged_res.join("plugins").join("conflua");
        fs::create_dir_all(&packaged_plugin).unwrap();
        fs::create_dir_all(packaged_res.join(".agents").join("plugins")).unwrap();
        fs::write(
            packaged_res
                .join(".agents")
                .join("plugins")
                .join("marketplace.json"),
            "{}",
        )
        .unwrap();

        let repo_root = dir.path().join("repo");
        fs::create_dir_all(repo_root.join("plugins").join("conflua")).unwrap();

        assert_eq!(
            resolve_bundled_plugin_dir(Some(&exe), Some(&repo_root)),
            Some(packaged_plugin)
        );
        let manifests = resolve_bundled_marketplace_manifests(Some(&exe), Some(&repo_root));
        assert_eq!(manifests.len(), 1);
        assert!(manifests[0].ends_with(".agents/plugins/marketplace.json"));

        // Falls back to repo root when packaged resources are absent.
        assert_eq!(
            resolve_bundled_plugin_dir(Some(&dir.path().join("missing")), Some(&repo_root)),
            Some(repo_root.join("plugins").join("conflua"))
        );

        // macOS single-process `.app` layout (`Contents/MacOS/conflua` -> `Contents/Resources/backend/_internal/resources`).
        let app_contents = dir.path().join("Conflua.app").join("Contents");
        let macos_exe = app_contents.join("MacOS").join("conflua");
        let macos_res = app_contents
            .join("Resources")
            .join("backend")
            .join("_internal")
            .join("resources");
        let macos_plugin = macos_res.join("plugins").join("conflua");
        fs::create_dir_all(&macos_plugin).unwrap();
        fs::create_dir_all(macos_res.join(".claude-plugin")).unwrap();
        fs::write(
            macos_res.join(".claude-plugin").join("marketplace.json"),
            "{}",
        )
        .unwrap();

        assert_eq!(
            resolve_bundled_plugin_dir(Some(&macos_exe), Some(&repo_root)),
            Some(macos_plugin)
        );
        let macos_manifests =
            resolve_bundled_marketplace_manifests(Some(&macos_exe), Some(&repo_root));
        assert_eq!(macos_manifests.len(), 1);
        assert!(macos_manifests[0].ends_with(".claude-plugin/marketplace.json"));
    }
}
