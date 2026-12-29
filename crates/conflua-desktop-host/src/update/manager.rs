use crate::events::{DesktopUiEventSink, APP_UPDATE_EVENT_NAME};
use crate::update::archive::extract_desktop_archive;
use crate::update::installer::{
    clear_last_update_error, detect_install_capability, launch_external_updater,
    open_file_location, read_last_update_error, InstallCapability,
};
use crate::update::operations;
use crate::update::release::{detect_desktop_target, DesktopPlatformTarget, ReleaseAssetCandidate};
use crate::update::state::{
    classify_check_error, classify_download_error, DesktopUpdateState, UpdateSnapshot, UpdateStatus,
};
use crate::update::transport::UpdateHttpTransport;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub const UPDATE_EVENT_NAME: &str = APP_UPDATE_EVENT_NAME;
pub const CHECK_COOLDOWN_SECONDS: i64 = 6 * 3600;
pub const PROGRESS_EMIT_INTERVAL_MS: u64 = 250;

pub type ExitTriggerFn = Arc<dyn Fn() + Send + Sync>;
pub type OpenLocationFn = Arc<dyn Fn(&Path) -> std::io::Result<()> + Send + Sync>;
pub type NowMsFn = Arc<dyn Fn() -> i64 + Send + Sync>;

struct Inner {
    user_root: PathBuf,
    updates_root: PathBuf,
    current_version: String,
    target: Option<DesktopPlatformTarget>,
    capability: InstallCapability,
    transport: Arc<dyn UpdateHttpTransport>,
    now_ms: NowMsFn,
    open_location: OpenLocationFn,
    shell_pid: Option<u32>,
    lock: Mutex<ManagerState>,
}

struct ManagerState {
    state: DesktopUpdateState,
    event_sink: Option<Arc<dyn DesktopUiEventSink>>,
    exit_trigger: Option<ExitTriggerFn>,
    closed: bool,
    cancel_flag: Arc<AtomicBool>,
}

/// Manages GitHub Release discovery, manual download, verification, and external apply on desktop.
#[derive(Clone)]
pub struct DesktopUpdateManager {
    inner: Arc<Inner>,
}

impl DesktopUpdateManager {
    pub fn new(
        user_root: impl AsRef<Path>,
        current_version: impl Into<String>,
        transport: Arc<dyn UpdateHttpTransport>,
    ) -> Self {
        Self::with_options(
            user_root,
            current_version,
            detect_desktop_target(None, None),
            detect_install_capability(false, None, None),
            transport,
            None,
            None,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_options(
        user_root: impl AsRef<Path>,
        current_version: impl Into<String>,
        target: Option<DesktopPlatformTarget>,
        install_capability: InstallCapability,
        transport: Arc<dyn UpdateHttpTransport>,
        now_ms: Option<NowMsFn>,
        open_location: Option<OpenLocationFn>,
        shell_pid: Option<u32>,
    ) -> Self {
        let root = user_root
            .as_ref()
            .canonicalize()
            .unwrap_or_else(|_| user_root.as_ref().to_path_buf());
        let updates_root = root.join("updates");
        let version_raw = current_version.into();
        let version = {
            let t = version_raw.trim();
            if t.is_empty() {
                env!("CARGO_PKG_VERSION").to_string()
            } else {
                t.to_string()
            }
        };

        let mut state = DesktopUpdateState::default();
        if let Some(persisted) = read_last_update_error(&updates_root, &version) {
            state.apply_persisted_error(
                persisted.error_code,
                persisted.message,
                persisted.failed_at,
            );
        }

        Self {
            inner: Arc::new(Inner {
                user_root: root,
                updates_root,
                current_version: version,
                target,
                capability: install_capability,
                transport,
                now_ms: now_ms
                    .unwrap_or_else(|| Arc::new(|| chrono::Utc::now().timestamp_millis())),
                open_location: open_location.unwrap_or_else(|| Arc::new(open_file_location)),
                shell_pid: shell_pid.filter(|&p| p > 0),
                lock: Mutex::new(ManagerState {
                    state,
                    event_sink: None,
                    exit_trigger: None,
                    closed: false,
                    cancel_flag: Arc::new(AtomicBool::new(false)),
                }),
            }),
        }
    }

    pub fn attach_event_sink(&self, sink: Option<Arc<dyn DesktopUiEventSink>>) {
        if let Ok(mut g) = self.inner.lock.lock() {
            g.event_sink = sink;
        }
    }

    pub fn set_exit_trigger(&self, trigger: Option<ExitTriggerFn>) {
        if let Ok(mut g) = self.inner.lock.lock() {
            g.exit_trigger = trigger;
        }
    }

    pub fn close(&self) {
        if let Ok(mut g) = self.inner.lock.lock() {
            g.closed = true;
            g.event_sink = None;
            g.cancel_flag.store(true, Ordering::SeqCst);
        }
    }

    pub fn cleanup_stale_downloads(&self) {
        operations::cleanup_stale_update_files(
            &self.inner.updates_root,
            &self.inner.current_version,
            self.inner.capability.install_root.as_deref(),
        );
    }

    pub fn get_state(&self) -> UpdateSnapshot {
        let g = self.inner.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.snapshot_locked(&g)
    }

    pub fn check_for_update(&self, manual: bool) -> UpdateSnapshot {
        let (snapshot, generation_and_target) = {
            let mut g = self.inner.lock.lock().unwrap_or_else(|e| e.into_inner());
            if g.closed || g.state.is_busy() {
                return self.snapshot_locked(&g);
            }
            let Some(target) = self.inner.target else {
                g.state.set_error(
                    "unsupported_platform",
                    "Current desktop platform is not supported for updates.",
                );
                let snap = self.snapshot_locked(&g);
                drop(g);
                self.emit_snapshot(&snap);
                return snap;
            };
            if !manual
                && (g.state.persisted_apply_error
                    || g.state
                        .within_cooldown((self.inner.now_ms)(), CHECK_COOLDOWN_SECONDS))
            {
                return self.snapshot_locked(&g);
            }
            if manual {
                clear_last_update_error(&self.inner.updates_root);
            }
            let gen = g.state.begin_check();
            (self.snapshot_locked(&g), Some((gen, target)))
        };

        self.emit_snapshot(&snapshot);
        if let Some((generation, target)) = generation_and_target {
            let mgr = self.clone();
            if let Err(err) = thread::Builder::new()
                .name("conflua-desktop-update-check".to_string())
                .spawn(move || mgr.run_check(generation, target))
            {
                tracing::error!(error = %err, "failed to spawn desktop update check thread");
                let now = (self.inner.now_ms)();
                self.commit_generation(generation, None, |state| {
                    state.mark_check_error(
                        now,
                        "check_failed".to_string(),
                        format!("Failed to start update check: {err}"),
                    );
                });
                return self.get_state();
            }
        }
        snapshot
    }

    pub fn download_update(&self) -> UpdateSnapshot {
        let (early_snap, cached_probe, start_job) = {
            let mut g = self.inner.lock.lock().unwrap_or_else(|e| e.into_inner());
            if g.closed || g.state.is_download_busy() {
                return self.snapshot_locked(&g);
            }
            let (target, candidate) = match (self.inner.target, g.state.candidate.clone()) {
                (Some(t), Some(c)) => (t, c),
                _ => {
                    g.state
                        .set_error("no_update_available", "No available update to download.");
                    let snap = self.snapshot_locked(&g);
                    drop(g);
                    self.emit_snapshot(&snap);
                    return snap;
                }
            };
            if let Some(cached_path) = g.state.downloaded_path.clone() {
                let expected = candidate
                    .expected_sha256
                    .clone()
                    .or_else(|| g.state.downloaded_sha256.clone());
                (None, Some((cached_path, candidate, target, expected)), None)
            } else {
                let (snap, job) = self.start_download_locked(&mut g, candidate, target);
                (Some(snap), None, Some(job))
            }
        };

        if let Some((cached_path, candidate, target, expected)) = cached_probe {
            let is_valid = operations::revalidate_or_discard_cached_archive(
                &cached_path,
                &candidate,
                target,
                expected.as_deref(),
            );
            let (snap, job) = {
                let mut g = self.inner.lock.lock().unwrap_or_else(|e| e.into_inner());
                if g.closed || g.state.is_download_busy() {
                    return self.snapshot_locked(&g);
                }
                match (self.inner.target, g.state.candidate.clone()) {
                    (Some(next_target), Some(next_cand)) => {
                        if g.state
                            .try_use_cached_download(&cached_path, &candidate, is_valid)
                        {
                            (self.snapshot_locked(&g), None)
                        } else {
                            let (s, j) = self.start_download_locked(&mut g, next_cand, next_target);
                            (s, Some(j))
                        }
                    }
                    _ => {
                        g.state
                            .set_error("no_update_available", "No available update to download.");
                        (self.snapshot_locked(&g), None)
                    }
                }
            };
            self.emit_snapshot(&snap);
            if let Some((gen, cand, tgt, cancel)) = job {
                if let Some(failed) = self.spawn_download_worker(gen, cand, tgt, cancel) {
                    return failed;
                }
            }
            return snap;
        }

        let snap = early_snap.unwrap();
        self.emit_snapshot(&snap);
        if let Some((gen, cand, tgt, cancel)) = start_job {
            if let Some(failed) = self.spawn_download_worker(gen, cand, tgt, cancel) {
                return failed;
            }
        }
        snap
    }

    pub fn cancel_download(&self) -> UpdateSnapshot {
        let snap = {
            let mut g = self.inner.lock.lock().unwrap_or_else(|e| e.into_inner());
            if !matches!(
                g.state.status,
                UpdateStatus::Downloading | UpdateStatus::Verifying
            ) {
                return self.snapshot_locked(&g);
            }
            g.cancel_flag.store(true, Ordering::SeqCst);
            g.state.cancel_download();
            self.snapshot_locked(&g)
        };
        self.emit_snapshot(&snap);
        snap
    }

    pub fn open_download_location(&self) -> serde_json::Value {
        let target = {
            let g = self.inner.lock.lock().unwrap_or_else(|e| e.into_inner());
            g.state.downloaded_path.clone()
        };
        let Some(path) = target.filter(|p| p.exists()) else {
            return serde_json::json!({"ok": false, "error": "download_missing"});
        };
        match (self.inner.open_location)(&path) {
            Ok(()) => serde_json::json!({"ok": true, "path": path.to_string_lossy()}),
            Err(err) => {
                serde_json::json!({"ok": false, "error": "open_location_failed", "message": err.to_string()})
            }
        }
    }

    pub fn install_update(&self) -> UpdateSnapshot {
        let (snapshot, job) = {
            let mut g = self.inner.lock.lock().unwrap_or_else(|e| e.into_inner());
            if g.closed || g.state.status == UpdateStatus::Installing {
                return self.snapshot_locked(&g);
            }
            let candidate = g.state.candidate.clone();
            let archive_path = g.state.downloaded_path.clone();
            let downloaded_sha = g.state.downloaded_sha256.clone();
            let exit_trigger = g.exit_trigger.clone();
            let early_error = g
                .state
                .begin_install(self.inner.target, &self.inner.capability);
            let snap = self.snapshot_locked(&g);
            if early_error.is_some() {
                (snap, None)
            } else {
                (
                    snap,
                    Some((
                        candidate.unwrap(),
                        self.inner.target.unwrap(),
                        archive_path.unwrap(),
                        downloaded_sha,
                        self.inner.capability.install_root.clone().unwrap(),
                        exit_trigger,
                    )),
                )
            }
        };

        self.emit_snapshot(&snapshot);
        let Some((candidate, target, archive_path, downloaded_sha, install_root, exit_trigger)) =
            job
        else {
            return snapshot;
        };

        let staged = match operations::verify_and_stage_archive(
            &archive_path,
            &candidate,
            downloaded_sha.as_deref(),
            target,
            &install_root,
            extract_desktop_archive,
        ) {
            Ok(pair) => pair,
            Err(err) => {
                let failed = {
                    let mut g = self.inner.lock.lock().unwrap_or_else(|e| e.into_inner());
                    g.state.fail_install_verification(&err);
                    self.snapshot_locked(&g)
                };
                self.emit_snapshot(&failed);
                return failed;
            }
        };

        let (stage_dir, staged_root) = staged;
        if self.is_closed() {
            let _ = std::fs::remove_dir_all(&stage_dir);
            return self.get_state();
        }

        let extra_pids: Vec<u32> = self.inner.shell_pid.into_iter().collect();
        let version_dir = archive_path.parent().unwrap_or(&self.inner.updates_root);
        let log_file = self.inner.user_root.join("logs").join("updater.log");
        if let Err(err) = launch_external_updater(
            &self.inner.updates_root,
            &log_file,
            &candidate.version,
            target,
            &install_root,
            &staged_root,
            version_dir,
            Some(&stage_dir),
            &extra_pids,
        ) {
            let _ = std::fs::remove_dir_all(&stage_dir);
            let failed = {
                let mut g = self.inner.lock.lock().unwrap_or_else(|e| e.into_inner());
                g.state.set_error("install_failed", err.to_string());
                self.snapshot_locked(&g)
            };
            self.emit_snapshot(&failed);
            return failed;
        }

        if let Some(trigger) = exit_trigger {
            let _ = thread::Builder::new()
                .name("conflua-desktop-update-exit".to_string())
                .spawn(move || trigger());
        }
        snapshot
    }

    fn start_download_locked(
        &self,
        g: &mut ManagerState,
        candidate: ReleaseAssetCandidate,
        target: DesktopPlatformTarget,
    ) -> (
        UpdateSnapshot,
        (
            u64,
            ReleaseAssetCandidate,
            DesktopPlatformTarget,
            Arc<AtomicBool>,
        ),
    ) {
        let gen = g.state.begin_download(&candidate);
        let cancel = Arc::new(AtomicBool::new(false));
        g.cancel_flag = Arc::clone(&cancel);
        (self.snapshot_locked(g), (gen, candidate, target, cancel))
    }

    fn spawn_download_worker(
        &self,
        generation: u64,
        candidate: ReleaseAssetCandidate,
        target: DesktopPlatformTarget,
        cancel_flag: Arc<AtomicBool>,
    ) -> Option<UpdateSnapshot> {
        let mgr = self.clone();
        if let Err(err) = thread::Builder::new()
            .name("conflua-desktop-update-download".to_string())
            .spawn(move || mgr.run_download(generation, candidate, target, cancel_flag))
        {
            tracing::error!(error = %err, "failed to spawn desktop update download thread");
            self.commit_generation(generation, None, |state| {
                state.set_error(
                    "download_failed",
                    format!("Failed to start update download: {err}"),
                );
            });
            return Some(self.get_state());
        }
        None
    }

    fn run_check(&self, generation: u64, target: DesktopPlatformTarget) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            operations::fetch_and_probe_latest(
                target,
                self.inner.transport.as_ref(),
                &self.inner.current_version,
                &self.inner.updates_root,
            )
        }));
        match outcome {
            Ok(Ok((candidate, is_newer, cached_ready))) => {
                tracing::info!(
                    current_version = %self.inner.current_version,
                    latest_version = candidate.as_ref().map(|c| c.version.as_str()).unwrap_or(""),
                    is_newer,
                    "desktop update check completed"
                );
                let now = (self.inner.now_ms)();
                self.commit_generation(generation, None, |state| {
                    state.apply_check_result(now, candidate, is_newer, cached_ready);
                });
            }
            Ok(Err(err)) => {
                let (code, msg) = classify_check_error(&err);
                tracing::warn!(
                    error_code = code,
                    error = %msg,
                    "failed to check GitHub Releases for desktop update"
                );
                let now = (self.inner.now_ms)();
                self.commit_generation(generation, None, |state| {
                    state.mark_check_error(now, code.to_string(), msg);
                });
            }
            Err(payload) => {
                let panic_msg = panic_payload_message(payload.as_ref());
                tracing::error!(
                    panic = %panic_msg,
                    "desktop update check worker panicked"
                );
                let now = (self.inner.now_ms)();
                self.commit_generation(generation, None, |state| {
                    state.mark_check_error(
                        now,
                        "check_failed".to_string(),
                        format!("Unexpected error while checking for updates: {panic_msg}"),
                    );
                });
            }
        }
    }

    fn run_download(
        &self,
        generation: u64,
        candidate: ReleaseAssetCandidate,
        target: DesktopPlatformTarget,
        cancel_flag: Arc<AtomicBool>,
    ) {
        let cancel_check = || cancel_flag.load(Ordering::SeqCst) || self.is_closed();
        let on_progress = |dl: u64, tot: Option<u64>| {
            self.commit_generation(generation, Some(&cancel_flag), |state| {
                state.apply_progress(dl, tot);
            });
        };
        let on_verifying = |dl: u64, tot: Option<u64>| {
            self.commit_generation(generation, Some(&cancel_flag), |state| {
                state.apply_verifying(dl, tot);
            });
        };
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            operations::download_and_verify_archive(
                &self.inner.updates_root,
                &candidate,
                target,
                self.inner.transport.as_ref(),
                &self.inner.current_version,
                &cancel_check,
                &on_progress,
                &on_verifying,
                Duration::from_millis(PROGRESS_EMIT_INTERVAL_MS),
            )
        }));
        match outcome {
            Ok(Ok(Some(archive))) => {
                tracing::info!(
                    version = %candidate.version,
                    asset = %candidate.asset_name,
                    size = archive.size,
                    "desktop update archive downloaded and verified"
                );
                self.commit_generation(generation, Some(&cancel_flag), |state| {
                    state.apply_download_ready(
                        &candidate,
                        archive.path,
                        archive.size,
                        archive.actual_sha256,
                        archive.resolved_expected_sha256,
                    );
                });
            }
            Ok(Ok(None)) => {}
            Ok(Err(err)) => {
                let (code, msg) = classify_download_error(&err);
                tracing::warn!(
                    version = %candidate.version,
                    asset = %candidate.asset_name,
                    error_code = code,
                    error = %msg,
                    "desktop update download failed"
                );
                self.commit_generation(generation, Some(&cancel_flag), |state| {
                    state.set_error(code, msg);
                });
            }
            Err(payload) => {
                let panic_msg = panic_payload_message(payload.as_ref());
                tracing::error!(
                    version = %candidate.version,
                    asset = %candidate.asset_name,
                    panic = %panic_msg,
                    "desktop update download worker panicked"
                );
                self.commit_generation(generation, Some(&cancel_flag), |state| {
                    state.set_error(
                        "download_failed",
                        format!("Unexpected error while downloading update: {panic_msg}"),
                    );
                });
            }
        }
    }

    fn commit_generation(
        &self,
        generation: u64,
        cancel_flag: Option<&Arc<AtomicBool>>,
        apply: impl FnOnce(&mut DesktopUpdateState),
    ) {
        let snap = {
            let mut g = self.inner.lock.lock().unwrap_or_else(|e| e.into_inner());
            if g.closed
                || generation != g.state.generation
                || cancel_flag.is_some_and(|f| f.load(Ordering::SeqCst))
            {
                return;
            }
            apply(&mut g.state);
            self.snapshot_locked(&g)
        };
        self.emit_snapshot(&snap);
    }

    fn is_closed(&self) -> bool {
        self.inner.lock.lock().map(|g| g.closed).unwrap_or(true)
    }

    fn snapshot_locked(&self, g: &ManagerState) -> UpdateSnapshot {
        g.state.snapshot(
            &self.inner.current_version,
            self.inner.capability.can_apply_in_place,
        )
    }

    fn emit_snapshot(&self, snapshot: &UpdateSnapshot) {
        let sink = {
            let Ok(g) = self.inner.lock.lock() else {
                return;
            };
            if g.closed {
                return;
            }
            g.event_sink.clone()
        };
        if let Some(sink) = sink {
            if let Ok(value) = serde_json::to_value(snapshot) {
                sink.publish(UPDATE_EVENT_NAME, value);
            }
        }
    }
}

fn panic_payload_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}
