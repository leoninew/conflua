use crate::job_object::JobObject;
use crate::protocol::{parse_sidecar_event, ErrorPayload, ReadyPayload, SidecarEvent};
use crate::updater::{UpdaterMode, UPDATER_MODE_ENV_VAR};
use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const ALREADY_RUNNING_EXIT_CODE: i32 = 3;
const MAX_STDERR_LINES: usize = 20;

/// Shell-only `CONFLUA_*` environment variables that must be stripped before spawning
/// the Python sidecar so Dynaconf/Pydantic (`extra="forbid"`) does not reject them.
pub const SHELL_ONLY_ENV_VARS: &[&str] = &[
    "CONFLUA_DESKTOP_HOST_CMD",
    "CONFLUA_DESKTOP_STARTUP_TIMEOUT_SECONDS",
    UPDATER_MODE_ENV_VAR,
];

const HOST_TERMINAL_ENV_PREFIX: &str = "ORCA_";
const TERM_PROGRAM_ENV_KEY: &str = "TERM_PROGRAM";
const TERM_PROGRAM_VERSION_ENV_KEY: &str = "TERM_PROGRAM_VERSION";
const ORCA_TERM_PROGRAM_VALUE: &str = "orca";

/// Return `true` when an environment variable key belongs to a host Orca terminal session
/// and must not leak into the sidecar process tree.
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

/// Collect host Orca terminal environment variable keys to remove from a child command.
///
/// Strips all keys with an ASCII case-insensitive `ORCA_` prefix, and also strips
/// `TERM_PROGRAM` / `TERM_PROGRAM_VERSION` when `TERM_PROGRAM` (trimmed, ASCII
/// case-insensitive) equals `"orca"`. Never touches `PATH` or regular variables.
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
        key.to_string_lossy()
            .eq_ignore_ascii_case(TERM_PROGRAM_ENV_KEY)
            && value
                .to_string_lossy()
                .trim()
                .eq_ignore_ascii_case(ORCA_TERM_PROGRAM_VALUE)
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
pub fn strip_host_terminal_env<I, K, V>(cmd: &mut Command, env_vars: I)
where
    I: IntoIterator<Item = (K, V)>,
    K: AsRef<OsStr>,
    V: AsRef<OsStr>,
{
    for key in collect_stripped_host_terminal_env_keys(env_vars) {
        cmd.env_remove(key);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidecarCommandSpec {
    pub program: String,
    pub args: Vec<String>,
}

/// Resolve the sidecar command from `CONFLUA_DESKTOP_HOST_CMD` (dev override)
/// or sibling `conflua-cli.exe` / `conflua-cli`.
pub fn resolve_sidecar_command(
    override_cmd: Option<&str>,
    current_exe: &Path,
    parent_pid: u32,
    updater_mode: UpdaterMode,
) -> Result<SidecarCommandSpec, String> {
    let pid_str = parent_pid.to_string();

    if let Some(raw) = override_cmd.map(str::trim).filter(|s| !s.is_empty()) {
        let mut parts = split_command_line(raw);
        if parts.is_empty() {
            return Err("CONFLUA_DESKTOP_HOST_CMD is empty after parsing".to_string());
        }
        let program = parts.remove(0);
        if !parts.iter().any(|a| a == "--shell") {
            parts.push("--shell".to_string());
            parts.push("tauri".to_string());
        }
        if !parts.iter().any(|a| a == "--parent-pid") {
            parts.push("--parent-pid".to_string());
            parts.push(pid_str);
        }
        if !parts.iter().any(|a| a == "--updater-mode") {
            parts.push("--updater-mode".to_string());
            parts.push(updater_mode.as_str().to_string());
        }
        return Ok(SidecarCommandSpec {
            program,
            args: parts,
        });
    }

    let bundled = resolve_packaged_sidecar_path(current_exe, cfg!(target_os = "macos"))?;
    Ok(SidecarCommandSpec {
        program: bundled.to_string_lossy().into_owned(),
        args: vec![
            "desktop-host".to_string(),
            "--shell".to_string(),
            "tauri".to_string(),
            "--parent-pid".to_string(),
            pid_str,
            "--updater-mode".to_string(),
            updater_mode.as_str().to_string(),
        ],
    })
}

/// Resolve the packaged sidecar executable path from `current_exe`.
///
/// On macOS (`is_macos == true`), prefers `Conflua.app/Contents/Resources/backend/conflua-cli`
/// (either when present on disk or when `current_exe` follows the `.app/Contents/MacOS/<bin>`
/// bundle layout) and falls back to sibling `conflua-cli` for flat development directories.
/// On non-macOS platforms, resolves sibling `conflua-cli.exe` (Windows) or `conflua-cli`.
pub fn resolve_packaged_sidecar_path(
    current_exe: &Path,
    is_macos: bool,
) -> Result<PathBuf, String> {
    resolve_packaged_sidecar_path_for(current_exe, is_macos, !is_macos && cfg!(windows))
}

fn resolve_packaged_sidecar_path_for(
    current_exe: &Path,
    is_macos: bool,
    is_windows: bool,
) -> Result<PathBuf, String> {
    let dir = current_exe
        .parent()
        .ok_or_else(|| "Unable to determine executable directory".to_string())?;

    if is_macos {
        let sibling = dir.join("conflua-cli");
        if let Some(contents_dir) = dir.parent() {
            let bundled = contents_dir
                .join("Resources")
                .join("backend")
                .join("conflua-cli");
            if bundled.is_file() {
                return Ok(bundled);
            }
            if is_macos_app_bundle_macos_dir(dir) && !sibling.is_file() {
                return Ok(bundled);
            }
        }
        return Ok(sibling);
    }

    let binary = if is_windows {
        "conflua-cli.exe"
    } else {
        "conflua-cli"
    };
    Ok(dir.join(binary))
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
/// portable in-place updates. Development overrides (`CONFLUA_DESKTOP_HOST_CMD`) preserve CWD.
pub fn resolve_safe_working_dir(
    current_cwd: &Path,
    current_exe: &Path,
    override_cmd: Option<&str>,
    fallback_dirs: &[PathBuf],
) -> Option<PathBuf> {
    if override_cmd
        .map(str::trim)
        .is_some_and(|raw| !raw.is_empty())
    {
        return None;
    }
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
/// before spawning the sidecar or initializing WebView2.
pub fn detach_cwd_from_install_dir(current_exe: &Path, override_cmd: Option<&str>) {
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
    if let Some(safe_dir) =
        resolve_safe_working_dir(&current_cwd, current_exe, override_cmd, &fallbacks)
    {
        let _ = std::env::set_current_dir(safe_dir);
    }
}

fn is_macos_app_bundle_macos_dir(dir: &Path) -> bool {
    let is_macos_dir = dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "MacOS");
    if !is_macos_dir {
        return false;
    }
    let Some(contents_dir) = dir.parent() else {
        return false;
    };
    let is_contents_dir = contents_dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "Contents");
    if !is_contents_dir {
        return false;
    }
    contents_dir
        .parent()
        .and_then(|p| p.extension())
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
}

/// Split a command line string respecting single and double quotes.
pub fn split_command_line(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut token_started = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '\'' if !in_double => {
                in_single = !in_single;
                token_started = true;
            }
            '"' if !in_single => {
                in_double = !in_double;
                token_started = true;
            }
            '\\' if in_double => {
                if let Some(&next) = chars.peek() {
                    if next == '"' || next == '\\' {
                        current.push(chars.next().unwrap());
                        token_started = true;
                        continue;
                    }
                }
                current.push(ch);
                token_started = true;
            }
            c if c.is_whitespace() && !in_single && !in_double => {
                if token_started {
                    args.push(std::mem::take(&mut current));
                    token_started = false;
                }
            }
            c => {
                current.push(c);
                token_started = true;
            }
        }
    }

    if token_started {
        args.push(current);
    }

    args
}

#[derive(Debug, Clone)]
pub enum RuntimeSidecarEvent {
    Activate,
    Stopped,
    Error(ErrorPayload),
    StdoutClosed,
}

#[derive(Debug)]
pub enum ReadyOutcome {
    Ready(Box<ReadyPayload>),
    AlreadyRunning,
    Failed {
        message: String,
        log_path: Option<String>,
    },
}

pub struct SidecarHandle {
    child: Child,
    stdin: Option<ChildStdin>,
    _job_object: Option<JobObject>,
    ready_rx: Option<Receiver<Result<ReadyPayload, ErrorPayload>>>,
    runtime_rx: Option<Receiver<RuntimeSidecarEvent>>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
}

impl SidecarHandle {
    pub fn spawn(spec: &SidecarCommandSpec) -> Result<Self, String> {
        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for var in SHELL_ONLY_ENV_VARS {
            cmd.env_remove(var);
        }
        strip_host_terminal_env(&mut cmd, std::env::vars_os());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let job = match JobObject::create_kill_on_close() {
            Ok(j) => Some(j),
            Err(err) => {
                eprintln!("warning: unable to create Job Object: {err}");
                None
            }
        };

        let mut child = cmd
            .spawn()
            .map_err(|err| format!("Failed to start sidecar '{}': {err}", spec.program))?;

        if let Some(ref j) = job {
            if let Err(err) = j.assign_child(&child) {
                eprintln!("warning: unable to assign sidecar to Job Object: {err}");
            }
        }

        let stdin = child.stdin.take();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Sidecar stdout pipe unavailable".to_string())?;
        let stderr = child.stderr.take();

        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_STDERR_LINES)));
        if let Some(stderr_pipe) = stderr {
            let tail_ref = Arc::clone(&stderr_tail);
            let _ = thread::Builder::new()
                .name("conflua-sidecar-stderr".to_string())
                .spawn(move || {
                    read_stderr_tail(stderr_pipe, &tail_ref);
                });
        }

        let (ready_tx, ready_rx) = mpsc::channel();
        let (runtime_tx, runtime_rx) = mpsc::channel();
        let _ = thread::Builder::new()
            .name("conflua-sidecar-stdout".to_string())
            .spawn(move || {
                read_stdout_events(stdout, ready_tx, runtime_tx);
            });

        Ok(Self {
            child,
            stdin,
            _job_object: job,
            ready_rx: Some(ready_rx),
            runtime_rx: Some(runtime_rx),
            stderr_tail,
        })
    }

    pub fn take_runtime_rx(&mut self) -> Option<Receiver<RuntimeSidecarEvent>> {
        self.runtime_rx.take()
    }

    pub fn wait_for_ready(&mut self, timeout: Duration) -> ReadyOutcome {
        let Some(rx) = self.ready_rx.take() else {
            return ReadyOutcome::Failed {
                message: "Sidecar ready channel already consumed.".to_string(),
                log_path: None,
            };
        };

        match rx.recv_timeout(timeout) {
            Ok(Ok(payload)) => ReadyOutcome::Ready(Box::new(payload)),
            Ok(Err(err)) => ReadyOutcome::Failed {
                message: err.message,
                log_path: err.log_path,
            },
            Err(RecvTimeoutError::Disconnected) => {
                let code = self.wait_brief_for_exit(Duration::from_secs(2));
                if code == Some(ALREADY_RUNNING_EXIT_CODE) {
                    return ReadyOutcome::AlreadyRunning;
                }
                let stderr_snippet = self.format_stderr_tail();
                let mut msg = match code {
                    Some(c) => format!("Sidecar exited before ready (code {c})."),
                    None => "Sidecar closed stdout before sending ready.".to_string(),
                };
                if !stderr_snippet.is_empty() {
                    msg.push_str("\n\n");
                    msg.push_str(&stderr_snippet);
                }
                ReadyOutcome::Failed {
                    message: msg,
                    log_path: None,
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                let _ = self.child.kill();
                let _ = self.child.wait();
                let stderr_snippet = self.format_stderr_tail();
                let mut msg = format!(
                    "Timed out waiting for sidecar ready after {}s.",
                    timeout.as_secs()
                );
                if !stderr_snippet.is_empty() {
                    msg.push_str("\n\n");
                    msg.push_str(&stderr_snippet);
                }
                ReadyOutcome::Failed {
                    message: msg,
                    log_path: None,
                }
            }
        }
    }

    pub fn shutdown(&mut self, timeout: Duration) {
        // Closing stdin signals the sidecar to begin graceful shutdown if HTTP call failed.
        self.stdin.take();

        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => thread::sleep(Duration::from_millis(50)),
                Err(_) => break,
            }
        }

        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn wait_brief_for_exit(&mut self, timeout: Duration) -> Option<i32> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(status)) => return status.code(),
                Ok(None) => thread::sleep(Duration::from_millis(25)),
                Err(_) => return None,
            }
        }
        None
    }

    fn format_stderr_tail(&self) -> String {
        let guard = self.stderr_tail.lock().unwrap_or_else(|p| p.into_inner());
        guard.iter().cloned().collect::<Vec<_>>().join("\n")
    }
}

impl Drop for SidecarHandle {
    fn drop(&mut self) {
        self.stdin.take();
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn read_stdout_events<R: Read>(
    stdout: R,
    ready_tx: Sender<Result<ReadyPayload, ErrorPayload>>,
    runtime_tx: Sender<RuntimeSidecarEvent>,
) {
    let reader = BufReader::new(stdout);
    let mut ready_resolved = false;

    for line_result in reader.lines() {
        let line = match line_result {
            Ok(l) => l,
            Err(_) => break,
        };
        match parse_sidecar_event(&line) {
            Ok(None) => continue,
            Ok(Some(SidecarEvent::Ready(payload))) => {
                if !ready_resolved {
                    ready_resolved = true;
                    let _ = ready_tx.send(Ok(*payload));
                }
            }
            Ok(Some(SidecarEvent::Error(err))) => {
                if !ready_resolved {
                    ready_resolved = true;
                    let _ = ready_tx.send(Err(err));
                } else {
                    let _ = runtime_tx.send(RuntimeSidecarEvent::Error(err));
                }
            }
            Ok(Some(SidecarEvent::Activate)) => {
                let _ = runtime_tx.send(RuntimeSidecarEvent::Activate);
            }
            Ok(Some(SidecarEvent::Stopped)) => {
                eprintln!("conflua-desktop: sidecar emitted stopped");
                let _ = runtime_tx.send(RuntimeSidecarEvent::Stopped);
                break;
            }
            Err(err) => {
                // Never print raw lines in case a malformed line contains tokens.
                eprintln!("warning: ignored sidecar stdout line ({err})");
            }
        }
    }

    let _ = runtime_tx.send(RuntimeSidecarEvent::StdoutClosed);
}

fn read_stderr_tail<R: Read>(stderr: R, tail: &Arc<Mutex<VecDeque<String>>>) {
    let reader = BufReader::new(stderr);
    for line in reader.lines().map_while(Result::ok) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut guard = tail.lock().unwrap_or_else(|p| p.into_inner());
        if guard.len() >= MAX_STDERR_LINES {
            guard.pop_front();
        }
        guard.push_back(trimmed.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_command_line_with_quotes() {
        let parts =
            split_command_line(r#""C:\Program Files\Python\python.exe" 'desktop/mock.py' --flag"#);
        assert_eq!(
            parts,
            vec![
                r"C:\Program Files\Python\python.exe",
                "desktop/mock.py",
                "--flag"
            ]
        );
    }

    #[test]
    fn resolves_sibling_cli_and_override_cmd() {
        let exe_dir = PathBuf::from("apps").join("conflua");
        let exe = exe_dir.join(if cfg!(windows) {
            "conflua.exe"
        } else {
            "conflua"
        });
        let spec = resolve_sidecar_command(None, &exe, 4321, UpdaterMode::Tauri).unwrap();
        let expected_bin = exe_dir
            .join(if cfg!(windows) {
                "conflua-cli.exe"
            } else {
                "conflua-cli"
            })
            .to_string_lossy()
            .into_owned();
        assert_eq!(spec.program, expected_bin);
        assert_eq!(
            spec.args,
            vec![
                "desktop-host",
                "--shell",
                "tauri",
                "--parent-pid",
                "4321",
                "--updater-mode",
                "tauri",
            ]
        );

        let override_spec = resolve_sidecar_command(
            Some("uv run conflua desktop-host"),
            &exe,
            999,
            UpdaterMode::Bridge,
        )
        .unwrap();
        assert_eq!(override_spec.program, "uv");
        assert_eq!(
            override_spec.args,
            vec![
                "run",
                "conflua",
                "desktop-host",
                "--shell",
                "tauri",
                "--parent-pid",
                "999",
                "--updater-mode",
                "bridge",
            ]
        );
    }

    #[test]
    fn resolves_macos_app_bundle_resources_and_flat_fallback() {
        // 1. macOS .app/Contents/MacOS/conflua -> Contents/Resources/backend/conflua-cli
        //    (even before the backend binary is materialized on disk).
        let app_root = PathBuf::from("Applications").join("Conflua.app");
        let app_exe = app_root.join("Contents").join("MacOS").join("conflua");
        let resolved_bundle = resolve_packaged_sidecar_path(&app_exe, true).unwrap();
        assert_eq!(
            resolved_bundle,
            app_root
                .join("Contents")
                .join("Resources")
                .join("backend")
                .join("conflua-cli")
        );

        // 2. Materialized Contents/Resources/backend/conflua-cli is preferred even outside .app.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temp_root = std::env::temp_dir().join(format!(
            "conflua-macos-bundle-test-{}-{nanos}",
            std::process::id()
        ));
        let macos_dir = temp_root.join("Conflua.app").join("Contents").join("MacOS");
        let backend_dir = temp_root
            .join("Conflua.app")
            .join("Contents")
            .join("Resources")
            .join("backend");
        std::fs::create_dir_all(&macos_dir).expect("create MacOS dir");
        std::fs::create_dir_all(&backend_dir).expect("create Resources/backend dir");
        let real_cli = backend_dir.join("conflua-cli");
        std::fs::write(&real_cli, b"stub").expect("write stub conflua-cli");
        let resolved_real =
            resolve_packaged_sidecar_path(&macos_dir.join("conflua"), true).unwrap();
        assert_eq!(resolved_real, real_cli);
        let _ = std::fs::remove_dir_all(&temp_root);

        // 3. Non-.app flat directory on macOS falls back to sibling conflua-cli.
        let flat_dir = PathBuf::from("opt").join("conflua");
        let flat_exe = flat_dir.join("conflua");
        assert_eq!(
            resolve_packaged_sidecar_path(&flat_exe, true).unwrap(),
            flat_dir.join("conflua-cli")
        );

        // 4. Windows layout always resolves sibling conflua-cli.exe.
        let win_dir = PathBuf::from("apps").join("conflua");
        let win_exe = win_dir.join("conflua.exe");
        assert_eq!(
            resolve_packaged_sidecar_path_for(&win_exe, false, true).unwrap(),
            win_dir.join("conflua-cli.exe")
        );
    }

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
            resolve_safe_working_dir(&install_dir, &exe_path, None, &fallbacks),
            Some(safe_home.clone())
        );
        assert_eq!(
            resolve_safe_working_dir(&nested_dir, &exe_path, None, &fallbacks),
            Some(safe_home.clone())
        );

        // Dev override preserves CWD so repo commands (e.g. `uv run`) stay in repo root.
        assert_eq!(
            resolve_safe_working_dir(
                &install_dir,
                &exe_path,
                Some("uv run conflua desktop-host"),
                &fallbacks
            ),
            None
        );

        // Already outside install dir -> unchanged.
        assert_eq!(
            resolve_safe_working_dir(&outside_dir, &exe_path, None, &fallbacks),
            None
        );

        // macOS .app bundle ancestor is treated as install root.
        let app_bundle = root.join("Conflua.app");
        let app_macos = app_bundle.join("Contents").join("MacOS");
        std::fs::create_dir_all(&app_macos).expect("create .app MacOS dir");
        let app_exe = app_macos.join("conflua");
        let app_fallbacks = vec![app_macos.clone(), safe_home.clone()];
        assert_eq!(
            resolve_safe_working_dir(&app_bundle, &app_exe, None, &app_fallbacks),
            Some(safe_home.clone())
        );
        assert_eq!(
            resolve_safe_working_dir(&app_macos, &app_exe, None, &app_fallbacks),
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

        let mut cmd = Command::new("conflua-cli");
        strip_host_terminal_env(&mut cmd, env_vars);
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
        let env_vars = vec![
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

        let vscode_env = vec![
            ("term_program", "vscode"),
            ("TERM_PROGRAM_VERSION", "1.99.0"),
            ("ORCA_TAB_ID", "tab-x"),
        ];
        let vscode_stripped: Vec<String> = collect_stripped_host_terminal_env_keys(vscode_env)
            .into_iter()
            .map(|k| k.to_string_lossy().into_owned())
            .collect();
        assert_eq!(vscode_stripped, vec!["ORCA_TAB_ID"]);

        let mut cmd = Command::new("conflua-cli");
        strip_host_terminal_env(&mut cmd, env_vars);
        let removed_keys: Vec<String> = cmd
            .get_envs()
            .filter(|(_, v)| v.is_none())
            .map(|(k, _)| k.to_string_lossy().into_owned())
            .collect();
        assert_eq!(removed_keys.len(), 2);
        assert!(removed_keys.contains(&"ORCA_PANE_KEY".to_string()));
        assert!(removed_keys.contains(&"orca_worktree_id".to_string()));
        assert!(!removed_keys.contains(&"TERM_PROGRAM".to_string()));
        assert!(!removed_keys.contains(&"TERM_PROGRAM_VERSION".to_string()));
        assert!(!removed_keys.contains(&"PATH".to_string()));
    }
}
