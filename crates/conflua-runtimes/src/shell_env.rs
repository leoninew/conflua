use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

const START_MARKER: &str = "__CONFLUA_ENV_START__";
const END_MARKER: &str = "__CONFLUA_ENV_END__";
const PROBE_COMMAND: &str =
    "/usr/bin/printf '\\n__CONFLUA_ENV_START__\\n'; /usr/bin/env; /usr/bin/printf '\\n__CONFLUA_ENV_END__\\n'";

const INTERACTIVE_SHELLS: &[&str] = &["zsh", "bash", "ksh", "fish"];
const DEFAULT_MACOS_SYSTEM_PATHS: &[&str] = &["/usr/bin", "/bin", "/usr/sbin", "/sbin"];
const IGNORED_ENV_KEYS: &[&str] = &[
    "PWD",
    "OLDPWD",
    "SHLVL",
    "TERM",
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "PS1",
    "PS2",
    "PROMPT",
    "RPROMPT",
    "ZDOTDIR",
    "FPATH",
    "INFOPATH",
    "MANPATH",
    "HISTFILE",
    "HISTSIZE",
    "SAVEHIST",
    "IFS",
    "OPTIND",
    "OPTARG",
    "LINENO",
    "RANDOM",
    "SECONDS",
    "COLUMNS",
    "LINES",
    "PPID",
    "UID",
    "EUID",
    "GROUPS",
    "SHELL_SESSION_ID",
    "SHELL_SESSION_DID_INIT",
    "SHELL_SESSION_DID_HISTORY_CHECK",
    "TMPDIR",
    "SECURITYSESSIONID",
    "LaunchInstanceID",
    "COMMAND_MODE",
    "OSLogRateLimit",
    "XPC_FLAGS",
    "XPC_SERVICE_NAME",
];
const IGNORED_ENV_PREFIXES: &[&str] = &["_", "CONFLUA_", "PYINSTALLER_", "DYLD_", "LD_", "ORCA_"];
const PROBE_STRIPPED_KEYS: &[&str] = &["PYTHONHOME", "PYTHONPATH"];
const PROBE_STRIPPED_PREFIXES: &[&str] = &["DYLD_", "_PYI_", "_MEIPASS"];

#[cfg(windows)]
const PATH_SEP: char = ';';
#[cfg(not(windows))]
const PATH_SEP: char = ':';

fn is_valid_env_key(key: &str) -> bool {
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Candidate CLI directories appended when missing from GUI-launched `PATH`.
pub fn fallback_path_entries(home: &Path) -> Vec<String> {
    let candidates = [
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/opt/homebrew/sbin"),
        PathBuf::from("/usr/local/bin"),
        home.join(".local").join("bin"),
        home.join(".grok").join("bin"),
        home.join(".gemini").join("antigravity").join("bin"),
        home.join("Library")
            .join("Application Support")
            .join("Antigravity")
            .join("bin"),
    ];
    candidates
        .into_iter()
        .filter(|p| p.is_dir())
        .map(|p| p.display().to_string())
        .collect()
}

pub fn should_import_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    if upper == "PATH"
        || IGNORED_ENV_KEYS.contains(&key)
        || IGNORED_ENV_KEYS.contains(&upper.as_str())
    {
        return false;
    }
    !IGNORED_ENV_PREFIXES
        .iter()
        .any(|prefix| upper.starts_with(prefix))
}

pub fn sanitize_probe_env(environ: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    conflua_domain::host_env::sanitize_host_terminal_env(environ)
        .into_iter()
        .filter(|(k, _)| {
            !PROBE_STRIPPED_KEYS.contains(&k.as_str())
                && !PROBE_STRIPPED_PREFIXES
                    .iter()
                    .any(|prefix| k.starts_with(prefix))
        })
        .collect()
}

pub fn parse_marked_env(output: &str) -> Option<BTreeMap<String, String>> {
    let start_token = format!("{START_MARKER}\n");
    let start_index = output.find(&start_token)?;
    let body_start = start_index + start_token.len();
    let end_token = format!("\n{END_MARKER}");
    let end_index = output[body_start..].find(&end_token)?;
    let body = &output[body_start..body_start + end_index];

    let mut parsed = BTreeMap::new();
    for line in body.lines() {
        if let Some((key, value)) = line.split_once('=') {
            if is_valid_env_key(key) {
                parsed.insert(key.to_string(), value.to_string());
            }
        }
    }
    Some(parsed)
}

pub fn merge_path(
    current_raw: &str,
    shell_raw: Option<&str>,
    fallback_entries: &[String],
) -> String {
    let split = |raw: &str| -> Vec<String> {
        raw.split(PATH_SEP)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect()
    };
    let current_entries = split(current_raw);
    let shell_entries = split(shell_raw.unwrap_or(""));
    let current_is_minimal = current_entries.is_empty()
        || current_entries
            .iter()
            .all(|e| DEFAULT_MACOS_SYSTEM_PATHS.contains(&e.as_str()));

    let mut ordered = Vec::new();
    if current_is_minimal {
        ordered.extend(shell_entries);
        ordered.extend(current_entries);
    } else {
        ordered.extend(current_entries);
        ordered.extend(shell_entries);
    }
    ordered.extend(fallback_entries.iter().cloned());

    let mut seen = HashSet::new();
    let mut merged = Vec::new();
    for entry in ordered {
        if !entry.is_empty() && seen.insert(entry.clone()) {
            merged.push(entry);
        }
    }
    merged.join(&PATH_SEP.to_string())
}

pub fn resolve_user_shell(environ: &BTreeMap<String, String>) -> String {
    if let Some(shell) = environ.get("SHELL") {
        let trimmed = shell.trim();
        if !trimmed.is_empty() && Path::new(trimmed).is_file() {
            return trimmed.to_string();
        }
    }
    for candidate in ["/bin/zsh", "/bin/bash", "/bin/sh"] {
        if Path::new(candidate).is_file() {
            return candidate.to_string();
        }
    }
    "/bin/sh".to_string()
}

/// Probe the user's login shell environment with timeout and clean process-group teardown.
pub fn probe_login_shell_env(
    shell: &str,
    probe_env: &BTreeMap<String, String>,
    cwd: Option<&Path>,
    interactive_timeout: Duration,
    login_timeout: Duration,
) -> Option<BTreeMap<String, String>> {
    if cfg!(windows) {
        return None;
    }
    let shell_name = Path::new(shell)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut attempts = Vec::new();
    if INTERACTIVE_SHELLS.contains(&shell_name.as_str()) {
        attempts.push(("-lic", interactive_timeout));
    }
    attempts.push(("-lc", login_timeout));

    for (flag, timeout) in attempts {
        let mut cmd = Command::new(shell);
        cmd.args([flag, PROBE_COMMAND])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .env_clear()
            .envs(probe_env);
        if let Some(dir) = cwd.filter(|d| d.is_dir()) {
            cmd.current_dir(dir);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // Start a fresh session (`setsid`) like Python's `start_new_session=True`.
            // Using `setpgid(0, 0)` alone leaves interactive shells (`zsh -lic`) attached
            // to the parent's controlling terminal, where they stop on SIGTTOU and hang.
            unsafe {
                cmd.pre_exec(|| {
                    extern "C" {
                        fn setsid() -> i32;
                    }
                    let _ = setsid();
                    Ok(())
                });
            }
        }

        let Ok(mut child) = cmd.spawn() else {
            continue;
        };
        let pid = child.id();
        let stdout_handle = child.stdout.take().map(|mut pipe| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = pipe.read_to_end(&mut buf);
                buf
            })
        });
        let deadline = std::time::Instant::now() + timeout;
        let mut timed_out = false;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) => {
                    if std::time::Instant::now() >= deadline {
                        timed_out = true;
                        crate::process::terminate_process_tree(pid, Duration::from_millis(100));
                        let _ = child.wait();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
        let raw_stdout = stdout_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        if timed_out {
            continue;
        }
        let stdout = String::from_utf8_lossy(&raw_stdout);
        if let Some(parsed) = parse_marked_env(&stdout) {
            return Some(parsed);
        }
    }
    None
}

/// Hydrate a target environment map with login-shell `PATH` and missing non-ignored variables.
pub fn hydrate_shell_environment(environ: &mut BTreeMap<String, String>, home: &Path) -> bool {
    if cfg!(windows) {
        return false;
    }
    let shell = resolve_user_shell(environ);
    let sanitized = sanitize_probe_env(environ);
    let shell_env = probe_login_shell_env(
        &shell,
        &sanitized,
        Some(home),
        Duration::from_secs(5),
        Duration::from_secs(3),
    );
    let fallback = fallback_path_entries(home);
    let current_path = environ.get("PATH").cloned().unwrap_or_default();
    let merged_path = merge_path(
        &current_path,
        shell_env
            .as_ref()
            .and_then(|e| e.get("PATH").map(String::as_str)),
        &fallback,
    );

    let mut changed = false;
    if !merged_path.is_empty() && merged_path != current_path {
        environ.insert("PATH".to_string(), merged_path);
        changed = true;
    }
    if let Some(probed) = shell_env {
        for (key, value) in probed {
            if should_import_env_key(&key) && !environ.contains_key(&key) {
                environ.insert(key, value);
                changed = true;
            }
        }
    }
    changed
}

/// Build an environment map hydrated from the current process (macOS login shell),
/// with host Orca terminal variables stripped.
pub fn current_hydrated_env() -> BTreeMap<String, String> {
    let raw: BTreeMap<String, String> = std::env::vars().collect();
    let mut env = conflua_domain::host_env::sanitize_host_terminal_env(&raw);
    if cfg!(target_os = "macos") {
        if let Some(home) = env.get("HOME").map(PathBuf::from) {
            let _ = hydrate_shell_environment(&mut env, &home);
        }
    }
    env
}

/// Process-wide cached hydrated environment (probes the login shell at most once).
pub fn cached_hydrated_env() -> &'static BTreeMap<String, String> {
    static CACHED: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    CACHED.get_or_init(current_hydrated_env)
}

/// Trigger login-shell environment hydration on a detached background OS thread so the first
/// HTTP handler or runtime subprocess spawn never blocks a Tokio worker waiting for the shell.
///
/// Idempotent and cheap to call repeatedly.
pub fn prewarm_hydrated_env() {
    static PREWARMED: OnceLock<()> = OnceLock::new();
    PREWARMED.get_or_init(|| {
        let _ = std::thread::Builder::new()
            .name("conflua-shell-env-prewarm".to_string())
            .spawn(|| {
                let _ = cached_hydrated_env();
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_marked_env_extracts_valid_entries() {
        let raw = "banner line\n\n__CONFLUA_ENV_START__\nPATH=/opt/homebrew/bin:/usr/bin\nFOO=bar=baz\n1BAD=no\n__CONFLUA_ENV_END__\ntrailing";
        let env = parse_marked_env(raw).expect("must parse");
        assert_eq!(
            env.get("PATH").map(String::as_str),
            Some("/opt/homebrew/bin:/usr/bin")
        );
        assert_eq!(env.get("FOO").map(String::as_str), Some("bar=baz"));
        assert!(!env.contains_key("1BAD"));
    }

    #[test]
    fn merge_path_prefers_shell_when_current_is_minimal() {
        let sep = PATH_SEP.to_string();
        let current = ["/usr/bin", "/bin"].join(&sep);
        let shell = ["/opt/homebrew/bin", "/usr/bin"].join(&sep);
        let merged = merge_path(&current, Some(&shell), &["/Users/x/.local/bin".into()]);
        assert_eq!(
            merged,
            [
                "/opt/homebrew/bin",
                "/usr/bin",
                "/bin",
                "/Users/x/.local/bin"
            ]
            .join(&sep)
        );
    }

    #[test]
    fn merge_path_keeps_custom_current_path_first() {
        let sep = PATH_SEP.to_string();
        let current = ["/custom/bin", "/usr/bin"].join(&sep);
        let shell = ["/opt/homebrew/bin", "/usr/bin"].join(&sep);
        let merged = merge_path(&current, Some(&shell), &["/Users/x/.local/bin".into()]);
        assert_eq!(
            merged,
            [
                "/custom/bin",
                "/usr/bin",
                "/opt/homebrew/bin",
                "/Users/x/.local/bin"
            ]
            .join(&sep)
        );
    }

    #[test]
    fn env_key_filtering_and_sanitization() {
        assert!(should_import_env_key("HOMEBREW_PREFIX"));
        assert!(should_import_env_key("ORCA"));
        assert!(should_import_env_key("MY_ORCA_FLAG"));
        assert!(!should_import_env_key("PATH"));
        assert!(!should_import_env_key("path"));
        assert!(!should_import_env_key("PWD"));
        assert!(!should_import_env_key("CONFLUA_URL"));
        assert!(!should_import_env_key("DYLD_LIBRARY_PATH"));
        assert!(!should_import_env_key("ORCA_PANE_KEY"));
        assert!(!should_import_env_key("orca_tab_id"));
        assert!(!should_import_env_key("Orca_Agent_Hook_Port"));

        let mut raw = BTreeMap::new();
        raw.insert("PYTHONHOME".into(), "/bad".into());
        raw.insert("_MEIPASS2".into(), "/tmp".into());
        raw.insert("ORCA_PANE_KEY".into(), "pane-1".into());
        raw.insert("orca_tab_id".into(), "tab-1".into());
        raw.insert("TERM_PROGRAM".into(), "Orca".into());
        raw.insert("TERM_PROGRAM_VERSION".into(), "1.0".into());
        raw.insert("KEEP".into(), "yes".into());
        let cleaned = sanitize_probe_env(&raw);
        assert_eq!(cleaned.len(), 1);
        assert_eq!(cleaned.get("KEEP").map(String::as_str), Some("yes"));
    }

    #[cfg(unix)]
    #[test]
    fn probe_login_shell_env_reads_real_sh() {
        let mut base = BTreeMap::new();
        base.insert("PATH".into(), "/usr/bin:/bin".into());
        base.insert("CONFLUA_PROBE_TEST".into(), "ok".into());
        let probed = probe_login_shell_env(
            "/bin/sh",
            &base,
            None,
            Duration::from_secs(3),
            Duration::from_secs(3),
        )
        .expect("sh probe must return marked env");
        assert_eq!(
            probed.get("CONFLUA_PROBE_TEST").map(String::as_str),
            Some("ok")
        );
    }
}
