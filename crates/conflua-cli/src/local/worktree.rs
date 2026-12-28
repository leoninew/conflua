use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

use super::{normalize_workspace_identity, normalize_workspace_path};
use crate::client::ConfluaClientError;

const WORKTREE_NAME_MAX_LENGTH: usize = 48;

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

pub fn normalize_worktree_name(value: &str) -> Result<String, ConfluaClientError> {
    let normalized = value.trim().to_ascii_lowercase();
    if WINDOWS_RESERVED_NAMES.contains(&normalized.as_str()) {
        return Err(ConfluaClientError::new(
            2,
            "worktree_name_invalid",
            "Worktree 短名不能使用 Windows 保留设备名（如 CON、NUL、AUX、PRN）",
        ));
    }
    let bytes = normalized.as_bytes();
    let valid_len = !bytes.is_empty() && bytes.len() <= WORKTREE_NAME_MAX_LENGTH;
    let valid_edges = valid_len
        && bytes[0].is_ascii_alphanumeric()
        && bytes[bytes.len() - 1].is_ascii_alphanumeric();
    let valid_chars = bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'_');
    if !(valid_edges && valid_chars) {
        return Err(ConfluaClientError::new(
            2,
            "worktree_name_invalid",
            "Worktree 短名仅支持 1–48 位英文字母、数字、连字符和下划线，且须以字母或数字开头和结尾",
        ));
    }
    Ok(normalized)
}

fn normalize_git_ref_name(
    value: &str,
    message: &str,
    code: &str,
) -> Result<String, ConfluaClientError> {
    let ref_name = value.trim();
    let forbidden_char = |c: char| {
        c.is_control() || c.is_whitespace() || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
    };
    if ref_name.is_empty()
        || ref_name == "@"
        || ref_name.starts_with(['/', '.', '-'])
        || ref_name.ends_with(['/', '.'])
        || ref_name.contains("//")
        || ref_name.contains("..")
        || ref_name.contains("@{")
        || ref_name.chars().any(forbidden_char)
    {
        return Err(ConfluaClientError::new(2, code, message));
    }
    for component in ref_name.split('/') {
        if component.is_empty()
            || component.starts_with('.')
            || component.ends_with('.')
            || component.ends_with(".lock")
        {
            return Err(ConfluaClientError::new(2, code, message));
        }
    }
    Ok(ref_name.to_string())
}

pub fn normalize_worktree_branch_name(value: &str) -> Result<String, ConfluaClientError> {
    normalize_git_ref_name(
        value,
        "Worktree 分支名不符合 Git 分支命名规范",
        "worktree_branch_invalid",
    )
}

pub fn normalize_worktree_base_branch(value: &str) -> Result<String, ConfluaClientError> {
    normalize_git_ref_name(
        value,
        "基准分支或引用不符合 Git 命名规范",
        "worktree_base_branch_invalid",
    )
}

pub fn sibling_worktree_path(
    source_workspace_path: &str,
    slug: &str,
) -> Result<String, ConfluaClientError> {
    let normalized_source = normalize_workspace_path(source_workspace_path);
    let parsed = Path::new(&normalized_source);
    let repo_name = parsed
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty());
    let parent = parsed.parent();
    match (parent, repo_name) {
        (Some(parent_dir), Some(name)) if parent_dir != parsed => {
            let target = parent_dir.join(format!("{name}-{slug}"));
            Ok(normalize_workspace_path(&target.to_string_lossy()))
        }
        _ => Err(ConfluaClientError::new(
            2,
            "worktree_parent_required",
            "仓库位于根目录，无法在同级目录创建 worktree",
        )),
    }
}

fn run_git_raw(source: &str, args: &[&str]) -> Result<std::process::Output, ConfluaClientError> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(source)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.output()
        .map_err(|_| ConfluaClientError::new(2, "worktree_git_unavailable", "无法完成 Git 操作"))
}

fn run_git(source: &str, args: &[&str]) -> Result<String, ConfluaClientError> {
    let out = run_git_raw(source, args)?;
    if !out.status.success() {
        return Err(ConfluaClientError::new(
            2,
            "worktree_git_failed",
            "Git 操作失败，请核对仓库状态",
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn primary_repo_root(checkout_root: &str, common_dir: &str) -> String {
    let common_resolved =
        std::fs::canonicalize(common_dir).unwrap_or_else(|_| Path::new(common_dir).to_path_buf());
    let is_dot_git = common_resolved
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(".git"));
    if is_dot_git {
        if let Some(parent) = common_resolved.parent() {
            if parent != common_resolved {
                return normalize_workspace_path(&parent.to_string_lossy());
            }
        }
    }
    checkout_root.to_string()
}

pub fn create_sibling_worktree(
    name: &str,
    repo: &Path,
    branch: Option<&str>,
    base_branch: Option<&str>,
) -> Result<Value, ConfluaClientError> {
    let slug = normalize_worktree_name(name)?;
    let resolved_branch = match branch {
        Some(b) => normalize_worktree_branch_name(b)?,
        None => format!("conflua/{slug}"),
    };
    let explicit_base = match base_branch.map(str::trim).filter(|s| !s.is_empty()) {
        Some(b) => Some(normalize_worktree_base_branch(b)?),
        None => None,
    };

    let repo_str = repo.to_string_lossy();
    let top_level = run_git(&repo_str, &["rev-parse", "--show-toplevel"])?;
    let checkout_canonical =
        std::fs::canonicalize(&top_level).unwrap_or_else(|_| Path::new(&top_level).to_path_buf());
    let checkout_root = normalize_workspace_path(&checkout_canonical.to_string_lossy());
    let common_dir = run_git(
        &checkout_root,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let repo_root = primary_repo_root(&checkout_root, &common_dir);
    let target_path = sibling_worktree_path(&repo_root, &slug)?;

    // Resolve base branch + commit
    let (resolved_base_branch, commit) = match explicit_base {
        Some(base) => {
            let rev = format!("{base}^{{commit}}");
            let out = run_git_raw(
                &checkout_root,
                &["rev-parse", "--verify", "--quiet", "--end-of-options", &rev],
            )?;
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !out.status.success() || stdout.is_empty() {
                return Err(ConfluaClientError::new(
                    2,
                    "worktree_base_branch_not_found",
                    format!("基准分支或引用不存在：{base}"),
                ));
            }
            (Some(base), stdout)
        }
        None => {
            let commit = run_git(&checkout_root, &["rev-parse", "--verify", "HEAD^{commit}"])?;
            let branch_out = run_git_raw(
                &checkout_root,
                &["symbolic-ref", "--quiet", "--short", "HEAD"],
            )?;
            let current = String::from_utf8_lossy(&branch_out.stdout)
                .trim()
                .to_string();
            let current_opt = if branch_out.status.success() && !current.is_empty() {
                Some(current)
            } else {
                None
            };
            (current_opt, commit)
        }
    };

    // Availability checks
    let target = Path::new(&target_path);
    if target.exists() || target.symlink_metadata().is_ok() {
        return Err(ConfluaClientError::new(
            3,
            "worktree_path_exists",
            "Worktree 目录已存在",
        ));
    }
    let ref_name = format!("refs/heads/{resolved_branch}");
    let existing_refs = run_git(
        &checkout_root,
        &["for-each-ref", "--format=%(refname)", "--", &ref_name],
    )?;
    if !existing_refs.is_empty() {
        return Err(ConfluaClientError::new(
            3,
            "worktree_branch_exists",
            "Worktree 分支已存在",
        ));
    }

    // Create worktree
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|_| {
            ConfluaClientError::new(2, "worktree_git_failed", "无法创建 worktree 父目录")
        })?;
    }
    run_git(
        &checkout_root,
        &[
            "worktree",
            "add",
            "-b",
            &resolved_branch,
            "--",
            &target_path,
            &commit,
        ],
    )?;

    // Verify identity
    let src_common = run_git(
        &checkout_root,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let dst_common = run_git(
        &target_path,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let dst_top = run_git(&target_path, &["rev-parse", "--show-toplevel"])?;
    let dst_head = run_git(&target_path, &["rev-parse", "HEAD"])?;
    let dst_sym = run_git(&target_path, &["symbolic-ref", "HEAD"])?;

    let canon = |p: &str| {
        std::fs::canonicalize(p)
            .unwrap_or_else(|_| Path::new(p).to_path_buf())
            .to_string_lossy()
            .into_owned()
    };
    let same_common = normalize_workspace_identity(&canon(&src_common))
        == normalize_workspace_identity(&canon(&dst_common));
    let same_root = normalize_workspace_identity(&canon(&dst_top))
        == normalize_workspace_identity(&canon(&target_path));

    if !same_common || !same_root || dst_head != commit || dst_sym != ref_name {
        return Err(ConfluaClientError::new(
            3,
            "worktree_identity_mismatch",
            "Worktree 身份不匹配",
        ));
    }

    Ok(json!({
        "name": slug,
        "repoRoot": repo_root,
        "sourceCheckout": checkout_root,
        "path": target_path,
        "branch": resolved_branch,
        "baseBranch": resolved_base_branch,
        "baseCommit": commit,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_worktree_names_and_refs() {
        assert_eq!(
            normalize_worktree_name("Feat-Auth_1").unwrap(),
            "feat-auth_1"
        );
        assert_eq!(
            normalize_worktree_name("CON").unwrap_err().code(),
            "worktree_name_invalid"
        );
        assert_eq!(
            normalize_worktree_name("-bad").unwrap_err().code(),
            "worktree_name_invalid"
        );
        assert_eq!(
            normalize_worktree_branch_name("conflua/feat-1").unwrap(),
            "conflua/feat-1"
        );
        assert!(normalize_worktree_branch_name("bad..ref").is_err());
        assert!(normalize_worktree_base_branch("bad.lock").is_err());
    }

    #[test]
    fn creates_real_sibling_worktree_and_detects_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("demo");
        std::fs::create_dir_all(&repo).unwrap();
        let repo_s = repo.to_string_lossy().into_owned();

        let status = |args: &[&str]| {
            let out = Command::new("git")
                .arg("-C")
                .arg(&repo_s)
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        status(&["init", "-b", "main"]);
        status(&["config", "user.email", "test@example.com"]);
        status(&["config", "user.name", "Test"]);
        std::fs::write(repo.join("README.md"), "hello\n").unwrap();
        status(&["add", "README.md"]);
        status(&["commit", "-m", "init"]);

        let created = create_sibling_worktree("poc", &repo, None, None).unwrap();
        assert_eq!(created["name"], "poc");
        assert_eq!(created["branch"], "conflua/poc");
        assert_eq!(created["baseBranch"], "main");
        let wt_path = created["path"].as_str().unwrap();
        assert!(Path::new(wt_path).join("README.md").is_file());

        // Duplicate directory/branch returns conflict (exit 3).
        let dup = create_sibling_worktree("poc", &repo, None, None).unwrap_err();
        assert_eq!(dup.exit_code, 3);
        assert_eq!(dup.code(), "worktree_path_exists");
    }
}
