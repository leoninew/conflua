use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use conflua_domain::tsid::new_tsid;
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const CONFLUA_MARKETPLACE: &str = "conflua-local";
pub const CONFLUA_PLUGIN_DIR: &str = "plugins/conflua";
pub const CONFLUA_MARKETPLACE_FILE: &str = ".agents/plugins/marketplace.json";
pub const CLAUDE_MARKETPLACE_FILE: &str = ".claude-plugin/marketplace.json";
pub const AGY_PLUGIN_MANIFEST: &str = ".antigravity-plugin/plugin.json";
pub const CODEX_PLUGIN_MANIFEST: &str = ".codex-plugin/plugin.json";
pub const CLAUDE_PLUGIN_MANIFEST: &str = ".claude-plugin/plugin.json";
pub const CLAUDE_PLUGIN_MCP: &str = ".claude-plugin/mcp.json";
pub const CODEX_PLUGIN_MCP: &str = ".codex-plugin/mcp.json";
pub const CONFLUA_PLUGIN_MCP_FILES: &[&str] = &[CLAUDE_PLUGIN_MCP, CODEX_PLUGIN_MCP];

const WINDOWS_LOCK_RETRIES: usize = 5;

/// Normalize path separators to the current platform's native separator without touching
/// symlinks on disk (critical on Windows where mixing `\` and `/` breaks external CLIs such as
/// `grok plugin install`, which treats `/` as GitHub `owner/repo` shorthand).
pub(crate) fn normalize_native_path(path: &Path) -> PathBuf {
    path.components().collect()
}

/// Join a POSIX-style relative path (using `/` separators) onto `base` using native OS path
/// separators.
pub(crate) fn join_posix_rel(base: &Path, rel: &str) -> PathBuf {
    let mut out = normalize_native_path(base);
    for part in rel.split('/').filter(|p| !p.is_empty()) {
        out.push(part);
    }
    out
}

/// Strip Windows verbatim `\\?\` prefix when normalizing paths reported by host CLIs.
pub(crate) fn normalize_reported_path(value: Option<&Value>) -> Option<PathBuf> {
    let text = value?.as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    let stripped = text.strip_prefix(r"\\?\").unwrap_or(text);
    Some(normalize_native_path(Path::new(stripped)))
}

/// Normalize a path for reliable cross-platform equality checks (resolving symlinks when present
/// and stripping Windows `\\?\` prefixes).
pub(crate) fn canonical_compare_path(path: &Path) -> PathBuf {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = resolved.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        resolved
    }
}

/// Return `true` if `path` is a symlink or Windows reparse point / NTFS junction.
pub(crate) fn is_link_or_junction(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        meta.file_type().is_symlink()
            || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// If `exe` is a direct Cargo dev binary under `<repo>/target/<profile>/<bin>` or
/// `<repo>/target/<triple>/<profile>/<bin>` (excluding `target/<profile>/deps/*` test binaries
/// so unit tests stay hermetic), return `<repo>` when it contains a valid bundled plugin.
fn resolve_cargo_dev_repo_root(exe: &Path) -> Option<PathBuf> {
    let profile_dir = exe.parent()?;
    let profile_name = profile_dir.file_name()?.to_str()?;
    if !matches!(profile_name, "debug" | "release") {
        return None;
    }
    let parent = profile_dir.parent()?;
    let target_dir = if parent.file_name().and_then(|n| n.to_str()) == Some("target") {
        parent
    } else if parent
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        == Some("target")
    {
        parent.parent()?
    } else {
        return None;
    };
    let repo_root = target_dir.parent()?;
    if repo_root.join("Cargo.toml").is_file() && has_bundled_plugin(repo_root) {
        Some(repo_root.to_path_buf())
    } else {
        None
    }
}

/// Resolve the bundled `plugins/conflua` resources root (packaged `_internal/resources` first,
/// then optional dev repository root fallback, then Cargo dev binary `<repo>/target/<profile>`
/// ancestor fallback).
pub fn resolve_bundled_resources_root(
    exe_path: Option<&Path>,
    repo_root: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(exe) = exe_path {
        if let Some(exe_dir) = exe.parent() {
            let packaged = exe_dir.join("_internal").join("resources");
            if packaged.join("plugins").join("conflua").is_dir() {
                return Some(packaged);
            }
            if let Some(contents_dir) = exe_dir.parent() {
                let macos_packaged = contents_dir
                    .join("Resources")
                    .join("backend")
                    .join("_internal")
                    .join("resources");
                if macos_packaged.join("plugins").join("conflua").is_dir() {
                    return Some(macos_packaged);
                }
            }
        }
    }
    if let Some(root) = repo_root {
        if root.join("plugins").join("conflua").is_dir() {
            return Some(root.to_path_buf());
        }
    }
    if let Some(exe) = exe_path {
        if let Some(dev_root) = resolve_cargo_dev_repo_root(exe) {
            return Some(dev_root);
        }
    }
    None
}

/// Resolve the bundled `conflua` plugin directory (`plugins/conflua`).
pub fn resolve_bundled_plugin_dir(
    exe_path: Option<&Path>,
    repo_root: Option<&Path>,
) -> Option<PathBuf> {
    resolve_bundled_resources_root(exe_path, repo_root)
        .map(|root| root.join("plugins").join("conflua"))
}

/// Resolve bundled marketplace manifest files next to `plugins/conflua` when present.
pub fn resolve_bundled_marketplace_manifests(
    exe_path: Option<&Path>,
    repo_root: Option<&Path>,
) -> Vec<PathBuf> {
    let Some(root) = resolve_bundled_resources_root(exe_path, repo_root) else {
        return Vec::new();
    };
    [
        root.join(".agents")
            .join("plugins")
            .join("marketplace.json"),
        root.join(".claude-plugin").join("marketplace.json"),
    ]
    .into_iter()
    .filter(|p| p.is_file())
    .collect()
}

fn normalize_relative_posix_source(raw: &str) -> Option<String> {
    if !raw.starts_with("./") {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for seg in raw.split('/') {
        match seg {
            "" | "." => continue,
            ".." => return None,
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

/// Validate that `root` hosts a dedicated local marketplace containing only Conflua.
pub fn validate_conflua_marketplace(root: &Path, claude: bool) -> Result<(), String> {
    let rel = if claude {
        CLAUDE_MARKETPLACE_FILE
    } else {
        CONFLUA_MARKETPLACE_FILE
    };
    let path = join_posix_rel(root, rel);
    let raw = fs::read(&path)
        .map_err(|err| format!("failed to read marketplace {}: {err}", path.display()))?;
    let marketplace: Value = serde_json::from_slice(&raw)
        .map_err(|err| format!("invalid marketplace JSON {}: {err}", path.display()))?;
    let Some(obj) = marketplace.as_object() else {
        return Err(format!(
            "Expected a dedicated Conflua marketplace: {}",
            path.display()
        ));
    };
    if obj.get("name").and_then(Value::as_str) != Some(CONFLUA_MARKETPLACE) {
        return Err(format!(
            "Expected a dedicated Conflua marketplace: {}",
            path.display()
        ));
    }
    let Some(plugins) = obj.get("plugins").and_then(Value::as_array) else {
        return Err(format!(
            "Expected a dedicated Conflua marketplace containing only Conflua: {}",
            path.display()
        ));
    };
    if plugins.len() != 1 || plugins[0].get("name").and_then(Value::as_str) != Some("conflua") {
        return Err(format!(
            "Expected a dedicated Conflua marketplace containing only Conflua: {}",
            path.display()
        ));
    }
    let source = plugins[0].get("source");
    let source_path = if claude {
        let owner_name = obj
            .get("owner")
            .and_then(Value::as_object)
            .and_then(|o| o.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if owner_name.is_empty() {
            return Err(format!(
                "Expected a Claude marketplace owner name: {}",
                path.display()
            ));
        }
        source.and_then(Value::as_str)
    } else {
        source.and_then(Value::as_object).and_then(|s| {
            (s.get("source").and_then(Value::as_str) == Some("local"))
                .then(|| s.get("path").and_then(Value::as_str))
                .flatten()
        })
    };
    let valid_source = source_path
        .and_then(normalize_relative_posix_source)
        .is_some_and(|norm| norm == CONFLUA_PLUGIN_DIR);
    if !valid_source {
        return Err(format!(
            "Marketplace Conflua source must be './{CONFLUA_PLUGIN_DIR}': {}",
            path.display()
        ));
    }
    Ok(())
}

/// Return `true` when `resources` contains the bundled plugin and both valid marketplace manifests.
pub fn has_bundled_plugin(resources: &Path) -> bool {
    if !join_posix_rel(resources, CONFLUA_PLUGIN_DIR).is_dir() {
        return false;
    }
    validate_conflua_marketplace(resources, false).is_ok()
        && validate_conflua_marketplace(resources, true).is_ok()
}

/// Compute a deterministic SHA-256 digest of regular files under `root`, ignoring symlinks,
/// junctions, `__pycache__`, and Python bytecode files.
pub fn tree_digest(root: &Path) -> io::Result<String> {
    let mut files: BTreeMap<String, PathBuf> = BTreeMap::new();
    collect_regular_files(root, root, true, &mut files)?;
    let mut hasher = Sha256::new();
    for (rel, path) in files {
        let data = fs::read(&path)?;
        hasher.update(rel.as_bytes());
        hasher.update([0u8]);
        hasher.update(data.len().to_string().as_bytes());
        hasher.update([0u8]);
        hasher.update(&data);
        hasher.update([0u8]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn collect_regular_files(
    root: &Path,
    current: &Path,
    skip_pycache: bool,
    out: &mut BTreeMap<String, PathBuf>,
) -> io::Result<()> {
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(current)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if is_link_or_junction(&path) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if skip_pycache && name == "__pycache__" {
                continue;
            }
            collect_regular_files(root, &path, skip_pycache, out)?;
        } else if path.is_file() {
            if skip_pycache && (name.ends_with(".pyc") || name.ends_with(".pyo")) {
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .map_err(|err| io::Error::other(err.to_string()))?;
            let rel_posix = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            out.insert(rel_posix, path);
        }
    }
    Ok(())
}

/// Stage the bundled plugin into `<stage_root>/<version>-<hash24>-v6`, rewriting both MCP
/// config files to point at `(mcp_command, mcp_args)` and copying both marketplace manifests.
pub fn stage_bundled_plugin(
    resources: &Path,
    stage_root: &Path,
    mcp_command: &str,
    mcp_args: &[String],
    version: &str,
) -> Result<PathBuf, String> {
    let plugin_src = join_posix_rel(resources, CONFLUA_PLUGIN_DIR);
    let content_digest = tree_digest(&plugin_src)
        .map_err(|err| format!("hash bundled plugin {}: {err}", plugin_src.display()))?;
    let fingerprint_json = serde_json::to_string(&(mcp_command, mcp_args, content_digest))
        .map_err(|err| format!("serialize stage fingerprint: {err}"))?;
    let digest = hex::encode(Sha256::digest(fingerprint_json.as_bytes()));
    let location = &digest[..24];
    let abs_stage_root = normalize_native_path(&if stage_root.is_absolute() {
        stage_root.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|err| format!("resolve current dir: {err}"))?
            .join(stage_root)
    });
    let target = normalize_native_path(&abs_stage_root.join(format!("{version}-{location}-v6")));

    fs::create_dir_all(&abs_stage_root)
        .map_err(|err| format!("create stage root {}: {err}", abs_stage_root.display()))?;
    if target.is_dir() {
        validate_conflua_marketplace(&target, false)?;
        validate_conflua_marketplace(&target, true)?;
        return Ok(target);
    }

    let tmp_dir = abs_stage_root.join(format!(".stage-tmp-{}", new_tsid()));
    let res = (|| -> Result<PathBuf, String> {
        let stage = tmp_dir.join("marketplace");
        let plugin_dest = join_posix_rel(&stage, CONFLUA_PLUGIN_DIR);
        copy_tree_filtered(&plugin_src, &plugin_dest)?;

        for relative_mcp in CONFLUA_PLUGIN_MCP_FILES {
            let config_file = join_posix_rel(&plugin_dest, relative_mcp);
            let raw = fs::read(&config_file)
                .map_err(|err| format!("read plugin MCP {}: {err}", config_file.display()))?;
            let mut config: Value = serde_json::from_slice(&raw)
                .map_err(|err| format!("parse plugin MCP {}: {err}", config_file.display()))?;
            let server = config
                .as_object_mut()
                .and_then(|o| o.get_mut("mcpServers"))
                .and_then(Value::as_object_mut)
                .and_then(|s| s.get_mut("conflua"))
                .and_then(Value::as_object_mut)
                .ok_or_else(|| {
                    format!(
                        "Expected mcpServers.conflua object in {}",
                        config_file.display()
                    )
                })?;
            server.insert("command".into(), Value::String(mcp_command.to_string()));
            server.insert(
                "args".into(),
                Value::Array(mcp_args.iter().cloned().map(Value::String).collect()),
            );
            let rendered = serde_json::to_string_pretty(&config)
                .map_err(|err| format!("render plugin MCP {}: {err}", config_file.display()))?;
            fs::write(&config_file, format!("{rendered}\n"))
                .map_err(|err| format!("write plugin MCP {}: {err}", config_file.display()))?;
        }

        for relative in [CONFLUA_MARKETPLACE_FILE, CLAUDE_MARKETPLACE_FILE] {
            let dest = join_posix_rel(&stage, relative);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)
                    .map_err(|err| format!("create marketplace dir {}: {err}", parent.display()))?;
            }
            fs::copy(join_posix_rel(resources, relative), &dest)
                .map_err(|err| format!("copy marketplace {}: {err}", dest.display()))?;
        }

        validate_conflua_marketplace(&stage, false)?;
        validate_conflua_marketplace(&stage, true)?;

        if let Err(err) = fs::rename(&stage, &target) {
            if target.is_dir() {
                validate_conflua_marketplace(&target, false)?;
                validate_conflua_marketplace(&target, true)?;
                return Ok(target.clone());
            }
            return Err(format!("publish stage {}: {err}", target.display()));
        }
        Ok(target.clone())
    })();

    let _ = fs::remove_dir_all(&tmp_dir);
    res
}

fn copy_tree_filtered(src: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest)
        .map_err(|err| format!("create directory {}: {err}", dest.display()))?;
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(src)
        .map_err(|err| format!("read directory {}: {err}", src.display()))?
        .collect::<Result<_, _>>()
        .map_err(|err| format!("iterate directory {}: {err}", src.display()))?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if is_link_or_junction(&path) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let target = dest.join(entry.file_name());
        if path.is_dir() {
            if name == "__pycache__" {
                continue;
            }
            copy_tree_filtered(&path, &target)?;
        } else if path.is_file() {
            if name.ends_with(".pyc") || name.ends_with(".pyo") {
                continue;
            }
            fs::copy(&path, &target)
                .map_err(|err| format!("copy {} -> {}: {err}", path.display(), target.display()))?;
        }
    }
    Ok(())
}

fn is_retryable_lock_error(err: &io::Error) -> bool {
    #[cfg(windows)]
    {
        // ERROR_ACCESS_DENIED (5) or ERROR_SHARING_VIOLATION (32) or ERROR_LOCK_VIOLATION (33)
        err.kind() == io::ErrorKind::PermissionDenied
            || matches!(err.raw_os_error(), Some(5 | 32 | 33))
    }
    #[cfg(not(windows))]
    {
        err.kind() == io::ErrorKind::PermissionDenied
    }
}

fn retry_on_permission_error<F>(mut op: F, description: &str) -> Result<(), String>
where
    F: FnMut() -> io::Result<()>,
{
    for attempt in 0..WINDOWS_LOCK_RETRIES {
        match op() {
            Ok(()) => return Ok(()),
            Err(err) if is_retryable_lock_error(&err) => {
                if attempt + 1 == WINDOWS_LOCK_RETRIES {
                    return Err(format!("{description} failed due to file lock: {err}"));
                }
                thread::sleep(Duration::from_millis(150 * (attempt as u64 + 1)));
            }
            Err(err) => return Err(format!("{description} failed: {err}")),
        }
    }
    Ok(())
}

/// Atomically sync `source` files into an existing non-symlink `destination` directory,
/// retrying transient Windows file locks, refusing symlinks/junctions, and pruning stale files.
pub fn sync_directory_in_place(source: &Path, destination: &Path) -> Result<(), String> {
    if is_link_or_junction(destination) || !destination.is_dir() {
        return Err(format!(
            "Cannot in-place sync non-directory destination: {}",
            destination.display()
        ));
    }

    let mut expected: BTreeMap<String, PathBuf> = BTreeMap::new();
    collect_regular_files(source, source, false, &mut expected)
        .map_err(|err| format!("walk source {}: {err}", source.display()))?;

    for (rel, src) in &expected {
        let parts: Vec<&str> = rel.split('/').collect();
        let mut current_dest = destination.to_path_buf();
        for part in &parts[..parts.len().saturating_sub(1)] {
            current_dest.push(part);
            if is_link_or_junction(&current_dest) {
                return Err(format!(
                    "Refusing to traverse linked plugin directory: {}",
                    current_dest.display()
                ));
            }
        }
        let dest = destination.join(parts.join(std::path::MAIN_SEPARATOR_STR));
        if is_link_or_junction(&dest) {
            return Err(format!(
                "Refusing to overwrite linked plugin file: {}",
                dest.display()
            ));
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("create dir {}: {err}", parent.display()))?;
        }
        let src_bytes =
            fs::read(src).map_err(|err| format!("read source file {}: {err}", src.display()))?;
        if dest.is_file() {
            if let Ok(existing) = fs::read(&dest) {
                if existing == src_bytes {
                    continue;
                }
            }
        }
        let file_name = dest
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("plugin");
        let tmp_dest = dest
            .parent()
            .unwrap_or(destination)
            .join(format!(".{file_name}.tmp-{}", new_tsid()));
        let replace_res = (|| -> Result<(), String> {
            fs::copy(src, &tmp_dest)
                .map_err(|err| format!("stage plugin file {}: {err}", tmp_dest.display()))?;
            retry_on_permission_error(
                || fs::rename(&tmp_dest, &dest),
                &format!("updating plugin file {}", dest.display()),
            )
        })();
        let _ = fs::remove_file(&tmp_dest);
        replace_res?;
    }

    let mut subdirs: Vec<PathBuf> = Vec::new();
    let mut existing_files: Vec<(String, PathBuf)> = Vec::new();
    walk_destination_safe(destination, destination, &mut subdirs, &mut existing_files)
        .map_err(|err| format!("walk destination {}: {err}", destination.display()))?;

    for (rel, path) in existing_files {
        if !expected.contains_key(&rel) {
            retry_on_permission_error(
                || match fs::remove_file(&path) {
                    Ok(()) => Ok(()),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                    Err(e) => Err(e),
                },
                &format!("removing stale plugin file {}", path.display()),
            )?;
        }
    }

    for dirpath in subdirs.into_iter().rev() {
        if let Ok(mut iter) = fs::read_dir(&dirpath) {
            if iter.next().is_none() {
                let _ = fs::remove_dir(&dirpath);
            }
        }
    }
    Ok(())
}

fn walk_destination_safe(
    root: &Path,
    current: &Path,
    subdirs: &mut Vec<PathBuf>,
    files: &mut Vec<(String, PathBuf)>,
) -> io::Result<()> {
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(current)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if is_link_or_junction(&path) {
            continue;
        }
        if path.is_dir() {
            subdirs.push(path.clone());
            walk_destination_safe(root, &path, subdirs, files)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|err| io::Error::other(err.to_string()))?;
            let rel_posix = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            files.push((rel_posix, path));
        }
    }
    Ok(())
}

/// Recursively sync a source plugin directory into `dest` atomically per file,
/// skipping unchanged files and returning the number of copied files.
pub fn sync_plugin_dir(src: &Path, dest: &Path) -> io::Result<usize> {
    if !src.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("plugin source directory not found: {}", src.display()),
        ));
    }
    fs::create_dir_all(dest)?;
    let mut copied = 0usize;
    copy_dir_recursive(src, dest, &mut copied)?;
    Ok(copied)
}

fn copy_dir_recursive(src: &Path, dest: &Path, copied: &mut usize) -> io::Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let src_path = entry.path();
        let dest_path = dest.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&src_path, &dest_path, copied)?;
        } else if file_type.is_file() {
            let src_bytes = fs::read(&src_path)?;
            let needs_write = match fs::read(&dest_path) {
                Ok(existing) => existing != src_bytes,
                Err(_) => true,
            };
            if needs_write {
                let tmp_path = dest.join(format!(".{}.tmp", entry.file_name().to_string_lossy()));
                fs::write(&tmp_path, &src_bytes)?;
                fs::rename(&tmp_path, &dest_path)?;
                *copied += 1;
            }
        }
    }
    Ok(())
}
