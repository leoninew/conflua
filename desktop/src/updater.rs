use serde_json::Value;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

pub const UPDATER_MODE_ENV_VAR: &str = "CONFLUA_TAURI_UPDATER_MODE";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdaterMode {
    Tauri,
    Bridge,
}

impl UpdaterMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tauri => "tauri",
            Self::Bridge => "bridge",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "tauri" => Some(Self::Tauri),
            "bridge" => Some(Self::Bridge),
            _ => None,
        }
    }
}

/// Detect whether `exe_path` resides in an NSIS installation layout by checking for
/// `uninstall.exe` in the executable directory or its immediate parent directory.
pub fn is_nsis_install_layout(exe_path: &Path) -> bool {
    let Some(exe_dir) = exe_path.parent() else {
        return false;
    };
    let has_uninstaller =
        |dir: &Path| dir.join("uninstall.exe").is_file() || dir.join("Uninstall.exe").is_file();
    if has_uninstaller(exe_dir) {
        return true;
    }
    exe_dir.parent().is_some_and(has_uninstaller)
}

/// Extract `plugins.updater.pubkey` from Tauri's plugin config map, if present and non-empty.
pub fn extract_updater_pubkey(
    plugins_config: &std::collections::HashMap<String, Value>,
) -> Option<String> {
    plugins_config
        .get("updater")
        .and_then(|v| v.get("pubkey"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

/// Resolve the active updater mode:
/// 1. Explicit `CONFLUA_TAURI_UPDATER_MODE` override (`tauri` / `bridge`) for dev & testing;
/// 2. `"tauri"` when a non-empty `plugins.updater.pubkey` is configured AND the binary is
///    running from an NSIS install layout (`uninstall.exe` present in exe dir or parent dir);
/// 3. `"bridge"` otherwise (portable ZIP layout or no signing pubkey configured).
pub fn resolve_updater_mode(
    override_env: Option<&str>,
    pubkey: Option<&str>,
    exe_path: &Path,
) -> UpdaterMode {
    if let Some(mode) = override_env.and_then(UpdaterMode::parse) {
        return mode;
    }
    let has_pubkey = pubkey.map(str::trim).is_some_and(|s| !s.is_empty());
    if has_pubkey && is_nsis_install_layout(exe_path) {
        UpdaterMode::Tauri
    } else {
        UpdaterMode::Bridge
    }
}

/// Execute the pre-install shutdown sequence for `prepare_update_install`:
/// 1. Mark close confirmed so window teardown does not trigger exit confirmation;
/// 2. Atomically set `shutdown_started` (idempotent; prevents crash dialogs when sidecar exits);
/// 3. Stop geometry debouncer and flush any pending geometry update;
/// 4. Call `POST /local/desktop/shutdown` with `notifyOffline: true`;
/// 5. Close sidecar stdin and wait for sidecar exit (killing on timeout).
///
/// Does NOT exit the Tauri shell itself — frontend invokes `update.install()` + `relaunch()` next.
pub fn run_prepare_update_install<FMark, FStopGeo, FShutdown, FStopSidecar>(
    shutdown_started: &AtomicBool,
    mark_confirmed: FMark,
    stop_and_flush_geometry: FStopGeo,
    post_shutdown_notify_offline: FShutdown,
    stop_sidecar: FStopSidecar,
) -> Result<(), String>
where
    FMark: FnOnce(),
    FStopGeo: FnOnce(),
    FShutdown: FnOnce() -> Result<(), String>,
    FStopSidecar: FnOnce(),
{
    mark_confirmed();
    if shutdown_started.swap(true, Ordering::SeqCst) {
        return Ok(());
    }

    stop_and_flush_geometry();
    if let Err(err) = post_shutdown_notify_offline() {
        eprintln!(
            "warning: prepare_update_install shutdown request failed ({err}); stopping sidecar"
        );
    }
    stop_sidecar();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(tag: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "conflua-updater-test-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn resolves_tauri_mode_for_nsis_install_with_pubkey() {
        let root = make_temp_dir("nsis");
        let exe = root.join("conflua.exe");
        fs::write(root.join("uninstall.exe"), b"").expect("write uninstall.exe");

        assert_eq!(
            resolve_updater_mode(None, Some("dW50cnVzdGVkIGNvbW1lbnQ="), &exe),
            UpdaterMode::Tauri
        );
        // Also detects uninstall.exe in parent directory.
        let nested_exe = root.join("bin").join("conflua.exe");
        assert_eq!(
            resolve_updater_mode(None, Some("dW50cnVzdGVkIGNvbW1lbnQ="), &nested_exe),
            UpdaterMode::Tauri
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn resolves_bridge_mode_for_portable_or_empty_pubkey() {
        let root = make_temp_dir("portable");
        let exe = root.join("conflua.exe");

        // Portable layout (no uninstall.exe), even with pubkey -> bridge.
        assert_eq!(
            resolve_updater_mode(None, Some("dW50cnVzdGVkIGNvbW1lbnQ="), &exe),
            UpdaterMode::Bridge
        );

        // Install layout with empty/whitespace pubkey -> bridge.
        fs::write(root.join("uninstall.exe"), b"").expect("write uninstall.exe");
        assert_eq!(resolve_updater_mode(None, None, &exe), UpdaterMode::Bridge);
        assert_eq!(
            resolve_updater_mode(None, Some("   "), &exe),
            UpdaterMode::Bridge
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn env_override_takes_precedence_over_layout_and_pubkey() {
        let root = make_temp_dir("override");
        let exe = root.join("conflua.exe");
        assert_eq!(
            resolve_updater_mode(Some("tauri"), None, &exe),
            UpdaterMode::Tauri
        );
        assert_eq!(
            resolve_updater_mode(Some("TAURI"), Some(""), &exe),
            UpdaterMode::Tauri
        );

        fs::write(root.join("uninstall.exe"), b"").expect("write uninstall.exe");
        assert_eq!(
            resolve_updater_mode(Some("bridge"), Some("pubkey"), &exe),
            UpdaterMode::Bridge
        );
        // Invalid override falls back to normal detection.
        assert_eq!(
            resolve_updater_mode(Some("invalid"), Some("pubkey"), &exe),
            UpdaterMode::Tauri
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn prepare_update_install_runs_steps_in_order_and_is_idempotent() {
        let shutdown_started = AtomicBool::new(false);
        let events: RefCell<Vec<&'static str>> = RefCell::new(Vec::new());

        let first = run_prepare_update_install(
            &shutdown_started,
            || events.borrow_mut().push("mark_confirmed"),
            || events.borrow_mut().push("stop_and_flush_geometry"),
            || {
                events.borrow_mut().push("post_shutdown_notify_offline");
                Ok(())
            },
            || events.borrow_mut().push("stop_sidecar"),
        );
        assert!(first.is_ok());
        assert!(shutdown_started.load(Ordering::SeqCst));
        assert_eq!(
            *events.borrow(),
            vec![
                "mark_confirmed",
                "stop_and_flush_geometry",
                "post_shutdown_notify_offline",
                "stop_sidecar",
            ]
        );

        // Second call is idempotent and does not re-run shutdown or sidecar stop.
        events.borrow_mut().clear();
        let second = run_prepare_update_install(
            &shutdown_started,
            || events.borrow_mut().push("mark_confirmed"),
            || events.borrow_mut().push("stop_and_flush_geometry"),
            || {
                events.borrow_mut().push("post_shutdown_notify_offline");
                Ok(())
            },
            || events.borrow_mut().push("stop_sidecar"),
        );
        assert!(second.is_ok());
        assert_eq!(*events.borrow(), vec!["mark_confirmed"]);
    }

    #[test]
    fn prepare_update_install_still_stops_sidecar_when_http_shutdown_errors() {
        let shutdown_started = AtomicBool::new(false);
        let events: RefCell<Vec<&'static str>> = RefCell::new(Vec::new());

        let res = run_prepare_update_install(
            &shutdown_started,
            || events.borrow_mut().push("mark_confirmed"),
            || events.borrow_mut().push("stop_and_flush_geometry"),
            || {
                events.borrow_mut().push("post_shutdown_err");
                Err("connection refused".to_string())
            },
            || events.borrow_mut().push("stop_sidecar"),
        );
        assert!(res.is_ok());
        assert_eq!(
            *events.borrow(),
            vec![
                "mark_confirmed",
                "stop_and_flush_geometry",
                "post_shutdown_err",
                "stop_sidecar",
            ]
        );
    }
}
