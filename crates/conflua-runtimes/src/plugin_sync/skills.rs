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
