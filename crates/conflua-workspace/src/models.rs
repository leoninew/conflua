use std::collections::HashSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::errors::WorkspaceFilesError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceRootKind {
    Main,
    Worktree,
    Extra,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceEntryKind {
    Dir,
    File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceLineEnding {
    Lf,
    Crlf,
    Cr,
    Mixed,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkspaceGitFileStatus {
    #[serde(rename = "M")]
    Modified,
    #[serde(rename = "A")]
    Added,
    #[serde(rename = "D")]
    Deleted,
    #[serde(rename = "R")]
    Renamed,
    #[serde(rename = "C")]
    Copied,
    #[serde(rename = "U")]
    Unmerged,
    #[serde(rename = "?")]
    Untracked,
    #[serde(rename = "T")]
    TypeChanged,
}

/// Minimal channel descriptor decoupled from storage/domain structs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceChannelRef {
    pub id: String,
    pub name: String,
    pub status: String,
    pub working_path: String,
    pub branch: Option<String>,
}

/// Read-only descriptor for an existing Git linked worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorktreeInfo {
    pub path: String,
    pub branch: Option<String>,
}

/// Resolved read-only workspace image file ready for streaming.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceRawImage {
    pub path: PathBuf,
    pub media_type: String,
    pub size: u64,
}

/// Registered workspace root scoped to a single room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceRoot {
    pub root_id: String,
    pub kind: WorkspaceRootKind,
    pub label: String,
    pub branch: Option<String>,
    pub channel_id: Option<String>,
    pub channel_name: Option<String>,
    pub path: String,
    pub is_git_repo: bool,
}

fn safe_normalize_path(raw: &str) -> String {
    match crate::worktree::normalize_workspace_path(raw) {
        Ok(normalized) => normalized,
        Err(_) => {
            let replaced = raw.replace('\\', "/");
            let trimmed = replaced.trim_end_matches('/');
            if trimmed.is_empty() {
                raw.to_string()
            } else {
                trimmed.to_string()
            }
        }
    }
}

fn safe_identity(raw: &str) -> String {
    match crate::worktree::normalize_workspace_path(raw) {
        Ok(_) => crate::worktree::normalize_workspace_identity(raw),
        Err(_) => safe_normalize_path(raw).to_lowercase(),
    }
}

fn canonical_identity(raw: &str) -> Option<String> {
    let canonical = std::fs::canonicalize(raw).ok()?;
    let identity = safe_identity(&canonical.to_string_lossy());
    if identity.is_empty() {
        None
    } else {
        Some(identity)
    }
}

fn register_root_identities(seen: &mut HashSet<String>, raw: &str) -> Option<String> {
    let lexical = safe_identity(raw);
    let canonical = canonical_identity(raw).filter(|canon| canon != &lexical);
    if seen.contains(&lexical)
        || canonical
            .as_ref()
            .is_some_and(|canon| seen.contains(canon.as_str()))
    {
        return None;
    }
    seen.insert(lexical.clone());
    if let Some(canon) = canonical {
        seen.insert(canon);
    }
    Some(lexical)
}

fn path_label(normalized_path: &str, fallback: &str) -> String {
    normalized_path
        .rsplit('/')
        .find(|segment| !segment.is_empty())
        .filter(|segment| !segment.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

/// Compute SHA-256 digest (FIPS 180-4) without adding an external dependency.
fn sha256_hex_12(input: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(input.len() + 72);
    padded.extend_from_slice(input);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, slot) in w.iter_mut().enumerate().take(16) {
            let base = i * 4;
            *slot = u32::from_be_bytes([
                chunk[base],
                chunk[base + 1],
                chunk[base + 2],
                chunk[base + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    format!("{:08x}{:04x}", h[0], h[1] >> 16)
}

/// Build a deterministic URL-safe root_id from a worktree path's canonical identity.
pub fn make_git_worktree_root_id(path: &str) -> String {
    let identity = safe_identity(path);
    format!("worktree:{}", sha256_hex_12(identity.as_bytes()))
}

pub fn is_valid_git_worktree_root_id(root_id: &str) -> bool {
    root_id.strip_prefix("worktree:").is_some_and(|hex| {
        hex.len() == 12
            && hex
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

/// Build deduplicated room-scoped roots: main, active worktree channels, then Git worktrees.
pub fn build_workspace_roots(
    room_workspace_path: &str,
    channels: &[WorkspaceChannelRef],
    git_worktrees: &[GitWorktreeInfo],
) -> Vec<WorkspaceRoot> {
    let main_path = safe_normalize_path(room_workspace_path);
    let mut roots = vec![WorkspaceRoot {
        root_id: "main".to_string(),
        kind: WorkspaceRootKind::Main,
        label: path_label(&main_path, "main"),
        branch: None,
        channel_id: None,
        channel_name: None,
        path: main_path,
        is_git_repo: false,
    }];
    let mut seen_identities = HashSet::new();
    let _ = register_root_identities(&mut seen_identities, room_workspace_path);

    for channel in channels {
        if channel.status != "active" {
            continue;
        }
        let working_path = safe_normalize_path(&channel.working_path);
        if register_root_identities(&mut seen_identities, &channel.working_path).is_none() {
            continue;
        }
        let trimmed_name = channel.name.trim();
        let label = if trimmed_name.is_empty() {
            path_label(&working_path, &channel.id)
        } else {
            trimmed_name.to_string()
        };
        roots.push(WorkspaceRoot {
            root_id: format!("channel:{}", channel.id),
            kind: WorkspaceRootKind::Worktree,
            label,
            branch: channel.branch.clone(),
            channel_id: Some(channel.id.clone()),
            channel_name: Some(channel.name.clone()),
            path: working_path,
            is_git_repo: false,
        });
    }

    for worktree in git_worktrees {
        if worktree.path.trim().is_empty() {
            continue;
        }
        let wt_path = safe_normalize_path(&worktree.path);
        let Some(identity) = register_root_identities(&mut seen_identities, &worktree.path) else {
            continue;
        };
        roots.push(WorkspaceRoot {
            root_id: format!("worktree:{}", sha256_hex_12(identity.as_bytes())),
            kind: WorkspaceRootKind::Worktree,
            label: path_label(&wt_path, "worktree"),
            branch: worktree.branch.clone(),
            channel_id: None,
            channel_name: None,
            path: wt_path,
            is_git_repo: true,
        });
    }

    roots
}

/// Resolve a registered root_id or reject unknown/cross-room roots.
pub fn resolve_workspace_root<'a>(
    roots: &'a [WorkspaceRoot],
    root_id: &str,
) -> Result<&'a WorkspaceRoot, WorkspaceFilesError> {
    let normalized_id = root_id.trim();
    roots
        .iter()
        .find(|root| root.root_id == normalized_id)
        .ok_or_else(|| WorkspaceFilesError::root_not_found("Workspace root not found"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_standard_vector() {
        // sha256("abc") = ba7816bf8f01cfea...
        assert_eq!(sha256_hex_12(b"abc"), "ba7816bf8f01");
        assert_eq!(sha256_hex_12(b""), "e3b0c44298fc");
    }

    #[test]
    fn validates_worktree_root_id_format() {
        assert!(is_valid_git_worktree_root_id("worktree:012345abcdef"));
        assert!(!is_valid_git_worktree_root_id("worktree:012345ABCDEF"));
        assert!(!is_valid_git_worktree_root_id("worktree:short"));
        assert!(!is_valid_git_worktree_root_id("main"));
    }

    #[test]
    fn normalizes_paths_and_worktree_ids_lexically_matching_python() {
        // Windows drive root preserves trailing slash and strips verbatim prefix.
        assert_eq!(safe_normalize_path("C:/"), "C:/");
        assert_eq!(safe_normalize_path(r"\\?\C:\Repo\..\wt\"), "C:/wt");
        assert_eq!(safe_identity(r"\\?\C:\Repo\..\wt\"), "c:/wt");
        assert_eq!(safe_identity("c:/wt"), "c:/wt");

        // Lexical POSIX normalization collapses `..` and `//` without symlink canonicalization.
        assert_eq!(safe_normalize_path("/var//tmp/repo/../wt/"), "/var/tmp/wt");
        assert_eq!(safe_identity("/var//tmp/repo/../wt/"), "/var/tmp/wt");
        assert_eq!(
            make_git_worktree_root_id("/var//tmp/repo/../wt/"),
            make_git_worktree_root_id("/var/tmp/wt")
        );

        // Deduplicates Windows verbatim vs regular worktree paths identically.
        let roots = build_workspace_roots(
            r"C:\Repo",
            &[WorkspaceChannelRef {
                id: "ch1".into(),
                name: "feat".into(),
                status: "active".into(),
                working_path: r"C:\Repo-feat".into(),
                branch: Some("conflua/feat".into()),
            }],
            &[
                GitWorktreeInfo {
                    path: r"\\?\c:\repo-feat\".into(),
                    branch: Some("conflua/feat".into()),
                },
                GitWorktreeInfo {
                    path: r"\\?\C:\Repo-other".into(),
                    branch: Some("other".into()),
                },
            ],
        );
        assert_eq!(roots.len(), 3);
        assert_eq!(roots[1].root_id, "channel:ch1");
        assert_eq!(roots[2].path, "C:/Repo-other");
        assert_eq!(roots[2].root_id, make_git_worktree_root_id("c:/repo-other"));
    }

    #[cfg(unix)]
    #[test]
    fn build_workspace_roots_deduplicates_symlink_and_canonical_paths() {
        let dir = tempfile::tempdir().unwrap();
        let real_main = dir.path().join("real-repo");
        let real_wt = dir.path().join("real-wt");
        let extra_wt = dir.path().join("extra-wt");
        std::fs::create_dir_all(&real_main).unwrap();
        std::fs::create_dir_all(&real_wt).unwrap();
        std::fs::create_dir_all(&extra_wt).unwrap();

        let link_main = dir.path().join("link-repo");
        let link_wt = dir.path().join("link-wt");
        std::os::unix::fs::symlink(&real_main, &link_main).unwrap();
        std::os::unix::fs::symlink(&real_wt, &link_wt).unwrap();

        let canon_main = std::fs::canonicalize(&real_main).unwrap();
        let canon_wt = std::fs::canonicalize(&real_wt).unwrap();
        let canon_extra = std::fs::canonicalize(&extra_wt).unwrap();

        let roots = build_workspace_roots(
            &link_main.to_string_lossy(),
            &[WorkspaceChannelRef {
                id: "ch1".into(),
                name: "feat".into(),
                status: "active".into(),
                working_path: link_wt.to_string_lossy().into_owned(),
                branch: Some("conflua/feat".into()),
            }],
            &[
                GitWorktreeInfo {
                    path: canon_main.to_string_lossy().into_owned(),
                    branch: Some("main".into()),
                },
                GitWorktreeInfo {
                    path: canon_wt.to_string_lossy().into_owned(),
                    branch: Some("conflua/feat".into()),
                },
                GitWorktreeInfo {
                    path: canon_extra.to_string_lossy().into_owned(),
                    branch: Some("extra".into()),
                },
            ],
        );

        assert_eq!(roots.len(), 3);
        assert_eq!(roots[0].root_id, "main");
        assert_eq!(roots[1].root_id, "channel:ch1");
        assert_eq!(roots[2].branch.as_deref(), Some("extra"));
    }
}
