use std::cmp::Ordering;
use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::dto::{
    WorkspaceFileResponse, WorkspaceSearchMatch, WorkspaceSearchResponse, WorkspaceTreeEntry,
    WorkspaceTreeResponse,
};
use crate::errors::WorkspaceFilesError;
use crate::models::{WorkspaceEntryKind, WorkspaceLineEnding, WorkspaceRawImage, WorkspaceRoot};
use crate::path_policy::{
    detect_binary, detect_line_ending, infer_language_hint, is_ignored_dir_name, is_within_root,
    raw_image_media_type, resolve_sandboxed_path, BINARY_SNIFF_BYTES, DEFAULT_SEARCH_MAX_NODES,
};

fn system_time_to_ms(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn is_hidden_entry(name: &str, _metadata: &fs::Metadata) -> bool {
    if name.starts_with('.') {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
        let attrs = _metadata.file_attributes();
        if (attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)) != 0 {
            return true;
        }
    }
    false
}

fn is_reparse_or_symlink(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if (metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

fn map_fs_err(err: std::io::Error, perm_msg: &str, io_msg: &str) -> WorkspaceFilesError {
    if err.kind() == ErrorKind::PermissionDenied {
        WorkspaceFilesError::permission_denied(perm_msg)
    } else {
        WorkspaceFilesError::io_error(io_msg)
    }
}

fn file_parent_posix(rel_path: &str) -> &str {
    rel_path
        .rsplit_once('/')
        .map(|(parent, _)| parent)
        .unwrap_or("")
}

/// Read-only local filesystem adapter enforcing sandbox and bounded scan limits.
#[derive(Debug, Clone)]
pub struct LocalWorkspaceFileReader {
    max_search_nodes: usize,
}

impl Default for LocalWorkspaceFileReader {
    fn default() -> Self {
        Self::new(DEFAULT_SEARCH_MAX_NODES)
    }
}

impl LocalWorkspaceFileReader {
    pub fn new(max_search_nodes: usize) -> Self {
        Self {
            max_search_nodes: max_search_nodes.max(1),
        }
    }

    pub fn list_tree(
        &self,
        root: &WorkspaceRoot,
        path: &str,
        include_hidden: bool,
        limit: usize,
    ) -> Result<WorkspaceTreeResponse, WorkspaceFilesError> {
        let (root_resolved, target, current_path) =
            resolve_sandboxed_path(&root.path, path, true, false)?;
        let target_meta = fs::metadata(&target).map_err(|err| {
            map_fs_err(
                err,
                "Directory permission denied",
                "Directory cannot be accessed",
            )
        })?;
        if !target_meta.is_dir() {
            return Err(WorkspaceFilesError::new(
                "Target path is not a directory",
                "workspace_not_a_directory",
                422,
            ));
        }

        let dir_iter = fs::read_dir(&target).map_err(|err| {
            map_fs_err(
                err,
                "Directory permission denied",
                "Directory cannot be read",
            )
        })?;

        let mut entries = Vec::new();
        for item_res in dir_iter {
            let Ok(item) = item_res else {
                continue;
            };
            let name = item.file_name().to_string_lossy().to_string();
            if name.eq_ignore_ascii_case(".git") {
                continue;
            }
            let Ok(lstat) = fs::symlink_metadata(item.path()) else {
                continue;
            };
            let mut is_dir = lstat.is_dir();
            let mut effective_meta = lstat.clone();
            if !is_dir && lstat.file_type().is_symlink() {
                if let Ok(resolved_item) = item.path().canonicalize() {
                    if is_within_root(&resolved_item, &root_resolved) {
                        if let Ok(meta) = fs::metadata(&resolved_item) {
                            is_dir = meta.is_dir();
                            effective_meta = meta;
                        }
                    }
                }
            }

            let hidden = is_hidden_entry(&name, &lstat);
            if !include_hidden && hidden {
                continue;
            }
            let kind = if is_dir {
                WorkspaceEntryKind::Dir
            } else {
                WorkspaceEntryKind::File
            };
            let ignored = is_dir && is_ignored_dir_name(&name);
            let entry_path = if current_path.is_empty() {
                name.clone()
            } else {
                format!("{current_path}/{name}")
            };
            let mtime_ms = effective_meta
                .modified()
                .map(system_time_to_ms)
                .unwrap_or(0);
            entries.push(WorkspaceTreeEntry {
                name,
                path: entry_path,
                kind,
                size: if is_dir { 0 } else { effective_meta.len() },
                mtime_ms,
                hidden,
                ignored,
            });
        }

        entries.sort_by(|a, b| {
            let kind_a = if a.kind == WorkspaceEntryKind::Dir {
                0u8
            } else {
                1u8
            };
            let kind_b = if b.kind == WorkspaceEntryKind::Dir {
                0u8
            } else {
                1u8
            };
            kind_a
                .cmp(&kind_b)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.name.cmp(&b.name))
        });

        let truncated = entries.len() > limit;
        entries.truncate(limit);
        Ok(WorkspaceTreeResponse {
            root_id: root.root_id.clone(),
            root_path: root.path.clone(),
            current_path,
            entries,
            truncated,
        })
    }

    pub fn search_paths(
        &self,
        roots: &[WorkspaceRoot],
        query: &str,
        limit: usize,
        timeout_seconds: f64,
    ) -> WorkspaceSearchResponse {
        let needle = query.trim().to_lowercase();
        let deadline = Instant::now() + Duration::from_secs_f64(timeout_seconds.max(0.05));
        let mut visited_nodes = 0usize;
        let mut truncated = false;
        let mut scored: Vec<((u8, usize, String, String), WorkspaceSearchMatch)> = Vec::new();

        for root in roots {
            if truncated {
                break;
            }
            let root_dir = Path::new(&root.path);
            let Ok(root_resolved) = root_dir.canonicalize() else {
                continue;
            };
            if !root_resolved.is_dir() {
                continue;
            }

            let mut queue: VecDeque<(PathBuf, String)> = VecDeque::new();
            queue.push_back((root_resolved, String::new()));

            while let Some((current_dir, rel_dir)) = queue.pop_front() {
                if Instant::now() >= deadline || visited_nodes >= self.max_search_nodes {
                    truncated = true;
                    break;
                }
                let Ok(read_dir) = fs::read_dir(&current_dir) else {
                    continue;
                };
                let mut children: Vec<(String, PathBuf)> = read_dir
                    .filter_map(Result::ok)
                    .map(|entry| {
                        (
                            entry.file_name().to_string_lossy().to_string(),
                            entry.path(),
                        )
                    })
                    .collect();
                children.sort_by(|(na, _), (nb, _)| {
                    na.to_lowercase()
                        .cmp(&nb.to_lowercase())
                        .then_with(|| na.cmp(nb))
                });

                for (name, item_path) in children {
                    visited_nodes += 1;
                    if visited_nodes > self.max_search_nodes || Instant::now() >= deadline {
                        truncated = true;
                        break;
                    }
                    if name.eq_ignore_ascii_case(".git") {
                        continue;
                    }
                    let Ok(lstat) = fs::symlink_metadata(&item_path) else {
                        continue;
                    };
                    if is_reparse_or_symlink(&lstat) {
                        continue;
                    }

                    let rel_path = if rel_dir.is_empty() {
                        name.clone()
                    } else {
                        format!("{rel_dir}/{name}")
                    };
                    if lstat.is_dir() {
                        if is_ignored_dir_name(&name) {
                            continue;
                        }
                        queue.push_back((item_path, rel_path));
                        continue;
                    }

                    let rel_folded = rel_path.to_lowercase();
                    let name_folded = name.to_lowercase();
                    if !needle.is_empty() && !rel_folded.contains(&needle) {
                        continue;
                    }

                    let rank = if needle.is_empty() || name_folded == needle {
                        0
                    } else if name_folded.starts_with(&needle) {
                        1
                    } else if name_folded.contains(&needle) {
                        2
                    } else {
                        3
                    };
                    let directory = file_parent_posix(&rel_path).to_string();
                    scored.push((
                        (rank, rel_path.len(), root.root_id.clone(), rel_folded),
                        WorkspaceSearchMatch {
                            root_id: root.root_id.clone(),
                            root_label: root.label.clone(),
                            path: rel_path,
                            name,
                            directory,
                        },
                    ));
                    if needle.is_empty() && scored.len() >= limit {
                        truncated = true;
                        break;
                    }
                }
                if truncated {
                    break;
                }
            }
        }

        scored.sort_by(|(ka, _), (kb, _)| match ka.0.cmp(&kb.0) {
            Ordering::Equal => {
                ka.1.cmp(&kb.1)
                    .then_with(|| ka.2.cmp(&kb.2))
                    .then_with(|| ka.3.cmp(&kb.3))
            }
            other => other,
        });
        if scored.len() > limit {
            truncated = true;
        }
        let matches = scored
            .into_iter()
            .take(limit)
            .map(|(_, item)| item)
            .collect();
        WorkspaceSearchResponse {
            query: query.to_string(),
            matches,
            truncated,
        }
    }

    pub fn read_file(
        &self,
        root: &WorkspaceRoot,
        path: &str,
        max_bytes: usize,
    ) -> Result<WorkspaceFileResponse, WorkspaceFilesError> {
        let (_root_resolved, target, rel_path) =
            resolve_sandboxed_path(&root.path, path, false, false)?;
        let file_meta = fs::metadata(&target)
            .map_err(|err| map_fs_err(err, "File permission denied", "File cannot be accessed"))?;
        if !file_meta.is_file() {
            return Err(WorkspaceFilesError::new(
                "Target path is not a regular file",
                "workspace_not_a_file",
                422,
            ));
        }

        let size = file_meta.len();
        let mtime_ms = file_meta.modified().map(system_time_to_ms).unwrap_or(0);
        let language_hint = infer_language_hint(&rel_path).to_string();

        let mut file = File::open(&target)
            .map_err(|err| map_fs_err(err, "File permission denied", "File cannot be read"))?;

        if size > max_bytes as u64 {
            let mut prefix = Vec::with_capacity(BINARY_SNIFF_BYTES);
            file.by_ref()
                .take(BINARY_SNIFF_BYTES as u64)
                .read_to_end(&mut prefix)
                .map_err(|err| map_fs_err(err, "File permission denied", "File cannot be read"))?;
            let is_binary = detect_binary(&prefix, true);
            return Ok(WorkspaceFileResponse {
                root_id: root.root_id.clone(),
                path: rel_path,
                content: String::new(),
                size,
                mtime_ms,
                is_binary,
                truncated: true,
                encoding: if is_binary { "binary" } else { "utf-8" }.to_string(),
                line_ending: WorkspaceLineEnding::None,
                language_hint,
            });
        }

        let mut raw = Vec::with_capacity(size as usize);
        file.take((max_bytes as u64) + 1)
            .read_to_end(&mut raw)
            .map_err(|err| map_fs_err(err, "File permission denied", "File cannot be read"))?;

        if raw.len() > max_bytes {
            let prefix_len = raw.len().min(BINARY_SNIFF_BYTES);
            let is_binary = detect_binary(&raw[..prefix_len], true);
            return Ok(WorkspaceFileResponse {
                root_id: root.root_id.clone(),
                path: rel_path,
                content: String::new(),
                size: size.max(raw.len() as u64),
                mtime_ms,
                is_binary,
                truncated: true,
                encoding: if is_binary { "binary" } else { "utf-8" }.to_string(),
                line_ending: WorkspaceLineEnding::None,
                language_hint,
            });
        }

        if detect_binary(&raw, false) {
            return Ok(WorkspaceFileResponse {
                root_id: root.root_id.clone(),
                path: rel_path,
                content: String::new(),
                size: raw.len() as u64,
                mtime_ms,
                is_binary: true,
                truncated: false,
                encoding: "binary".to_string(),
                line_ending: WorkspaceLineEnding::None,
                language_hint,
            });
        }

        let content = String::from_utf8(raw).expect("detect_binary verified UTF-8");
        let len = content.len() as u64;
        let line_ending = detect_line_ending(&content);
        Ok(WorkspaceFileResponse {
            root_id: root.root_id.clone(),
            path: rel_path,
            content,
            size: len,
            mtime_ms,
            is_binary: false,
            truncated: false,
            encoding: "utf-8".to_string(),
            line_ending,
            language_hint,
        })
    }

    pub fn read_raw_image(
        &self,
        root: &WorkspaceRoot,
        path: &str,
        max_bytes: u64,
    ) -> Result<WorkspaceRawImage, WorkspaceFilesError> {
        let (_root_resolved, target, rel_path) =
            resolve_sandboxed_path(&root.path, path, false, false)?;
        let file_meta = fs::metadata(&target)
            .map_err(|err| map_fs_err(err, "File permission denied", "File cannot be accessed"))?;
        if !file_meta.is_file() {
            return Err(WorkspaceFilesError::new(
                "Target path is not a regular file",
                "workspace_not_a_file",
                422,
            ));
        }

        let target_name = target.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let media_type = raw_image_media_type(&rel_path);
        let resolved_media_type = raw_image_media_type(target_name);
        let (Some(_), Some(resolved_mime)) = (media_type, resolved_media_type) else {
            return Err(WorkspaceFilesError::new(
                "Unsupported image media type",
                "workspace_unsupported_media_type",
                415,
            ));
        };

        let size = file_meta.len();
        if size > max_bytes {
            return Err(WorkspaceFilesError::new(
                "Workspace image exceeds size limit",
                "workspace_file_too_large",
                413,
            ));
        }

        Ok(WorkspaceRawImage {
            path: target,
            media_type: resolved_mime.to_string(),
            size,
        })
    }
}
