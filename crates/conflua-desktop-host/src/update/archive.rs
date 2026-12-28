use crate::update::release::{DesktopPlatformTarget, DesktopSystem};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use thiserror::Error;
use zip::ZipArchive;

pub const DOWNLOAD_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct ArchiveVerificationError(pub String);

impl ArchiveVerificationError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self(msg.into())
    }
}

pub fn compute_file_sha256(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; DOWNLOAD_CHUNK_BYTES];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn has_windows_drive_prefix(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn normalize_zip_entry_name(raw_name: &str) -> Result<String, ArchiveVerificationError> {
    let normalized = raw_name.replace('\\', "/");
    if normalized.starts_with('/') || has_windows_drive_prefix(&normalized) {
        return Err(ArchiveVerificationError::new(format!(
            "Unsafe absolute path in ZIP archive: {raw_name}"
        )));
    }
    let mut clean_parts = Vec::new();
    for part in normalized.split('/') {
        if part == ".." {
            return Err(ArchiveVerificationError::new(format!(
                "Unsafe traversal path in ZIP archive: {raw_name}"
            )));
        }
        if !part.is_empty() && part != "." {
            clean_parts.push(part);
        }
    }
    Ok(clean_parts.join("/"))
}

/// Verify ZIP integrity, path safety, and target platform layout (with anti-mix protection).
pub fn validate_desktop_archive(
    archive_path: &Path,
    target: DesktopPlatformTarget,
) -> Result<(), ArchiveVerificationError> {
    if !archive_path.is_file() {
        return Err(ArchiveVerificationError::new(
            "Downloaded archive does not exist",
        ));
    }
    let file = File::open(archive_path)
        .map_err(|_| ArchiveVerificationError::new("Downloaded file is not a valid ZIP archive"))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|_| ArchiveVerificationError::new("Downloaded file is not a valid ZIP archive"))?;
    if archive.is_empty() {
        return Err(ArchiveVerificationError::new(
            "Downloaded ZIP archive is empty",
        ));
    }

    let mut normalized_names = HashSet::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|_| {
            ArchiveVerificationError::new("Downloaded file is not a valid ZIP archive")
        })?;
        let raw_name = entry.name().map_err(|_| {
            ArchiveVerificationError::new("Downloaded file is not a valid ZIP archive")
        })?;
        let norm = normalize_zip_entry_name(&raw_name)?;
        normalized_names.insert(norm);
    }

    let mut missing = Vec::new();
    match target.system {
        DesktopSystem::Windows => {
            if normalized_names
                .iter()
                .any(|n| n.starts_with("Conflua.app/"))
            {
                return Err(ArchiveVerificationError::new(
                    "macOS app bundle entries found inside Windows desktop archive",
                ));
            }
            for req in ["conflua/conflua.exe", "conflua/conflua-cli.exe"] {
                if !normalized_names.contains(req) {
                    missing.push(req);
                }
            }
            if !normalized_names
                .iter()
                .any(|n| n.starts_with("conflua/_internal/"))
            {
                missing.push("conflua/_internal/");
            }
        }
        DesktopSystem::Macos => {
            if normalized_names.contains("conflua/conflua.exe") {
                return Err(ArchiveVerificationError::new(
                    "Windows executable entries found inside macOS desktop archive",
                ));
            }
            for req in [
                "Conflua.app/Contents/MacOS/conflua",
                "Conflua.app/Contents/Info.plist",
                "Conflua.app/Contents/Resources/backend/conflua-cli",
            ] {
                if !normalized_names.contains(req) {
                    missing.push(req);
                }
            }
            if !normalized_names
                .iter()
                .any(|n| n.starts_with("Conflua.app/Contents/Resources/backend/_internal/"))
            {
                missing.push("Conflua.app/Contents/Resources/backend/_internal/");
            }
        }
    }

    if !missing.is_empty() {
        return Err(ArchiveVerificationError::new(format!(
            "Desktop archive is missing expected entries: {}",
            missing.join(", ")
        )));
    }
    Ok(())
}

/// Extract a validated desktop archive into `stage_dir` and return the staged app/dir path.
pub fn extract_desktop_archive(
    archive_path: &Path,
    stage_dir: &Path,
    target: DesktopPlatformTarget,
) -> Result<PathBuf, ArchiveVerificationError> {
    validate_desktop_archive(archive_path, target)?;
    if stage_dir.exists() {
        fs::remove_dir_all(stage_dir).map_err(|e| {
            ArchiveVerificationError::new(format!("Failed to clear stage dir: {e}"))
        })?;
    }
    fs::create_dir_all(stage_dir)
        .map_err(|e| ArchiveVerificationError::new(format!("Failed to create stage dir: {e}")))?;

    if target.system == DesktopSystem::Macos {
        #[cfg(target_os = "macos")]
        {
            let status = std::process::Command::new("/usr/bin/ditto")
                .args(["-x", "-k"])
                .arg(archive_path)
                .arg(stage_dir)
                .output()
                .map_err(|e| {
                    ArchiveVerificationError::new(format!("Failed to run /usr/bin/ditto: {e}"))
                })?;
            if !status.status.success() {
                let stderr = String::from_utf8_lossy(&status.stderr);
                return Err(ArchiveVerificationError::new(format!(
                    "ditto extraction failed: {}",
                    stderr.trim()
                )));
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            extract_zip_safely(archive_path, stage_dir)?;
        }

        let extracted_app = stage_dir.join("Conflua.app");
        if !extracted_app
            .join("Contents")
            .join("MacOS")
            .join("conflua")
            .is_file()
        {
            return Err(ArchiveVerificationError::new(
                "Extracted macOS app bundle is incomplete",
            ));
        }
        if !extracted_app
            .join("Contents")
            .join("Resources")
            .join("backend")
            .join("conflua-cli")
            .is_file()
        {
            return Err(ArchiveVerificationError::new(
                "Extracted macOS app bundle is missing sidecar",
            ));
        }
        return Ok(extracted_app);
    }

    extract_zip_safely(archive_path, stage_dir)?;
    let extracted_dir = stage_dir.join("conflua");
    if !extracted_dir.join("conflua.exe").is_file() {
        return Err(ArchiveVerificationError::new(
            "Extracted Windows package is incomplete",
        ));
    }
    if !extracted_dir.join("conflua-cli.exe").is_file() {
        return Err(ArchiveVerificationError::new(
            "Extracted Windows package is missing sidecar",
        ));
    }
    if !extracted_dir.join("_internal").is_dir() {
        return Err(ArchiveVerificationError::new(
            "Extracted Windows package is missing runtime files",
        ));
    }
    Ok(extracted_dir)
}

fn extract_zip_safely(
    archive_path: &Path,
    stage_dir: &Path,
) -> Result<(), ArchiveVerificationError> {
    let file = File::open(archive_path)
        .map_err(|e| ArchiveVerificationError::new(format!("Failed to open ZIP archive: {e}")))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|_| ArchiveVerificationError::new("Downloaded file is not a valid ZIP archive"))?;
    let canonical_stage = stage_dir
        .canonicalize()
        .map_err(|e| ArchiveVerificationError::new(format!("Failed to resolve stage dir: {e}")))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| ArchiveVerificationError::new(format!("Failed to read ZIP entry: {e}")))?;
        let raw_name = entry
            .name()
            .map_err(|e| {
                ArchiveVerificationError::new(format!("Failed to read ZIP entry name: {e}"))
            })?
            .into_owned();
        let norm = normalize_zip_entry_name(&raw_name)?;
        if norm.is_empty() {
            continue;
        }
        let target_path = canonical_stage.join(&norm);
        if !target_path.starts_with(&canonical_stage) {
            return Err(ArchiveVerificationError::new(format!(
                "Unsafe traversal path in ZIP archive: {raw_name}"
            )));
        }
        if entry.is_dir() || raw_name.ends_with('/') || raw_name.ends_with('\\') {
            fs::create_dir_all(&target_path).map_err(|e| {
                ArchiveVerificationError::new(format!("Failed to create directory: {e}"))
            })?;
        } else {
            if let Some(parent) = target_path.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    ArchiveVerificationError::new(format!("Failed to create parent dir: {e}"))
                })?;
            }
            let mut out = File::create(&target_path).map_err(|e| {
                ArchiveVerificationError::new(format!("Failed to create extracted file: {e}"))
            })?;
            io::copy(&mut entry, &mut out).map_err(|e| {
                ArchiveVerificationError::new(format!("Failed to write extracted file: {e}"))
            })?;
            #[cfg(unix)]
            if let Some(mode) = entry.unix_mode() {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&target_path, fs::Permissions::from_mode(mode & 0o777));
            }
        }
    }
    Ok(())
}
