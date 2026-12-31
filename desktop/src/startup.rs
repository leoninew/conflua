use std::path::{Path, PathBuf};

use conflua_domain::host_env::collect_stripped_host_terminal_env_keys;

/// Remove host Orca terminal environment variables (`ORCA_*` and Orca's `TERM_PROGRAM*`)
/// from the current process early in `main()` before spawning threads or initializing
/// runtimes, ensuring neither the embedded backend nor child agent processes inherit them.
pub fn strip_current_process_host_terminal_env() {
    for key in collect_stripped_host_terminal_env_keys(std::env::vars_os()) {
        std::env::remove_var(key);
    }
}

fn resolve_install_root(current_exe: &Path) -> Option<PathBuf> {
    for ancestor in current_exe.ancestors() {
        if ancestor
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        {
            return Some(ancestor.to_path_buf());
        }
    }
    current_exe.parent().map(Path::to_path_buf)
}

fn normalized_components(path: &Path) -> Vec<String> {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    #[cfg(windows)]
    let raw = resolved.to_string_lossy();
    #[cfg(windows)]
    let cleaned = PathBuf::from(raw.strip_prefix(r"\\?\").unwrap_or(&raw));
    #[cfg(not(windows))]
    let cleaned = resolved;

    cleaned
        .components()
        .map(|comp| {
            let text = comp.as_os_str().to_string_lossy();
            #[cfg(windows)]
            {
                text.to_ascii_lowercase()
            }
            #[cfg(not(windows))]
            {
                text.into_owned()
            }
        })
        .collect()
}

fn is_path_within(candidate: &Path, root: &Path) -> bool {
    let cand_parts = normalized_components(candidate);
    let root_parts = normalized_components(root);
    !root_parts.is_empty()
        && cand_parts.len() >= root_parts.len()
        && cand_parts[..root_parts.len()] == root_parts[..]
}

/// Resolve a safe working directory outside the packaged installation directory so neither
/// the Tauri shell nor detached agent / MCP subprocesses hold an install-dir CWD lock during
/// portable in-place updates.
pub fn resolve_safe_working_dir(
    current_cwd: &Path,
    current_exe: &Path,
    fallback_dirs: &[PathBuf],
) -> Option<PathBuf> {
    let install_root = resolve_install_root(current_exe)?;
    if !is_path_within(current_cwd, &install_root) {
        return None;
    }
    fallback_dirs
        .iter()
        .find(|dir| dir.is_dir() && !is_path_within(dir, &install_root))
        .cloned()
}

/// Switch the current process working directory away from the packaged install directory
/// before initializing the embedded backend or WebView2.
pub fn detach_cwd_from_install_dir(current_exe: &Path) {
    let Ok(current_cwd) = std::env::current_dir() else {
        return;
    };
    let mut fallbacks = Vec::new();
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    if let Some(ref home_dir) = home {
        let conflua_home = home_dir.join(".conflua");
        if conflua_home.is_dir() {
            fallbacks.push(conflua_home);
        }
        fallbacks.push(home_dir.clone());
    }
    fallbacks.push(std::env::temp_dir());
    if let Some(safe_dir) = resolve_safe_working_dir(&current_cwd, current_exe, &fallbacks) {
        let _ = std::env::set_current_dir(safe_dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conflua_domain::host_env::strip_host_terminal_env_from_command;
    use std::process::Command;

    #[test]
    fn detaches_packaged_working_dir_outside_install_root_only() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("conflua-cwd-test-{}-{nanos}", std::process::id()));
        let install_dir = root.join("portable").join("conflua");
        let nested_dir = install_dir.join("_internal");
        let safe_home = root.join("home");
        let outside_dir = root.join("workspace");
        std::fs::create_dir_all(&nested_dir).expect("create nested dir");
        std::fs::create_dir_all(&safe_home).expect("create safe home");
        std::fs::create_dir_all(&outside_dir).expect("create outside dir");

        let exe_path = install_dir.join("conflua.exe");
        let fallbacks = vec![nested_dir.clone(), safe_home.clone()];

        // Packaged app launched from install dir or nested dir switches to safe fallback.
        assert_eq!(
            resolve_safe_working_dir(&install_dir, &exe_path, &fallbacks),
            Some(safe_home.clone())
        );
        assert_eq!(
            resolve_safe_working_dir(&nested_dir, &exe_path, &fallbacks),
            Some(safe_home.clone())
        );

        // Already outside install dir (including dev repo root launching target/debug/conflua) -> unchanged.
        assert_eq!(
            resolve_safe_working_dir(&outside_dir, &exe_path, &fallbacks),
            None
        );

        // macOS .app bundle ancestor is treated as install root.
        let app_bundle = root.join("Conflua.app");
        let app_macos = app_bundle.join("Contents").join("MacOS");
        std::fs::create_dir_all(&app_macos).expect("create .app MacOS dir");
        let app_exe = app_macos.join("conflua");
        let app_fallbacks = vec![app_macos.clone(), safe_home.clone()];
        assert_eq!(
            resolve_safe_working_dir(&app_bundle, &app_exe, &app_fallbacks),
            Some(safe_home.clone())
        );
        assert_eq!(
            resolve_safe_working_dir(&app_macos, &app_exe, &app_fallbacks),
            Some(safe_home)
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn strips_orca_env_vars_and_orca_term_program_preserving_normal_vars() {
        let env_vars = vec![
            ("PATH", r"C:\Tools;C:\Users\dev\.local\bin"),
            ("CONFLUA_PROFILE", "prod"),
            ("HTTPS_PROXY", "http://127.0.0.1:7890"),
            ("ORCA", "keep-exact-no-underscore"),
            ("MY_ORCA_FLAG", "keep-non-prefix"),
            ("ORCA_PANE_KEY", "pane-123"),
            ("ORCA_AGENT_PANE", "1"),
            ("orca_tab_id", "tab-456"),
            ("Orca_Agent_Hook_Endpoint", "http://127.0.0.1:4321"),
            ("TERM_PROGRAM", " Orca "),
            ("TERM_PROGRAM_VERSION", "1.4.2"),
            ("term_program_version", "1.4.2"),
        ];

        let stripped: Vec<String> =
            collect_stripped_host_terminal_env_keys(env_vars.iter().copied())
                .into_iter()
                .map(|k| k.to_string_lossy().into_owned())
                .collect();

        assert_eq!(
            stripped,
            vec![
                "ORCA_PANE_KEY",
                "ORCA_AGENT_PANE",
                "orca_tab_id",
                "Orca_Agent_Hook_Endpoint",
                "TERM_PROGRAM",
                "TERM_PROGRAM_VERSION",
                "term_program_version",
            ]
        );

        let mut cmd = Command::new("conflua");
        strip_host_terminal_env_from_command(&mut cmd, env_vars);
        let removed_keys: Vec<String> = cmd
            .get_envs()
            .filter(|(_, v)| v.is_none())
            .map(|(k, _)| k.to_string_lossy().into_owned())
            .collect();
        assert!(removed_keys.contains(&"ORCA_PANE_KEY".to_string()));
        assert!(removed_keys.contains(&"orca_tab_id".to_string()));
        assert!(removed_keys.contains(&"TERM_PROGRAM".to_string()));
        assert!(removed_keys.contains(&"TERM_PROGRAM_VERSION".to_string()));
        assert!(!removed_keys.contains(&"PATH".to_string()));
        assert!(!removed_keys.contains(&"CONFLUA_PROFILE".to_string()));
        assert!(!removed_keys.contains(&"HTTPS_PROXY".to_string()));
        assert!(!removed_keys.contains(&"ORCA".to_string()));
        assert!(!removed_keys.contains(&"MY_ORCA_FLAG".to_string()));
    }

    #[test]
    fn preserves_non_orca_term_program_while_stripping_orca_prefix() {
        let env_vars = [
            ("PATH", "/usr/local/bin:/usr/bin"),
            ("CONFLUA_PROFILE", "dev"),
            ("ORCA_PANE_KEY", "pane-999"),
            ("orca_worktree_id", "wt-1"),
            ("TERM_PROGRAM", "WezTerm"),
            ("TERM_PROGRAM_VERSION", "20260101"),
        ];

        let stripped: Vec<String> =
            collect_stripped_host_terminal_env_keys(env_vars.iter().copied())
                .into_iter()
                .map(|k| k.to_string_lossy().into_owned())
                .collect();
        assert_eq!(stripped, vec!["ORCA_PANE_KEY", "orca_worktree_id"]);

        let vscode_env = [
            ("term_program", "vscode"),
            ("TERM_PROGRAM_VERSION", "1.99.0"),
            ("ORCA_TAB_ID", "tab-x"),
        ];
        let vscode_stripped: Vec<String> = collect_stripped_host_terminal_env_keys(vscode_env)
            .into_iter()
            .map(|k| k.to_string_lossy().into_owned())
            .collect();
        assert_eq!(vscode_stripped, vec!["ORCA_TAB_ID"]);
    }
}
