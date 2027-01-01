use std::collections::HashMap;
use std::path::{Path, PathBuf};

use conflua_desktop_host::resolve_tray_icon_path;
use conflua_domain::config::resolve_path;

/// Return packaged resource root candidates relative to the running executable.
///
/// Supports both:
/// 1. Windows / flat packaged layout: `<exe_dir>/_internal/resources`
/// 2. macOS single-process `.app` layout: `<exe_dir>/../Resources/backend/_internal/resources`
pub fn bundled_resources_candidates(exe_path: Option<&Path>) -> Vec<PathBuf> {
    let Some(exe_dir) = exe_path.and_then(Path::parent) else {
        return Vec::new();
    };
    let mut candidates = vec![exe_dir.join("_internal").join("resources")];
    if let Some(contents_dir) = exe_dir.parent() {
        candidates.push(
            contents_dir
                .join("Resources")
                .join("backend")
                .join("_internal")
                .join("resources"),
        );
    }
    candidates
}

/// Resolve the static frontend directory for embedded desktop runs.
///
/// Precedence:
/// 1. `CONFLUA_STATIC__DIRECTORY` (resolved relative to `path_root` when relative)
/// 2. Packaged `<exe_dir>/_internal/resources/web/dist` (Windows / flat layout)
/// 3. Packaged `<exe_dir>/../Resources/backend/_internal/resources/web/dist` (macOS single-process `.app`)
/// 4. Development fallback `<path_root>/web/dist`
pub fn resolve_static_dir_with_exe(
    dotenv: &HashMap<String, String>,
    path_root: &Path,
    exe_path: Option<&Path>,
    allow_process_env: bool,
) -> PathBuf {
    let explicit = if allow_process_env {
        std::env::var("CONFLUA_STATIC__DIRECTORY")
            .ok()
            .or_else(|| dotenv.get("CONFLUA_STATIC__DIRECTORY").cloned())
    } else {
        dotenv.get("CONFLUA_STATIC__DIRECTORY").cloned()
    }
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty());

    if let Some(explicit) = explicit {
        return resolve_path(Path::new(&explicit), path_root);
    }

    for resources_root in bundled_resources_candidates(exe_path) {
        let packaged = resources_root.join("web").join("dist");
        if packaged.join("index.html").is_file() {
            return packaged;
        }
    }

    path_root.join("web").join("dist")
}

/// Resolve the bundled tray icon path across Windows and macOS single-process `.app` layouts.
pub fn resolve_bundled_tray_icon_path(exe_path: Option<&Path>) -> Option<PathBuf> {
    resolve_bundled_tray_icon_path_for_platform(exe_path, None)
}

/// Platform-parameterized variant of [`resolve_bundled_tray_icon_path`] for cross-platform testing.
pub fn resolve_bundled_tray_icon_path_for_platform(
    exe_path: Option<&Path>,
    platform: Option<&str>,
) -> Option<PathBuf> {
    for resources_root in bundled_resources_candidates(exe_path) {
        if let Some(icon) = resolve_tray_icon_path(&resources_root, platform) {
            return Some(icon);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn resolves_windows_flat_packaged_static_dir_and_tray_icon() {
        let dir = tempdir().unwrap();
        let exe_path = dir.path().join("install").join("conflua.exe");
        let packaged_web = dir
            .path()
            .join("install")
            .join("_internal")
            .join("resources")
            .join("web")
            .join("dist");
        let packaged_assets = dir
            .path()
            .join("install")
            .join("_internal")
            .join("resources")
            .join("assets");
        std::fs::create_dir_all(&packaged_web).unwrap();
        std::fs::create_dir_all(&packaged_assets).unwrap();
        std::fs::write(packaged_web.join("index.html"), "<html></html>").unwrap();
        std::fs::write(packaged_assets.join("conflua.png"), b"png").unwrap();

        let empty = HashMap::new();
        assert_eq!(
            resolve_static_dir_with_exe(&empty, dir.path(), Some(&exe_path), false),
            packaged_web
        );
        assert_eq!(
            resolve_bundled_tray_icon_path_for_platform(Some(&exe_path), Some("windows")),
            Some(packaged_assets.join("conflua.png"))
        );
    }

    #[test]
    fn resolves_macos_single_process_app_bundle_resources_and_tray_icon() {
        let dir = tempdir().unwrap();
        let app_contents = dir.path().join("Conflua.app").join("Contents");
        let exe_path = app_contents.join("MacOS").join("conflua");
        let packaged_web = app_contents
            .join("Resources")
            .join("backend")
            .join("_internal")
            .join("resources")
            .join("web")
            .join("dist");
        let packaged_assets = app_contents
            .join("Resources")
            .join("backend")
            .join("_internal")
            .join("resources")
            .join("assets");
        std::fs::create_dir_all(&packaged_web).unwrap();
        std::fs::create_dir_all(&packaged_assets).unwrap();
        std::fs::write(packaged_web.join("index.html"), "<html></html>").unwrap();
        std::fs::write(packaged_assets.join("conflua-macos.png"), b"mac").unwrap();
        std::fs::write(packaged_assets.join("conflua.png"), b"png").unwrap();

        let empty = HashMap::new();
        assert_eq!(
            resolve_static_dir_with_exe(&empty, dir.path(), Some(&exe_path), false),
            packaged_web
        );
        assert_eq!(
            resolve_bundled_tray_icon_path_for_platform(Some(&exe_path), Some("macos")),
            Some(packaged_assets.join("conflua-macos.png"))
        );
    }

    #[test]
    fn resolves_explicit_override_and_dev_fallback() {
        let dir = tempdir().unwrap();
        let mut override_map = HashMap::new();
        override_map.insert("CONFLUA_STATIC__DIRECTORY".into(), "custom/static".into());
        assert_eq!(
            resolve_static_dir_with_exe(&override_map, dir.path(), None, false),
            dir.path().join("custom").join("static")
        );

        let empty = HashMap::new();
        let fallback_root = dir.path().join("repo");
        assert_eq!(
            resolve_static_dir_with_exe(
                &empty,
                &fallback_root,
                Some(&dir.path().join("dev")),
                false
            ),
            fallback_root.join("web").join("dist")
        );
        assert!(resolve_bundled_tray_icon_path(Some(&dir.path().join("dev"))).is_none());
    }
}
