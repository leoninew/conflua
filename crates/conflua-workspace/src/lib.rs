//! Read-only workspace file browser, path safety policy, and Git inspection.

pub mod dto;
pub mod errors;
pub mod local_files;
pub mod local_git;
mod local_git_history;
pub mod local_git_write;
pub mod models;
pub mod path_policy;
pub mod repository;
pub mod service;
pub mod worktree;

pub use dto::{
    WorkspaceBusyAgent, WorkspaceFileResponse, WorkspaceGitChangesResponse,
    WorkspaceGitCommitDetailResponse, WorkspaceGitCommitDiffResponse, WorkspaceGitCommitFileChange,
    WorkspaceGitCommitRef, WorkspaceGitCommitStats, WorkspaceGitCommitSummary,
    WorkspaceGitDiffResponse, WorkspaceGitFileChange, WorkspaceGitInProgressOp,
    WorkspaceGitLogResponse, WorkspaceGitPullMode, WorkspaceGitRefItem, WorkspaceGitRefKind,
    WorkspaceGitRefsResponse, WorkspaceGitRootChanges, WorkspaceGitWriteResult, WorkspaceRootItem,
    WorkspaceRootsResponse, WorkspaceSearchMatch, WorkspaceSearchResponse, WorkspaceTreeEntry,
    WorkspaceTreeResponse,
};
pub use errors::WorkspaceFilesError;
pub use local_files::LocalWorkspaceFileReader;
pub use local_git::LocalWorkspaceGitReader;
pub use local_git_write::{
    sanitize_git_output, WorkspaceGitWriteGuard, WorkspaceGitWriteLock, MAX_GIT_COMMIT_MESSAGE_LEN,
    MAX_GIT_WRITE_PATHS,
};
pub use models::{
    build_workspace_roots, is_valid_git_worktree_root_id, make_git_worktree_root_id,
    resolve_workspace_root, GitWorktreeInfo, WorkspaceChannelRef, WorkspaceEntryKind,
    WorkspaceGitFileStatus, WorkspaceLineEnding, WorkspaceRawImage, WorkspaceRoot,
    WorkspaceRootKind,
};
pub use path_policy::{
    delivery_raster_image_media_type, detect_binary, detect_line_ending, infer_language_hint,
    is_ignored_dir_name, is_within_root, normalize_relative_path, raw_image_media_type,
    resolve_sandboxed_path, BINARY_SNIFF_BYTES, DEFAULT_FILE_MAX_BYTES,
    DEFAULT_GIT_LOCAL_WRITE_TIMEOUT_SECONDS, DEFAULT_GIT_LOG_LIMIT, DEFAULT_GIT_MAX_FILES,
    DEFAULT_GIT_REMOTE_TIMEOUT_SECONDS, DEFAULT_GIT_TIMEOUT_SECONDS, DEFAULT_RAW_IMAGE_MAX_BYTES,
    DEFAULT_SEARCH_LIMIT, DEFAULT_SEARCH_MAX_NODES, DEFAULT_SEARCH_TIMEOUT_SECONDS,
    DEFAULT_TREE_LIMIT, DEFAULT_UNIFIED_DIFF_MAX_CHARS, IGNORED_DIR_NAMES, MAX_GIT_BRANCH_LEN,
    MAX_GIT_LOG_LIMIT, MAX_GIT_LOG_SKIP, MAX_GIT_OUTPUT_BYTES, MAX_GIT_SEARCH_LEN,
    MAX_SEARCH_LIMIT, MAX_TREE_LIMIT,
};
pub use repository::{
    normalize_repository_url, GitRepositoryResolver, DEFAULT_NEGATIVE_CACHE_TTL_SECONDS,
};
pub use service::WorkspaceFilesService;
pub use worktree::{
    candidate_worktree_slugs, derive_worktree_slug, derive_worktree_slug_at,
    normalize_workspace_identity, normalize_workspace_path, normalize_worktree_base_branch,
    normalize_worktree_branch_name, normalize_worktree_name, sibling_worktree_path,
    workspace_in_use, worktree_branch_name, CreatedWorktree, GitWorktreeDriver,
    ResolvedWorktreeBase, RoomWorktreeContext, WorktreeRemovalPreview, WorktreeRemovalState,
    GIT_WORKTREE_TIMEOUT_SECONDS, WORKTREE_NAME_MAX_LENGTH,
};

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    use tempfile::tempdir;

    use super::*;

    fn git(cwd: &Path, args: &[&str]) {
        let output = Command::new("git")
            .current_dir(cwd)
            .args(args)
            .output()
            .expect("git must execute");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn init_repo(dir: &Path) {
        git(dir, &["init", "-b", "main"]);
        git(dir, &["config", "user.email", "test@example.com"]);
        git(dir, &["config", "user.name", "Tester"]);
        fs::write(
            dir.join("hello.rs"),
            "fn main() {\n    println!(\"hi\");\n}\n",
        )
        .unwrap();
        fs::write(dir.join("delete_me.txt"), "gone\n").unwrap();
        git(dir, &["add", "."]);
        git(dir, &["commit", "-m", "init"]);
    }

    #[test]
    fn path_policy_blocks_traversal_absolute_nul_and_git() {
        assert_eq!(
            normalize_relative_path("src/./lib.rs", false).unwrap(),
            "src/lib.rs"
        );
        assert_eq!(normalize_relative_path("", true).unwrap(), "");
        assert_eq!(
            normalize_relative_path("", false).unwrap_err().status_code,
            422
        );
        assert_eq!(
            normalize_relative_path("../secret", false)
                .unwrap_err()
                .code,
            "workspace_path_invalid"
        );
        assert_eq!(
            normalize_relative_path("/etc/passwd", false)
                .unwrap_err()
                .code,
            "workspace_path_invalid"
        );
        assert_eq!(
            normalize_relative_path("C:\\Windows\\win.ini", false)
                .unwrap_err()
                .code,
            "workspace_path_invalid"
        );
        assert_eq!(
            normalize_relative_path("foo\0bar", false).unwrap_err().code,
            "workspace_path_invalid"
        );
        let git_err = normalize_relative_path(".git/config", false).unwrap_err();
        assert_eq!(git_err.code, "workspace_path_forbidden");
        assert_eq!(git_err.status_code, 403);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_escape_is_blocked_for_existing_and_missing_leaf() {
        use std::os::unix::fs::symlink;

        let outer = tempdir().unwrap();
        let root_dir = outer.path().join("workspace");
        let outside_dir = outer.path().join("outside");
        fs::create_dir_all(&root_dir).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();
        fs::write(outside_dir.join("secret.txt"), "top-secret").unwrap();

        symlink(outside_dir.join("secret.txt"), root_dir.join("escape_file")).unwrap();
        symlink(&outside_dir, root_dir.join("escape_dir")).unwrap();

        let err = resolve_sandboxed_path(&root_dir, "escape_file", false, false).unwrap_err();
        assert_eq!(err.code, "workspace_path_forbidden");
        assert_eq!(err.status_code, 403);

        let err_missing =
            resolve_sandboxed_path(&root_dir, "escape_dir/new.txt", false, true).unwrap_err();
        assert_eq!(err_missing.code, "workspace_path_forbidden");
        assert_eq!(err_missing.status_code, 403);

        // Symlink inside root pointing inside root is allowed.
        fs::write(root_dir.join("ok.txt"), "hello").unwrap();
        symlink(root_dir.join("ok.txt"), root_dir.join("alias.txt")).unwrap();
        assert!(resolve_sandboxed_path(&root_dir, "alias.txt", false, false).is_ok());
    }

    #[test]
    fn file_reader_handles_tree_search_binary_truncation_and_images() {
        let dir = tempdir().unwrap();
        let root_path = dir.path();
        fs::create_dir_all(root_path.join("src")).unwrap();
        fs::create_dir_all(root_path.join("node_modules/pkg")).unwrap();
        fs::create_dir_all(root_path.join(".git")).unwrap();
        fs::write(root_path.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(root_path.join(".hidden"), "h").unwrap();
        fs::write(root_path.join("node_modules/pkg/index.js"), "x").unwrap();
        fs::write(root_path.join("blob.bin"), [0u8, 1, 2, 3]).unwrap();
        fs::write(root_path.join("big.txt"), "a".repeat(2048)).unwrap();
        fs::write(
            root_path.join("pic.png"),
            [137u8, 80, 78, 71, 13, 10, 26, 10],
        )
        .unwrap();
        fs::write(root_path.join("notes.txt"), "not an image").unwrap();

        let service = WorkspaceFilesService::default().with_limits(1024, 1024, 2.0, 100, 4096);
        let roots = build_workspace_roots(&root_path.to_string_lossy(), &[], &[]);

        let tree_no_hidden = service.tree(&roots, "main", "", false, None).unwrap();
        assert!(tree_no_hidden
            .entries
            .iter()
            .all(|e| e.name != ".git" && e.name != ".hidden"));
        let nm = tree_no_hidden
            .entries
            .iter()
            .find(|e| e.name == "node_modules")
            .unwrap();
        assert!(nm.ignored);

        let search = service.search(&roots, "main", None, None).unwrap();
        assert_eq!(search.matches.len(), 1);
        assert_eq!(search.matches[0].path, "src/main.rs");

        let bin = service.read_file(&roots, "main", "blob.bin").unwrap();
        assert!(bin.is_binary);
        assert_eq!(bin.encoding, "binary");
        assert!(bin.content.is_empty());

        let big = service.read_file(&roots, "main", "big.txt").unwrap();
        assert!(big.truncated);
        assert!(!big.is_binary);
        assert!(big.content.is_empty());

        let img = service.read_raw_image(&roots, "main", "pic.png").unwrap();
        assert_eq!(img.media_type, "image/png");

        let unsupported = service
            .read_raw_image(&roots, "main", "notes.txt")
            .unwrap_err();
        assert_eq!(unsupported.status_code, 415);
        assert_eq!(unsupported.code, "workspace_unsupported_media_type");

        let file_resp = service.read_file(&roots, "main", "src/main.rs").unwrap();
        assert_eq!(file_resp.language_hint, "rust");
        assert_eq!(file_resp.line_ending, WorkspaceLineEnding::Lf);
        let json_val = serde_json::to_value(&file_resp).unwrap();
        assert!(json_val.get("rootId").is_some());
        assert!(json_val.get("lineEnding").is_some());
        assert!(json_val.get("languageHint").is_some());
        assert!(json_val.get("mtimeMs").is_some());
    }

    #[test]
    fn git_reader_discovers_worktrees_changes_and_diffs() {
        let outer = tempdir().unwrap();
        let repo = outer.path().join("repo");
        let wt = outer.path().join("repo-feat");
        fs::create_dir_all(&repo).unwrap();
        init_repo(&repo);
        git(
            &repo,
            &["worktree", "add", "-b", "feat", wt.to_str().unwrap()],
        );

        fs::write(
            repo.join("hello.rs"),
            "fn main() {\n    println!(\"hello rust\");\n}\n",
        )
        .unwrap();
        fs::remove_file(repo.join("delete_me.txt")).unwrap();
        fs::write(repo.join("new_file.txt"), "added\n").unwrap();

        let service = WorkspaceFilesService::default();
        let discovered = service.discover_git_worktrees(repo.to_str().unwrap());
        assert!(discovered.len() >= 2);
        assert!(discovered
            .iter()
            .any(|item| item.branch.as_deref() == Some("feat")));

        let roots = build_workspace_roots(repo.to_str().unwrap(), &[], &discovered);
        let roots_resp = service.list_roots("room-1", &roots);
        assert_eq!(roots_resp.roots[0].root_id, "main");
        assert!(roots_resp.roots[0].is_git_repo);
        assert_eq!(roots_resp.roots[0].branch.as_deref(), Some("main"));
        assert!(roots_resp.roots.len() >= 2);

        let changes = service.git_changes("room-1", &roots, Some("main")).unwrap();
        assert_eq!(changes.total_count, 3);
        let main_files = &changes.roots[0].files;
        assert!(main_files
            .iter()
            .any(|f| f.path == "hello.rs" && f.status == WorkspaceGitFileStatus::Modified));
        assert!(main_files
            .iter()
            .any(|f| f.path == "delete_me.txt" && f.status == WorkspaceGitFileStatus::Deleted));
        assert!(main_files
            .iter()
            .any(|f| f.path == "new_file.txt" && f.status == WorkspaceGitFileStatus::Untracked));

        let diff = service.git_diff(&roots, "main", "hello.rs").unwrap();
        assert_eq!(diff.status, WorkspaceGitFileStatus::Modified);
        assert!(diff.original_exists && diff.modified_exists);
        assert!(diff.unified_diff.contains("-    println!(\"hi\");"));
        assert!(diff.unified_diff.contains("+    println!(\"hello rust\");"));

        let added_diff = service.git_diff(&roots, "main", "new_file.txt").unwrap();
        assert!(!added_diff.original_exists && added_diff.modified_exists);
        assert!(added_diff.unified_diff.contains("+added"));

        let deleted_diff = service.git_diff(&roots, "main", "delete_me.txt").unwrap();
        assert!(deleted_diff.original_exists && !deleted_diff.modified_exists);
        assert!(deleted_diff.unified_diff.contains("-gone"));
    }

    #[test]
    fn worktree_naming_and_path_rules_match_python_contract() {
        assert_eq!(normalize_worktree_name(" AI-MCP ").unwrap(), "ai-mcp");
        assert_eq!(normalize_worktree_name("a").unwrap(), "a");
        assert_eq!(
            normalize_worktree_name("CON").unwrap_err().code,
            "worktree_name_invalid"
        );
        assert_eq!(
            normalize_worktree_name("-bad").unwrap_err().code,
            "worktree_name_invalid"
        );
        assert_eq!(
            normalize_worktree_base_branch("release/v1").unwrap(),
            "release/v1"
        );
        assert_eq!(
            normalize_worktree_base_branch("bad..ref").unwrap_err().code,
            "worktree_base_branch_invalid"
        );
        assert_eq!(
            normalize_worktree_base_branch("foo.lock").unwrap_err().code,
            "worktree_base_branch_invalid"
        );

        assert_eq!(derive_worktree_slug("API Gateway 2"), "api-gateway-2");
        let epoch = std::time::UNIX_EPOCH;
        assert_eq!(derive_worktree_slug_at("中文频道", epoch), "wt-0101-1");
        let fallback_candidates = candidate_worktree_slugs("wt-0101-1", 4);
        assert_eq!(
            fallback_candidates,
            vec!["wt-0101-1", "wt-0101-2", "wt-0101-3", "wt-0101-4"]
        );

        assert_eq!(
            sibling_worktree_path("/tmp/my-repo", "feat").unwrap(),
            "/tmp/my-repo-feat"
        );
        assert_eq!(
            sibling_worktree_path("/", "feat").unwrap_err().code,
            "worktree_parent_required"
        );
        assert_eq!(worktree_branch_name("feat"), "conflua/feat");
    }

    #[test]
    fn worktree_driver_context_create_preview_and_remove_lifecycle() {
        let outer = tempdir().unwrap();
        let repo = outer.path().join("demo");
        let subdir = repo.join("sub");
        let non_git = outer.path().join("plain");
        fs::create_dir_all(&subdir).unwrap();
        fs::create_dir_all(&non_git).unwrap();
        init_repo(&repo);
        git(&repo, &["branch", "release/v1"]);

        let driver = GitWorktreeDriver::default();

        // 1. Non-git directory
        let non_ctx = driver.worktree_context(non_git.to_str().unwrap());
        assert!(!non_ctx.is_git_repo);
        assert!(!non_ctx.is_repository_root);
        assert_eq!(non_ctx.error_code.as_deref(), Some("worktree_git_failed"));

        // 2. Subdirectory of git repo -> isGitRepo=true, isRepositoryRoot=false
        let sub_ctx = driver.worktree_context(subdir.to_str().unwrap());
        assert!(sub_ctx.is_git_repo);
        assert!(!sub_ctx.is_repository_root);
        assert_eq!(
            sub_ctx.error_code.as_deref(),
            Some("worktree_repository_root_required")
        );

        // 3. Repository root -> full metadata
        let root_ctx = driver.worktree_context(repo.to_str().unwrap());
        assert!(root_ctx.is_git_repo);
        assert!(root_ctx.is_repository_root);
        assert_eq!(root_ctx.current_branch.as_deref(), Some("main"));
        assert!(root_ctx.head_commit.as_ref().is_some_and(|c| c.len() == 40));
        assert!(root_ctx.head_short_commit.is_some());
        assert_eq!(root_ctx.branches.first().map(String::as_str), Some("main"));
        assert!(root_ctx.branches.iter().any(|b| b == "release/v1"));
        assert!(root_ctx.error_code.is_none());

        // 4. Missing base_branch rejected strictly (never falls back to HEAD)
        let missing_err = driver
            .create_worktree(
                repo.to_str().unwrap(),
                "feat",
                Some("bad-base"),
                Some("nonexistent-branch"),
                &[],
            )
            .unwrap_err();
        assert_eq!(missing_err.code, "worktree_base_branch_not_found");

        // 5. Explicit worktree_name + base_branch
        let created = driver
            .create_worktree(
                repo.to_str().unwrap(),
                "Feature One",
                Some("api"),
                Some("release/v1"),
                &[],
            )
            .unwrap();
        assert!(created.working_path.ends_with("/demo-api"));
        assert_eq!(created.branch, "conflua/api");
        assert_eq!(created.base_branch.as_deref(), Some("release/v1"));
        assert_eq!(created.base_commit, root_ctx.head_commit.unwrap());
        assert!(Path::new(&created.working_path).is_dir());

        // 6. Auto-derived slug avoids collision with demo-api
        let created2 = driver
            .create_worktree(repo.to_str().unwrap(), "api", None, None, &[])
            .unwrap();
        assert!(created2.working_path.ends_with("/demo-api-2"));
        assert_eq!(created2.branch, "conflua/api-2");

        // 7. Dirty worktree blocks removal preview
        let wt1_path = Path::new(&created.working_path);
        fs::write(wt1_path.join("dirty.txt"), "untracked\n").unwrap();
        let dirty_preview = driver.preview_removal(
            repo.to_str().unwrap(),
            &created.working_path,
            Some(&created.branch),
            created.base_branch.as_deref(),
            Some(&created.base_commit),
        );
        assert!(dirty_preview.directory_exists);
        assert!(dirty_preview.is_valid_worktree);
        assert!(dirty_preview.is_dirty);
        assert_eq!(dirty_preview.uncommitted_changes_count, 1);
        assert!(!dirty_preview.can_remove_worktree);
        assert_eq!(
            dirty_preview.worktree_block_reason.as_deref(),
            Some("worktree_dirty")
        );
        assert!(driver
            .remove_worktree(repo.to_str().unwrap(), &created.working_path)
            .is_err());

        // 8. Commit on worktree branch -> clean worktree, unmerged commit requires force delete
        git(wt1_path, &["add", "dirty.txt"]);
        git(wt1_path, &["commit", "-m", "unmerged work"]);
        let unmerged_preview = driver.preview_removal(
            repo.to_str().unwrap(),
            &created.working_path,
            Some(&created.branch),
            created.base_branch.as_deref(),
            Some(&created.base_commit),
        );
        assert!(!unmerged_preview.is_dirty);
        assert!(unmerged_preview.can_remove_worktree);
        assert!(unmerged_preview.branch_exists);
        assert_eq!(unmerged_preview.unmerged_commit_count, 1);
        assert!(!unmerged_preview.is_branch_merged_or_unchanged);
        assert!(unmerged_preview.can_delete_branch);
        assert!(unmerged_preview.requires_force_delete_branch);
        assert!(unmerged_preview.branch_block_reason.is_none());

        // 9. Remove clean worktree, safe delete fails on unmerged, force delete succeeds
        driver
            .remove_worktree(repo.to_str().unwrap(), &created.working_path)
            .unwrap();
        assert!(!wt1_path.exists());
        assert_eq!(
            driver
                .delete_branch(repo.to_str().unwrap(), &created.branch, false, None)
                .unwrap_err()
                .code,
            "worktree_branch_delete_failed"
        );
        driver
            .delete_branch(repo.to_str().unwrap(), &created.branch, true, None)
            .unwrap();

        // 10. Clean unchanged worktree2 can be removed and safe-deleted
        let p2 = driver.preview_removal(
            repo.to_str().unwrap(),
            &created2.working_path,
            Some(&created2.branch),
            created2.base_branch.as_deref(),
            Some(&created2.base_commit),
        );
        assert!(p2.can_remove_worktree);
        assert!(p2.is_branch_merged_or_unchanged);
        assert!(!p2.requires_force_delete_branch);
        driver
            .remove_worktree(repo.to_str().unwrap(), &created2.working_path)
            .unwrap();
        driver
            .delete_branch(
                repo.to_str().unwrap(),
                &created2.branch,
                false,
                p2.branch_tip.as_deref(),
            )
            .unwrap();
    }
}
