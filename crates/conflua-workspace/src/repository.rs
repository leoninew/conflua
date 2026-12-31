use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::net::Ipv6Addr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use crate::worktree::normalize_workspace_identity;

/// Default positive cache TTL (skips repeated filesystem stat/git checks within the window).
pub const DEFAULT_POSITIVE_CACHE_TTL_SECONDS: u64 = 30;
/// Default negative cache TTL (non-Git or unreadable workspace), matching Python `DEFAULT_NEGATIVE_CACHE_TTL_SECONDS`.
pub const DEFAULT_NEGATIVE_CACHE_TTL_SECONDS: u64 = 10;
const DEFAULT_GIT_CONFIG_TIMEOUT_SECONDS: u64 = 2;
const DEFAULT_MAX_CACHE_ENTRIES: usize = 1024;

const SUPPORTED_SCHEMES: &[&str] = &["ssh", "http", "https", "git"];

fn default_port_for_scheme(scheme: &str) -> Option<u16> {
    match scheme {
        "ssh" => Some(22),
        "http" => Some(80),
        "https" => Some(443),
        "git" => Some(9418),
        _ => None,
    }
}

fn is_valid_host_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-')
}

fn normalize_host(raw_host: &str) -> Option<String> {
    if raw_host.starts_with('[') && raw_host.ends_with(']') {
        let inner = &raw_host[1..raw_host.len() - 1];
        if inner.is_empty() || inner.contains('%') {
            return None;
        }
        let parsed: Ipv6Addr = inner.parse().ok()?;
        return Some(format!("[{}]", parsed.to_string().to_ascii_lowercase()));
    }
    if raw_host.contains(':') {
        if raw_host.contains('%') {
            return None;
        }
        let parsed: Ipv6Addr = raw_host.parse().ok()?;
        return Some(format!("[{}]", parsed.to_string().to_ascii_lowercase()));
    }
    let host = raw_host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty()
        || host.contains("..")
        || host.starts_with('.')
        || host.starts_with('-')
        || host.ends_with('-')
        || !host.chars().all(is_valid_host_char)
    {
        return None;
    }
    Some(host)
}

fn normalize_path(raw_path: &str) -> Option<String> {
    let cleaned = raw_path.trim_matches('/');
    if cleaned.is_empty() {
        return None;
    }
    let segments: Vec<&str> = cleaned.split('/').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() || segments.contains(&"..") {
        return None;
    }
    let mut joined = segments.join("/");
    if joined.to_ascii_lowercase().ends_with(".git") {
        joined.truncate(joined.len() - 4);
    }
    let trimmed = joined.trim_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let final_segments: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
    if final_segments.is_empty() || final_segments.contains(&"..") {
        return None;
    }
    Some(final_segments.join("/").to_lowercase())
}

fn parse_url_authority(authority: &str) -> Option<(&str, Option<u16>)> {
    if authority.is_empty() || (authority.ends_with(':') && !authority.ends_with(']')) {
        return None;
    }
    if authority.starts_with('[') {
        let end = authority.find(']')?;
        let host = &authority[..=end];
        let rest = &authority[end + 1..];
        if rest.is_empty() {
            return Some((host, None));
        }
        let port_str = rest.strip_prefix(':')?;
        let port: u16 = port_str.parse().ok()?;
        if port == 0 {
            return None;
        }
        return Some((host, Some(port)));
    }
    if let Some((host, port_str)) = authority.split_once(':') {
        if port_str.contains(':') {
            return None;
        }
        let port: u16 = port_str.parse().ok()?;
        if port == 0 {
            return None;
        }
        Some((host, Some(port)))
    } else {
        Some((authority, None))
    }
}

/// Normalize a Git remote URL to a credential-free lowercase `host[:port]/path` key.
///
/// Supports SCP-style remotes (`git@host:owner/repo.git`) and `ssh`/`http`/`https`/`git` URLs.
/// Strips credentials, query strings, fragments, default ports, and `.git` suffixes, and rejects
/// local filesystem paths and `file:` URLs.
pub fn normalize_repository_url(raw: &str) -> Option<String> {
    let value = raw.trim();
    if value.is_empty() {
        return None;
    }
    if value
        .chars()
        .any(|c| (c as u32) < 0x20 || c == '\x7f' || c.is_control() || c.is_whitespace())
    {
        return None;
    }
    if value.contains('\\') {
        return None;
    }
    let lower = value.to_ascii_lowercase();
    let bytes = value.as_bytes();
    if lower.starts_with("file:")
        || value.starts_with('/')
        || value.starts_with("./")
        || value.starts_with("../")
        || value.starts_with("~/")
        || matches!(value, "." | ".." | "~")
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
    {
        return None;
    }

    if let Some((raw_scheme, rest)) = value.split_once("://") {
        let scheme = raw_scheme.to_ascii_lowercase();
        if !SUPPORTED_SCHEMES.contains(&scheme.as_str()) {
            return None;
        }
        let before_frag = rest.split('#').next().unwrap_or("");
        let before_query = before_frag.split('?').next().unwrap_or("");
        let (netloc, raw_path) = before_query.split_once('/')?;
        let authority = netloc.rsplit('@').next().unwrap_or("");
        let (raw_host, port) = parse_url_authority(authority)?;
        if raw_host.is_empty() {
            return None;
        }
        let host = normalize_host(raw_host)?;
        let default_port = default_port_for_scheme(&scheme);
        let host_with_port = match port {
            Some(p) if Some(p) != default_port => format!("{host}:{p}"),
            _ => host,
        };
        let path = normalize_path(raw_path)?;
        return Some(format!("{host_with_port}/{path}").to_lowercase());
    }

    // SCP-style: [user@]host:path
    let (user_opt, after_user) = match value.split_once('@') {
        Some((u, rest)) => {
            if u.is_empty() || u.contains('/') || u.contains(':') || rest.contains('@') {
                return None;
            }
            (Some(u), rest)
        }
        None => (None, value),
    };

    let (raw_host, raw_path_full) = if after_user.starts_with('[') {
        let end = after_user.find(']')?;
        let host = &after_user[..=end];
        let after_bracket = &after_user[end + 1..];
        let path = after_bracket.strip_prefix(':')?;
        (host, path)
    } else {
        after_user.split_once(':')?
    };

    if raw_host.is_empty() || raw_path_full.is_empty() || raw_path_full.starts_with('/') {
        return None;
    }
    if !raw_host.starts_with('[')
        && !raw_host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return None;
    }
    let raw_path = raw_path_full
        .split('#')
        .next()
        .unwrap_or("")
        .split('?')
        .next()
        .unwrap_or("");
    let host_lower = raw_host.to_ascii_lowercase();
    if user_opt.is_none()
        && (SUPPORTED_SCHEMES.contains(&host_lower.as_str()) || host_lower == "file")
    {
        return None;
    }
    let first_segment = raw_path.split('/').next().unwrap_or("");
    if !first_segment.is_empty() && first_segment.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let host = normalize_host(raw_host)?;
    let path = normalize_path(raw_path)?;
    Some(format!("{host}/{path}").to_lowercase())
}

fn unescape_git_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut escaped = false;
    for ch in raw.chars() {
        if escaped {
            match ch {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'b' => out.push('\u{0008}'),
                other => out.push(other),
            }
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else {
            out.push(ch);
        }
    }
    if escaped {
        out.push('\\');
    }
    out
}

fn parse_git_config_value(raw: &str) -> String {
    let value = raw.trim();
    if value.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(value.len());
    let mut in_quotes = false;
    let mut escaped = false;
    for ch in value.chars() {
        if escaped {
            match ch {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'b' => out.push('\u{0008}'),
                other => out.push(other),
            }
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if !in_quotes && matches!(ch, '#' | ';') {
            break;
        }
        out.push(ch);
    }
    out.trim().to_string()
}

fn parse_section_header(line: &str) -> Option<(String, Option<String>)> {
    let inner_start = line.strip_prefix('[')?;
    // Find closing `]` outside of double quotes (respecting escapes).
    let mut in_quotes = false;
    let mut escaped = false;
    let mut close_idx = None;
    for (idx, ch) in inner_start.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_quotes {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_quotes = false;
            }
        } else if ch == '"' {
            in_quotes = true;
        } else if ch == ']' {
            close_idx = Some(idx);
            break;
        }
    }
    let close_pos = close_idx?;
    let trailing = inner_start[close_pos + 1..].trim();
    if !trailing.is_empty() && !trailing.starts_with('#') && !trailing.starts_with(';') {
        return None;
    }
    let header_body = inner_start[..close_pos].trim_end();
    if header_body.is_empty() {
        return None;
    }
    if let Some(quote_pos) = header_body.find('"') {
        let section = header_body[..quote_pos].trim();
        let rest = &header_body[quote_pos + 1..];
        let subsection = rest.strip_suffix('"')?;
        if section.is_empty()
            || !section
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        {
            return None;
        }
        Some((
            section.to_ascii_lowercase(),
            Some(unescape_git_string(subsection)),
        ))
    } else {
        let section = header_body.trim();
        if section.is_empty()
            || !section
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        {
            return None;
        }
        Some((section.to_ascii_lowercase(), None))
    }
}

fn parse_git_config_remotes(text: &str) -> (BTreeMap<String, Vec<String>>, bool) {
    let mut remotes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut current_remote: Option<String> = None;
    let mut has_includes = false;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            match parse_section_header(line) {
                Some((section, Some(subsection))) if section == "remote" => {
                    current_remote = Some(subsection);
                }
                Some((section, _)) => {
                    if matches!(section.as_str(), "include" | "includeif") {
                        has_includes = true;
                    }
                    current_remote = None;
                }
                None => {
                    current_remote = None;
                }
            }
            continue;
        }
        let Some(ref remote_name) = current_remote else {
            continue;
        };
        let Some((key, raw_value)) = line.split_once('=') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("url") {
            continue;
        }
        let url = parse_git_config_value(raw_value);
        if !url.is_empty() {
            remotes.entry(remote_name.clone()).or_default().push(url);
        }
    }

    (remotes, has_includes)
}

fn select_repository_key(remotes: &BTreeMap<String, Vec<String>>) -> Option<String> {
    if let Some(origin_urls) = remotes.get("origin") {
        for url in origin_urls {
            if let Some(normalized) = normalize_repository_url(url) {
                return Some(normalized);
            }
        }
    }
    for (name, urls) in remotes {
        if name == "origin" {
            continue;
        }
        for url in urls {
            if let Some(normalized) = normalize_repository_url(url) {
                return Some(normalized);
            }
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TrackedFileStamp {
    path: PathBuf,
    mtime: Option<SystemTime>,
    size: u64,
}

fn stat_file(path: &Path) -> Option<TrackedFileStamp> {
    let meta = fs::metadata(path).ok()?;
    Some(TrackedFileStamp {
        path: path.to_path_buf(),
        mtime: meta.modified().ok(),
        size: meta.len(),
    })
}

fn find_dot_git(start: &Path) -> Option<PathBuf> {
    if !start.is_dir() {
        return None;
    }
    let resolved = fs::canonicalize(start).ok()?;
    let mut current: Option<&Path> = Some(resolved.as_path());
    while let Some(dir) = current {
        let dot_git = dir.join(".git");
        if dot_git.exists() {
            return Some(dot_git);
        }
        current = dir.parent();
    }
    None
}

fn resolve_common_dir(git_dir: &Path) -> PathBuf {
    let commondir_file = git_dir.join("commondir");
    if commondir_file.is_file() {
        if let Ok(raw) = fs::read_to_string(&commondir_file) {
            for line in raw.lines() {
                let stripped = line.trim();
                if !stripped.is_empty() {
                    let candidate = git_dir.join(stripped);
                    return fs::canonicalize(&candidate).unwrap_or(candidate);
                }
            }
        }
    }
    git_dir.to_path_buf()
}

fn resolve_git_config_files(dot_git: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut tracked = Vec::new();
    let mut configs = Vec::new();

    let git_dir = if dot_git.is_dir() {
        dot_git.to_path_buf()
    } else if dot_git.is_file() {
        tracked.push(dot_git.to_path_buf());
        let Ok(raw) = fs::read_to_string(dot_git) else {
            return (tracked, configs);
        };
        let mut gitdir_val: Option<String> = None;
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("gitdir:") {
                gitdir_val = Some(trimmed[7..].trim().to_string());
                break;
            }
        }
        let Some(raw_gitdir) = gitdir_val.filter(|s| !s.is_empty()) else {
            return (tracked, configs);
        };
        let parent = dot_git.parent().unwrap_or_else(|| Path::new("."));
        let joined = parent.join(raw_gitdir);
        fs::canonicalize(&joined).unwrap_or(joined)
    } else {
        return (tracked, configs);
    };

    let common_dir = resolve_common_dir(&git_dir);
    let common_config = common_dir.join("config");
    if common_config.is_file() {
        tracked.push(common_config.clone());
        configs.push(common_config);
    }
    if git_dir != common_dir {
        let worktree_config = git_dir.join("config.worktree");
        if worktree_config.is_file() {
            tracked.push(worktree_config.clone());
            configs.push(worktree_config);
        }
    }
    (tracked, configs)
}

fn parse_remotes_regexp_output(stdout: &str) -> Option<String> {
    let mut remotes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for raw_line in stdout.lines() {
        let trimmed = raw_line.trim();
        let Some((key, value)) = trimmed.split_once(' ') else {
            continue;
        };
        let Some(rest) = key.strip_prefix("remote.") else {
            continue;
        };
        let Some(remote_name) = rest.strip_suffix(".url") else {
            continue;
        };
        let url = value.trim();
        if !remote_name.is_empty() && !url.is_empty() {
            remotes
                .entry(remote_name.to_string())
                .or_default()
                .push(url.to_string());
        }
    }
    select_repository_key(&remotes)
}

fn run_command_stdout_with_timeout(mut cmd: Command, timeout: Duration) -> Option<String> {
    use std::io::Read;

    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    let _ = reader.join();
                    return None;
                }
                let bytes = reader.join().ok()?;
                return Some(String::from_utf8_lossy(&bytes).into_owned());
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn run_git_config_remotes_with_timeout(workspace: &Path, timeout: Duration) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.args([
        "-C",
        &workspace.to_string_lossy(),
        "config",
        "--get-regexp",
        r"^remote\..*\.url$",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let stdout = run_command_stdout_with_timeout(cmd, timeout)?;
    parse_remotes_regexp_output(&stdout)
}

fn workspace_cache_key(workspace_path: &str) -> String {
    normalize_workspace_identity(workspace_path)
}

#[derive(Debug, Clone)]
struct CacheEntry {
    tracked_files: Vec<TrackedFileStamp>,
    repository_key: Option<String>,
    cached_at: Instant,
    is_negative: bool,
}

/// Resolve and cache normalized Git repository keys (`host[:port]/path`) for workspace directories.
///
/// Mirrors `src/conflua/infrastructure/git/repository.py::GitRepositoryResolver`:
/// supports standard `.git/config`, worktree `.git` pointer + `commondir` + `config.worktree`,
/// validates cache entries by `(path, mtime, size)`, and caches negative results for `negative_ttl`.
pub struct GitRepositoryResolver {
    positive_ttl: Duration,
    negative_ttl: Duration,
    max_entries: usize,
    cache: Mutex<HashMap<String, CacheEntry>>,
}

impl Default for GitRepositoryResolver {
    fn default() -> Self {
        Self::new(
            Duration::from_secs(DEFAULT_NEGATIVE_CACHE_TTL_SECONDS),
            DEFAULT_MAX_CACHE_ENTRIES,
        )
    }
}

impl GitRepositoryResolver {
    pub fn new(negative_ttl: Duration, max_entries: usize) -> Self {
        Self {
            positive_ttl: Duration::from_secs(DEFAULT_POSITIVE_CACHE_TTL_SECONDS),
            negative_ttl,
            max_entries: max_entries.max(1),
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn with_positive_ttl(mut self, positive_ttl: Duration) -> Self {
        self.positive_ttl = positive_ttl;
        self
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.cache.lock() {
            guard.clear();
        }
    }

    pub fn invalidate(&self, workspace_path: &str) {
        if workspace_path.trim().is_empty() {
            return;
        }
        let cache_key = workspace_cache_key(workspace_path);
        if let Ok(mut guard) = self.cache.lock() {
            guard.remove(&cache_key);
        }
    }

    /// Pure in-memory fast-path cache lookup without touching the filesystem.
    ///
    /// Returns `Some(cached_key)` when a fresh entry exists within `positive_ttl` / `negative_ttl`,
    /// or `None` when a blocking resolution/revalidation is needed.
    pub fn try_get_fresh_cached(&self, workspace_path: &str) -> Option<Option<String>> {
        if workspace_path.trim().is_empty() {
            return Some(None);
        }
        let cache_key = workspace_cache_key(workspace_path);
        let now = Instant::now();
        let guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.get(&cache_key)?;
        let ttl = if entry.is_negative {
            self.negative_ttl
        } else {
            self.positive_ttl
        };
        if now.saturating_duration_since(entry.cached_at) < ttl {
            Some(entry.repository_key.clone())
        } else {
            None
        }
    }

    fn resolve_via_git_cli(&self, workspace: &Path) -> Option<String> {
        run_git_config_remotes_with_timeout(
            workspace,
            Duration::from_secs(DEFAULT_GIT_CONFIG_TIMEOUT_SECONDS),
        )
    }

    pub fn resolve(&self, workspace_path: &str) -> Option<String> {
        if workspace_path.trim().is_empty() {
            return None;
        }
        let cache_key = workspace_cache_key(workspace_path);
        let now = Instant::now();

        let cached_entry = {
            let guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            guard.get(&cache_key).cloned()
        };

        if let Some(mut entry) = cached_entry {
            if entry.is_negative {
                if now.saturating_duration_since(entry.cached_at) < self.negative_ttl {
                    return entry.repository_key;
                }
            } else if now.saturating_duration_since(entry.cached_at) < self.positive_ttl {
                return entry.repository_key;
            } else {
                let unchanged = entry.tracked_files.iter().all(|stamp| {
                    stat_file(&stamp.path)
                        .is_some_and(|curr| curr.mtime == stamp.mtime && curr.size == stamp.size)
                });
                if unchanged {
                    let key = entry.repository_key.clone();
                    entry.cached_at = now;
                    self.store(cache_key, entry);
                    return key;
                }
            }
        }

        let workspace = Path::new(workspace_path);
        let Some(dot_git) = find_dot_git(workspace) else {
            self.store(
                cache_key,
                CacheEntry {
                    tracked_files: Vec::new(),
                    repository_key: None,
                    cached_at: now,
                    is_negative: true,
                },
            );
            return None;
        };

        let (tracked_paths, config_paths) = resolve_git_config_files(&dot_git);
        let tracked_files: Vec<TrackedFileStamp> =
            tracked_paths.iter().filter_map(|p| stat_file(p)).collect();

        let mut remotes: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut has_includes = false;
        let mut read_error = false;
        for config_path in &config_paths {
            match fs::read_to_string(config_path) {
                Ok(content) => {
                    let (parsed, file_has_includes) = parse_git_config_remotes(&content);
                    if file_has_includes {
                        has_includes = true;
                    }
                    for (name, urls) in parsed {
                        remotes.entry(name).or_default().extend(urls);
                    }
                }
                Err(_) => {
                    read_error = true;
                }
            }
        }

        let mut repository_key = select_repository_key(&remotes);
        let should_fallback = config_paths.is_empty()
            || read_error
            || (has_includes && !remotes.contains_key("origin"));
        if should_fallback {
            if let Some(cli_key) = self.resolve_via_git_cli(workspace) {
                repository_key = Some(cli_key);
            }
        }

        let is_negative = tracked_files.is_empty();
        self.store(
            cache_key,
            CacheEntry {
                tracked_files,
                repository_key: repository_key.clone(),
                cached_at: now,
                is_negative,
            },
        );
        repository_key
    }

    fn store(&self, key: String, entry: CacheEntry) {
        let mut guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.contains_key(&key) && guard.len() >= self.max_entries {
            if let Some(evict_key) = guard.keys().next().cloned() {
                guard.remove(&evict_key);
            }
        }
        guard.insert(key, entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn run_git(cwd: &Path, args: &[&str]) {
        let out = Command::new("git")
            .current_dir(cwd)
            .args(args)
            .output()
            .expect("git must run");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn normalize_repository_url_matches_python_rules() {
        // SCP-style and URL equivalents normalize identically
        assert_eq!(
            normalize_repository_url("git@GitHub.com:LeonineW/Conflua.git").as_deref(),
            Some("github.com/leoninew/conflua")
        );
        assert_eq!(
            normalize_repository_url(
                "https://user:secret@github.com:443/LeonineW/Conflua.git?ref=main#top"
            )
            .as_deref(),
            Some("github.com/leoninew/conflua")
        );
        assert_eq!(
            normalize_repository_url("ssh://git@github.com:22/LeonineW/Conflua/").as_deref(),
            Some("github.com/leoninew/conflua")
        );
        assert_eq!(
            normalize_repository_url("http://gitlab.example.com:80/Group/Sub/Repo.git").as_deref(),
            Some("gitlab.example.com/group/sub/repo")
        );
        assert_eq!(
            normalize_repository_url("git://git.example.com:9418/Org/Proj.git").as_deref(),
            Some("git.example.com/org/proj")
        );

        // Non-default ports preserved
        assert_eq!(
            normalize_repository_url("ssh://git@gitlab.internal:2222/team/app.git").as_deref(),
            Some("gitlab.internal:2222/team/app")
        );
        assert_eq!(
            normalize_repository_url("https://code.internal:8443/team/app").as_deref(),
            Some("code.internal:8443/team/app")
        );

        // IPv6 host normalization
        assert_eq!(
            normalize_repository_url("https://[2001:0db8::0001]:8443/org/repo.git").as_deref(),
            Some("[2001:db8::1]:8443/org/repo")
        );
        assert_eq!(
            normalize_repository_url("git@[::1]:org/repo.git").as_deref(),
            Some("[::1]/org/repo")
        );

        // Local paths, file://, bad schemes, control chars, traversal rejected
        for invalid in [
            "",
            "   ",
            "/tmp/repo.git",
            "./repo",
            "../repo",
            "~/repo",
            ".",
            "..",
            "~",
            "C:\\Users\\demo\\repo",
            "D:/code/repo",
            "file:///tmp/repo.git",
            "ftp://example.com/org/repo.git",
            "https://example.com/org/../secret.git",
            "https://example.com:0/org/repo.git",
            "https://example.com/org/repo\n.git",
            "example.com:8080/org/repo.git",
            "http:owner/repo.git",
        ] {
            assert_eq!(
                normalize_repository_url(invalid),
                None,
                "expected None for {invalid:?}"
            );
        }
    }

    #[test]
    fn resolver_handles_standard_repo_worktree_priority_and_cache_invalidation() {
        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        let wt = dir.path().join("repo-wt");
        let non_git = dir.path().join("plain");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&non_git).unwrap();

        run_git(&repo, &["init", "-b", "main"]);
        run_git(&repo, &["config", "user.email", "test@example.com"]);
        run_git(&repo, &["config", "user.name", "Tester"]);
        fs::write(repo.join("README.md"), "# demo\n").unwrap();
        run_git(&repo, &["add", "."]);
        run_git(&repo, &["commit", "-m", "init"]);

        // Non-origin remotes sorted ascending: "alpha" before "upstream"
        run_git(
            &repo,
            &[
                "remote",
                "add",
                "upstream",
                "https://example.com/Org/Up.git",
            ],
        );
        run_git(
            &repo,
            &["remote", "add", "alpha", "git@github.com:Team/Alpha.git"],
        );

        let resolver = GitRepositoryResolver::default().with_positive_ttl(Duration::ZERO);
        assert_eq!(resolver.resolve(non_git.to_str().unwrap()), None);
        assert_eq!(
            resolver.resolve(repo.to_str().unwrap()).as_deref(),
            Some("github.com/team/alpha")
        );

        // Adding origin overrides alphabetical fallback immediately (mtime/size invalidation)
        run_git(
            &repo,
            &[
                "remote",
                "add",
                "origin",
                "https://token@github.com/LeonineW/Conflua.git",
            ],
        );
        assert_eq!(
            resolver.resolve(repo.to_str().unwrap()).as_deref(),
            Some("github.com/leoninew/conflua")
        );

        // Linked worktree resolves identical repositoryKey via `.git` file + `commondir`
        run_git(
            &repo,
            &["worktree", "add", "-b", "feat", wt.to_str().unwrap()],
        );
        assert_eq!(
            resolver.resolve(wt.to_str().unwrap()).as_deref(),
            Some("github.com/leoninew/conflua")
        );

        // Subdirectory inside repo also resolves
        let sub = repo.join("nested").join("dir");
        fs::create_dir_all(&sub).unwrap();
        assert_eq!(
            resolver.resolve(sub.to_str().unwrap()).as_deref(),
            Some("github.com/leoninew/conflua")
        );
    }

    #[test]
    fn default_positive_ttl_serves_fresh_cache_without_restat_until_cleared() {
        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        run_git(&repo, &["init", "-b", "main"]);
        run_git(
            &repo,
            &["remote", "add", "alpha", "git@github.com:Team/Alpha.git"],
        );

        let resolver = GitRepositoryResolver::default();
        let repo_str = repo.to_str().unwrap();
        assert_eq!(resolver.try_get_fresh_cached(repo_str), None);
        assert_eq!(
            resolver.resolve(repo_str).as_deref(),
            Some("github.com/team/alpha")
        );
        assert_eq!(
            resolver.try_get_fresh_cached(repo_str),
            Some(Some("github.com/team/alpha".to_string()))
        );

        // Within 30s positive TTL, cached value is returned without re-statting `.git/config`.
        run_git(
            &repo,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/LeonineW/Conflua.git",
            ],
        );
        assert_eq!(
            resolver.resolve(repo_str).as_deref(),
            Some("github.com/team/alpha")
        );

        // Explicit clear forces fresh resolution.
        resolver.clear();
        assert_eq!(
            resolver.resolve(repo_str).as_deref(),
            Some("github.com/leoninew/conflua")
        );
    }

    #[cfg(unix)]
    #[test]
    fn command_stdout_with_timeout_kills_hanging_process_and_returns_none() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "sleep 5"]);
        let start = Instant::now();
        let out = run_command_stdout_with_timeout(cmd, Duration::from_millis(120));
        assert!(out.is_none());
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
