use std::collections::HashMap;

use crate::dto::{
    WorkspaceGitCommitDetailResponse, WorkspaceGitCommitDiffResponse, WorkspaceGitCommitFileChange,
    WorkspaceGitCommitRef, WorkspaceGitCommitStats, WorkspaceGitCommitSummary,
    WorkspaceGitLogResponse, WorkspaceGitRefItem, WorkspaceGitRefKind, WorkspaceGitRefsResponse,
};
use crate::errors::WorkspaceFilesError;
use crate::local_git::{
    build_unified_diff, is_git_internal_path, normalize_git_path, parse_numstat_z,
    parse_porcelain_v2_z, LocalWorkspaceGitReader,
};
use crate::models::{WorkspaceGitFileStatus, WorkspaceRoot};
use crate::path_policy::{
    detect_binary, infer_language_hint, normalize_relative_path, MAX_GIT_BRANCH_LEN,
    MAX_GIT_LOG_LIMIT, MAX_GIT_LOG_SKIP, MAX_GIT_SEARCH_LEN,
};
use crate::worktree::normalize_git_ref_name;

const FOR_EACH_REF_FORMAT: &str = concat!(
    "--format=",
    "%(refname)%1f",
    "%(objecttype)%1f",
    "%(objectname)%1f",
    "%(*objecttype)%1f",
    "%(*objectname)%1f",
    "%(upstream:short)%1f",
    "%(committerdate:unix)%1f",
    "%(*committerdate:unix)%1f",
    "%(taggerdate:unix)%1f",
    "%(symref)%1e",
);

const LOG_SUMMARY_FORMAT: &str =
    "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%aI%x1f%cn%x1f%ce%x1f%cI%x1f%s";
const LOG_DETAIL_FORMAT: &str =
    "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%aI%x1f%cn%x1f%ce%x1f%cI%x1f%s%x1f%b";

const SHORT_SHA_LEN: usize = 8;

#[derive(Debug, Clone)]
struct HeadState {
    head_branch: Option<String>,
    head_sha: Option<String>,
    is_detached: bool,
}

#[derive(Debug, Clone)]
struct ParsedRefRecord {
    item: WorkspaceGitRefItem,
    committed_unix: i64,
}

#[derive(Debug, Clone)]
struct ParsedCommitMeta {
    sha: String,
    short_sha: String,
    parents: Vec<String>,
    subject: String,
    body: String,
    author_name: String,
    author_email: String,
    authored_at: String,
    committer_name: String,
    committer_email: String,
    committed_at: String,
}

#[derive(Debug, Clone)]
struct ParsedDiffTreeEntry {
    path: String,
    old_path: Option<String>,
    status: WorkspaceGitFileStatus,
}

fn short_sha(sha: &str) -> String {
    sha.get(..SHORT_SHA_LEN).unwrap_or(sha).to_string()
}

fn is_valid_commit_sha(raw: &str) -> bool {
    let len = raw.len();
    (4..=40).contains(&len) && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(crate) fn validate_commit_sha(raw: &str) -> Result<(), WorkspaceFilesError> {
    if !is_valid_commit_sha(raw) {
        return Err(WorkspaceFilesError::invalid_git_ref(
            "Invalid Git commit SHA",
        ));
    }
    Ok(())
}

pub(crate) fn validate_git_ref_name(raw: &str) -> Result<String, WorkspaceFilesError> {
    if raw.is_empty() || raw.chars().count() > MAX_GIT_BRANCH_LEN {
        return Err(WorkspaceFilesError::invalid_git_ref("Invalid Git ref name"));
    }
    if raw
        .chars()
        .any(|ch| (ch as u32) <= 0x1f || (ch as u32) == 0x7f || ch.is_whitespace())
    {
        return Err(WorkspaceFilesError::invalid_git_ref("Invalid Git ref name"));
    }
    normalize_git_ref_name(raw, "Invalid Git ref name", "workspace_git_invalid_ref")
        .map_err(|err| WorkspaceFilesError::invalid_git_ref(err.message))
}

fn ref_kind_rank(kind: WorkspaceGitRefKind) -> u8 {
    match kind {
        WorkspaceGitRefKind::Local => 0,
        WorkspaceGitRefKind::Remote => 1,
        WorkspaceGitRefKind::Tag => 2,
    }
}

fn to_commit_ref(item: &WorkspaceGitRefItem) -> WorkspaceGitCommitRef {
    WorkspaceGitCommitRef {
        name: item.name.clone(),
        full_name: item.full_name.clone(),
        kind: item.kind,
        is_head: item.is_head,
        remote: item.remote.clone(),
    }
}

fn build_refs_by_commit(
    refs: &[WorkspaceGitRefItem],
    show_remote_badges: bool,
) -> HashMap<String, Vec<WorkspaceGitCommitRef>> {
    let mut map: HashMap<String, Vec<WorkspaceGitCommitRef>> = HashMap::new();
    for item in refs {
        if !show_remote_badges && item.kind == WorkspaceGitRefKind::Remote {
            continue;
        }
        map.entry(item.commit_sha.clone())
            .or_default()
            .push(to_commit_ref(item));
    }
    map
}

fn resolve_branch_ref<'a>(
    refs: &'a [WorkspaceGitRefItem],
    branch: &str,
) -> Option<&'a WorkspaceGitRefItem> {
    if branch.starts_with("refs/") {
        return refs.iter().find(|r| r.full_name == branch);
    }
    refs.iter()
        .find(|r| r.kind == WorkspaceGitRefKind::Local && r.name == branch)
        .or_else(|| {
            refs.iter()
                .find(|r| r.kind == WorkspaceGitRefKind::Remote && r.name == branch)
        })
        .or_else(|| {
            refs.iter()
                .find(|r| r.kind == WorkspaceGitRefKind::Tag && r.name == branch)
        })
}

fn parse_unix_ts(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        trimmed.parse::<i64>().ok()
    }
}

fn parse_commit_meta_z(payload: &[u8], with_body: bool) -> Vec<ParsedCommitMeta> {
    let mut commits = Vec::new();
    for raw_record in payload.split(|&b| b == 0) {
        let trimmed = raw_record.strip_prefix(b"\n").unwrap_or(raw_record);
        if trimmed.is_empty() {
            continue;
        }
        let text = String::from_utf8_lossy(trimmed);
        let expected_fields = if with_body { 10 } else { 9 };
        let mut fields = text.splitn(expected_fields, '\x1f');
        let (
            Some(sha),
            Some(parents_raw),
            Some(author_name),
            Some(author_email),
            Some(authored_at),
            Some(committer_name),
            Some(committer_email),
            Some(committed_at),
            Some(subject),
        ) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        )
        else {
            continue;
        };
        let sha_clean = sha.trim();
        if sha_clean.is_empty() {
            continue;
        }
        let parents = parents_raw
            .split_whitespace()
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        let body = if with_body {
            fields
                .next()
                .unwrap_or("")
                .trim_end_matches(['\r', '\n'])
                .to_string()
        } else {
            String::new()
        };
        commits.push(ParsedCommitMeta {
            short_sha: short_sha(sha_clean),
            sha: sha_clean.to_string(),
            parents,
            subject: subject.trim_end_matches(['\r', '\n']).to_string(),
            body,
            author_name: author_name.to_string(),
            author_email: author_email.to_string(),
            authored_at: authored_at.trim().to_string(),
            committer_name: committer_name.to_string(),
            committer_email: committer_email.to_string(),
            committed_at: committed_at.trim().to_string(),
        });
    }
    commits
}

fn parse_diff_tree_status(raw_code: &str) -> Option<WorkspaceGitFileStatus> {
    match raw_code.chars().next()? {
        'M' => Some(WorkspaceGitFileStatus::Modified),
        'A' => Some(WorkspaceGitFileStatus::Added),
        'D' => Some(WorkspaceGitFileStatus::Deleted),
        'R' => Some(WorkspaceGitFileStatus::Renamed),
        'C' => Some(WorkspaceGitFileStatus::Copied),
        'T' => Some(WorkspaceGitFileStatus::TypeChanged),
        'U' => Some(WorkspaceGitFileStatus::Unmerged),
        _ => None,
    }
}

/// Parse `git diff-tree --name-status -z` (note: rename/copy order is `old_path\0new_path`).
fn parse_diff_tree_name_status_z(payload: &[u8]) -> Vec<ParsedDiffTreeEntry> {
    let tokens: Vec<&[u8]> = payload.split(|&b| b == 0).collect();
    let mut entries = Vec::new();
    let mut index = 0usize;
    while index < tokens.len() {
        let raw_code = tokens[index];
        index += 1;
        if raw_code.is_empty() {
            continue;
        }
        let code = String::from_utf8_lossy(raw_code);
        let Some(status) = parse_diff_tree_status(code.trim()) else {
            continue;
        };
        let is_rename_or_copy = matches!(
            status,
            WorkspaceGitFileStatus::Renamed | WorkspaceGitFileStatus::Copied
        );
        if is_rename_or_copy {
            if index + 1 >= tokens.len() {
                break;
            }
            let raw_old = tokens[index];
            let raw_new = tokens[index + 1];
            index += 2;
            let path = normalize_git_path(&String::from_utf8_lossy(raw_new));
            let old_raw = normalize_git_path(&String::from_utf8_lossy(raw_old));
            if path.is_empty() || is_git_internal_path(&path) {
                continue;
            }
            let old_path =
                (!old_raw.is_empty() && !is_git_internal_path(&old_raw)).then_some(old_raw);
            entries.push(ParsedDiffTreeEntry {
                path,
                old_path,
                status,
            });
        } else {
            if index >= tokens.len() {
                break;
            }
            let raw_path = tokens[index];
            index += 1;
            let path = normalize_git_path(&String::from_utf8_lossy(raw_path));
            if path.is_empty() || is_git_internal_path(&path) {
                continue;
            }
            entries.push(ParsedDiffTreeEntry {
                path,
                old_path: None,
                status,
            });
        }
    }
    entries
}

fn to_commit_summary(
    meta: ParsedCommitMeta,
    head_sha: Option<&str>,
    refs_by_commit: &HashMap<String, Vec<WorkspaceGitCommitRef>>,
) -> WorkspaceGitCommitSummary {
    let is_head = head_sha == Some(meta.sha.as_str());
    let refs = refs_by_commit.get(&meta.sha).cloned().unwrap_or_default();
    WorkspaceGitCommitSummary {
        sha: meta.sha,
        short_sha: meta.short_sha,
        parents: meta.parents,
        subject: meta.subject,
        author_name: meta.author_name,
        author_email: meta.author_email,
        authored_at: meta.authored_at,
        committer_name: meta.committer_name,
        committer_email: meta.committer_email,
        committed_at: meta.committed_at,
        refs,
        is_head,
    }
}

impl LocalWorkspaceGitReader {
    fn read_head_state(&self, root_path: &str) -> Result<HeadState, WorkspaceFilesError> {
        let head_sha = self.read_head_sha(root_path)?;
        let branch_out =
            self.run_git(root_path, &["symbolic-ref", "--quiet", "--short", "HEAD"])?;
        let head_branch = if branch_out.status_code == Some(0) {
            let text = String::from_utf8_lossy(&branch_out.stdout)
                .trim()
                .to_string();
            (!text.is_empty()).then_some(text)
        } else {
            None
        };
        let is_detached = head_sha.is_some() && head_branch.is_none();
        Ok(HeadState {
            head_branch,
            head_sha,
            is_detached,
        })
    }

    fn resolve_commit_sha(
        &self,
        root_path: &str,
        raw_sha: &str,
    ) -> Result<String, WorkspaceFilesError> {
        validate_commit_sha(raw_sha)?;
        let spec = format!("{raw_sha}^{{commit}}");
        let out = self.run_git(root_path, &["rev-parse", "--verify", "--quiet", &spec])?;
        if out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_commit_not_found(
                "Git commit not found",
            ));
        }
        let resolved = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if resolved.is_empty() {
            return Err(WorkspaceFilesError::git_commit_not_found(
                "Git commit not found",
            ));
        }
        Ok(resolved)
    }

    fn peel_ref_to_commit(
        &self,
        root_path: &str,
        full_name: &str,
    ) -> Result<Option<String>, WorkspaceFilesError> {
        let spec = format!("{full_name}^{{commit}}");
        let out = self.run_git(root_path, &["rev-parse", "--verify", "--quiet", &spec])?;
        if out.status_code != Some(0) {
            return Ok(None);
        }
        let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok((!sha.is_empty()).then_some(sha))
    }

    fn read_refs(
        &self,
        root_path: &str,
        head_branch: Option<&str>,
    ) -> Result<Vec<WorkspaceGitRefItem>, WorkspaceFilesError> {
        let out = self.run_git(
            root_path,
            &[
                "-c",
                "core.quotepath=false",
                "for-each-ref",
                FOR_EACH_REF_FORMAT,
                "refs/heads",
                "refs/remotes",
                "refs/tags",
            ],
        )?;
        if out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to read Git references",
            ));
        }

        let mut records = Vec::new();
        for raw_record in out.stdout.split(|&b| b == 0x1e) {
            let trimmed = String::from_utf8_lossy(raw_record);
            let record = trimmed.trim_matches(['\r', '\n']);
            if record.is_empty() {
                continue;
            }
            let fields: Vec<&str> = record.splitn(10, '\x1f').collect();
            if fields.len() < 10 {
                continue;
            }
            let full_name = fields[0].trim();
            let obj_type = fields[1].trim();
            let obj_name = fields[2].trim();
            let peeled_type = fields[3].trim();
            let peeled_name = fields[4].trim();
            let raw_upstream = fields[5].trim();
            let committer_unix = fields[6];
            let peeled_committer_unix = fields[7];
            let tagger_unix = fields[8];
            let symref = fields[9].trim();

            if full_name.is_empty() || obj_name.is_empty() {
                continue;
            }

            let (kind, name, remote, upstream) =
                if let Some(local_name) = full_name.strip_prefix("refs/heads/") {
                    if local_name.is_empty() {
                        continue;
                    }
                    let up = (!raw_upstream.is_empty()).then(|| raw_upstream.to_string());
                    (WorkspaceGitRefKind::Local, local_name.to_string(), None, up)
                } else if let Some(remote_name) = full_name.strip_prefix("refs/remotes/") {
                    // Skip symbolic remote HEAD pointers such as refs/remotes/origin/HEAD.
                    if !symref.is_empty() {
                        continue;
                    }
                    let Some((remote_id, branch_part)) = remote_name.split_once('/') else {
                        continue;
                    };
                    if remote_id.is_empty() || branch_part.is_empty() || branch_part == "HEAD" {
                        continue;
                    }
                    (
                        WorkspaceGitRefKind::Remote,
                        remote_name.to_string(),
                        Some(remote_id.to_string()),
                        None,
                    )
                } else if let Some(tag_name) = full_name.strip_prefix("refs/tags/") {
                    if tag_name.is_empty() {
                        continue;
                    }
                    (WorkspaceGitRefKind::Tag, tag_name.to_string(), None, None)
                } else {
                    continue;
                };

            let commit_sha = if !peeled_name.is_empty() {
                if peeled_type == "commit" {
                    peeled_name.to_string()
                } else if peeled_type == "tag" {
                    match self.peel_ref_to_commit(root_path, full_name)? {
                        Some(sha) => sha,
                        None => continue,
                    }
                } else {
                    continue;
                }
            } else if obj_type == "commit" {
                obj_name.to_string()
            } else {
                continue;
            };

            let committed_unix = parse_unix_ts(peeled_committer_unix)
                .or_else(|| parse_unix_ts(committer_unix))
                .or_else(|| parse_unix_ts(tagger_unix))
                .unwrap_or(0);
            let is_head = kind == WorkspaceGitRefKind::Local && head_branch == Some(name.as_str());

            records.push(ParsedRefRecord {
                item: WorkspaceGitRefItem {
                    name,
                    full_name: full_name.to_string(),
                    kind,
                    commit_sha,
                    is_head,
                    upstream,
                    remote,
                },
                committed_unix,
            });
        }

        records.sort_by(|a, b| {
            (!a.item.is_head)
                .cmp(&(!b.item.is_head))
                .then_with(|| ref_kind_rank(a.item.kind).cmp(&ref_kind_rank(b.item.kind)))
                .then_with(|| b.committed_unix.cmp(&a.committed_unix))
                .then_with(|| a.item.name.to_lowercase().cmp(&b.item.name.to_lowercase()))
                .then_with(|| a.item.full_name.cmp(&b.item.full_name))
        });

        Ok(records.into_iter().map(|rec| rec.item).collect())
    }

    fn read_first_parent_sha(
        &self,
        root_path: &str,
        commit_sha: &str,
    ) -> Result<Option<String>, WorkspaceFilesError> {
        let out = self.run_git(root_path, &["log", "-1", "--format=%P", commit_sha, "--"])?;
        if out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to read Git commit parents",
            ));
        }
        let first = String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .next()
            .map(ToOwned::to_owned);
        Ok(first)
    }

    fn run_commit_diff_tree(
        &self,
        root_path: &str,
        commit_sha: &str,
        first_parent_sha: Option<&str>,
        mode_flag: &str,
    ) -> Result<crate::local_git::GitOutput, WorkspaceFilesError> {
        // Git ignores `--first-parent` when `diff-tree` is given a single commit directly with
        // `-m` (emitting diffs against every parent), so diff against the explicit first parent
        // when one exists and fall back to `--root` only for root commits.
        let mut args = vec![
            "-c",
            "core.quotepath=false",
            "diff-tree",
            "--no-commit-id",
            "-r",
            "-M",
            mode_flag,
            "-z",
        ];
        if let Some(parent_sha) = first_parent_sha {
            args.push(parent_sha);
            args.push(commit_sha);
        } else {
            args.insert(3, "--root");
            args.push(commit_sha);
        }
        self.run_git(root_path, &args)
    }

    fn read_commit_diff_tree_entries(
        &self,
        root_path: &str,
        commit_sha: &str,
        first_parent_sha: Option<&str>,
    ) -> Result<Vec<ParsedDiffTreeEntry>, WorkspaceFilesError> {
        let out =
            self.run_commit_diff_tree(root_path, commit_sha, first_parent_sha, "--name-status")?;
        if out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to read Git commit file list",
            ));
        }
        Ok(parse_diff_tree_name_status_z(&out.stdout))
    }

    fn is_commit_in_scope(
        &self,
        root_path: &str,
        commit_sha: &str,
        selected_ref_sha: Option<&str>,
        include_remotes: bool,
        head_sha: Option<&str>,
    ) -> Result<bool, WorkspaceFilesError> {
        if let Some(tip_sha) = selected_ref_sha {
            let out = self.run_git(
                root_path,
                &["merge-base", "--is-ancestor", commit_sha, tip_sha],
            )?;
            return Ok(out.status_code == Some(0));
        }

        if head_sha == Some(commit_sha) {
            return Ok(true);
        }

        let mut args = vec![
            "for-each-ref",
            "--contains",
            commit_sha,
            "--count=1",
            "--format=%(refname)",
            "refs/heads",
            "refs/tags",
        ];
        if include_remotes {
            args.push("refs/remotes");
        }
        let out = self.run_git(root_path, &args)?;
        if out.status_code == Some(0) && !out.stdout.trim_ascii().is_empty() {
            return Ok(true);
        }

        if head_sha.is_some() {
            let anc = self.run_git(
                root_path,
                &["merge-base", "--is-ancestor", commit_sha, "HEAD"],
            )?;
            return Ok(anc.status_code == Some(0));
        }

        Ok(false)
    }

    pub fn git_refs(
        &self,
        root: &WorkspaceRoot,
    ) -> Result<WorkspaceGitRefsResponse, WorkspaceFilesError> {
        self.ensure_git_repo(&root.path)?;
        let head = self.read_head_state(&root.path)?;
        // Always read refs even when HEAD is unborn so orphan branches with existing refs/tags appear.
        let refs = self.read_refs(&root.path, head.head_branch.as_deref())?;
        let in_progress_op = self.detect_in_progress_op(&root.path)?;
        let status_out = self.run_git(
            &root.path,
            &[
                "-c",
                "core.quotepath=false",
                "status",
                "--porcelain=v2",
                "--branch",
                "-z",
                "-uno",
            ],
        )?;
        let (upstream, ahead, behind) = if status_out.status_code == Some(0) {
            let parsed = parse_porcelain_v2_z(&status_out.stdout);
            (parsed.upstream, parsed.ahead, parsed.behind)
        } else {
            (None, 0, 0)
        };
        Ok(WorkspaceGitRefsResponse {
            root_id: root.root_id.clone(),
            head_branch: head.head_branch,
            head_sha: head.head_sha,
            is_detached: head.is_detached,
            upstream,
            ahead,
            behind,
            in_progress_op,
            busy_agents: Vec::new(),
            refs,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn git_log(
        &self,
        root: &WorkspaceRoot,
        branch: Option<&str>,
        include_remotes: bool,
        query: Option<&str>,
        limit: usize,
        skip: usize,
    ) -> Result<WorkspaceGitLogResponse, WorkspaceFilesError> {
        if !(1..=MAX_GIT_LOG_LIMIT).contains(&limit) || skip > MAX_GIT_LOG_SKIP {
            return Err(WorkspaceFilesError::validation_error("Validation error"));
        }
        let normalized_query = match query {
            Some(raw) => {
                if raw.chars().count() > MAX_GIT_SEARCH_LEN || raw.contains('\0') {
                    return Err(WorkspaceFilesError::validation_error("Validation error"));
                }
                let trimmed = raw.trim();
                (!trimmed.is_empty()).then_some(trimmed)
            }
            None => None,
        };
        let validated_branch = match branch {
            Some(raw) if !raw.is_empty() => Some(validate_git_ref_name(raw)?),
            _ => None,
        };

        self.ensure_git_repo(&root.path)?;
        let head = self.read_head_state(&root.path)?;
        let all_refs = self.read_refs(&root.path, head.head_branch.as_deref())?;

        let selected_ref = if let Some(ref target) = validated_branch {
            let found = resolve_branch_ref(&all_refs, target)
                .ok_or_else(|| WorkspaceFilesError::git_ref_not_found("Git reference not found"))?;
            Some(found)
        } else {
            None
        };

        if selected_ref.is_none() && head.head_sha.is_none() && all_refs.is_empty() {
            return Ok(WorkspaceGitLogResponse {
                root_id: root.root_id.clone(),
                head_sha: None,
                head_branch: head.head_branch,
                is_detached: false,
                commits: Vec::new(),
                has_more: false,
                next_skip: 0,
            });
        }

        let show_remote_badges =
            include_remotes || selected_ref.is_some_and(|r| r.kind == WorkspaceGitRefKind::Remote);
        let refs_by_commit = build_refs_by_commit(&all_refs, show_remote_badges);

        let max_count_arg = format!("--max-count={}", limit.saturating_add(1));
        let skip_arg = format!("--skip={skip}");
        let mut owned_args: Vec<String> = vec![
            "-c".into(),
            "core.quotepath=false".into(),
            "log".into(),
            "--topo-order".into(),
            "-z".into(),
            LOG_SUMMARY_FORMAT.into(),
            max_count_arg,
            skip_arg,
        ];
        if let Some(keyword) = normalized_query {
            owned_args.push("--fixed-strings".into());
            owned_args.push("--regexp-ignore-case".into());
            owned_args.push(format!("--grep={keyword}"));
        }
        if let Some(target_ref) = selected_ref {
            owned_args.push(target_ref.commit_sha.clone());
        } else {
            owned_args.push("--branches".into());
            owned_args.push("--tags".into());
            if include_remotes {
                owned_args.push("--remotes".into());
            }
            if head.head_sha.is_some() {
                owned_args.push("HEAD".into());
            }
        }
        owned_args.push("--".into());

        let arg_refs: Vec<&str> = owned_args.iter().map(String::as_str).collect();
        let out = self.run_git(&root.path, &arg_refs)?;
        if out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to read Git commit history",
            ));
        }

        let mut parsed = parse_commit_meta_z(&out.stdout, false);
        let has_more = parsed.len() > limit;
        if has_more {
            parsed.truncate(limit);
        }

        // Exact SHA fallback when grep yields no hits on the first page.
        if skip == 0 && parsed.is_empty() {
            if let Some(keyword) = normalized_query {
                if is_valid_commit_sha(keyword) {
                    if let Ok(resolved_sha) = self.resolve_commit_sha(&root.path, keyword) {
                        let in_scope = self.is_commit_in_scope(
                            &root.path,
                            &resolved_sha,
                            selected_ref.map(|r| r.commit_sha.as_str()),
                            include_remotes,
                            head.head_sha.as_deref(),
                        )?;
                        if in_scope {
                            let single_out = self.run_git(
                                &root.path,
                                &[
                                    "-c",
                                    "core.quotepath=false",
                                    "log",
                                    "-1",
                                    "-z",
                                    LOG_SUMMARY_FORMAT,
                                    &resolved_sha,
                                    "--",
                                ],
                            )?;
                            if single_out.status_code == Some(0) {
                                parsed = parse_commit_meta_z(&single_out.stdout, false);
                            }
                        }
                    }
                }
            }
        }

        let next_skip = skip.saturating_add(parsed.len());
        let commits = parsed
            .into_iter()
            .map(|meta| to_commit_summary(meta, head.head_sha.as_deref(), &refs_by_commit))
            .collect();

        Ok(WorkspaceGitLogResponse {
            root_id: root.root_id.clone(),
            head_sha: head.head_sha,
            head_branch: head.head_branch,
            is_detached: head.is_detached,
            commits,
            has_more,
            next_skip,
        })
    }

    pub fn git_commit_detail(
        &self,
        root: &WorkspaceRoot,
        sha: &str,
        max_files: usize,
    ) -> Result<WorkspaceGitCommitDetailResponse, WorkspaceFilesError> {
        self.ensure_git_repo(&root.path)?;
        let resolved_sha = self.resolve_commit_sha(&root.path, sha)?;

        let meta_out = self.run_git(
            &root.path,
            &[
                "-c",
                "core.quotepath=false",
                "log",
                "-1",
                "-z",
                LOG_DETAIL_FORMAT,
                &resolved_sha,
                "--",
            ],
        )?;
        if meta_out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to read Git commit details",
            ));
        }
        let meta = parse_commit_meta_z(&meta_out.stdout, true)
            .into_iter()
            .next()
            .ok_or_else(|| WorkspaceFilesError::git_commit_not_found("Git commit not found"))?;

        let first_parent_sha = meta.parents.first().map(String::as_str);
        let mut entries =
            self.read_commit_diff_tree_entries(&root.path, &resolved_sha, first_parent_sha)?;
        entries.sort_by(|a, b| {
            a.path
                .to_lowercase()
                .cmp(&b.path.to_lowercase())
                .then_with(|| a.path.cmp(&b.path))
        });

        let numstat_out =
            self.run_commit_diff_tree(&root.path, &resolved_sha, first_parent_sha, "--numstat")?;
        let numstat = if numstat_out.status_code == Some(0) {
            parse_numstat_z(&numstat_out.stdout)
        } else {
            HashMap::new()
        };

        let mut total_insertions = 0i64;
        let mut total_deletions = 0i64;
        let all_files: Vec<WorkspaceGitCommitFileChange> = entries
            .into_iter()
            .map(|entry| {
                let (insertions, deletions, is_binary) = match numstat.get(&entry.path).copied() {
                    Some((None, _)) | Some((_, None)) => (None, None, true),
                    Some((Some(ins), Some(del))) => {
                        total_insertions = total_insertions.saturating_add(ins);
                        total_deletions = total_deletions.saturating_add(del);
                        (Some(ins), Some(del), false)
                    }
                    None => (None, None, false),
                };
                WorkspaceGitCommitFileChange {
                    path: entry.path,
                    old_path: entry.old_path,
                    status: entry.status,
                    insertions,
                    deletions,
                    is_binary,
                }
            })
            .collect();

        let total_files = all_files.len();
        let truncated = total_files > max_files;
        let files = all_files.into_iter().take(max_files).collect();

        let head = self.read_head_state(&root.path)?;
        let all_refs = self.read_refs(&root.path, head.head_branch.as_deref())?;
        let refs_by_commit = build_refs_by_commit(&all_refs, true);
        let refs = refs_by_commit.get(&meta.sha).cloned().unwrap_or_default();
        let is_head = head.head_sha.as_deref() == Some(meta.sha.as_str());

        Ok(WorkspaceGitCommitDetailResponse {
            root_id: root.root_id.clone(),
            sha: meta.sha,
            short_sha: meta.short_sha,
            parents: meta.parents,
            subject: meta.subject,
            body: meta.body,
            author_name: meta.author_name,
            author_email: meta.author_email,
            authored_at: meta.authored_at,
            committer_name: meta.committer_name,
            committer_email: meta.committer_email,
            committed_at: meta.committed_at,
            refs,
            is_head,
            files,
            total_files,
            truncated,
            stats: WorkspaceGitCommitStats {
                insertions: total_insertions,
                deletions: total_deletions,
            },
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn git_commit_diff(
        &self,
        root: &WorkspaceRoot,
        sha: &str,
        path: &str,
        old_path: Option<&str>,
        max_bytes: usize,
        max_unified_chars: usize,
    ) -> Result<WorkspaceGitCommitDiffResponse, WorkspaceFilesError> {
        self.ensure_git_repo(&root.path)?;
        let rel_path = normalize_relative_path(path, false)?;
        let requested_old_path = match old_path {
            Some(raw) if !raw.is_empty() => Some(normalize_relative_path(raw, false)?),
            _ => None,
        };
        let resolved_sha = self.resolve_commit_sha(&root.path, sha)?;
        let parent_sha = self.read_first_parent_sha(&root.path, &resolved_sha)?;

        let diff_entries =
            self.read_commit_diff_tree_entries(&root.path, &resolved_sha, parent_sha.as_deref())?;
        let matched_entry = diff_entries.iter().find(|entry| entry.path == rel_path);
        let effective_old_path =
            requested_old_path.or_else(|| matched_entry.and_then(|entry| entry.old_path.clone()));

        let (original_exists, original_bytes, original_truncated) = match parent_sha.as_deref() {
            Some(p_sha) => self.read_rev_blob(
                &root.path,
                p_sha,
                effective_old_path.as_deref().unwrap_or(&rel_path),
                max_bytes,
            )?,
            None => (false, Vec::new(), false),
        };
        let (modified_exists, modified_bytes, modified_truncated) =
            self.read_rev_blob(&root.path, &resolved_sha, &rel_path, max_bytes)?;

        if !original_exists && !modified_exists {
            return Err(WorkspaceFilesError::not_found(
                "File not found in commit or its first parent",
            ));
        }

        let status = if let Some(entry) = matched_entry {
            entry.status
        } else if !original_exists && modified_exists {
            WorkspaceGitFileStatus::Added
        } else if original_exists && !modified_exists {
            WorkspaceGitFileStatus::Deleted
        } else if effective_old_path.is_some() {
            WorkspaceGitFileStatus::Renamed
        } else {
            WorkspaceGitFileStatus::Modified
        };

        let language_hint = infer_language_hint(&rel_path).to_string();
        let truncated = original_truncated || modified_truncated;
        let is_binary = (original_exists && detect_binary(&original_bytes, original_truncated))
            || (modified_exists && detect_binary(&modified_bytes, modified_truncated));

        if is_binary || truncated {
            return Ok(WorkspaceGitCommitDiffResponse {
                root_id: root.root_id.clone(),
                sha: resolved_sha,
                parent_sha,
                path: rel_path,
                old_path: effective_old_path,
                status,
                language_hint,
                original_exists,
                modified_exists,
                original_content: String::new(),
                modified_content: String::new(),
                is_binary,
                truncated,
                unified_diff: String::new(),
            });
        }

        let original_content = if original_exists {
            String::from_utf8(original_bytes).expect("detect_binary verified UTF-8")
        } else {
            String::new()
        };
        let modified_content = if modified_exists {
            String::from_utf8(modified_bytes).expect("detect_binary verified UTF-8")
        } else {
            String::new()
        };
        let (unified_diff, diff_truncated) = build_unified_diff(
            &rel_path,
            effective_old_path.as_deref(),
            original_exists,
            modified_exists,
            &original_content,
            &modified_content,
            max_unified_chars,
        );

        Ok(WorkspaceGitCommitDiffResponse {
            root_id: root.root_id.clone(),
            sha: resolved_sha,
            parent_sha,
            path: rel_path,
            old_path: effective_old_path,
            status,
            language_hint,
            original_exists,
            modified_exists,
            original_content,
            modified_content,
            is_binary: false,
            truncated: diff_truncated,
            unified_diff,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    use tempfile::tempdir;

    use super::*;
    use crate::models::build_workspace_roots;
    use crate::service::WorkspaceFilesService;

    fn git_out(cwd: &Path, args: &[&str]) -> String {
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
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn init_repo_base(dir: &Path) {
        git_out(dir, &["init", "-b", "main"]);
        git_out(dir, &["config", "user.email", "tester@example.com"]);
        git_out(dir, &["config", "user.name", "Tester"]);
    }

    #[test]
    fn validates_sha_and_ref_names_against_injection() {
        assert!(validate_commit_sha("abcd").is_ok());
        assert!(validate_commit_sha("0123456789abcdefABCDEF0123456789abcdef01").is_ok());
        for bad_sha in [
            "",
            "abc",
            "0123456789abcdef0123456789abcdef012345678",
            "HEAD",
            "--all",
            "abcd^{tree}",
            "dead beef",
            "zz1234",
        ] {
            let err = validate_commit_sha(bad_sha).unwrap_err();
            assert_eq!(err.code, "workspace_git_invalid_ref", "sha={bad_sha}");
            assert_eq!(err.status_code, 422);
        }

        for good_ref in [
            "main",
            "feature/git-graph",
            "origin/develop",
            "refs/heads/main",
            "refs/remotes/origin/main",
            "refs/tags/v1.0.0",
        ] {
            assert!(validate_git_ref_name(good_ref).is_ok(), "ref={good_ref}");
        }
        for bad_ref in [
            "",
            "   ",
            "-n1",
            "--all",
            "a..b",
            "main@{0}",
            "main\nfoo",
            "main\x7f",
            "main foo",
            "main~1",
            "main^",
            "main:file",
            "main?",
            "main*",
            "main[0]",
            "main\\sub",
            "main.lock",
            "refs/heads/bad.lock/sub",
            "/main",
            "main/",
            "refs//heads/main",
        ] {
            let err = validate_git_ref_name(bad_ref).unwrap_err();
            assert_eq!(err.code, "workspace_git_invalid_ref", "ref={bad_ref:?}");
            assert_eq!(err.status_code, 422);
        }
    }

    #[test]
    fn empty_unborn_repo_and_non_git_root_handling() {
        let outer = tempdir().unwrap();
        let empty_repo = outer.path().join("empty");
        let plain = outer.path().join("plain");
        let missing = outer.path().join("missing");
        fs::create_dir_all(&empty_repo).unwrap();
        fs::create_dir_all(&plain).unwrap();
        init_repo_base(&empty_repo);

        let service = WorkspaceFilesService::default();

        let empty_roots = build_workspace_roots(&empty_repo.to_string_lossy(), &[], &[]);
        let refs = service.git_refs(&empty_roots, "main").unwrap();
        assert_eq!(refs.root_id, "main");
        assert_eq!(refs.head_sha, None);
        assert!(!refs.is_detached);
        assert!(refs.refs.is_empty());

        let log = service
            .git_log(&empty_roots, "main", None, true, None, 100, 0)
            .unwrap();
        assert_eq!(log.head_sha, None);
        assert!(!log.is_detached);
        assert!(log.commits.is_empty());
        assert!(!log.has_more);
        assert_eq!(log.next_skip, 0);

        let missing_ref = service
            .git_log(&empty_roots, "main", Some("main"), true, None, 100, 0)
            .unwrap_err();
        assert_eq!(missing_ref.code, "workspace_git_ref_not_found");
        assert_eq!(missing_ref.status_code, 404);

        let plain_roots = build_workspace_roots(&plain.to_string_lossy(), &[], &[]);
        assert_eq!(
            service.git_refs(&plain_roots, "main").unwrap_err().code,
            "workspace_not_git_repo"
        );
        assert_eq!(
            service
                .git_log(&plain_roots, "main", None, true, None, 100, 0)
                .unwrap_err()
                .code,
            "workspace_not_git_repo"
        );

        let missing_roots = build_workspace_roots(&missing.to_string_lossy(), &[], &[]);
        let unavail = service.git_refs(&missing_roots, "main").unwrap_err();
        assert_eq!(unavail.code, "workspace_root_unavailable");
        assert_eq!(unavail.status_code, 404);
    }

    #[test]
    fn history_covers_root_merge_rename_binary_truncation_tags_detached_and_worktrees() {
        let outer = tempdir().unwrap();
        let repo = outer.path().join("repo");
        let wt = outer.path().join("repo-wt");
        let bare_remote = outer.path().join("remote.git");
        fs::create_dir_all(&repo).unwrap();
        init_repo_base(&repo);

        // 1. Root commit with text, binary, and oversized file.
        fs::write(repo.join("readme.md"), "line1\nline2\n").unwrap();
        fs::write(
            repo.join("old.txt"),
            "hello world\nkeep line 1\nkeep line 2\n",
        )
        .unwrap();
        fs::write(repo.join("bin.dat"), [0u8, 1, 2, 3, 255]).unwrap();
        fs::write(repo.join("big.txt"), "x".repeat(2048)).unwrap();
        git_out(&repo, &["add", "."]);
        git_out(&repo, &["commit", "-m", "root commit"]);
        let root_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        // Annotated tag pointing to commit + lightweight tag pointing to blob (must be ignored).
        git_out(
            &repo,
            &["tag", "-a", "v1.0", "-m", "release v1.0", &root_sha],
        );
        let blob_sha = git_out(&repo, &["rev-parse", "HEAD:readme.md"]);
        git_out(&repo, &["tag", "blob-tag", &blob_sha]);

        // 2. Rename + edit + binary modify + body commit.
        git_out(&repo, &["mv", "old.txt", "new.txt"]);
        fs::write(
            repo.join("new.txt"),
            "hello rust\nkeep line 1\nkeep line 2\n",
        )
        .unwrap();
        fs::write(repo.join("readme.md"), "line1\nline2 updated\n").unwrap();
        fs::write(repo.join("bin.dat"), [0u8, 9, 8, 7]).unwrap();
        git_out(&repo, &["add", "."]);
        git_out(
            &repo,
            &[
                "commit",
                "-m",
                "rename --all & edit",
                "-m",
                "second paragraph body",
            ],
        );
        let rename_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        // 3. Feature branch + merge commit.
        git_out(&repo, &["checkout", "-b", "feat", &root_sha]);
        fs::write(repo.join("feat.txt"), "feature line\n").unwrap();
        git_out(&repo, &["add", "feat.txt"]);
        git_out(&repo, &["commit", "-m", "add feat"]);
        let feat_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        git_out(&repo, &["checkout", "main"]);
        git_out(
            &repo,
            &["merge", "--no-ff", "feat", "-m", "merge feat into main"],
        );
        let merge_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        // 4. Remote tracking ref (plus refs/remotes/origin/HEAD symref that must be skipped).
        git_out(outer.path(), &["init", "--bare", "remote.git"]);
        git_out(
            &repo,
            &["remote", "add", "origin", &bare_remote.to_string_lossy()],
        );
        git_out(&repo, &["push", "-u", "origin", "main"]);
        git_out(&repo, &["remote", "set-head", "origin", "main"]);

        // Remote-only branch to test include_remotes filtering and SHA fallback scoping.
        git_out(&repo, &["checkout", "-b", "remote-only", &root_sha]);
        fs::write(repo.join("remote_only.txt"), "remote\n").unwrap();
        git_out(&repo, &["add", "remote_only.txt"]);
        git_out(&repo, &["commit", "-m", "remote-only commit"]);
        let remote_only_sha = git_out(&repo, &["rev-parse", "HEAD"]);
        git_out(&repo, &["push", "origin", "remote-only"]);
        git_out(&repo, &["checkout", "main"]);
        git_out(&repo, &["branch", "-D", "remote-only"]);

        // 5. Linked worktree.
        git_out(
            &repo,
            &["worktree", "add", "-b", "wt-branch", &wt.to_string_lossy()],
        );
        let service = WorkspaceFilesService::default().with_limits(512, 1024, 2.0, 2, 128);
        let discovered = service.discover_git_worktrees(&repo.to_string_lossy());
        let roots = build_workspace_roots(&repo.to_string_lossy(), &[], &discovered);

        // Verify refs ordering, annotated tag peeling, blob tag ignored, origin/HEAD skipped.
        let refs = service.git_refs(&roots, "main").unwrap();
        assert_eq!(refs.head_branch.as_deref(), Some("main"));
        assert_eq!(refs.head_sha.as_deref(), Some(merge_sha.as_str()));
        assert!(!refs.is_detached);
        assert!(refs.refs[0].is_head && refs.refs[0].name == "main");
        assert_eq!(refs.refs[0].upstream.as_deref(), Some("origin/main"));
        assert!(refs
            .refs
            .iter()
            .all(|r| r.full_name != "refs/remotes/origin/HEAD"));
        assert!(refs.refs.iter().all(|r| r.name != "blob-tag"));
        let v1_tag = refs.refs.iter().find(|r| r.name == "v1.0").unwrap();
        assert_eq!(v1_tag.kind, WorkspaceGitRefKind::Tag);
        assert_eq!(v1_tag.commit_sha, root_sha);
        let origin_main = refs.refs.iter().find(|r| r.name == "origin/main").unwrap();
        assert_eq!(origin_main.kind, WorkspaceGitRefKind::Remote);
        assert_eq!(origin_main.remote.as_deref(), Some("origin"));

        // Verify log pagination and remote inclusion.
        let log_page1 = service
            .git_log(&roots, "main", None, true, None, 2, 0)
            .unwrap();
        assert_eq!(log_page1.commits.len(), 2);
        assert!(log_page1.has_more);
        assert_eq!(log_page1.next_skip, 2);

        let log_no_remotes = service
            .git_log(&roots, "main", None, false, None, 100, 0)
            .unwrap();
        assert!(log_no_remotes
            .commits
            .iter()
            .all(|c| c.sha != remote_only_sha));
        assert!(log_no_remotes
            .commits
            .iter()
            .all(|c| c.refs.iter().all(|r| r.kind != WorkspaceGitRefKind::Remote)));

        // Fixed-strings grep treats "--all" as literal text (no arg injection).
        let grep_literal = service
            .git_log(&roots, "main", None, true, Some("--all"), 100, 0)
            .unwrap();
        assert_eq!(grep_literal.commits.len(), 1);
        assert_eq!(grep_literal.commits[0].sha, rename_sha);

        // SHA fallback obeys current filter scope.
        let short_remote = &remote_only_sha[..8];
        let fallback_hit = service
            .git_log(&roots, "main", None, true, Some(short_remote), 100, 0)
            .unwrap();
        assert_eq!(fallback_hit.commits.len(), 1);
        assert_eq!(fallback_hit.commits[0].sha, remote_only_sha);

        let fallback_hidden_no_remotes = service
            .git_log(&roots, "main", None, false, Some(short_remote), 100, 0)
            .unwrap();
        assert!(fallback_hidden_no_remotes.commits.is_empty());

        let fallback_wrong_branch = service
            .git_log(
                &roots,
                "main",
                Some("main"),
                true,
                Some(short_remote),
                100,
                0,
            )
            .unwrap();
        assert!(fallback_wrong_branch.commits.is_empty());

        // Explicit remote branch keeps remote badges even when include_remotes=false.
        let explicit_remote = service
            .git_log(
                &roots,
                "main",
                Some("origin/remote-only"),
                false,
                None,
                100,
                0,
            )
            .unwrap();
        assert!(explicit_remote.commits.iter().any(|c| {
            c.sha == remote_only_sha
                && c.refs.iter().any(|r| {
                    r.name == "origin/remote-only" && r.kind == WorkspaceGitRefKind::Remote
                })
        }));

        // Worktree root works independently.
        let wt_root = roots.iter().find(|r| r.root_id != "main").unwrap();
        let wt_refs = service.git_refs(&roots, &wt_root.root_id).unwrap();
        assert_eq!(wt_refs.head_branch.as_deref(), Some("wt-branch"));

        // Root commit detail: truncated at max_files=2 while totalFiles=4 and stats cover all non-binary files.
        let root_detail = service
            .git_commit_detail(&roots, "main", &root_sha)
            .unwrap();
        assert_eq!(root_detail.total_files, 4);
        assert!(root_detail.truncated);
        assert_eq!(root_detail.files.len(), 2);
        assert!(root_detail.parents.is_empty());
        assert_eq!(root_detail.stats.insertions, 6);
        assert_eq!(root_detail.stats.deletions, 0);

        // Root commit diff for added file.
        let root_diff = service
            .git_commit_diff(&roots, "main", &root_sha, "readme.md", None)
            .unwrap();
        assert_eq!(root_diff.parent_sha, None);
        assert!(!root_diff.original_exists && root_diff.modified_exists);
        assert_eq!(root_diff.status, WorkspaceGitFileStatus::Added);
        assert!(root_diff.unified_diff.contains("+line1"));

        // Oversized blob returns truncated=true and empty content.
        let big_diff = service
            .git_commit_diff(&roots, "main", &root_sha, "big.txt", None)
            .unwrap();
        assert!(big_diff.truncated);
        assert!(big_diff.modified_content.is_empty());

        // Rename + binary commit detail & diff.
        let rename_detail = service
            .git_commit_detail(&roots, "main", &rename_sha)
            .unwrap();
        assert_eq!(rename_detail.body, "second paragraph body");
        let rename_diff = service
            .git_commit_diff(&roots, "main", &rename_sha, "new.txt", Some("old.txt"))
            .unwrap();
        assert_eq!(rename_diff.status, WorkspaceGitFileStatus::Renamed);
        assert_eq!(rename_diff.old_path.as_deref(), Some("old.txt"));
        assert!(rename_diff.unified_diff.contains("-hello world"));
        assert!(rename_diff.unified_diff.contains("+hello rust"));

        // Auto-discovered old_path when caller omits old_path for a rename.
        let rename_diff_auto = service
            .git_commit_diff(&roots, "main", &rename_sha, "new.txt", None)
            .unwrap();
        assert_eq!(rename_diff_auto.status, WorkspaceGitFileStatus::Renamed);
        assert_eq!(rename_diff_auto.old_path.as_deref(), Some("old.txt"));

        let bin_diff = service
            .git_commit_diff(&roots, "main", &rename_sha, "bin.dat", None)
            .unwrap();
        assert!(bin_diff.is_binary);
        assert!(bin_diff.unified_diff.is_empty());

        // Merge commit uses first-parent diff (only feat.txt added).
        let merge_detail = service
            .git_commit_detail(&roots, "main", &merge_sha)
            .unwrap();
        assert_eq!(merge_detail.parents, vec![rename_sha.clone(), feat_sha]);
        assert_eq!(merge_detail.total_files, 1);
        assert_eq!(merge_detail.files[0].path, "feat.txt");
        assert_eq!(merge_detail.files[0].status, WorkspaceGitFileStatus::Added);

        let merge_diff = service
            .git_commit_diff(&roots, "main", &merge_sha, "feat.txt", None)
            .unwrap();
        assert_eq!(merge_diff.parent_sha.as_deref(), Some(rename_sha.as_str()));
        assert!(!merge_diff.original_exists && merge_diff.modified_exists);

        // Deleted / nonexistent file in commit diff -> 404.
        let missing_file = service
            .git_commit_diff(&roots, "main", &merge_sha, "does_not_exist.txt", None)
            .unwrap_err();
        assert_eq!(missing_file.code, "workspace_file_not_found");
        assert_eq!(missing_file.status_code, 404);

        // Path policy blocks .git and traversal.
        let git_err = service
            .git_commit_diff(&roots, "main", &merge_sha, ".git/config", None)
            .unwrap_err();
        assert_eq!(git_err.code, "workspace_path_forbidden");
        assert_eq!(git_err.status_code, 403);

        let trav_err = service
            .git_commit_diff(&roots, "main", &merge_sha, "../secret", None)
            .unwrap_err();
        assert_eq!(trav_err.code, "workspace_path_invalid");
        assert_eq!(trav_err.status_code, 422);

        // Detached HEAD state with a detached-only commit.
        git_out(&repo, &["checkout", "--detach", &root_sha]);
        fs::write(repo.join("detached.txt"), "detached\n").unwrap();
        git_out(&repo, &["add", "detached.txt"]);
        git_out(&repo, &["commit", "-m", "detached commit"]);
        let detached_sha = git_out(&repo, &["rev-parse", "HEAD"]);
        let detached_refs = service.git_refs(&roots, "main").unwrap();
        assert!(detached_refs.is_detached);
        assert_eq!(detached_refs.head_branch, None);
        assert_eq!(
            detached_refs.head_sha.as_deref(),
            Some(detached_sha.as_str())
        );
        assert!(detached_refs.refs.iter().all(|r| !r.is_head));
        let detached_log = service
            .git_log(&roots, "main", None, true, None, 100, 0)
            .unwrap();
        assert!(detached_log.is_detached);
        assert!(detached_log
            .commits
            .iter()
            .any(|c| c.sha == detached_sha && c.is_head));

        // Detached HEAD commit is reachable in unfiltered SHA fallback scope.
        let detached_fallback = service
            .git_log(
                &roots,
                "main",
                None,
                false,
                Some(&detached_sha[..8]),
                100,
                0,
            )
            .unwrap();
        assert_eq!(detached_fallback.commits.len(), 1);
        assert_eq!(detached_fallback.commits[0].sha, detached_sha);

        let missing_commit = service
            .git_commit_detail(&roots, "main", "0000000000000000000000000000000000000000")
            .unwrap_err();
        assert_eq!(missing_commit.code, "workspace_git_commit_not_found");
        assert_eq!(missing_commit.status_code, 404);
    }

    #[test]
    fn commit_diff_handles_deleted_historical_file_and_unified_diff_truncation() {
        let dir = tempdir().unwrap();
        init_repo_base(dir.path());
        let long_text: String = (0..50).map(|i| format!("line-{i:02}\n")).collect();
        fs::write(dir.path().join("gone.txt"), &long_text).unwrap();
        git_out(dir.path(), &["add", "gone.txt"]);
        git_out(dir.path(), &["commit", "-m", "add gone"]);

        fs::remove_file(dir.path().join("gone.txt")).unwrap();
        git_out(dir.path(), &["add", "-A"]);
        git_out(dir.path(), &["commit", "-m", "delete gone"]);
        let del_sha = git_out(dir.path(), &["rev-parse", "HEAD"]);

        let service = WorkspaceFilesService::default().with_limits(64 * 1024, 1024, 2.0, 100, 64);
        let roots = build_workspace_roots(&dir.path().to_string_lossy(), &[], &[]);
        let diff = service
            .git_commit_diff(&roots, "main", &del_sha, "gone.txt", None)
            .unwrap();
        assert!(diff.original_exists && !diff.modified_exists);
        assert_eq!(diff.status, WorkspaceGitFileStatus::Deleted);
        assert!(diff.truncated);
        assert!(diff.unified_diff.chars().count() <= 64);
    }
}
