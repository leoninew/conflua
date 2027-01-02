use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::errors::WorkspaceFilesError;
use crate::models::WorkspaceLineEnding;

pub const DEFAULT_FILE_MAX_BYTES: usize = 2 * 1024 * 1024;
pub const DEFAULT_RAW_IMAGE_MAX_BYTES: u64 = 10 * 1024 * 1024;
pub const DEFAULT_TREE_LIMIT: usize = 500;
pub const MAX_TREE_LIMIT: usize = 2000;
pub const DEFAULT_SEARCH_LIMIT: usize = 100;
pub const MAX_SEARCH_LIMIT: usize = 500;
pub const DEFAULT_SEARCH_TIMEOUT_SECONDS: f64 = 2.0;
pub const DEFAULT_SEARCH_MAX_NODES: usize = 20_000;
pub const DEFAULT_GIT_TIMEOUT_SECONDS: f64 = 5.0;
pub const DEFAULT_GIT_LOCAL_WRITE_TIMEOUT_SECONDS: f64 = 10.0;
pub const DEFAULT_GIT_REMOTE_TIMEOUT_SECONDS: f64 = 30.0;
pub const MAX_GIT_OUTPUT_BYTES: usize = 4096;
pub const DEFAULT_GIT_MAX_FILES: usize = 2000;
pub const DEFAULT_GIT_LOG_LIMIT: usize = 100;
pub const MAX_GIT_LOG_LIMIT: usize = 500;
pub const MAX_GIT_LOG_SKIP: usize = 100_000;
pub const MAX_GIT_LOG_BRANCHES: usize = 20;
pub const MAX_GIT_BRANCH_LEN: usize = 256;
pub const MAX_GIT_SEARCH_LEN: usize = 200;
pub const MAX_GIT_AUTHOR_LEN: usize = 200;
pub const MAX_GIT_PATH_LEN: usize = 2000;
pub const MAX_GIT_STASH_INDEX: usize = 999;
pub const MAX_GIT_STASH_MESSAGE_LEN: usize = 512;
pub const MAX_GIT_TAG_MESSAGE_LEN: usize = 16_384;
pub const DEFAULT_UNIFIED_DIFF_MAX_CHARS: usize = 512 * 1024;
pub const BINARY_SNIFF_BYTES: usize = 8192;

pub const IGNORED_DIR_NAMES: &[&str] = &[
    ".git",
    "node_modules",
    ".venv",
    "target",
    "dist",
    "__pycache__",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
];

pub fn raw_image_media_type(relative_path: &str) -> Option<&'static str> {
    let suffix = path_suffix_lower(relative_path)?;
    match suffix.as_str() {
        ".png" => Some("image/png"),
        ".jpg" | ".jpeg" => Some("image/jpeg"),
        ".gif" => Some("image/gif"),
        ".webp" => Some("image/webp"),
        ".svg" => Some("image/svg+xml"),
        ".ico" => Some("image/x-icon"),
        ".bmp" => Some("image/bmp"),
        ".avif" => Some("image/avif"),
        _ => None,
    }
}

pub fn delivery_raster_image_media_type(relative_path: &str) -> Option<&'static str> {
    let suffix = path_suffix_lower(relative_path)?;
    match suffix.as_str() {
        ".png" => Some("image/png"),
        ".jpg" | ".jpeg" => Some("image/jpeg"),
        ".webp" => Some("image/webp"),
        ".gif" => Some("image/gif"),
        _ => None,
    }
}

pub fn is_ignored_dir_name(name: &str) -> bool {
    let lowered = name.to_lowercase();
    IGNORED_DIR_NAMES.iter().any(|item| *item == lowered)
}

fn contains_git_metadata_segment(path: &Path) -> bool {
    path.components().any(|component| match component {
        Component::Normal(segment) => segment.to_string_lossy().eq_ignore_ascii_case(".git"),
        _ => false,
    })
}

fn has_windows_drive_prefix(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn path_name(relative_path: &str) -> &str {
    relative_path.rsplit('/').next().unwrap_or(relative_path)
}

fn path_suffix_lower(relative_path: &str) -> Option<String> {
    let name = path_name(relative_path);
    let idx = name.rfind('.')?;
    if idx == 0 {
        return None;
    }
    Some(name[idx..].to_lowercase())
}

/// Validate and normalize a client-supplied relative POSIX path.
pub fn normalize_relative_path(
    raw: &str,
    allow_empty: bool,
) -> Result<String, WorkspaceFilesError> {
    if raw.chars().any(|ch| (ch as u32) < 32) {
        return Err(WorkspaceFilesError::invalid_path("Invalid path characters"));
    }

    let replaced = raw.trim().replace('\\', "/");
    if replaced.is_empty() {
        return if allow_empty {
            Ok(String::new())
        } else {
            Err(WorkspaceFilesError::invalid_path("File path is required"))
        };
    }

    if replaced.starts_with('/') || has_windows_drive_prefix(&replaced) {
        return Err(WorkspaceFilesError::invalid_path(
            "Absolute paths are not allowed",
        ));
    }

    let mut segments = Vec::new();
    for segment in replaced.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return Err(WorkspaceFilesError::invalid_path(
                "Parent directory traversal is not allowed",
            ));
        }
        if segment.eq_ignore_ascii_case(".git") {
            return Err(WorkspaceFilesError::forbidden(
                "Access to .git metadata is forbidden",
            ));
        }
        segments.push(segment);
    }

    if segments.is_empty() {
        return if allow_empty {
            Ok(String::new())
        } else {
            Err(WorkspaceFilesError::invalid_path("File path is required"))
        };
    }

    Ok(segments.join("/"))
}

/// Return true iff `target_resolved` is equal to or inside `root_resolved`.
pub fn is_within_root(target_resolved: &Path, root_resolved: &Path) -> bool {
    if cfg!(windows) {
        let target_norm = target_resolved.to_string_lossy().to_lowercase();
        let root_norm = root_resolved.to_string_lossy().to_lowercase();
        Path::new(&target_norm).starts_with(Path::new(&root_norm))
    } else {
        target_resolved.starts_with(root_resolved)
    }
}

/// Resolve a candidate path while defending against symlink escapes even when leaf is missing.
fn resolve_candidate(candidate: &Path) -> Result<PathBuf, WorkspaceFilesError> {
    match candidate.canonicalize() {
        Ok(resolved) => Ok(resolved),
        Err(err) if err.kind() == ErrorKind::PermissionDenied => Err(
            WorkspaceFilesError::permission_denied("Path permission denied"),
        ),
        Err(err) if err.kind() == ErrorKind::NotFound => {
            // Walk up to the deepest existing ancestor so symlinks on parent segments still resolve.
            let mut missing_tail = Vec::new();
            let mut cursor = candidate;
            while let Some(name) = cursor.file_name() {
                missing_tail.push(name.to_os_string());
                let Some(parent) = cursor.parent() else {
                    break;
                };
                match parent.canonicalize() {
                    Ok(mut base) => {
                        for part in missing_tail.into_iter().rev() {
                            base.push(part);
                        }
                        return Ok(base);
                    }
                    Err(parent_err) if parent_err.kind() == ErrorKind::PermissionDenied => {
                        return Err(WorkspaceFilesError::permission_denied(
                            "Path permission denied",
                        ));
                    }
                    Err(parent_err) if parent_err.kind() == ErrorKind::NotFound => {
                        cursor = parent;
                    }
                    Err(_) => {
                        return Err(WorkspaceFilesError::invalid_path("Invalid path"));
                    }
                }
            }
            Ok(candidate.to_path_buf())
        }
        Err(_) => Err(WorkspaceFilesError::invalid_path("Invalid path")),
    }
}

/// Resolve `relative_path` inside `root_path`, blocking traversal, symlink escapes, and `.git`.
pub fn resolve_sandboxed_path(
    root_path: impl AsRef<Path>,
    relative_path: &str,
    allow_empty: bool,
    allow_missing: bool,
) -> Result<(PathBuf, PathBuf, String), WorkspaceFilesError> {
    let normalized = normalize_relative_path(relative_path, allow_empty)?;

    let root_dir = root_path.as_ref();
    if !root_dir.exists() || !root_dir.is_dir() {
        return Err(WorkspaceFilesError::root_unavailable(
            "Workspace root directory is unavailable",
        ));
    }
    let root_resolved = root_dir.canonicalize().map_err(|err| {
        if err.kind() == ErrorKind::PermissionDenied {
            WorkspaceFilesError::permission_denied("Workspace root permission denied")
        } else {
            WorkspaceFilesError::root_unavailable("Workspace root directory is unavailable")
        }
    })?;

    let mut candidate = root_resolved.clone();
    if !normalized.is_empty() {
        for segment in normalized.split('/') {
            candidate.push(segment);
        }
    }

    let target_resolved = resolve_candidate(&candidate)?;
    if !is_within_root(&target_resolved, &root_resolved) {
        return Err(WorkspaceFilesError::forbidden(
            "Path escapes workspace root",
        ));
    }

    if let Ok(rel_resolved) = target_resolved.strip_prefix(&root_resolved) {
        if contains_git_metadata_segment(rel_resolved) {
            return Err(WorkspaceFilesError::forbidden(
                "Access to .git metadata is forbidden",
            ));
        }
    } else if cfg!(windows) {
        let target_str = target_resolved.to_string_lossy().to_lowercase();
        let root_str = root_resolved.to_string_lossy().to_lowercase();
        if let Ok(rel) = Path::new(&target_str).strip_prefix(Path::new(&root_str)) {
            if contains_git_metadata_segment(rel) {
                return Err(WorkspaceFilesError::forbidden(
                    "Access to .git metadata is forbidden",
                ));
            }
        }
    }

    if !allow_missing {
        match std::fs::symlink_metadata(&target_resolved) {
            Ok(_) => {}
            Err(err) if err.kind() == ErrorKind::PermissionDenied => {
                return Err(WorkspaceFilesError::permission_denied(
                    "Path permission denied",
                ));
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {
                return Err(WorkspaceFilesError::not_found("Path not found"));
            }
            Err(_) => {
                return Err(WorkspaceFilesError::io_error("Path cannot be accessed"));
            }
        }
    }

    Ok((root_resolved, target_resolved, normalized))
}

fn trim_incomplete_utf8_tail(data: &[u8]) -> &[u8] {
    let tail_len = data.len().min(3);
    for drop in 1..=tail_len {
        let lead = data[data.len() - drop];
        if (lead & 0xC0) == 0x80 {
            continue;
        }
        if (lead & 0xE0) == 0xC0 && drop < 2 {
            return &data[..data.len() - drop];
        }
        if (lead & 0xF0) == 0xE0 && drop < 3 {
            return &data[..data.len() - drop];
        }
        if (lead & 0xF8) == 0xF0 && drop < 4 {
            return &data[..data.len() - drop];
        }
        break;
    }
    data
}

/// Detect NUL bytes or non-UTF-8 binary content.
pub fn detect_binary(data: &[u8], is_prefix: bool) -> bool {
    let mut check = if is_prefix && data.len() > BINARY_SNIFF_BYTES {
        &data[..BINARY_SNIFF_BYTES]
    } else {
        data
    };
    if check.contains(&0) {
        return true;
    }
    if is_prefix {
        check = trim_incomplete_utf8_tail(check);
    }
    std::str::from_utf8(check).is_err()
}

/// Infer the dominant line ending convention of text content.
pub fn detect_line_ending(content: &str) -> WorkspaceLineEnding {
    let has_crlf = content.contains("\r\n");
    let without_crlf = if has_crlf {
        content.replace("\r\n", "")
    } else {
        content.to_string()
    };
    let has_lf = without_crlf.contains('\n');
    let has_cr = without_crlf.contains('\r');
    let kinds = u8::from(has_crlf) + u8::from(has_lf) + u8::from(has_cr);
    match (kinds, has_crlf, has_lf) {
        (0, _, _) => WorkspaceLineEnding::None,
        (2..=3, _, _) => WorkspaceLineEnding::Mixed,
        (1, true, _) => WorkspaceLineEnding::Crlf,
        (1, false, true) => WorkspaceLineEnding::Lf,
        _ => WorkspaceLineEnding::Cr,
    }
}

/// Infer a Monaco-compatible language identifier from a relative path.
pub fn infer_language_hint(relative_path: &str) -> &'static str {
    let lower_name = path_name(relative_path).to_lowercase();
    match lower_name.as_str() {
        "dockerfile" => return "dockerfile",
        "makefile" | "gnumakefile" | "justfile" => return "makefile",
        "cmakelists.txt" => return "cmake",
        "gemfile" | "rakefile" => return "ruby",
        ".gitignore" | ".gitattributes" => return "ignore",
        ".editorconfig" => return "ini",
        ".env" => return "dotenv",
        _ => {}
    }
    if lower_name.starts_with(".env.") {
        return "dotenv";
    }
    let Some(suffix) = path_suffix_lower(&lower_name) else {
        return "plaintext";
    };
    match suffix.as_str() {
        ".py" | ".pyi" => "python",
        ".ts" | ".mts" | ".cts" | ".tsx" => "typescript",
        ".js" | ".mjs" | ".cjs" | ".jsx" => "javascript",
        ".vue" | ".html" | ".htm" => "html",
        ".svg" | ".xml" => "xml",
        ".css" => "css",
        ".scss" | ".sass" => "scss",
        ".less" => "less",
        ".json" | ".jsonc" | ".json5" => "json",
        ".md" | ".mdx" | ".markdown" => "markdown",
        ".yaml" | ".yml" => "yaml",
        ".toml" => "toml",
        ".ini" | ".cfg" | ".conf" => "ini",
        ".env" => "dotenv",
        ".sh" | ".bash" | ".zsh" => "shell",
        ".ps1" | ".psm1" => "powershell",
        ".bat" | ".cmd" => "bat",
        ".sql" => "sql",
        ".go" => "go",
        ".rs" => "rust",
        ".java" => "java",
        ".kt" | ".kts" => "kotlin",
        ".cs" => "csharp",
        ".fs" => "fsharp",
        ".c" | ".h" => "c",
        ".cc" | ".cpp" | ".cxx" | ".hpp" | ".hh" => "cpp",
        ".rb" => "ruby",
        ".php" => "php",
        ".swift" => "swift",
        ".lua" => "lua",
        ".r" => "r",
        ".diff" | ".patch" => "diff",
        ".graphql" | ".gql" => "graphql",
        ".proto" => "protobuf",
        ".dockerfile" => "dockerfile",
        _ => "plaintext",
    }
}
