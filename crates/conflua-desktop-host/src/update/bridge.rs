use crate::window_state::write_json_atomic;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const PORTABLE_MIGRATION_FILENAME: &str = "portable-migration.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableMigrationMarker {
    pub portable_install_dir: String,
    pub target_version: Option<String>,
    pub created_at: Option<String>,
    pub exists: bool,
}

/// Return the directory containing the current executable when running a bundled build.
pub fn detect_current_install_dir(frozen: bool, executable: Option<&Path>) -> Option<PathBuf> {
    if !frozen {
        return None;
    }
    let exe_path = match executable {
        Some(p) => p.to_path_buf(),
        None => std::env::current_exe().ok()?,
    };
    let resolved = exe_path.canonicalize().unwrap_or(exe_path);
    resolved.parent().map(Path::to_path_buf)
}

fn normalized_path_key(path: &Path) -> String {
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let s = resolved.to_string_lossy();
    #[cfg(windows)]
    {
        s.replace('/', "\\").to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        s.into_owned()
    }
}

/// Read migration hint if marker exists and current install dir differs from portable dir.
pub fn read_portable_migration_marker(
    user_root: &Path,
    current_install_dir: Option<&Path>,
) -> Option<PortableMigrationMarker> {
    let root = user_root
        .canonicalize()
        .unwrap_or_else(|_| user_root.to_path_buf());
    let marker_path = root.join(PORTABLE_MIGRATION_FILENAME);
    if !marker_path.is_file() {
        return None;
    }
    let raw = fs::read_to_string(&marker_path).ok()?;
    let Value::Object(map) = serde_json::from_str::<Value>(&raw).ok()? else {
        return None;
    };
    let raw_dir = map.get("portableInstallDir")?.as_str()?.trim();
    if raw_dir.is_empty() {
        return None;
    }
    let portable_dir = PathBuf::from(raw_dir);
    if let Some(current) = current_install_dir {
        if normalized_path_key(current) == normalized_path_key(&portable_dir) {
            return None;
        }
    }
    let target_version = map
        .get("targetVersion")
        .and_then(Value::as_str)
        .map(str::trim)
        .map(ToOwned::to_owned);
    let created_at = map
        .get("createdAt")
        .and_then(Value::as_str)
        .map(str::trim)
        .map(ToOwned::to_owned);
    Some(PortableMigrationMarker {
        portable_install_dir: portable_dir.to_string_lossy().into_owned(),
        target_version,
        created_at,
        exists: portable_dir.exists(),
    })
}

/// Atomically persist `portable-migration.json` when migrating a portable install to NSIS.
pub fn write_portable_migration_marker(
    user_root: &Path,
    portable_install_dir: &Path,
    target_version: Option<&str>,
    created_at: Option<&str>,
) -> io::Result<PathBuf> {
    let root = user_root
        .canonicalize()
        .unwrap_or_else(|_| user_root.to_path_buf());
    let marker_path = root.join(PORTABLE_MIGRATION_FILENAME);
    let payload = serde_json::json!({
        "portableInstallDir": portable_install_dir.to_string_lossy(),
        "targetVersion": target_version,
        "createdAt": created_at,
    });
    write_json_atomic(&marker_path, ".portable-migration-", &payload)?;
    Ok(marker_path)
}

/// Remove the migration hint marker file without touching the old portable directory.
pub fn dismiss_portable_migration_marker(user_root: &Path) -> bool {
    let root = user_root
        .canonicalize()
        .unwrap_or_else(|_| user_root.to_path_buf());
    let marker_path = root.join(PORTABLE_MIGRATION_FILENAME);
    if !marker_path.exists() {
        return false;
    }
    fs::remove_file(&marker_path).is_ok()
}
