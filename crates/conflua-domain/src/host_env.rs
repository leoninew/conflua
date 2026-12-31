use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::process::Command;

pub const HOST_TERMINAL_ENV_PREFIX: &str = "ORCA_";
pub const TERM_PROGRAM_ENV_KEY: &str = "TERM_PROGRAM";
pub const TERM_PROGRAM_VERSION_ENV_KEY: &str = "TERM_PROGRAM_VERSION";
pub const ORCA_TERM_PROGRAM_VALUE: &str = "orca";

/// Return `true` when `key` belongs to a host Orca terminal session and must not
/// leak into child processes (agent runtimes, external terminals/editors, or updaters).
///
/// Strips all keys with an ASCII case-insensitive `ORCA_` prefix, and also strips
/// `TERM_PROGRAM` / `TERM_PROGRAM_VERSION` when `is_orca_terminal` is `true`.
pub fn is_stripped_host_terminal_env_key(key: &str, is_orca_terminal: bool) -> bool {
    if key
        .get(..HOST_TERMINAL_ENV_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(HOST_TERMINAL_ENV_PREFIX))
    {
        return true;
    }
    is_orca_terminal
        && (key.eq_ignore_ascii_case(TERM_PROGRAM_ENV_KEY)
            || key.eq_ignore_ascii_case(TERM_PROGRAM_VERSION_ENV_KEY))
}

fn is_orca_term_program_entry(key: &str, value: &str) -> bool {
    key.eq_ignore_ascii_case(TERM_PROGRAM_ENV_KEY)
        && value.trim().eq_ignore_ascii_case(ORCA_TERM_PROGRAM_VALUE)
}

/// Return a sanitized copy of `base_env` with host Orca terminal variables removed.
///
/// Never modifies `PATH`, proxy settings, or non-Orca terminal variables.
pub fn sanitize_host_terminal_env(base_env: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let is_orca_terminal = base_env
        .iter()
        .any(|(key, value)| is_orca_term_program_entry(key, value));
    base_env
        .iter()
        .filter(|(key, _)| !is_stripped_host_terminal_env_key(key, is_orca_terminal))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// Collect host Orca terminal environment variable keys to remove from a child `Command`.
pub fn collect_stripped_host_terminal_env_keys<I, K, V>(env_vars: I) -> Vec<OsString>
where
    I: IntoIterator<Item = (K, V)>,
    K: AsRef<OsStr>,
    V: AsRef<OsStr>,
{
    let entries: Vec<(OsString, OsString)> = env_vars
        .into_iter()
        .map(|(k, v)| (k.as_ref().to_os_string(), v.as_ref().to_os_string()))
        .collect();

    let is_orca_terminal = entries.iter().any(|(key, value)| {
        let key_str = key.to_string_lossy();
        let value_str = value.to_string_lossy();
        is_orca_term_program_entry(&key_str, &value_str)
    });

    entries
        .into_iter()
        .filter_map(|(key, _)| {
            let key_str = key.to_string_lossy();
            if is_stripped_host_terminal_env_key(&key_str, is_orca_terminal) {
                Some(key)
            } else {
                None
            }
        })
        .collect()
}

/// Remove host Orca terminal environment variables from `cmd` based on `env_vars`.
pub fn strip_host_terminal_env_from_command<I, K, V>(cmd: &mut Command, env_vars: I)
where
    I: IntoIterator<Item = (K, V)>,
    K: AsRef<OsStr>,
    V: AsRef<OsStr>,
{
    for key in collect_stripped_host_terminal_env_keys(env_vars) {
        cmd.env_remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_host_terminal_env_strips_orca_vars_and_preserves_normal_vars() {
        let mut raw = BTreeMap::new();
        raw.insert("PATH".into(), "/usr/local/bin:/usr/bin".into());
        raw.insert("CONFLUA_PROFILE".into(), "prod".into());
        raw.insert("HTTPS_PROXY".into(), "http://127.0.0.1:7890".into());
        raw.insert("ORCA".into(), "keep-without-underscore".into());
        raw.insert("MY_ORCA_FLAG".into(), "keep-non-prefix".into());
        raw.insert("ORCA_PANE_KEY".into(), "pane-123".into());
        raw.insert("ORCA_AGENT_PANE".into(), "1".into());
        raw.insert("orca_tab_id".into(), "tab-456".into());
        raw.insert(
            "Orca_Agent_Hook_Endpoint".into(),
            "http://127.0.0.1:4321".into(),
        );
        raw.insert("TERM_PROGRAM".into(), " Orca ".into());
        raw.insert("TERM_PROGRAM_VERSION".into(), "1.4.2".into());
        raw.insert("term_program_version".into(), "1.4.2".into());

        let sanitized = sanitize_host_terminal_env(&raw);

        assert_eq!(
            sanitized.get("PATH").map(String::as_str),
            Some("/usr/local/bin:/usr/bin")
        );
        assert_eq!(
            sanitized.get("CONFLUA_PROFILE").map(String::as_str),
            Some("prod")
        );
        assert_eq!(
            sanitized.get("HTTPS_PROXY").map(String::as_str),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            sanitized.get("ORCA").map(String::as_str),
            Some("keep-without-underscore")
        );
        assert_eq!(
            sanitized.get("MY_ORCA_FLAG").map(String::as_str),
            Some("keep-non-prefix")
        );
        for removed in [
            "ORCA_PANE_KEY",
            "ORCA_AGENT_PANE",
            "orca_tab_id",
            "Orca_Agent_Hook_Endpoint",
            "TERM_PROGRAM",
            "TERM_PROGRAM_VERSION",
            "term_program_version",
        ] {
            assert!(
                !sanitized.contains_key(removed),
                "expected {removed} to be stripped"
            );
        }
    }

    #[test]
    fn sanitize_host_terminal_env_preserves_non_orca_term_program() {
        let mut raw = BTreeMap::new();
        raw.insert("PATH".into(), "/usr/bin:/bin".into());
        raw.insert("ORCA_PANE_KEY".into(), "pane-999".into());
        raw.insert("TERM_PROGRAM".into(), "WezTerm".into());
        raw.insert("TERM_PROGRAM_VERSION".into(), "20260101".into());

        let sanitized = sanitize_host_terminal_env(&raw);

        assert!(!sanitized.contains_key("ORCA_PANE_KEY"));
        assert_eq!(
            sanitized.get("TERM_PROGRAM").map(String::as_str),
            Some("WezTerm")
        );
        assert_eq!(
            sanitized.get("TERM_PROGRAM_VERSION").map(String::as_str),
            Some("20260101")
        );
        assert_eq!(
            sanitized.get("PATH").map(String::as_str),
            Some("/usr/bin:/bin")
        );
    }

    #[test]
    fn collect_stripped_keys_matches_case_insensitive_contract() {
        let stripped: Vec<String> = collect_stripped_host_terminal_env_keys([
            ("PATH", "/usr/bin"),
            ("ORCA", "keep"),
            ("MY_ORCA_VAR", "keep"),
            ("ORCA_PANE_KEY", "pane-1"),
            ("orca_worktree_id", "wt-1"),
            ("TERM_PROGRAM", "orca"),
            ("TERM_PROGRAM_VERSION", "2.0"),
        ])
        .into_iter()
        .map(|k| k.to_string_lossy().into_owned())
        .collect();

        assert_eq!(
            stripped,
            vec![
                "ORCA_PANE_KEY",
                "orca_worktree_id",
                "TERM_PROGRAM",
                "TERM_PROGRAM_VERSION",
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn strip_host_terminal_env_from_command_removes_inherited_keys() {
        let mut cmd = Command::new("/usr/bin/env");
        cmd.env("ORCA_PANE_KEY", "pane-leak")
            .env("TERM_PROGRAM", "Orca")
            .env("TERM_PROGRAM_VERSION", "1.0.0")
            .env("CONFLUA_KEEP_TEST", "present");
        strip_host_terminal_env_from_command(
            &mut cmd,
            [
                ("ORCA_PANE_KEY", "pane-leak"),
                ("TERM_PROGRAM", "Orca"),
                ("TERM_PROGRAM_VERSION", "1.0.0"),
                ("CONFLUA_KEEP_TEST", "present"),
            ],
        );
        let output = cmd.output().expect("spawn /usr/bin/env");
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout
            .lines()
            .any(|line| line == "CONFLUA_KEEP_TEST=present"));
        assert!(!stdout
            .lines()
            .any(|line| line.starts_with("ORCA_PANE_KEY=")));
        assert!(!stdout.lines().any(|line| line.starts_with("TERM_PROGRAM=")));
        assert!(!stdout
            .lines()
            .any(|line| line.starts_with("TERM_PROGRAM_VERSION=")));
    }
}
