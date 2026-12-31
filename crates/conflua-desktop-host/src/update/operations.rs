use crate::update::archive::{
    compute_file_sha256, validate_desktop_archive, ArchiveVerificationError,
};
use crate::update::release::{
    is_newer_version, is_trusted_github_url, parse_semver, DesktopPlatformTarget,
    ReleaseAssetCandidate,
};
use crate::update::transport::{
    download_archive_stream, fetch_latest_candidate, fetch_sha256, TransportError,
    UpdateHttpTransport, DOWNLOAD_RETRY_DELAY_MS, DOWNLOAD_STREAM_MAX_ATTEMPTS,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadedArchive {
    pub path: PathBuf,
    pub size: u64,
    pub actual_sha256: String,
    pub resolved_expected_sha256: Option<String>,
}

pub fn cleanup_stale_update_files(
    updates_root: &Path,
    current_version: &str,
    install_root: Option<&Path>,
) {
    if let Ok(entries) = fs::read_dir(updates_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_file() && name.starts_with("apply-update-") {
                let _ = fs::remove_file(&path);
                continue;
            }
            if path.is_dir()
                && parse_semver(&name).is_some()
                && !is_newer_version(&name, current_version)
            {
                let _ = fs::remove_dir_all(&path);
            }
        }
    }
    if let Some(parent) = install_root.and_then(Path::parent) {
        if let Ok(entries) = fs::read_dir(parent) {
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if path.is_dir() && name.starts_with(".conflua-update-stage-") {
                    let _ = fs::remove_dir_all(&path);
                }
            }
        }
    }
}

pub fn is_cached_archive_valid(
    archive_path: &Path,
    candidate: &ReleaseAssetCandidate,
    target: DesktopPlatformTarget,
    expected_sha256: Option<&str>,
) -> bool {
    let resolved_sha = expected_sha256.or(candidate.expected_sha256.as_deref());
    if resolved_sha.is_none() && candidate.sha256_url.is_some() {
        return false;
    }
    if let Some(expected_size) = candidate.asset_size {
        let Ok(meta) = fs::metadata(archive_path) else {
            return false;
        };
        if meta.len() != expected_size {
            return false;
        }
    }
    if let Some(expected) = resolved_sha {
        let Ok(actual) = compute_file_sha256(archive_path) else {
            return false;
        };
        if actual != expected {
            return false;
        }
    }
    validate_desktop_archive(archive_path, target).is_ok()
}

#[allow(clippy::too_many_arguments)]
pub fn download_and_verify_archive(
    updates_root: &Path,
    candidate: &ReleaseAssetCandidate,
    target: DesktopPlatformTarget,
    transport: &dyn UpdateHttpTransport,
    current_version: &str,
    cancel_check: &dyn Fn() -> bool,
    on_progress: &dyn Fn(u64, Option<u64>),
    on_verifying: &dyn Fn(u64, Option<u64>),
    progress_interval: Duration,
) -> Result<Option<DownloadedArchive>, TransportError> {
    let version_dir = updates_root.join(&candidate.version);
    let part_path = version_dir.join(format!("{}.part", candidate.asset_name));
    let final_path = version_dir.join(&candidate.asset_name);

    let res = (|| -> Result<Option<DownloadedArchive>, TransportError> {
        if !is_trusted_github_url(&candidate.download_url) {
            return Err(TransportError::UntrustedUrl(candidate.download_url.clone()));
        }
        fs::create_dir_all(&version_dir)?;
        let _ = fs::remove_file(&part_path);

        let mut expected_sha256 = candidate.expected_sha256.clone();
        if expected_sha256.is_none() {
            if let Some(sha_url) = candidate.sha256_url.as_deref() {
                expected_sha256 = Some(fetch_sha256(transport, sha_url, current_version)?);
            }
        }

        let Some((downloaded, actual_sha256, total)) = download_archive_stream(
            transport,
            &candidate.download_url,
            &part_path,
            current_version,
            candidate.asset_size,
            cancel_check,
            on_progress,
            progress_interval,
            DOWNLOAD_STREAM_MAX_ATTEMPTS,
            Duration::from_millis(DOWNLOAD_RETRY_DELAY_MS),
        )?
        else {
            return Ok(None);
        };

        on_verifying(downloaded, total);

        if let Some(exp_size) = candidate.asset_size {
            if downloaded != exp_size {
                return Err(TransportError::Verification(ArchiveVerificationError::new(
                    format!(
                        "Downloaded archive size ({downloaded} bytes) does not match release metadata ({exp_size} bytes)"
                    ),
                )));
            }
        }
        if let Some(exp_sha) = expected_sha256.as_deref() {
            if actual_sha256 != exp_sha {
                return Err(TransportError::Verification(ArchiveVerificationError::new(
                    "Downloaded archive SHA-256 verification failed",
                )));
            }
        }

        validate_desktop_archive(&part_path, target)?;
        fs::rename(&part_path, &final_path)?;
        Ok(Some(DownloadedArchive {
            path: final_path,
            size: downloaded,
            actual_sha256,
            resolved_expected_sha256: expected_sha256,
        }))
    })();

    if res.is_err() {
        let _ = fs::remove_file(&part_path);
    }
    res
}

pub type CachedReadyTuple = (PathBuf, u64, Option<String>);

pub fn probe_cached_candidate(
    updates_root: &Path,
    candidate: Option<&ReleaseAssetCandidate>,
    current_version: &str,
    target: DesktopPlatformTarget,
) -> (bool, Option<CachedReadyTuple>) {
    let Some(cand) = candidate else {
        return (false, None);
    };
    if !is_newer_version(&cand.version, current_version) {
        return (false, None);
    }
    let cached = updates_root.join(&cand.version).join(&cand.asset_name);
    if cached.is_file() && is_cached_archive_valid(&cached, cand, target, None) {
        if let Ok(meta) = fs::metadata(&cached) {
            return (
                true,
                Some((cached, meta.len(), cand.expected_sha256.clone())),
            );
        }
    }
    (true, None)
}

pub fn fetch_and_probe_latest(
    target: DesktopPlatformTarget,
    transport: &dyn UpdateHttpTransport,
    current_version: &str,
    updates_root: &Path,
) -> Result<
    (
        Option<ReleaseAssetCandidate>,
        bool,
        Option<CachedReadyTuple>,
    ),
    TransportError,
> {
    let candidate = fetch_latest_candidate(transport, target, current_version)?;
    let (is_newer, cached_ready) =
        probe_cached_candidate(updates_root, candidate.as_ref(), current_version, target);
    Ok((candidate, is_newer, cached_ready))
}

pub fn revalidate_or_discard_cached_archive(
    cached_path: &Path,
    candidate: &ReleaseAssetCandidate,
    target: DesktopPlatformTarget,
    expected_sha256: Option<&str>,
) -> bool {
    let is_valid = cached_path.is_file()
        && is_cached_archive_valid(cached_path, candidate, target, expected_sha256);
    if !is_valid {
        let _ = fs::remove_file(cached_path);
    }
    is_valid
}

pub fn verify_and_stage_archive<F>(
    archive_path: &Path,
    candidate: &ReleaseAssetCandidate,
    downloaded_sha256: Option<&str>,
    target: DesktopPlatformTarget,
    install_root: &Path,
    extract_fn: F,
) -> Result<(PathBuf, PathBuf), ArchiveVerificationError>
where
    F: FnOnce(&Path, &Path, DesktopPlatformTarget) -> Result<PathBuf, ArchiveVerificationError>,
{
    let expected_sha = candidate.expected_sha256.as_deref().or(downloaded_sha256);
    if expected_sha.is_none() && candidate.sha256_url.is_some() {
        return Err(ArchiveVerificationError::new(
            "Missing expected SHA-256 checksum for update package",
        ));
    }
    if let Some(exp) = expected_sha {
        let actual = compute_file_sha256(archive_path).map_err(|_| {
            ArchiveVerificationError::new("Downloaded archive SHA-256 verification failed")
        })?;
        if actual != exp {
            return Err(ArchiveVerificationError::new(
                "Downloaded archive SHA-256 verification failed",
            ));
        }
    }
    let parent = install_root.parent().unwrap_or(install_root);
    let stage_dir = parent.join(format!(
        ".conflua-update-stage-{}-{}",
        candidate.version,
        std::process::id()
    ));
    match extract_fn(archive_path, &stage_dir, target) {
        Ok(staged_root) => Ok((stage_dir, staged_root)),
        Err(err) => {
            let _ = fs::remove_dir_all(&stage_dir);
            Err(err)
        }
    }
}
