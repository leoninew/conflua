use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeSessionInfo {
    pub id: String,
    pub provider: String,
    pub runtime: String,
    pub cwd: Option<String>,
    pub name: String,
    pub model: Option<String>,
    pub reasoning_effort: Option<String>,
    pub status: String,
}

fn internal_prompt_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?s)<(command-name|command-message|command-args|local-command-caveat|local-command-stdout|local-command-stderr|system-reminder|task-notification|ide_opened_file|ide_selection)(?:\s[^>]*)?>.*?</(?:command-name|command-message|command-args|local-command-caveat|local-command-stdout|local-command-stderr|system-reminder|task-notification|ide_opened_file|ide_selection)>",
        )
        .expect("valid internal prompt regex")
    })
}

fn clean_prompt_text(text: &str) -> String {
    internal_prompt_regex()
        .replace_all(text, "")
        .trim()
        .to_string()
}

fn first_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => clean_prompt_text(s),
        Some(Value::Array(items)) => {
            for part in items {
                if let Some(obj) = part.as_object() {
                    if obj.get("type").and_then(Value::as_str) == Some("text") {
                        if let Some(text) = obj.get("text").and_then(Value::as_str) {
                            let cleaned = clean_prompt_text(text);
                            if !cleaned.is_empty() {
                                return cleaned;
                            }
                        }
                    }
                }
            }
            String::new()
        }
        _ => String::new(),
    }
}

fn normalize_identity(raw: &str) -> String {
    let trimmed = raw.trim();
    let canonical = Path::new(trimmed)
        .canonicalize()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| trimmed.to_string());
    let mut norm = canonical.replace('\\', "/");
    if let Some(rest) = norm.strip_prefix("//?/") {
        if rest
            .as_bytes()
            .get(..4)
            .is_some_and(|p| p.eq_ignore_ascii_case(b"UNC/"))
        {
            norm = format!("//{}", &rest[4..]);
        } else {
            norm = rest.to_string();
        }
    }
    let norm = norm.trim_end_matches('/').to_string();
    if cfg!(windows) {
        norm.to_lowercase()
    } else {
        norm
    }
}

fn mtime_nanos(path: &Path) -> u128 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t: SystemTime| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct ClaudeSessionStore {
    pub projects: PathBuf,
}

impl ClaudeSessionStore {
    pub fn new(projects: PathBuf) -> Self {
        Self { projects }
    }

    pub fn path_for(&self, session_id: &str) -> Option<PathBuf> {
        let parsed = Uuid::parse_str(session_id).ok()?;
        let filename = format!("{parsed}.jsonl");
        let dir_entries = fs::read_dir(&self.projects).ok()?;
        for project_entry in dir_entries.flatten() {
            let candidate = project_entry.path().join(&filename);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }

    pub fn summary(path: &Path, workspace: Option<&str>) -> Option<ClaudeSessionInfo> {
        let stem = path.file_stem()?.to_str()?;
        let parsed_uuid = Uuid::parse_str(stem).ok()?;
        if parsed_uuid.to_string() != stem {
            return None;
        }
        let target_ws = workspace.map(normalize_identity);
        let file = File::open(path).ok()?;
        let reader = BufReader::new(file);

        let mut cwd = String::new();
        let mut title = String::new();
        let mut agent = String::new();
        let mut prompt = String::new();
        let mut model: Option<String> = None;

        for line in reader.lines().map_while(Result::ok) {
            if !cwd.is_empty()
                && !prompt.is_empty()
                && !line.contains("\"customTitle\"")
                && !line.contains("\"agentName\"")
                && !line.contains("\"model\"")
            {
                continue;
            }
            let Ok(row) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let Some(obj) = row.as_object() else {
                continue;
            };
            if obj
                .get("isSidechain")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                continue;
            }
            if obj
                .get("sessionId")
                .and_then(Value::as_str)
                .is_some_and(|sid| sid != stem)
            {
                continue;
            }
            let kind = obj.get("type").and_then(Value::as_str).unwrap_or("");
            if kind == "custom-title" {
                if let Some(t) = obj.get("customTitle").and_then(Value::as_str) {
                    title = t.trim().to_string();
                }
            } else if kind == "agent-name" {
                if let Some(a) = obj.get("agentName").and_then(Value::as_str) {
                    agent = a.trim().to_string();
                }
            }
            if kind != "user" && kind != "assistant" {
                continue;
            }
            if cwd.is_empty() {
                if let Some(raw_cwd) = obj.get("cwd").and_then(Value::as_str) {
                    let identity = normalize_identity(raw_cwd);
                    if let Some(expected) = target_ws.as_deref() {
                        if identity != expected {
                            return None;
                        }
                    }
                    cwd = raw_cwd.to_string();
                }
            }
            if let Some(msg) = obj.get("message").and_then(Value::as_object) {
                if kind == "user"
                    && prompt.is_empty()
                    && !obj.get("isMeta").and_then(Value::as_bool).unwrap_or(false)
                {
                    prompt = first_text(msg.get("content")).chars().take(160).collect();
                } else if kind == "assistant" {
                    if let Some(m) = msg.get("model").and_then(Value::as_str) {
                        model = Some(m.to_string());
                    }
                }
            }
        }

        if cwd.is_empty() {
            return None;
        }
        let compact_prompt = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
        let name = if !title.is_empty() {
            title
        } else if !agent.is_empty() {
            agent
        } else if !compact_prompt.is_empty() {
            compact_prompt
        } else {
            "未命名会话".to_string()
        };

        Some(ClaudeSessionInfo {
            id: stem.to_string(),
            provider: "claude".to_string(),
            runtime: "claude".to_string(),
            cwd: Some(cwd),
            name,
            model,
            reasoning_effort: None,
            status: "offline".to_string(),
        })
    }

    pub fn list_sessions(&self, cwd: Option<&str>) -> Vec<ClaudeSessionInfo> {
        let Ok(project_dirs) = fs::read_dir(&self.projects) else {
            return Vec::new();
        };
        let mut entries: Vec<(u128, ClaudeSessionInfo)> = Vec::new();
        for project in project_dirs.flatten() {
            let Ok(files) = fs::read_dir(project.path()) else {
                continue;
            };
            for file in files.flatten() {
                let path = file.path();
                if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                    continue;
                }
                if let Some(info) = Self::summary(&path, cwd) {
                    entries.push((mtime_nanos(&path), info));
                }
            }
        }
        entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.id.cmp(&a.1.id)));
        entries.into_iter().map(|(_, info)| info).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_identity_strips_windows_verbatim_prefixes() {
        assert_eq!(
            normalize_identity(r"\\?\C:\Users\Demo\Repo\"),
            normalize_identity(r"C:\Users\Demo\Repo")
        );
        assert_eq!(
            normalize_identity(r"\\?\UNC\server\share\repo\"),
            normalize_identity(r"\\server\share\repo")
        );
        // Non-ASCII after verbatim prefix must not panic on UTF-8 char boundary.
        assert_eq!(
            normalize_identity(r"\\?\中文目录\repo"),
            normalize_identity(r"中文目录\repo")
        );
        let existing = tempfile::tempdir().unwrap();
        let canonical = existing
            .path()
            .canonicalize()
            .unwrap_or_else(|_| existing.path().to_path_buf());
        let raw = canonical.to_string_lossy().into_owned();
        assert!(!normalize_identity(&raw).starts_with("//?/"));
    }
}
