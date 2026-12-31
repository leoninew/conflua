use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

const FAST_SCAN_THRESHOLD_BYTES: u64 = 128 * 1024;
const TAIL_WINDOW_BYTES: u64 = 128 * 1024;
const MAX_SUMMARY_CACHE_ENTRIES: usize = 2048;

#[derive(Debug, Clone)]
enum CachedSummaryState {
    /// Only the session's first `cwd` was parsed before early-exiting on a workspace filter mismatch.
    CwdOnly { normalized_cwd: String },
    /// Complete summary parse result (including `None` if the transcript had no valid `cwd`).
    Full {
        normalized_cwd: Option<String>,
        info: Option<ClaudeSessionInfo>,
    },
}

#[derive(Debug, Clone)]
struct CachedSummaryEntry {
    mtime_nanos: u128,
    file_len: u64,
    state: CachedSummaryState,
}

fn summary_cache() -> &'static Mutex<HashMap<PathBuf, CachedSummaryEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, CachedSummaryEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn file_stamp(path: &Path) -> Option<(u128, u64)> {
    let meta = fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t: SystemTime| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some((mtime, meta.len()))
}

#[derive(Default)]
struct ParsedFields {
    cwd: String,
    normalized_cwd: Option<String>,
    title: String,
    agent: String,
    prompt: String,
    model: Option<String>,
}

enum LineAction {
    Continue,
    WorkspaceMismatch(String),
}

fn process_transcript_line(
    line: &str,
    stem: &str,
    target_ws: Option<&str>,
    fields: &mut ParsedFields,
) -> LineAction {
    if !fields.cwd.is_empty()
        && !fields.prompt.is_empty()
        && !line.contains("\"customTitle\"")
        && !line.contains("\"agentName\"")
        && !line.contains("\"model\"")
    {
        return LineAction::Continue;
    }
    let Ok(row) = serde_json::from_str::<Value>(line) else {
        return LineAction::Continue;
    };
    let Some(obj) = row.as_object() else {
        return LineAction::Continue;
    };
    if obj
        .get("isSidechain")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return LineAction::Continue;
    }
    if obj
        .get("sessionId")
        .and_then(Value::as_str)
        .is_some_and(|sid| sid != stem)
    {
        return LineAction::Continue;
    }
    let kind = obj.get("type").and_then(Value::as_str).unwrap_or("");
    if kind == "custom-title" {
        if let Some(t) = obj.get("customTitle").and_then(Value::as_str) {
            fields.title = t.trim().to_string();
        }
    } else if kind == "agent-name" {
        if let Some(a) = obj.get("agentName").and_then(Value::as_str) {
            fields.agent = a.trim().to_string();
        }
    }
    if kind != "user" && kind != "assistant" {
        return LineAction::Continue;
    }
    if fields.cwd.is_empty() {
        if let Some(raw_cwd) = obj.get("cwd").and_then(Value::as_str) {
            let identity = normalize_identity(raw_cwd);
            if let Some(expected) = target_ws {
                if identity != expected {
                    return LineAction::WorkspaceMismatch(identity);
                }
            }
            fields.normalized_cwd = Some(identity);
            fields.cwd = raw_cwd.to_string();
        }
    }
    if let Some(msg) = obj.get("message").and_then(Value::as_object) {
        if kind == "user"
            && fields.prompt.is_empty()
            && !obj.get("isMeta").and_then(Value::as_bool).unwrap_or(false)
        {
            fields.prompt = first_text(msg.get("content")).chars().take(160).collect();
        } else if kind == "assistant" {
            if let Some(m) = msg.get("model").and_then(Value::as_str) {
                fields.model = Some(m.to_string());
            }
        }
    }
    LineAction::Continue
}

fn process_tail_metadata_line(line: &str, stem: &str, fields: &mut ParsedFields) {
    if !line.contains("\"customTitle\"")
        && !line.contains("\"agentName\"")
        && !line.contains("\"model\"")
    {
        return;
    }
    let Ok(row) = serde_json::from_str::<Value>(line) else {
        return;
    };
    let Some(obj) = row.as_object() else {
        return;
    };
    if obj
        .get("isSidechain")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return;
    }
    if obj
        .get("sessionId")
        .and_then(Value::as_str)
        .is_some_and(|sid| sid != stem)
    {
        return;
    }
    let kind = obj.get("type").and_then(Value::as_str).unwrap_or("");
    if kind == "custom-title" {
        if let Some(t) = obj.get("customTitle").and_then(Value::as_str) {
            fields.title = t.trim().to_string();
        }
    } else if kind == "agent-name" {
        if let Some(a) = obj.get("agentName").and_then(Value::as_str) {
            fields.agent = a.trim().to_string();
        }
    } else if kind == "assistant" {
        if let Some(m) = obj
            .get("message")
            .and_then(Value::as_object)
            .and_then(|msg| msg.get("model"))
            .and_then(Value::as_str)
        {
            fields.model = Some(m.to_string());
        }
    }
}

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
        let target_ws = workspace.map(normalize_identity);
        Self::summary_with_normalized_workspace(path, target_ws.as_deref())
    }

    fn summary_with_normalized_workspace(
        path: &Path,
        target_ws: Option<&str>,
    ) -> Option<ClaudeSessionInfo> {
        let stem = path.file_stem()?.to_str()?;
        let parsed_uuid = Uuid::parse_str(stem).ok()?;
        if parsed_uuid.to_string() != stem {
            return None;
        }
        let (mtime_nanos, file_len) = file_stamp(path)?;

        if let Ok(cache) = summary_cache().lock() {
            if let Some(entry) = cache.get(path) {
                if entry.mtime_nanos == mtime_nanos && entry.file_len == file_len {
                    match &entry.state {
                        CachedSummaryState::CwdOnly { normalized_cwd } => {
                            if let Some(expected) = target_ws {
                                if normalized_cwd != expected {
                                    return None;
                                }
                            }
                        }
                        CachedSummaryState::Full {
                            normalized_cwd,
                            info,
                        } => {
                            if let Some(expected) = target_ws {
                                if normalized_cwd.as_deref() != Some(expected) {
                                    return None;
                                }
                            }
                            return info.clone();
                        }
                    }
                }
            }
        }

        let file = File::open(path).ok()?;
        let mut reader = BufReader::new(file);
        let mut fields = ParsedFields::default();
        let mut line = String::new();
        let use_fast_scan = file_len > FAST_SCAN_THRESHOLD_BYTES;
        let tail_start = file_len.saturating_sub(TAIL_WINDOW_BYTES);
        let mut head_end_pos: u64 = 0;

        loop {
            line.clear();
            let read_bytes = reader.read_line(&mut line).ok()?;
            if read_bytes == 0 {
                break;
            }
            head_end_pos = head_end_pos.saturating_add(read_bytes as u64);
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if let LineAction::WorkspaceMismatch(identity) =
                process_transcript_line(trimmed, stem, target_ws, &mut fields)
            {
                Self::insert_cache(
                    path,
                    mtime_nanos,
                    file_len,
                    CachedSummaryState::CwdOnly {
                        normalized_cwd: identity,
                    },
                );
                return None;
            }
            if use_fast_scan
                && !fields.cwd.is_empty()
                && !fields.prompt.is_empty()
                && head_end_pos < tail_start
            {
                break;
            }
        }

        if use_fast_scan && head_end_pos < tail_start {
            // Fast path: jump to the tail window to capture the latest model/customTitle/agentName.
            if reader.seek(SeekFrom::Start(tail_start)).is_ok() {
                // Discard the partial line landed on by the seek offset.
                line.clear();
                let _ = reader.read_line(&mut line);
                loop {
                    line.clear();
                    let read_bytes = reader.read_line(&mut line).unwrap_or(0);
                    if read_bytes == 0 {
                        break;
                    }
                    let trimmed = line.trim_end_matches(['\r', '\n']);
                    process_tail_metadata_line(trimmed, stem, &mut fields);
                }
            }
            // Fallback: if the tail window contained no model (e.g. giant trailing tool output),
            // scan the skipped middle range so we preserve exact full-scan metadata semantics.
            if fields.model.is_none() && reader.seek(SeekFrom::Start(head_end_pos)).is_ok() {
                let mut pos = head_end_pos;
                while pos < tail_start {
                    line.clear();
                    let read_bytes = reader.read_line(&mut line).unwrap_or(0);
                    if read_bytes == 0 {
                        break;
                    }
                    pos = pos.saturating_add(read_bytes as u64);
                    let trimmed = line.trim_end_matches(['\r', '\n']);
                    process_tail_metadata_line(trimmed, stem, &mut fields);
                }
            }
        }

        let info = if fields.cwd.is_empty() {
            None
        } else {
            let compact_prompt = fields
                .prompt
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let name = if !fields.title.is_empty() {
                fields.title
            } else if !fields.agent.is_empty() {
                fields.agent
            } else if !compact_prompt.is_empty() {
                compact_prompt
            } else {
                "未命名会话".to_string()
            };
            Some(ClaudeSessionInfo {
                id: stem.to_string(),
                provider: "claude".to_string(),
                runtime: "claude".to_string(),
                cwd: Some(fields.cwd),
                name,
                model: fields.model,
                reasoning_effort: None,
                status: "offline".to_string(),
            })
        };

        Self::insert_cache(
            path,
            mtime_nanos,
            file_len,
            CachedSummaryState::Full {
                normalized_cwd: fields.normalized_cwd,
                info: info.clone(),
            },
        );
        info
    }

    fn insert_cache(path: &Path, mtime_nanos: u128, file_len: u64, state: CachedSummaryState) {
        if let Ok(mut cache) = summary_cache().lock() {
            if cache.len() >= MAX_SUMMARY_CACHE_ENTRIES && !cache.contains_key(path) {
                cache.clear();
            }
            cache.insert(
                path.to_path_buf(),
                CachedSummaryEntry {
                    mtime_nanos,
                    file_len,
                    state,
                },
            );
        }
    }

    pub fn list_sessions(&self, cwd: Option<&str>) -> Vec<ClaudeSessionInfo> {
        let Ok(project_dirs) = fs::read_dir(&self.projects) else {
            return Vec::new();
        };
        let target_ws = cwd.map(normalize_identity);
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
                if let Some(info) =
                    Self::summary_with_normalized_workspace(&path, target_ws.as_deref())
                {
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

    #[test]
    fn large_transcript_fast_tail_scan_and_mtime_len_cache_work() {
        let dir = tempfile::tempdir().unwrap();
        let proj = dir.path().join("proj");
        fs::create_dir_all(&proj).unwrap();
        let sid = "11111111-2222-4333-8444-555555555555";
        let transcript = proj.join(format!("{sid}.jsonl"));

        let mut content = String::new();
        content.push_str(
            &serde_json::to_string(&serde_json::json!({
                "type": "user",
                "sessionId": sid,
                "cwd": dir.path().display().to_string(),
                "message": { "content": "first prompt text" },
            }))
            .unwrap(),
        );
        content.push('\n');
        content.push_str(&format!(
            "{{\"type\":\"assistant\",\"sessionId\":\"{sid}\",\"message\":{{\"model\":\"claude-old\"}}}}\n"
        ));
        // Pad middle well past FAST_SCAN_THRESHOLD_BYTES + TAIL_WINDOW_BYTES (300 KiB).
        let filler = "x".repeat(4096);
        for i in 0..80 {
            content.push_str(&format!(
                "{{\"type\":\"progress\",\"sessionId\":\"{sid}\",\"idx\":{i},\"blob\":\"{filler}\"}}\n"
            ));
        }
        content.push_str(&format!(
            "{{\"type\":\"assistant\",\"sessionId\":\"{sid}\",\"message\":{{\"model\":\"claude-sonnet-4-5\"}}}}\n"
        ));
        content.push_str(&format!(
            "{{\"type\":\"custom-title\",\"sessionId\":\"{sid}\",\"customTitle\":\"Final Title\"}}\n"
        ));
        fs::write(&transcript, &content).unwrap();
        assert!(fs::metadata(&transcript).unwrap().len() > FAST_SCAN_THRESHOLD_BYTES * 2);

        let store = ClaudeSessionStore::new(dir.path().to_path_buf());
        let ws = dir.path().to_string_lossy().to_string();
        let first = store.list_sessions(Some(&ws));
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].id, sid);
        assert_eq!(first[0].name, "Final Title");
        assert_eq!(first[0].model.as_deref(), Some("claude-sonnet-4-5"));

        // Second call hits cache and matches identically.
        let cached = store.list_sessions(Some(&ws));
        assert_eq!(cached, first);

        // Appending a newer title/model changes file length and invalidates cache.
        let mut updated = content;
        updated.push_str(&format!(
            "{{\"type\":\"custom-title\",\"sessionId\":\"{sid}\",\"customTitle\":\"Updated Title\"}}\n"
        ));
        fs::write(&transcript, &updated).unwrap();
        let refreshed = store.list_sessions(Some(&ws));
        assert_eq!(refreshed[0].name, "Updated Title");
    }
}
