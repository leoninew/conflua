use crate::update::archive::ArchiveVerificationError;
use crate::update::installer::InstallCapability;
use crate::update::release::{DesktopPlatformTarget, ReleaseAssetCandidate};
use crate::update::transport::TransportError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Verifying,
    ReadyToInstall,
    Installing,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSnapshot {
    pub platform: String,
    pub status: UpdateStatus,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub release_tag: Option<String>,
    pub release_name: Option<String>,
    pub release_url: Option<String>,
    pub release_notes: Option<String>,
    pub published_at: Option<String>,
    pub asset_name: Option<String>,
    pub asset_size: Option<u64>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub progress: Option<u32>,
    pub downloaded_path: Option<String>,
    pub can_apply_in_place: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub managed_by_shell: Option<bool>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub checked_at: Option<i64>,
}

impl UpdateSnapshot {
    pub fn shell_managed(current_version: impl Into<String>) -> Self {
        Self {
            platform: "desktop".to_string(),
            status: UpdateStatus::Idle,
            current_version: current_version.into(),
            latest_version: None,
            release_tag: None,
            release_name: None,
            release_url: None,
            release_notes: None,
            published_at: None,
            asset_name: None,
            asset_size: None,
            downloaded_bytes: 0,
            total_bytes: None,
            progress: None,
            downloaded_path: None,
            can_apply_in_place: false,
            managed_by_shell: Some(true),
            error_code: None,
            error_message: None,
            checked_at: None,
        }
    }
}

/// Mutable state machine guarded by `DesktopUpdateManager`'s mutex.
#[derive(Debug, Default)]
pub struct DesktopUpdateState {
    pub candidate: Option<ReleaseAssetCandidate>,
    pub downloaded_path: Option<PathBuf>,
    pub downloaded_sha256: Option<String>,
    pub status: UpdateStatus,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub progress: Option<u32>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub checked_at: Option<i64>,
    pub generation: u64,
    pub persisted_apply_error: bool,
}

impl DesktopUpdateState {
    pub fn snapshot(&self, current_version: &str, can_apply_in_place: bool) -> UpdateSnapshot {
        let cand = self.candidate.as_ref();
        UpdateSnapshot {
            platform: "desktop".to_string(),
            status: self.status,
            current_version: current_version.to_string(),
            latest_version: cand.map(|c| c.version.clone()),
            release_tag: cand.map(|c| c.release_tag.clone()),
            release_name: cand.map(|c| c.release_name.clone()),
            release_url: cand.map(|c| c.release_url.clone()),
            release_notes: cand.and_then(|c| c.release_notes.clone()),
            published_at: cand.and_then(|c| c.published_at.clone()),
            asset_name: cand.map(|c| c.asset_name.clone()),
            asset_size: cand.and_then(|c| c.asset_size),
            downloaded_bytes: self.downloaded_bytes,
            total_bytes: self.total_bytes,
            progress: self.progress,
            downloaded_path: self
                .downloaded_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            can_apply_in_place,
            managed_by_shell: None,
            error_code: self.error_code.clone(),
            error_message: self.error_message.clone(),
            checked_at: self.checked_at,
        }
    }

    pub fn mark_ready_to_install(&mut self, path: PathBuf, size: u64, sha256: Option<String>) {
        self.downloaded_path = Some(path);
        self.downloaded_sha256 = sha256;
        self.downloaded_bytes = size;
        self.total_bytes = Some(size);
        self.progress = Some(100);
        self.status = UpdateStatus::ReadyToInstall;
        self.error_code = None;
        self.error_message = None;
    }

    pub fn set_error(&mut self, code: impl Into<String>, message: impl Into<String>) {
        self.status = UpdateStatus::Error;
        self.error_code = Some(code.into());
        self.error_message = Some(message.into());
    }

    pub fn apply_persisted_error(&mut self, code: String, message: String, failed_at: Option<i64>) {
        self.status = UpdateStatus::Error;
        self.error_code = Some(code);
        self.error_message = Some(message);
        self.checked_at = failed_at;
        self.persisted_apply_error = true;
    }

    pub fn begin_check(&mut self) -> u64 {
        self.generation += 1;
        self.status = UpdateStatus::Checking;
        self.error_code = None;
        self.error_message = None;
        self.persisted_apply_error = false;
        self.generation
    }

    pub fn begin_download(&mut self, candidate: &ReleaseAssetCandidate) -> u64 {
        self.generation += 1;
        self.status = UpdateStatus::Downloading;
        self.downloaded_bytes = 0;
        self.total_bytes = candidate.asset_size;
        self.progress = candidate.asset_size.map(|_| 0);
        self.error_code = None;
        self.error_message = None;
        self.persisted_apply_error = false;
        self.generation
    }

    pub fn cancel_download(&mut self) {
        self.generation += 1;
        self.status = if self.candidate.is_some() {
            UpdateStatus::Available
        } else {
            UpdateStatus::Idle
        };
        self.downloaded_bytes = 0;
        self.total_bytes = self.candidate.as_ref().and_then(|c| c.asset_size);
        self.progress = None;
        self.error_code = None;
        self.error_message = None;
    }

    pub fn apply_check_result(
        &mut self,
        now_ms: i64,
        candidate: Option<ReleaseAssetCandidate>,
        is_newer: bool,
        cached_ready: Option<(PathBuf, u64, Option<String>)>,
    ) {
        self.checked_at = Some(now_ms);
        self.error_code = None;
        self.error_message = None;
        self.candidate = candidate;
        if self.candidate.is_none() || !is_newer {
            self.downloaded_path = None;
            self.downloaded_sha256 = None;
            self.downloaded_bytes = 0;
            self.total_bytes = None;
            self.progress = None;
            self.status = UpdateStatus::UpToDate;
            return;
        }
        if let Some((path, size, sha)) = cached_ready {
            self.mark_ready_to_install(path, size, sha);
            return;
        }
        self.downloaded_path = None;
        self.downloaded_sha256 = None;
        self.downloaded_bytes = 0;
        self.total_bytes = self.candidate.as_ref().and_then(|c| c.asset_size);
        self.progress = None;
        self.status = UpdateStatus::Available;
    }

    pub fn apply_download_ready(
        &mut self,
        candidate: &ReleaseAssetCandidate,
        path: PathBuf,
        size: u64,
        actual_sha256: String,
        resolved_expected_sha256: Option<String>,
    ) {
        if self.candidate.as_ref() == Some(candidate) {
            if let (Some(expected), Some(ref mut current)) =
                (resolved_expected_sha256, self.candidate.as_mut())
            {
                if current.expected_sha256.is_none() {
                    current.expected_sha256 = Some(expected);
                }
            }
        }
        self.mark_ready_to_install(path, size, Some(actual_sha256));
    }

    pub fn apply_progress(&mut self, downloaded: u64, total: Option<u64>) {
        self.downloaded_bytes = downloaded;
        self.total_bytes = total;
        self.progress = total
            .filter(|&t| t > 0)
            .map(|t| ((downloaded.saturating_mul(100)) / t).min(100) as u32);
    }

    pub fn apply_verifying(&mut self, downloaded: u64, total: Option<u64>) {
        self.status = UpdateStatus::Verifying;
        self.downloaded_bytes = downloaded;
        self.total_bytes = total.or(Some(downloaded));
        self.progress = Some(100);
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self.status,
            UpdateStatus::Checking
                | UpdateStatus::Downloading
                | UpdateStatus::Verifying
                | UpdateStatus::Installing
        )
    }

    pub fn is_download_busy(&self) -> bool {
        matches!(
            self.status,
            UpdateStatus::Downloading | UpdateStatus::Verifying | UpdateStatus::Installing
        )
    }

    pub fn within_cooldown(&self, now_ms: i64, cooldown_seconds: i64) -> bool {
        let Some(checked_at) = self.checked_at else {
            return false;
        };
        matches!(
            self.status,
            UpdateStatus::UpToDate | UpdateStatus::Available | UpdateStatus::ReadyToInstall
        ) && (now_ms - checked_at) < cooldown_seconds * 1000
    }

    pub fn begin_install(
        &mut self,
        target: Option<DesktopPlatformTarget>,
        capability: &InstallCapability,
    ) -> Option<(String, String)> {
        let has_file = self.downloaded_path.as_deref().is_some_and(Path::is_file);
        if self.candidate.is_none() || target.is_none() || !has_file {
            let err = (
                "download_missing".to_string(),
                "Update package is missing. Please download again.".to_string(),
            );
            self.set_error(&err.0, &err.1);
            return Some(err);
        }
        if !capability.can_apply_in_place || capability.install_root.is_none() {
            let err = (
                capability
                    .reason
                    .clone()
                    .unwrap_or_else(|| "manual_install_required".to_string()),
                "Automatic replacement is unavailable for this installation directory. Open the downloaded package to update manually.".to_string(),
            );
            self.set_error(&err.0, &err.1);
            return Some(err);
        }
        self.status = UpdateStatus::Installing;
        self.error_code = None;
        self.error_message = None;
        self.persisted_apply_error = false;
        None
    }

    pub fn clear_downloaded_if(&mut self, path: &Path) {
        if self.downloaded_path.as_deref() == Some(path) {
            self.downloaded_path = None;
            self.downloaded_sha256 = None;
        }
    }

    pub fn try_use_cached_download(
        &mut self,
        cached_path: &Path,
        cached_candidate: &ReleaseAssetCandidate,
        is_valid: bool,
    ) -> bool {
        if is_valid
            && self.downloaded_path.as_deref() == Some(cached_path)
            && self.candidate.as_ref() == Some(cached_candidate)
        {
            if let Ok(meta) = std::fs::metadata(cached_path) {
                let sha = self.downloaded_sha256.clone();
                self.mark_ready_to_install(cached_path.to_path_buf(), meta.len(), sha);
                return true;
            }
        }
        self.clear_downloaded_if(cached_path);
        false
    }

    pub fn mark_check_error(&mut self, now_ms: i64, code: String, message: String) {
        self.checked_at = Some(now_ms);
        self.set_error(code, message);
    }

    pub fn fail_install_verification(&mut self, err: &ArchiveVerificationError) {
        self.downloaded_path = None;
        self.downloaded_sha256 = None;
        self.set_error("verification_failed", &err.0);
    }
}

pub fn classify_check_error(err: &TransportError) -> (&'static str, String) {
    match err {
        TransportError::HttpStatus { status, .. } => {
            let code = if matches!(status, 403 | 429) {
                "rate_limited"
            } else {
                "http_error"
            };
            (code, format!("GitHub API returned HTTP {status}"))
        }
        TransportError::Timeout => ("timeout", "Timed out checking GitHub Releases.".to_string()),
        other => ("network_error", other.to_string()),
    }
}

pub fn classify_download_error(err: &TransportError) -> (&'static str, String) {
    match err {
        TransportError::HttpStatus { status, .. } => {
            let code = if matches!(status, 403 | 429) {
                "rate_limited"
            } else {
                "http_error"
            };
            (code, format!("Download failed with HTTP {status}"))
        }
        TransportError::Timeout => (
            "timeout",
            "Timed out downloading update package.".to_string(),
        ),
        TransportError::IncompleteDownload { .. } => ("download_interrupted", err.to_string()),
        TransportError::TransientNetwork(_) => ("network_error", err.to_string()),
        TransportError::Verification(v) => ("verification_failed", v.0.clone()),
        other => ("download_failed", other.to_string()),
    }
}
