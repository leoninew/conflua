use std::collections::{BTreeMap, HashMap, HashSet};

use crate::dto::{
    WorkspaceGitCheckedOutWorktree, WorkspaceGitCommitDetailResponse,
    WorkspaceGitCommitDiffResponse, WorkspaceGitCommitFileChange, WorkspaceGitCommitFileResponse,
    WorkspaceGitCommitRef, WorkspaceGitCommitStats, WorkspaceGitCommitSummary,
    WorkspaceGitCompareDiffResponse, WorkspaceGitCompareResponse, WorkspaceGitLogOptions,
    WorkspaceGitLogResponse, WorkspaceGitRefItem, WorkspaceGitRefKind, WorkspaceGitRefsResponse,
    WorkspaceGitRemoteItem, WorkspaceGitRemotesResponse, WorkspaceGitStashDetailResponse,
    WorkspaceGitStashDiffResponse, WorkspaceGitStashItem, WorkspaceGitStashesResponse,
    WorkspaceGitTagDetailResponse,
};
use crate::errors::WorkspaceFilesError;
use crate::local_git::{
    build_unified_diff, count_text_lines, is_git_internal_path, normalize_git_path,
    parse_numstat_z, parse_porcelain_v2_z, parse_worktree_list_porcelain, LocalWorkspaceGitReader,
};
use crate::models::{
    WorkspaceGitFileStatus, WorkspaceLineEnding, WorkspaceRoot, WorkspaceRootKind,
};
use crate::path_policy::{
    detect_binary, detect_line_ending, infer_language_hint, normalize_relative_path,
    resolve_sandboxed_path, MAX_GIT_AUTHOR_LEN, MAX_GIT_BRANCH_LEN, MAX_GIT_LOG_BRANCHES,
    MAX_GIT_LOG_LIMIT, MAX_GIT_LOG_SKIP, MAX_GIT_PATH_LEN, MAX_GIT_SEARCH_LEN, MAX_GIT_STASH_INDEX,
};
use crate::worktree::{normalize_git_ref_name, normalize_workspace_identity};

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
const STASH_LIST_FORMAT: &str = "--format=%gd%x1f%H%x1f%P%x1f%aI%x1f%gs";
const TAG_DETAIL_FORMAT: &str = concat!(
    "--format=",
    "%(refname)%1f",
    "%(objecttype)%1f",
    "%(objectname)%1f",
    "%(*objecttype)%1f",
    "%(*objectname)%1f",
    "%(taggername)%1f",
    "%(taggeremail)%1f",
    "%(taggerdate:iso-strict)%1f",
    "%(contents)%1e",
);

const SHORT_SHA_LEN: usize = 8;
const COMPARE_WORKING_SENTINEL: &str = "WORKING";

#[derive(Debug, Clone)]
struct ParsedStashRecord {
    index: usize,
    selector: String,
    sha: String,
    short_sha: String,
    parents: Vec<String>,
    branch_name: Option<String>,
    created_at: String,
    message: String,
}

fn parse_stash_selector_index(selector: &str) -> Option<usize> {
    selector
        .trim()
        .strip_prefix("stash@{")
        .and_then(|rest| rest.strip_suffix('}'))
        .and_then(|num| num.parse::<usize>().ok())
}

fn extract_stash_branch_name(message: &str) -> Option<String> {
    let rest = message
        .strip_prefix("WIP on ")
        .or_else(|| message.strip_prefix("On "))?;
    let (branch, _) = rest.split_once(':')?;
    let trimmed = branch.trim();
    if trimmed.is_empty() || trimmed == "(no branch)" {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn parse_stash_list_z(payload: &[u8]) -> Vec<ParsedStashRecord> {
    let mut records = Vec::new();
    for (seq, raw_record) in payload.split(|&b| b == 0).enumerate() {
        let trimmed = raw_record.strip_prefix(b"\n").unwrap_or(raw_record);
        if trimmed.is_empty() {
            continue;
        }
        let text = String::from_utf8_lossy(trimmed);
        let mut fields = text.splitn(5, '\x1f');
        let (Some(raw_selector), Some(sha), Some(parents_raw), Some(created_at), Some(message)) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            continue;
        };
        let sha_clean = sha.trim();
        if sha_clean.is_empty() {
            continue;
        }
        let index = parse_stash_selector_index(raw_selector).unwrap_or(seq);
        let selector = format!("stash@{{{index}}}");
        let parents: Vec<String> = parents_raw
            .split_whitespace()
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        let message_clean = message.trim_end_matches(['\r', '\n']).to_string();
        let branch_name = extract_stash_branch_name(&message_clean);
        records.push(ParsedStashRecord {
            index,
            selector,
            short_sha: short_sha(sha_clean),
            sha: sha_clean.to_string(),
            parents,
            branch_name,
            created_at: created_at.trim().to_string(),
            message: message_clean,
        });
    }
    records
}

pub(crate) fn validate_short_ref_name(
    raw: &str,
    err_message: &str,
) -> Result<String, WorkspaceFilesError> {
    let valid = validate_git_ref_name(raw)?;
    if valid == "HEAD" || valid.starts_with("refs/") {
        return Err(WorkspaceFilesError::invalid_git_ref(err_message));
    }
    Ok(valid)
}

fn select_parent_sha(
    parents: &[String],
    parent_index: usize,
) -> Result<Option<String>, WorkspaceFilesError> {
    if parents.is_empty() {
        if parent_index == 0 {
            Ok(None)
        } else {
            Err(WorkspaceFilesError::validation_error(
                "parent_index is out of bounds for root commit",
            ))
        }
    } else if parent_index < parents.len() {
        Ok(Some(parents[parent_index].clone()))
    } else {
        Err(WorkspaceFilesError::validation_error(
            "parent_index is out of bounds for commit parents",
        ))
    }
}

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
        checked_out_worktree: item.checked_out_worktree.clone(),
    }
}

fn worktree_basename(raw_path: &str) -> String {
    let normalized = raw_path.replace('\\', "/");
    normalized
        .trim_end_matches('/')
        .rsplit('/')
        .find(|segment| !segment.is_empty() && !segment.ends_with(':'))
        .unwrap_or("worktree")
        .to_string()
}

pub(crate) fn apply_checked_out_worktrees_to_ref_items(
    refs: &mut [WorkspaceGitRefItem],
    by_branch: &HashMap<String, WorkspaceGitCheckedOutWorktree>,
) {
    for item in refs {
        if item.kind == WorkspaceGitRefKind::Local {
            item.checked_out_worktree = by_branch.get(&item.name).cloned();
        } else {
            item.checked_out_worktree = None;
        }
    }
}

pub(crate) fn apply_checked_out_worktrees_to_commit_refs(
    refs: &mut [WorkspaceGitCommitRef],
    by_branch: &HashMap<String, WorkspaceGitCheckedOutWorktree>,
) {
    for item in refs {
        if item.kind == WorkspaceGitRefKind::Local {
            item.checked_out_worktree = by_branch.get(&item.name).cloned();
        } else {
            item.checked_out_worktree = None;
        }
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
                    checked_out_worktree: None,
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

    fn read_commit_parents(
        &self,
        root_path: &str,
        commit_sha: &str,
    ) -> Result<Vec<String>, WorkspaceFilesError> {
        let out = self.run_git(root_path, &["log", "-1", "--format=%P", commit_sha, "--"])?;
        if out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to read Git commit parents",
            ));
        }
        let parents = String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        Ok(parents)
    }

    fn read_commit_meta(
        &self,
        root_path: &str,
        resolved_sha: &str,
        with_body: bool,
    ) -> Result<ParsedCommitMeta, WorkspaceFilesError> {
        let format = if with_body {
            LOG_DETAIL_FORMAT
        } else {
            LOG_SUMMARY_FORMAT
        };
        let meta_out = self.run_git(
            root_path,
            &[
                "-c",
                "core.quotepath=false",
                "log",
                "-1",
                "-z",
                format,
                resolved_sha,
                "--",
            ],
        )?;
        if meta_out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to read Git commit details",
            ));
        }
        parse_commit_meta_z(&meta_out.stdout, with_body)
            .into_iter()
            .next()
            .ok_or_else(|| WorkspaceFilesError::git_commit_not_found("Git commit not found"))
    }

    fn run_commit_diff_tree(
        &self,
        root_path: &str,
        commit_sha: &str,
        parent_sha: Option<&str>,
        mode_flag: &str,
    ) -> Result<crate::local_git::GitOutput, WorkspaceFilesError> {
        // Diff against the explicit selected parent when one exists and fall back to `--root`
        // only for root commits (so merge commits compare cleanly against `parents[parent_index]`).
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
        if let Some(p_sha) = parent_sha {
            args.push(p_sha);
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
        parent_sha: Option<&str>,
    ) -> Result<Vec<ParsedDiffTreeEntry>, WorkspaceFilesError> {
        let out = self.run_commit_diff_tree(root_path, commit_sha, parent_sha, "--name-status")?;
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
        selected_ref_shas: &[&str],
        include_remotes: bool,
        head_sha: Option<&str>,
    ) -> Result<bool, WorkspaceFilesError> {
        if !selected_ref_shas.is_empty() {
            for tip_sha in selected_ref_shas {
                let out = self.run_git(
                    root_path,
                    &["merge-base", "--is-ancestor", commit_sha, tip_sha],
                )?;
                if out.status_code == Some(0) {
                    return Ok(true);
                }
            }
            return Ok(false);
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

    pub(crate) fn checked_out_worktrees_by_branch(
        &self,
        current_root: &WorkspaceRoot,
        roots: &[WorkspaceRoot],
    ) -> HashMap<String, WorkspaceGitCheckedOutWorktree> {
        let Ok(out) = self.run_git(&current_root.path, &["worktree", "list", "--porcelain"]) else {
            return HashMap::new();
        };
        if out.status_code != Some(0) {
            return HashMap::new();
        }

        let mut root_by_identity: HashMap<String, &WorkspaceRoot> = HashMap::new();
        for root in roots {
            let lexical = normalize_workspace_identity(&root.path);
            if !lexical.is_empty() {
                root_by_identity.entry(lexical).or_insert(root);
            }
            if let Ok(canon) = std::fs::canonicalize(&root.path) {
                let canon_id = normalize_workspace_identity(&canon.to_string_lossy());
                if !canon_id.is_empty() {
                    root_by_identity.entry(canon_id).or_insert(root);
                }
            }
        }

        let mut by_branch: HashMap<String, WorkspaceGitCheckedOutWorktree> = HashMap::new();
        for wt in parse_worktree_list_porcelain(&out.stdout) {
            let Some(raw_branch) = wt.branch else {
                continue;
            };
            let branch = raw_branch
                .strip_prefix("refs/heads/")
                .unwrap_or(&raw_branch)
                .trim();
            if branch.is_empty() {
                continue;
            }
            let lexical = normalize_workspace_identity(&wt.path);
            let matched_root = root_by_identity.get(&lexical).copied().or_else(|| {
                std::fs::canonicalize(&wt.path).ok().and_then(|canon| {
                    let canon_id = normalize_workspace_identity(&canon.to_string_lossy());
                    root_by_identity.get(&canon_id).copied()
                })
            });

            let info = if let Some(root) = matched_root {
                WorkspaceGitCheckedOutWorktree {
                    root_id: Some(root.root_id.clone()),
                    channel_id: root.channel_id.clone(),
                    channel_name: root.channel_name.clone(),
                    label: root.label.clone(),
                    is_main: root.kind == WorkspaceRootKind::Main,
                    is_current_root: root.root_id == current_root.root_id,
                }
            } else {
                WorkspaceGitCheckedOutWorktree {
                    root_id: None,
                    channel_id: None,
                    channel_name: None,
                    label: worktree_basename(&wt.path),
                    is_main: false,
                    is_current_root: false,
                }
            };
            by_branch.entry(branch.to_string()).or_insert(info);
        }
        by_branch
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

    pub fn git_log(
        &self,
        root: &WorkspaceRoot,
        options: &WorkspaceGitLogOptions<'_>,
    ) -> Result<WorkspaceGitLogResponse, WorkspaceFilesError> {
        let limit = options.limit;
        let skip = options.skip;
        if !(1..=MAX_GIT_LOG_LIMIT).contains(&limit) || skip > MAX_GIT_LOG_SKIP {
            return Err(WorkspaceFilesError::validation_error("Validation error"));
        }
        let normalized_query = match options.query {
            Some(raw) => {
                if raw.chars().count() > MAX_GIT_SEARCH_LEN || raw.contains('\0') {
                    return Err(WorkspaceFilesError::validation_error("Validation error"));
                }
                let trimmed = raw.trim();
                (!trimmed.is_empty()).then_some(trimmed)
            }
            None => None,
        };
        let normalized_author = match options.author {
            Some(raw) => {
                if raw.chars().count() > MAX_GIT_AUTHOR_LEN || raw.contains('\0') {
                    return Err(WorkspaceFilesError::validation_error("Validation error"));
                }
                let trimmed = raw.trim();
                (!trimmed.is_empty()).then_some(trimmed)
            }
            None => None,
        };
        let normalized_path = match options.path {
            Some(raw) => {
                if raw.chars().count() > MAX_GIT_PATH_LEN || raw.contains('\0') {
                    return Err(WorkspaceFilesError::validation_error("Validation error"));
                }
                if raw.chars().any(|ch| (ch as u32) < 32) {
                    return Err(WorkspaceFilesError::invalid_path("Invalid path characters"));
                }
                if raw.trim().is_empty() {
                    None
                } else {
                    Some(normalize_relative_path(raw, false)?)
                }
            }
            None => None,
        };

        let mut unique_branches: Vec<&str> = Vec::new();
        let mut seen_branch_names: HashSet<&str> = HashSet::new();
        for raw in options.branches {
            if raw.is_empty() {
                continue;
            }
            if seen_branch_names.insert(raw.as_str()) {
                unique_branches.push(raw.as_str());
            }
        }
        if unique_branches.len() > MAX_GIT_LOG_BRANCHES {
            return Err(WorkspaceFilesError::validation_error(
                "Too many branches requested",
            ));
        }
        let mut validated_branches = Vec::with_capacity(unique_branches.len());
        for raw in unique_branches {
            validated_branches.push(validate_git_ref_name(raw)?);
        }

        self.ensure_git_repo(&root.path)?;
        let head = self.read_head_state(&root.path)?;
        let all_refs = self.read_refs(&root.path, head.head_branch.as_deref())?;

        let mut selected_refs = Vec::with_capacity(validated_branches.len());
        for target in &validated_branches {
            let found = resolve_branch_ref(&all_refs, target)
                .ok_or_else(|| WorkspaceFilesError::git_ref_not_found("Git reference not found"))?;
            selected_refs.push(found);
        }

        if selected_refs.is_empty() && head.head_sha.is_none() && all_refs.is_empty() {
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

        let show_remote_badges = options.include_remotes
            || selected_refs
                .iter()
                .any(|r| r.kind == WorkspaceGitRefKind::Remote);
        let refs_by_commit = build_refs_by_commit(&all_refs, show_remote_badges);

        let max_count_arg = format!("--max-count={}", limit.saturating_add(1));
        let skip_arg = format!("--skip={skip}");
        let mut owned_args: Vec<String> = vec![
            "-c".into(),
            "core.quotepath=false".into(),
            "log".into(),
            options.order.git_flag().into(),
            "-z".into(),
            LOG_SUMMARY_FORMAT.into(),
            max_count_arg,
            skip_arg,
        ];
        if options.first_parent {
            owned_args.push("--first-parent".into());
        }
        if normalized_query.is_some() || normalized_author.is_some() {
            owned_args.push("--fixed-strings".into());
            owned_args.push("--regexp-ignore-case".into());
        }
        if let Some(keyword) = normalized_query {
            owned_args.push(format!("--grep={keyword}"));
        }
        if let Some(author) = normalized_author {
            owned_args.push(format!("--author={author}"));
        }
        if normalized_path.is_some() {
            owned_args.push("--follow".into());
        }

        let mut selected_shas: Vec<&str> = Vec::with_capacity(selected_refs.len());
        if !selected_refs.is_empty() {
            let mut seen_shas: HashSet<&str> = HashSet::new();
            for target_ref in &selected_refs {
                if seen_shas.insert(target_ref.commit_sha.as_str()) {
                    selected_shas.push(target_ref.commit_sha.as_str());
                    owned_args.push(target_ref.commit_sha.clone());
                }
            }
        } else {
            owned_args.push("--branches".into());
            owned_args.push("--tags".into());
            if options.include_remotes {
                owned_args.push("--remotes".into());
            }
            if head.head_sha.is_some() {
                owned_args.push("HEAD".into());
            }
        }
        owned_args.push("--".into());
        if let Some(ref rel_path) = normalized_path {
            owned_args.push(rel_path.clone());
        }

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

        // Exact SHA fallback when grep yields no hits on the first page (disabled when author/path filters are active).
        if skip == 0
            && parsed.is_empty()
            && normalized_author.is_none()
            && normalized_path.is_none()
        {
            if let Some(keyword) = normalized_query {
                if is_valid_commit_sha(keyword) {
                    if let Ok(resolved_sha) = self.resolve_commit_sha(&root.path, keyword) {
                        let in_scope = self.is_commit_in_scope(
                            &root.path,
                            &resolved_sha,
                            &selected_shas,
                            options.include_remotes,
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
        parent_index: usize,
        max_files: usize,
    ) -> Result<WorkspaceGitCommitDetailResponse, WorkspaceFilesError> {
        self.ensure_git_repo(&root.path)?;
        let resolved_sha = self.resolve_commit_sha(&root.path, sha)?;
        let meta = self.read_commit_meta(&root.path, &resolved_sha, true)?;
        let parent_sha = select_parent_sha(&meta.parents, parent_index)?;

        let mut entries =
            self.read_commit_diff_tree_entries(&root.path, &resolved_sha, parent_sha.as_deref())?;
        entries.sort_by(|a, b| {
            a.path
                .to_lowercase()
                .cmp(&b.path.to_lowercase())
                .then_with(|| a.path.cmp(&b.path))
        });

        let numstat_out = self.run_commit_diff_tree(
            &root.path,
            &resolved_sha,
            parent_sha.as_deref(),
            "--numstat",
        )?;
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
            parent_index,
            parent_sha,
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
        parent_index: usize,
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
        let parents = self.read_commit_parents(&root.path, &resolved_sha)?;
        let parent_sha = select_parent_sha(&parents, parent_index)?;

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
                "File not found in commit or selected parent",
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
                parent_index,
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
            parent_index,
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

    pub fn git_commit_file(
        &self,
        root: &WorkspaceRoot,
        sha: &str,
        path: &str,
        max_bytes: usize,
    ) -> Result<WorkspaceGitCommitFileResponse, WorkspaceFilesError> {
        self.ensure_git_repo(&root.path)?;
        let rel_path = normalize_relative_path(path, false)?;
        let resolved_sha = self.resolve_commit_sha(&root.path, sha)?;

        let Some((bytes, size, truncated)) =
            self.read_rev_blob_with_size(&root.path, &resolved_sha, &rel_path, max_bytes)?
        else {
            return Err(WorkspaceFilesError::not_found("File not found in commit"));
        };

        let language_hint = infer_language_hint(&rel_path).to_string();
        let is_binary = detect_binary(&bytes, truncated);
        let commit_short_sha = short_sha(&resolved_sha);

        if is_binary || truncated {
            return Ok(WorkspaceGitCommitFileResponse {
                root_id: root.root_id.clone(),
                sha: resolved_sha,
                short_sha: commit_short_sha,
                path: rel_path,
                content: String::new(),
                size,
                is_binary,
                truncated,
                encoding: if is_binary { "binary" } else { "utf-8" }.to_string(),
                line_ending: WorkspaceLineEnding::None,
                language_hint,
            });
        }

        let content = String::from_utf8(bytes).expect("detect_binary verified UTF-8");
        let line_ending = detect_line_ending(&content);

        Ok(WorkspaceGitCommitFileResponse {
            root_id: root.root_id.clone(),
            sha: resolved_sha,
            short_sha: commit_short_sha,
            path: rel_path,
            content,
            size,
            is_binary: false,
            truncated: false,
            encoding: "utf-8".to_string(),
            line_ending,
            language_hint,
        })
    }

    pub fn git_compare(
        &self,
        root: &WorkspaceRoot,
        base: &str,
        head: &str,
        max_files: usize,
        max_file_bytes: usize,
    ) -> Result<WorkspaceGitCompareResponse, WorkspaceFilesError> {
        self.ensure_git_repo(&root.path)?;
        let base_sha = self.resolve_commit_sha(&root.path, base)?;
        let head_is_working = head == COMPARE_WORKING_SENTINEL;
        let head_sha = if head_is_working {
            None
        } else {
            Some(self.resolve_commit_sha(&root.path, head)?)
        };

        let head_state = self.read_head_state(&root.path)?;
        let all_refs = self.read_refs(&root.path, head_state.head_branch.as_deref())?;
        let refs_by_commit = build_refs_by_commit(&all_refs, true);

        let base_meta = self.read_commit_meta(&root.path, &base_sha, false)?;
        let base_commit =
            to_commit_summary(base_meta, head_state.head_sha.as_deref(), &refs_by_commit);
        let head_commit = if let Some(ref h_sha) = head_sha {
            let head_meta = self.read_commit_meta(&root.path, h_sha, false)?;
            Some(to_commit_summary(
                head_meta,
                head_state.head_sha.as_deref(),
                &refs_by_commit,
            ))
        } else {
            None
        };

        let (name_status_out, numstat_out) = if let Some(ref h_sha) = head_sha {
            let ns = self.run_git(
                &root.path,
                &[
                    "-c",
                    "core.quotepath=false",
                    "diff",
                    "--no-commit-id",
                    "-r",
                    "-M",
                    "--name-status",
                    "-z",
                    &base_sha,
                    h_sha,
                    "--",
                ],
            )?;
            let num = self.run_git(
                &root.path,
                &[
                    "-c",
                    "core.quotepath=false",
                    "diff",
                    "-M",
                    "--numstat",
                    "-z",
                    &base_sha,
                    h_sha,
                    "--",
                ],
            )?;
            (ns, num)
        } else {
            let ns = self.run_git(
                &root.path,
                &[
                    "-c",
                    "core.quotepath=false",
                    "diff",
                    "-M",
                    "--name-status",
                    "-z",
                    &base_sha,
                    "--",
                ],
            )?;
            let num = self.run_git(
                &root.path,
                &[
                    "-c",
                    "core.quotepath=false",
                    "diff",
                    "-M",
                    "--numstat",
                    "-z",
                    &base_sha,
                    "--",
                ],
            )?;
            (ns, num)
        };

        if name_status_out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to compare Git revisions",
            ));
        }
        let entries = parse_diff_tree_name_status_z(&name_status_out.stdout);
        let numstat = if numstat_out.status_code == Some(0) {
            parse_numstat_z(&numstat_out.stdout)
        } else {
            HashMap::new()
        };

        let mut total_insertions = 0i64;
        let mut total_deletions = 0i64;
        let mut all_files: Vec<WorkspaceGitCommitFileChange> = entries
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

        if head_is_working {
            let mut seen_paths: HashSet<String> =
                all_files.iter().map(|f| f.path.clone()).collect();
            let status_out = self.run_git(
                &root.path,
                &[
                    "-c",
                    "core.quotepath=false",
                    "status",
                    "--porcelain=v2",
                    "-z",
                    "-uall",
                ],
            )?;
            if status_out.status_code == Some(0) {
                let parsed_status = parse_porcelain_v2_z(&status_out.stdout);
                for entry in parsed_status.entries.into_values() {
                    if entry.status != WorkspaceGitFileStatus::Untracked
                        || is_git_internal_path(&entry.path)
                        || !seen_paths.insert(entry.path.clone())
                    {
                        continue;
                    }
                    let (insertions, deletions, is_binary) =
                        match resolve_sandboxed_path(&root.path, &entry.path, false, true) {
                            Ok((_, target, _)) => {
                                match Self::read_worktree_blob(&target, max_file_bytes) {
                                    Ok((true, bytes, truncated)) => {
                                        if detect_binary(&bytes, truncated) {
                                            (None, None, true)
                                        } else if truncated {
                                            (None, None, false)
                                        } else {
                                            let text = String::from_utf8(bytes)
                                                .expect("detect_binary verified UTF-8");
                                            let lines = count_text_lines(&text);
                                            total_insertions =
                                                total_insertions.saturating_add(lines);
                                            (Some(lines), Some(0), false)
                                        }
                                    }
                                    _ => (None, None, false),
                                }
                            }
                            Err(_) => (None, None, false),
                        };
                    all_files.push(WorkspaceGitCommitFileChange {
                        path: entry.path,
                        old_path: None,
                        status: WorkspaceGitFileStatus::Untracked,
                        insertions,
                        deletions,
                        is_binary,
                    });
                }
            }
        }

        all_files.sort_by(|a, b| {
            a.path
                .to_lowercase()
                .cmp(&b.path.to_lowercase())
                .then_with(|| a.path.cmp(&b.path))
        });

        let total_files = all_files.len();
        let truncated = total_files > max_files;
        let files = all_files.into_iter().take(max_files).collect();

        Ok(WorkspaceGitCompareResponse {
            root_id: root.root_id.clone(),
            base_sha,
            head_sha,
            head_is_working,
            base_commit,
            head_commit,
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
    pub fn git_compare_diff(
        &self,
        root: &WorkspaceRoot,
        base: &str,
        head: &str,
        path: &str,
        old_path: Option<&str>,
        max_bytes: usize,
        max_unified_chars: usize,
    ) -> Result<WorkspaceGitCompareDiffResponse, WorkspaceFilesError> {
        self.ensure_git_repo(&root.path)?;
        let head_is_working = head == COMPARE_WORKING_SENTINEL;
        let (rel_path, worktree_target) = if head_is_working {
            let (_root_resolved, target, normalized) =
                resolve_sandboxed_path(&root.path, path, false, true)?;
            (normalized, Some(target))
        } else {
            (normalize_relative_path(path, false)?, None)
        };
        let requested_old_path = match old_path {
            Some(raw) if !raw.is_empty() => Some(normalize_relative_path(raw, false)?),
            _ => None,
        };

        let base_sha = self.resolve_commit_sha(&root.path, base)?;
        let head_sha = if head_is_working {
            None
        } else {
            Some(self.resolve_commit_sha(&root.path, head)?)
        };

        let name_status_out = if let Some(ref h_sha) = head_sha {
            self.run_git(
                &root.path,
                &[
                    "-c",
                    "core.quotepath=false",
                    "diff",
                    "--no-commit-id",
                    "-r",
                    "-M",
                    "--name-status",
                    "-z",
                    &base_sha,
                    h_sha,
                    "--",
                ],
            )?
        } else {
            self.run_git(
                &root.path,
                &[
                    "-c",
                    "core.quotepath=false",
                    "diff",
                    "-M",
                    "--name-status",
                    "-z",
                    &base_sha,
                    "--",
                ],
            )?
        };
        let diff_entries = if name_status_out.status_code == Some(0) {
            parse_diff_tree_name_status_z(&name_status_out.stdout)
        } else {
            Vec::new()
        };
        let matched_entry = diff_entries.iter().find(|entry| entry.path == rel_path);
        let effective_old_path =
            requested_old_path.or_else(|| matched_entry.and_then(|entry| entry.old_path.clone()));

        let (original_exists, original_bytes, original_truncated) = self.read_rev_blob(
            &root.path,
            &base_sha,
            effective_old_path.as_deref().unwrap_or(&rel_path),
            max_bytes,
        )?;
        let (modified_exists, modified_bytes, modified_truncated) =
            if let Some(ref target) = worktree_target {
                Self::read_worktree_blob(target, max_bytes)?
            } else {
                let h_sha = head_sha
                    .as_deref()
                    .expect("head_sha is always Some when not comparing WORKING");
                self.read_rev_blob(&root.path, h_sha, &rel_path, max_bytes)?
            };

        if !original_exists && !modified_exists {
            return Err(WorkspaceFilesError::not_found(
                "File not found in base or head",
            ));
        }

        let status = if let Some(entry) = matched_entry {
            entry.status
        } else if !original_exists && modified_exists {
            if head_is_working {
                let status_out = self.run_git(
                    &root.path,
                    &[
                        "-c",
                        "core.quotepath=false",
                        "status",
                        "--porcelain=v2",
                        "-z",
                        "-uall",
                        "--",
                        &rel_path,
                    ],
                )?;
                let is_untracked = status_out.status_code == Some(0)
                    && parse_porcelain_v2_z(&status_out.stdout)
                        .entries
                        .get(&rel_path)
                        .is_some_and(|e| e.status == WorkspaceGitFileStatus::Untracked);
                if is_untracked {
                    WorkspaceGitFileStatus::Untracked
                } else {
                    WorkspaceGitFileStatus::Added
                }
            } else {
                WorkspaceGitFileStatus::Added
            }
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
            return Ok(WorkspaceGitCompareDiffResponse {
                root_id: root.root_id.clone(),
                base_sha,
                head_sha,
                head_is_working,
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

        Ok(WorkspaceGitCompareDiffResponse {
            root_id: root.root_id.clone(),
            base_sha,
            head_sha,
            head_is_working,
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

    pub fn git_remotes(
        &self,
        root: &WorkspaceRoot,
    ) -> Result<WorkspaceGitRemotesResponse, WorkspaceFilesError> {
        self.ensure_git_repo(&root.path)?;
        let out = self.run_git(&root.path, &["-c", "core.quotepath=false", "remote", "-v"])?;
        if out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to read Git remotes",
            ));
        }

        let mut map: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();
        for raw_line in String::from_utf8_lossy(&out.stdout).lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((raw_name, rest)) = line.split_once('\t') else {
                continue;
            };
            let name = raw_name.trim();
            if name.is_empty() {
                continue;
            }
            let rest = rest.trim();
            let entry = map.entry(name.to_string()).or_insert((None, None));
            if let Some(url) = rest.strip_suffix(" (fetch)") {
                entry.0.get_or_insert_with(|| url.trim().to_string());
            } else if let Some(url) = rest.strip_suffix(" (push)") {
                entry.1.get_or_insert_with(|| url.trim().to_string());
            } else if !rest.is_empty() {
                entry.0.get_or_insert_with(|| rest.to_string());
                entry.1.get_or_insert_with(|| rest.to_string());
            }
        }

        let remotes = map
            .into_iter()
            .map(|(name, (fetch, push))| {
                let fetch_url = fetch.clone().or_else(|| push.clone()).unwrap_or_default();
                let push_url = push.or(fetch).unwrap_or_default();
                WorkspaceGitRemoteItem {
                    name,
                    fetch_url,
                    push_url,
                }
            })
            .collect();

        Ok(WorkspaceGitRemotesResponse {
            root_id: root.root_id.clone(),
            remotes,
        })
    }

    fn read_stash_records(
        &self,
        root_path: &str,
    ) -> Result<Vec<ParsedStashRecord>, WorkspaceFilesError> {
        let out = self.run_git(
            root_path,
            &[
                "-c",
                "core.quotepath=false",
                "stash",
                "list",
                "-z",
                STASH_LIST_FORMAT,
            ],
        )?;
        if out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to read Git stashes",
            ));
        }
        Ok(parse_stash_list_z(&out.stdout))
    }

    pub fn git_stashes(
        &self,
        root: &WorkspaceRoot,
    ) -> Result<WorkspaceGitStashesResponse, WorkspaceFilesError> {
        self.ensure_git_repo(&root.path)?;
        let records = self.read_stash_records(&root.path)?;
        let stashes = records
            .into_iter()
            .map(|rec| WorkspaceGitStashItem {
                index: rec.index,
                selector: rec.selector,
                sha: rec.sha,
                short_sha: rec.short_sha,
                parent_sha: rec.parents.first().cloned().unwrap_or_default(),
                branch_name: rec.branch_name,
                created_at: rec.created_at,
                message: rec.message,
            })
            .collect();
        Ok(WorkspaceGitStashesResponse {
            root_id: root.root_id.clone(),
            stashes,
        })
    }

    pub fn git_stash_detail(
        &self,
        root: &WorkspaceRoot,
        index: usize,
        max_files: usize,
        max_file_bytes: usize,
    ) -> Result<WorkspaceGitStashDetailResponse, WorkspaceFilesError> {
        if index > MAX_GIT_STASH_INDEX {
            return Err(WorkspaceFilesError::validation_error("Validation error"));
        }
        self.ensure_git_repo(&root.path)?;
        let rec = self
            .read_stash_records(&root.path)?
            .into_iter()
            .find(|item| item.index == index)
            .ok_or_else(|| WorkspaceFilesError::git_stash_not_found("Git stash not found"))?;

        let parent_sha = rec.parents.first().cloned().unwrap_or_default();
        let parent_opt = (!parent_sha.is_empty()).then_some(parent_sha.as_str());

        let entries = self.read_commit_diff_tree_entries(&root.path, &rec.sha, parent_opt)?;
        let numstat_out =
            self.run_commit_diff_tree(&root.path, &rec.sha, parent_opt, "--numstat")?;
        let numstat = if numstat_out.status_code == Some(0) {
            parse_numstat_z(&numstat_out.stdout)
        } else {
            HashMap::new()
        };

        let mut total_insertions = 0i64;
        let mut total_deletions = 0i64;
        let mut all_files: Vec<WorkspaceGitCommitFileChange> = entries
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

        if let Some(untracked_parent) = rec.parents.get(2) {
            let mut seen_paths: HashSet<String> =
                all_files.iter().map(|f| f.path.clone()).collect();
            let ls_out = self.run_git(
                &root.path,
                &[
                    "-c",
                    "core.quotepath=false",
                    "ls-tree",
                    "-r",
                    "-z",
                    "--name-only",
                    untracked_parent,
                ],
            )?;
            if ls_out.status_code == Some(0) {
                for raw_path in ls_out.stdout.split(|&b| b == 0) {
                    if raw_path.is_empty() {
                        continue;
                    }
                    let rel_path = normalize_git_path(&String::from_utf8_lossy(raw_path));
                    if rel_path.is_empty()
                        || is_git_internal_path(&rel_path)
                        || !seen_paths.insert(rel_path.clone())
                    {
                        continue;
                    }
                    let (insertions, deletions, is_binary) = match self.read_rev_blob_with_size(
                        &root.path,
                        untracked_parent,
                        &rel_path,
                        max_file_bytes,
                    )? {
                        Some((bytes, _size, truncated)) => {
                            if detect_binary(&bytes, truncated) {
                                (None, None, true)
                            } else if truncated {
                                (None, None, false)
                            } else {
                                let text =
                                    String::from_utf8(bytes).expect("detect_binary verified UTF-8");
                                let lines = count_text_lines(&text);
                                total_insertions = total_insertions.saturating_add(lines);
                                (Some(lines), Some(0), false)
                            }
                        }
                        None => (None, None, false),
                    };
                    all_files.push(WorkspaceGitCommitFileChange {
                        path: rel_path,
                        old_path: None,
                        status: WorkspaceGitFileStatus::Untracked,
                        insertions,
                        deletions,
                        is_binary,
                    });
                }
            }
        }

        all_files.sort_by(|a, b| {
            a.path
                .to_lowercase()
                .cmp(&b.path.to_lowercase())
                .then_with(|| a.path.cmp(&b.path))
        });

        let total_files = all_files.len();
        let truncated = total_files > max_files;
        let files = all_files.into_iter().take(max_files).collect();

        Ok(WorkspaceGitStashDetailResponse {
            root_id: root.root_id.clone(),
            index: rec.index,
            selector: rec.selector,
            sha: rec.sha,
            short_sha: rec.short_sha,
            parent_sha,
            branch_name: rec.branch_name,
            created_at: rec.created_at,
            message: rec.message,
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
    pub fn git_stash_diff(
        &self,
        root: &WorkspaceRoot,
        index: usize,
        path: &str,
        old_path: Option<&str>,
        max_bytes: usize,
        max_unified_chars: usize,
    ) -> Result<WorkspaceGitStashDiffResponse, WorkspaceFilesError> {
        if index > MAX_GIT_STASH_INDEX {
            return Err(WorkspaceFilesError::validation_error("Validation error"));
        }
        self.ensure_git_repo(&root.path)?;
        let rel_path = normalize_relative_path(path, false)?;
        let requested_old_path = match old_path {
            Some(raw) if !raw.is_empty() => Some(normalize_relative_path(raw, false)?),
            _ => None,
        };

        let rec = self
            .read_stash_records(&root.path)?
            .into_iter()
            .find(|item| item.index == index)
            .ok_or_else(|| WorkspaceFilesError::git_stash_not_found("Git stash not found"))?;

        let parent_sha = rec.parents.first().cloned().unwrap_or_default();
        let parent_opt = (!parent_sha.is_empty()).then_some(parent_sha.as_str());
        let untracked_parent = rec.parents.get(2).map(String::as_str);

        let diff_entries = self.read_commit_diff_tree_entries(&root.path, &rec.sha, parent_opt)?;
        let matched_entry = diff_entries.iter().find(|entry| entry.path == rel_path);
        let effective_old_path =
            requested_old_path.or_else(|| matched_entry.and_then(|entry| entry.old_path.clone()));

        let (original_exists, original_bytes, original_truncated) = match parent_opt {
            Some(p_sha) => self.read_rev_blob(
                &root.path,
                p_sha,
                effective_old_path.as_deref().unwrap_or(&rel_path),
                max_bytes,
            )?,
            None => (false, Vec::new(), false),
        };

        let (mut modified_exists, mut modified_bytes, mut modified_truncated) =
            self.read_rev_blob(&root.path, &rec.sha, &rel_path, max_bytes)?;
        let mut from_untracked_tree = false;
        if !modified_exists {
            if let Some(u_sha) = untracked_parent {
                let (u_exists, u_bytes, u_trunc) =
                    self.read_rev_blob(&root.path, u_sha, &rel_path, max_bytes)?;
                if u_exists {
                    modified_exists = true;
                    modified_bytes = u_bytes;
                    modified_truncated = u_trunc;
                    from_untracked_tree = true;
                }
            }
        }

        if !original_exists && !modified_exists {
            return Err(WorkspaceFilesError::not_found(
                "File not found in stash or its parent commit",
            ));
        }

        let status = if from_untracked_tree && !original_exists {
            WorkspaceGitFileStatus::Untracked
        } else if let Some(entry) = matched_entry {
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
            return Ok(WorkspaceGitStashDiffResponse {
                root_id: root.root_id.clone(),
                index: rec.index,
                selector: rec.selector,
                sha: rec.sha,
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

        Ok(WorkspaceGitStashDiffResponse {
            root_id: root.root_id.clone(),
            index: rec.index,
            selector: rec.selector,
            sha: rec.sha,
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

    pub fn git_tag_detail(
        &self,
        root: &WorkspaceRoot,
        name: &str,
    ) -> Result<WorkspaceGitTagDetailResponse, WorkspaceFilesError> {
        let stripped = name.strip_prefix("refs/tags/").unwrap_or(name);
        let valid_name = validate_short_ref_name(stripped, "Invalid Git tag name")?;
        self.ensure_git_repo(&root.path)?;

        let full_name = format!("refs/tags/{valid_name}");
        let out = self.run_git(
            &root.path,
            &[
                "-c",
                "core.quotepath=false",
                "for-each-ref",
                TAG_DETAIL_FORMAT,
                &full_name,
            ],
        )?;
        if out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to read Git tag details",
            ));
        }

        for raw_record in out.stdout.split(|&b| b == 0x1e) {
            let trimmed = String::from_utf8_lossy(raw_record);
            let record = trimmed.trim_start_matches(['\r', '\n']);
            if record.is_empty() {
                continue;
            }
            let fields: Vec<&str> = record.splitn(9, '\x1f').collect();
            if fields.len() < 9 || fields[0].trim() != full_name {
                continue;
            }
            let obj_type = fields[1].trim();
            let obj_name = fields[2].trim();
            let peeled_type = fields[3].trim();
            let peeled_name = fields[4].trim();
            let raw_tagger_name = fields[5].trim();
            let raw_tagger_email = fields[6]
                .trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .trim();
            let raw_tagged_at = fields[7].trim();
            let raw_contents = fields[8].trim_end_matches(['\r', '\n']);

            let is_annotated = obj_type == "tag";
            let target_sha = if is_annotated {
                if !peeled_name.is_empty() && peeled_type == "commit" {
                    peeled_name.to_string()
                } else {
                    self.peel_ref_to_commit(&root.path, &full_name)?
                        .or_else(|| (!peeled_name.is_empty()).then(|| peeled_name.to_string()))
                        .unwrap_or_else(|| obj_name.to_string())
                }
            } else {
                obj_name.to_string()
            };
            let target_short_sha = short_sha(&target_sha);

            let (tagger_name, tagger_email, tagged_at, message) = if is_annotated {
                (
                    (!raw_tagger_name.is_empty()).then(|| raw_tagger_name.to_string()),
                    (!raw_tagger_email.is_empty()).then(|| raw_tagger_email.to_string()),
                    (!raw_tagged_at.is_empty()).then(|| raw_tagged_at.to_string()),
                    raw_contents.to_string(),
                )
            } else {
                (None, None, None, String::new())
            };

            return Ok(WorkspaceGitTagDetailResponse {
                root_id: root.root_id.clone(),
                name: valid_name,
                full_name,
                is_annotated,
                target_sha,
                target_short_sha,
                tagger_name,
                tagger_email,
                tagged_at,
                message,
            });
        }

        Err(WorkspaceFilesError::git_ref_not_found("Git tag not found"))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    use tempfile::tempdir;

    use super::*;
    use crate::dto::WorkspaceGitLogOrder;
    use crate::models::build_workspace_roots;
    use crate::service::WorkspaceFilesService;

    fn git_out_with_env(cwd: &Path, args: &[&str], envs: &[(&str, &str)]) -> String {
        let mut cmd = Command::new("git");
        cmd.current_dir(cwd).args(args);
        for (k, v) in envs {
            cmd.env(k, v);
        }
        let output = cmd.output().expect("git must execute");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn git_out(cwd: &Path, args: &[&str]) -> String {
        git_out_with_env(cwd, args, &[])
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
            .git_log(&empty_roots, "main", &WorkspaceGitLogOptions::default())
            .unwrap();
        assert_eq!(log.head_sha, None);
        assert!(!log.is_detached);
        assert!(log.commits.is_empty());
        assert!(!log.has_more);
        assert_eq!(log.next_skip, 0);

        let main_branch = vec!["main".to_string()];
        let missing_ref = service
            .git_log(
                &empty_roots,
                "main",
                &WorkspaceGitLogOptions {
                    branches: &main_branch,
                    ..Default::default()
                },
            )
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
                .git_log(&plain_roots, "main", &WorkspaceGitLogOptions::default())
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
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    limit: 2,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(log_page1.commits.len(), 2);
        assert!(log_page1.has_more);
        assert_eq!(log_page1.next_skip, 2);

        let log_no_remotes = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    include_remotes: false,
                    ..Default::default()
                },
            )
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
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    query: Some("--all"),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(grep_literal.commits.len(), 1);
        assert_eq!(grep_literal.commits[0].sha, rename_sha);

        // SHA fallback obeys current filter scope.
        let short_remote = &remote_only_sha[..8];
        let fallback_hit = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    query: Some(short_remote),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(fallback_hit.commits.len(), 1);
        assert_eq!(fallback_hit.commits[0].sha, remote_only_sha);

        let fallback_hidden_no_remotes = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    include_remotes: false,
                    query: Some(short_remote),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(fallback_hidden_no_remotes.commits.is_empty());

        let main_only = vec!["main".to_string()];
        let fallback_wrong_branch = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    branches: &main_only,
                    query: Some(short_remote),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(fallback_wrong_branch.commits.is_empty());

        // Explicit remote branch keeps remote badges even when include_remotes=false.
        let explicit_remote_branches = vec!["origin/remote-only".to_string()];
        let explicit_remote = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    branches: &explicit_remote_branches,
                    include_remotes: false,
                    ..Default::default()
                },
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
            .git_commit_detail(&roots, "main", &root_sha, 0)
            .unwrap();
        assert_eq!(root_detail.parent_index, 0);
        assert_eq!(root_detail.parent_sha, None);
        assert_eq!(root_detail.total_files, 4);
        assert!(root_detail.truncated);
        assert_eq!(root_detail.files.len(), 2);
        assert!(root_detail.parents.is_empty());
        assert_eq!(root_detail.stats.insertions, 6);
        assert_eq!(root_detail.stats.deletions, 0);

        // Root commit diff for added file.
        let root_diff = service
            .git_commit_diff(&roots, "main", &root_sha, "readme.md", None, 0)
            .unwrap();
        assert_eq!(root_diff.parent_index, 0);
        assert_eq!(root_diff.parent_sha, None);
        assert!(!root_diff.original_exists && root_diff.modified_exists);
        assert_eq!(root_diff.status, WorkspaceGitFileStatus::Added);
        assert!(root_diff.unified_diff.contains("+line1"));

        // Oversized blob returns truncated=true and empty content.
        let big_diff = service
            .git_commit_diff(&roots, "main", &root_sha, "big.txt", None, 0)
            .unwrap();
        assert!(big_diff.truncated);
        assert!(big_diff.modified_content.is_empty());

        // Rename + binary commit detail & diff.
        let rename_detail = service
            .git_commit_detail(&roots, "main", &rename_sha, 0)
            .unwrap();
        assert_eq!(rename_detail.body, "second paragraph body");
        assert_eq!(rename_detail.parent_index, 0);
        assert_eq!(rename_detail.parent_sha.as_deref(), Some(root_sha.as_str()));
        let rename_diff = service
            .git_commit_diff(&roots, "main", &rename_sha, "new.txt", Some("old.txt"), 0)
            .unwrap();
        assert_eq!(rename_diff.status, WorkspaceGitFileStatus::Renamed);
        assert_eq!(rename_diff.old_path.as_deref(), Some("old.txt"));
        assert!(rename_diff.unified_diff.contains("-hello world"));
        assert!(rename_diff.unified_diff.contains("+hello rust"));

        // Auto-discovered old_path when caller omits old_path for a rename.
        let rename_diff_auto = service
            .git_commit_diff(&roots, "main", &rename_sha, "new.txt", None, 0)
            .unwrap();
        assert_eq!(rename_diff_auto.status, WorkspaceGitFileStatus::Renamed);
        assert_eq!(rename_diff_auto.old_path.as_deref(), Some("old.txt"));

        let bin_diff = service
            .git_commit_diff(&roots, "main", &rename_sha, "bin.dat", None, 0)
            .unwrap();
        assert!(bin_diff.is_binary);
        assert!(bin_diff.unified_diff.is_empty());

        // Merge commit uses first-parent diff (only feat.txt added).
        let merge_detail = service
            .git_commit_detail(&roots, "main", &merge_sha, 0)
            .unwrap();
        assert_eq!(merge_detail.parent_index, 0);
        assert_eq!(
            merge_detail.parent_sha.as_deref(),
            Some(rename_sha.as_str())
        );
        assert_eq!(merge_detail.parents, vec![rename_sha.clone(), feat_sha]);
        assert_eq!(merge_detail.total_files, 1);
        assert_eq!(merge_detail.files[0].path, "feat.txt");
        assert_eq!(merge_detail.files[0].status, WorkspaceGitFileStatus::Added);

        let merge_diff = service
            .git_commit_diff(&roots, "main", &merge_sha, "feat.txt", None, 0)
            .unwrap();
        assert_eq!(merge_diff.parent_index, 0);
        assert_eq!(merge_diff.parent_sha.as_deref(), Some(rename_sha.as_str()));
        assert!(!merge_diff.original_exists && merge_diff.modified_exists);

        // Deleted / nonexistent file in commit diff -> 404.
        let missing_file = service
            .git_commit_diff(&roots, "main", &merge_sha, "does_not_exist.txt", None, 0)
            .unwrap_err();
        assert_eq!(missing_file.code, "workspace_file_not_found");
        assert_eq!(missing_file.status_code, 404);

        // Path policy blocks .git and traversal.
        let git_err = service
            .git_commit_diff(&roots, "main", &merge_sha, ".git/config", None, 0)
            .unwrap_err();
        assert_eq!(git_err.code, "workspace_path_forbidden");
        assert_eq!(git_err.status_code, 403);

        let trav_err = service
            .git_commit_diff(&roots, "main", &merge_sha, "../secret", None, 0)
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
            .git_log(&roots, "main", &WorkspaceGitLogOptions::default())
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
                &WorkspaceGitLogOptions {
                    include_remotes: false,
                    query: Some(&detached_sha[..8]),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(detached_fallback.commits.len(), 1);
        assert_eq!(detached_fallback.commits[0].sha, detached_sha);

        let missing_commit = service
            .git_commit_detail(
                &roots,
                "main",
                "0000000000000000000000000000000000000000",
                0,
            )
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
            .git_commit_diff(&roots, "main", &del_sha, "gone.txt", None, 0)
            .unwrap();
        assert!(diff.original_exists && !diff.modified_exists);
        assert_eq!(diff.status, WorkspaceGitFileStatus::Deleted);
        assert!(diff.truncated);
        assert!(diff.unified_diff.chars().count() <= 64);
    }

    #[test]
    fn log_filters_support_multi_branches_orders_first_parent_author_and_follow_path() {
        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        fs::create_dir_all(repo.join("src")).unwrap();
        init_repo_base(&repo);

        // Root commit by Alice (author + committer at t=1000)
        fs::write(repo.join("src/orig.rs"), "pub fn v1() {}\n").unwrap();
        git_out(&repo, &["add", "."]);
        git_out_with_env(
            &repo,
            &["commit", "-m", "root alice"],
            &[
                ("GIT_AUTHOR_NAME", "Alice+Dev"),
                ("GIT_AUTHOR_EMAIL", "alice+dev@example.com"),
                ("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z"),
                ("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z"),
            ],
        );
        let root_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        // Branch feat-a: older author date, newer committer date, by Bob
        git_out(&repo, &["checkout", "-b", "feat-a", &root_sha]);
        fs::write(repo.join("a.txt"), "branch a\n").unwrap();
        git_out(&repo, &["add", "a.txt"]);
        git_out_with_env(
            &repo,
            &["commit", "-m", "feat-a bob"],
            &[
                ("GIT_AUTHOR_NAME", "Bob"),
                ("GIT_AUTHOR_EMAIL", "bob@example.com"),
                ("GIT_AUTHOR_DATE", "2026-01-02T00:00:00Z"),
                ("GIT_COMMITTER_DATE", "2026-01-05T00:00:00Z"),
            ],
        );
        let feat_a_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        // Branch feat-b: newer author date, older committer date, by Carol
        git_out(&repo, &["checkout", "-b", "feat-b", &root_sha]);
        fs::write(repo.join("b.txt"), "branch b\n").unwrap();
        git_out(&repo, &["add", "b.txt"]);
        git_out_with_env(
            &repo,
            &["commit", "-m", "feat-b carol"],
            &[
                ("GIT_AUTHOR_NAME", "Carol"),
                ("GIT_AUTHOR_EMAIL", "carol@example.com"),
                ("GIT_AUTHOR_DATE", "2026-01-06T00:00:00Z"),
                ("GIT_COMMITTER_DATE", "2026-01-03T00:00:00Z"),
            ],
        );
        let feat_b_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        // Branch feat-c: unrelated branch
        git_out(&repo, &["checkout", "-b", "feat-c", &root_sha]);
        fs::write(repo.join("c.txt"), "branch c\n").unwrap();
        git_out(&repo, &["add", "c.txt"]);
        git_out_with_env(
            &repo,
            &["commit", "-m", "feat-c dave"],
            &[
                ("GIT_AUTHOR_NAME", "Dave"),
                ("GIT_AUTHOR_EMAIL", "dave@example.com"),
                ("GIT_AUTHOR_DATE", "2026-01-04T00:00:00Z"),
                ("GIT_COMMITTER_DATE", "2026-01-04T00:00:00Z"),
            ],
        );
        let feat_c_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        // Back to main: rename src/orig.rs -> src/renamed.rs and merge feat-a
        git_out(&repo, &["checkout", "main"]);
        git_out(&repo, &["mv", "src/orig.rs", "src/renamed.rs"]);
        fs::write(
            repo.join("src/renamed.rs"),
            "pub fn v1() {}\npub fn v2() {}\n",
        )
        .unwrap();
        git_out(&repo, &["add", "."]);
        git_out_with_env(
            &repo,
            &["commit", "-m", "rename file in src"],
            &[
                ("GIT_AUTHOR_NAME", "Alice+Dev"),
                ("GIT_AUTHOR_EMAIL", "alice+dev@example.com"),
                ("GIT_AUTHOR_DATE", "2026-01-03T00:00:00Z"),
                ("GIT_COMMITTER_DATE", "2026-01-03T00:00:00Z"),
            ],
        );
        let rename_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        git_out_with_env(
            &repo,
            &["merge", "--no-ff", "feat-a", "-m", "merge feat-a"],
            &[
                ("GIT_AUTHOR_NAME", "Alice+Dev"),
                ("GIT_AUTHOR_EMAIL", "alice+dev@example.com"),
                ("GIT_AUTHOR_DATE", "2026-01-07T00:00:00Z"),
                ("GIT_COMMITTER_DATE", "2026-01-07T00:00:00Z"),
            ],
        );
        let merge_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        let service = WorkspaceFilesService::default();
        let roots = build_workspace_roots(&repo.to_string_lossy(), &[], &[]);

        // 1. Multi-branch filtering with duplicates collapsed
        let ab_branches = vec![
            "feat-a".to_string(),
            "feat-b".to_string(),
            "feat-a".to_string(),
        ];
        let ab_log = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    branches: &ab_branches,
                    ..Default::default()
                },
            )
            .unwrap();
        let ab_shas: Vec<&str> = ab_log.commits.iter().map(|c| c.sha.as_str()).collect();
        assert!(ab_shas.contains(&feat_a_sha.as_str()));
        assert!(ab_shas.contains(&feat_b_sha.as_str()));
        assert!(ab_shas.contains(&root_sha.as_str()));
        assert!(!ab_shas.contains(&feat_c_sha.as_str()));
        assert!(!ab_shas.contains(&merge_sha.as_str()));

        // 2. Order comparison: date vs author-date on [feat-a, feat-b]
        let date_log = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    branches: &ab_branches,
                    order: WorkspaceGitLogOrder::Date,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(date_log.commits[0].sha, feat_a_sha);
        assert_eq!(date_log.commits[1].sha, feat_b_sha);

        let author_date_log = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    branches: &ab_branches,
                    order: WorkspaceGitLogOrder::AuthorDate,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(author_date_log.commits[0].sha, feat_b_sha);
        assert_eq!(author_date_log.commits[1].sha, feat_a_sha);

        // 3. first_parent on main hides feat-a side commit
        let main_only = vec!["main".to_string()];
        let fp_log = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    branches: &main_only,
                    first_parent: true,
                    ..Default::default()
                },
            )
            .unwrap();
        let fp_shas: Vec<&str> = fp_log.commits.iter().map(|c| c.sha.as_str()).collect();
        assert_eq!(
            fp_shas,
            vec![merge_sha.as_str(), rename_sha.as_str(), root_sha.as_str()]
        );

        // 4. Author fixed-string case-insensitive matching (+ literal, regex .* yields 0)
        let alice_log = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    author: Some("ALICE+DEV"),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(alice_log.commits.len(), 3);
        let regex_author = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    author: Some(".*"),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(regex_author.commits.is_empty());

        // 5. Path filter with --follow traces across rename + directory filter works
        let follow_log = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    branches: &main_only,
                    path: Some("src/renamed.rs"),
                    ..Default::default()
                },
            )
            .unwrap();
        let follow_shas: Vec<&str> = follow_log.commits.iter().map(|c| c.sha.as_str()).collect();
        assert_eq!(follow_shas, vec![rename_sha.as_str(), root_sha.as_str()]);

        let dir_log = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    branches: &main_only,
                    path: Some("src"),
                    ..Default::default()
                },
            )
            .unwrap();
        let dir_shas: Vec<&str> = dir_log.commits.iter().map(|c| c.sha.as_str()).collect();
        assert_eq!(dir_shas, vec![rename_sha.as_str(), root_sha.as_str()]);

        // 6. Exact SHA fallback works in multi-branch scope, but disabled when author/path active
        let multi_sha_hit = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    branches: &ab_branches,
                    query: Some(&feat_b_sha[..8]),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(multi_sha_hit.commits.len(), 1);
        assert_eq!(multi_sha_hit.commits[0].sha, feat_b_sha);

        let multi_sha_miss = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    branches: &ab_branches,
                    query: Some(&feat_c_sha[..8]),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(multi_sha_miss.commits.is_empty());

        let sha_blocked_by_author = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    query: Some(&feat_b_sha[..8]),
                    author: Some("Bob"),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(sha_blocked_by_author.commits.is_empty());

        let sha_blocked_by_path = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    query: Some(&feat_b_sha[..8]),
                    path: Some("src/renamed.rs"),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(sha_blocked_by_path.commits.is_empty());

        // 7. Validation errors: >20 unique branches, bad paths
        let too_many: Vec<String> = (0..21).map(|i| format!("b{i}")).collect();
        let err_many = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    branches: &too_many,
                    ..Default::default()
                },
            )
            .unwrap_err();
        assert_eq!(err_many.code, "validation_error");
        assert_eq!(err_many.status_code, 422);

        let err_trav = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    path: Some("../escape"),
                    ..Default::default()
                },
            )
            .unwrap_err();
        assert_eq!(err_trav.code, "workspace_path_invalid");

        let err_git = service
            .git_log(
                &roots,
                "main",
                &WorkspaceGitLogOptions {
                    path: Some(".git/HEAD"),
                    ..Default::default()
                },
            )
            .unwrap_err();
        assert_eq!(err_git.code, "workspace_path_forbidden");
        assert_eq!(err_git.status_code, 403);
    }

    #[test]
    fn merge_commit_multi_parent_detail_diff_and_commit_file_snapshot() {
        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        fs::create_dir_all(repo.join("src")).unwrap();
        init_repo_base(&repo);

        // Root commit with LF text, CRLF text, binary, oversized text
        fs::write(repo.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(repo.join("crlf.txt"), "line1\r\nline2\r\n").unwrap();
        fs::write(repo.join("bin.dat"), [0u8, 1, 2, 3, 255]).unwrap();
        fs::write(repo.join("big.txt"), "z".repeat(2048)).unwrap();
        git_out(&repo, &["add", "."]);
        git_out(&repo, &["commit", "-m", "root"]);
        let root_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        // Main branch adds main_only.txt
        fs::write(repo.join("main_only.txt"), "from main\n").unwrap();
        git_out(&repo, &["add", "main_only.txt"]);
        git_out(&repo, &["commit", "-m", "main edit"]);
        let main_parent_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        // Feature branch adds feat_only.txt
        git_out(&repo, &["checkout", "-b", "feat", &root_sha]);
        fs::write(repo.join("feat_only.txt"), "from feat\n").unwrap();
        git_out(&repo, &["add", "feat_only.txt"]);
        git_out(&repo, &["commit", "-m", "feat edit"]);
        let feat_parent_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        // Merge feat into main
        git_out(&repo, &["checkout", "main"]);
        git_out(&repo, &["merge", "--no-ff", "feat", "-m", "merge feat"]);
        let merge_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        let service = WorkspaceFilesService::default().with_limits(512, 1024, 2.0, 100, 4096);
        let roots = build_workspace_roots(&repo.to_string_lossy(), &[], &[]);

        // Merge parent_index = 0 (vs main_parent): feat_only.txt added
        let d0 = service
            .git_commit_detail(&roots, "main", &merge_sha, 0)
            .unwrap();
        assert_eq!(d0.parent_index, 0);
        assert_eq!(d0.parent_sha.as_deref(), Some(main_parent_sha.as_str()));
        assert_eq!(d0.files.len(), 1);
        assert_eq!(d0.files[0].path, "feat_only.txt");

        // Merge parent_index = 1 (vs feat_parent): main_only.txt added
        let d1 = service
            .git_commit_detail(&roots, "main", &merge_sha, 1)
            .unwrap();
        assert_eq!(d1.parent_index, 1);
        assert_eq!(d1.parent_sha.as_deref(), Some(feat_parent_sha.as_str()));
        assert_eq!(d1.files.len(), 1);
        assert_eq!(d1.files[0].path, "main_only.txt");

        let diff_p1 = service
            .git_commit_diff(&roots, "main", &merge_sha, "main_only.txt", None, 1)
            .unwrap();
        assert_eq!(diff_p1.parent_index, 1);
        assert_eq!(
            diff_p1.parent_sha.as_deref(),
            Some(feat_parent_sha.as_str())
        );
        assert!(!diff_p1.original_exists && diff_p1.modified_exists);
        assert_eq!(diff_p1.modified_content, "from main\n");

        // Out-of-bounds parent_index -> 422 validation_error
        let err_merge_oob = service
            .git_commit_detail(&roots, "main", &merge_sha, 2)
            .unwrap_err();
        assert_eq!(err_merge_oob.code, "validation_error");
        assert_eq!(err_merge_oob.status_code, 422);

        let err_diff_oob = service
            .git_commit_diff(&roots, "main", &merge_sha, "main_only.txt", None, 2)
            .unwrap_err();
        assert_eq!(err_diff_oob.code, "validation_error");
        assert_eq!(err_diff_oob.status_code, 422);

        let err_root_oob = service
            .git_commit_detail(&roots, "main", &root_sha, 1)
            .unwrap_err();
        assert_eq!(err_root_oob.code, "validation_error");
        assert_eq!(err_root_oob.status_code, 422);

        // Commit file snapshots: text LF, text CRLF, binary, oversized truncated, missing, dir
        let snap_rs = service
            .git_commit_file(&roots, "main", &root_sha[..8], "src/main.rs")
            .unwrap();
        assert_eq!(snap_rs.sha, root_sha);
        assert_eq!(snap_rs.short_sha, &root_sha[..8]);
        assert_eq!(snap_rs.path, "src/main.rs");
        assert_eq!(snap_rs.content, "fn main() {}\n");
        assert_eq!(snap_rs.size, 13);
        assert!(!snap_rs.is_binary && !snap_rs.truncated);
        assert_eq!(snap_rs.encoding, "utf-8");
        assert_eq!(snap_rs.line_ending, WorkspaceLineEnding::Lf);
        assert_eq!(snap_rs.language_hint, "rust");

        let snap_crlf = service
            .git_commit_file(&roots, "main", &root_sha, "crlf.txt")
            .unwrap();
        assert_eq!(snap_crlf.line_ending, WorkspaceLineEnding::Crlf);

        let snap_bin = service
            .git_commit_file(&roots, "main", &root_sha, "bin.dat")
            .unwrap();
        assert!(snap_bin.is_binary && !snap_bin.truncated);
        assert_eq!(snap_bin.content, "");
        assert_eq!(snap_bin.size, 5);
        assert_eq!(snap_bin.encoding, "binary");
        assert_eq!(snap_bin.line_ending, WorkspaceLineEnding::None);

        let snap_big = service
            .git_commit_file(&roots, "main", &root_sha, "big.txt")
            .unwrap();
        assert!(snap_big.truncated && !snap_big.is_binary);
        assert_eq!(snap_big.content, "");
        assert_eq!(snap_big.size, 2048);
        assert_eq!(snap_big.line_ending, WorkspaceLineEnding::None);

        let err_missing = service
            .git_commit_file(&roots, "main", &root_sha, "nope.txt")
            .unwrap_err();
        assert_eq!(err_missing.code, "workspace_file_not_found");
        assert_eq!(err_missing.status_code, 404);

        let err_dir = service
            .git_commit_file(&roots, "main", &root_sha, "src")
            .unwrap_err();
        assert_eq!(err_dir.code, "workspace_file_not_found");
        assert_eq!(err_dir.status_code, 404);

        let err_git = service
            .git_commit_file(&roots, "main", &root_sha, ".git/config")
            .unwrap_err();
        assert_eq!(err_git.code, "workspace_path_forbidden");
        assert_eq!(err_git.status_code, 403);
    }

    #[test]
    fn compare_and_compare_diff_cover_two_commits_and_working_tree() {
        let outer = tempdir().unwrap();
        let repo = outer.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        init_repo_base(&repo);

        // Base commit
        fs::write(repo.join("keep.txt"), "base line\nshared\n").unwrap();
        fs::write(repo.join("old_name.txt"), "alpha\nbeta\ngamma\n").unwrap();
        fs::write(repo.join("to_delete.txt"), "bye\n").unwrap();
        git_out(&repo, &["add", "."]);
        git_out(&repo, &["commit", "-m", "base commit"]);
        let base_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        // Head commit: modify keep.txt, rename old_name -> new_name, delete to_delete, add bin.dat
        fs::write(repo.join("keep.txt"), "head line\nshared\n").unwrap();
        git_out(&repo, &["mv", "old_name.txt", "new_name.txt"]);
        fs::write(repo.join("new_name.txt"), "alpha\nbeta edited\ngamma\n").unwrap();
        fs::remove_file(repo.join("to_delete.txt")).unwrap();
        fs::write(repo.join("bin.dat"), [0u8, 42, 99]).unwrap();
        git_out(&repo, &["add", "-A"]);
        git_out(&repo, &["commit", "-m", "head commit"]);
        let head_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        let service = WorkspaceFilesService::default();
        let roots = build_workspace_roots(&repo.to_string_lossy(), &[], &[]);

        // 1. Two-commit compare
        let cmp = service
            .git_compare(&roots, "main", &base_sha[..8], &head_sha[..8])
            .unwrap();
        assert_eq!(cmp.base_sha, base_sha);
        assert_eq!(cmp.head_sha.as_deref(), Some(head_sha.as_str()));
        assert!(!cmp.head_is_working);
        assert_eq!(cmp.base_commit.sha, base_sha);
        assert_eq!(cmp.head_commit.as_ref().unwrap().sha, head_sha);
        assert!(cmp.head_commit.as_ref().unwrap().is_head);
        assert_eq!(cmp.total_files, 4);
        assert!(!cmp.truncated);
        let renamed = cmp.files.iter().find(|f| f.path == "new_name.txt").unwrap();
        assert_eq!(renamed.status, WorkspaceGitFileStatus::Renamed);
        assert_eq!(renamed.old_path.as_deref(), Some("old_name.txt"));
        let bin_file = cmp.files.iter().find(|f| f.path == "bin.dat").unwrap();
        assert!(bin_file.is_binary);
        assert_eq!(bin_file.insertions, None);

        // Two-commit compare/diff with auto-discovered rename old_path
        let cmp_diff = service
            .git_compare_diff(&roots, "main", &base_sha, &head_sha, "new_name.txt", None)
            .unwrap();
        assert!(!cmp_diff.head_is_working);
        assert_eq!(cmp_diff.status, WorkspaceGitFileStatus::Renamed);
        assert_eq!(cmp_diff.old_path.as_deref(), Some("old_name.txt"));
        assert!(cmp_diff.unified_diff.contains("-beta"));
        assert!(cmp_diff.unified_diff.contains("+beta edited"));

        // 2. Compare base -> WORKING with staged, unstaged, and untracked (text + binary)
        fs::write(repo.join("keep.txt"), "working line\nshared\nextra\n").unwrap();
        fs::write(repo.join("staged.txt"), "staged one\nstaged two\n").unwrap();
        git_out(&repo, &["add", "staged.txt"]);
        fs::write(repo.join("untracked.txt"), "u1\nu2\nu3\n").unwrap();
        fs::write(repo.join("untracked.bin"), [0u8, 1, 2, 3]).unwrap();

        let cmp_work = service
            .git_compare(&roots, "main", &base_sha, "WORKING")
            .unwrap();
        assert_eq!(cmp_work.base_sha, base_sha);
        assert_eq!(cmp_work.head_sha, None);
        assert!(cmp_work.head_is_working);
        assert!(cmp_work.head_commit.is_none());
        let u_txt = cmp_work
            .files
            .iter()
            .find(|f| f.path == "untracked.txt")
            .unwrap();
        assert_eq!(u_txt.status, WorkspaceGitFileStatus::Untracked);
        assert_eq!(u_txt.insertions, Some(3));
        assert_eq!(u_txt.deletions, Some(0));
        assert!(!u_txt.is_binary);

        let u_bin = cmp_work
            .files
            .iter()
            .find(|f| f.path == "untracked.bin")
            .unwrap();
        assert_eq!(u_bin.status, WorkspaceGitFileStatus::Untracked);
        assert_eq!(u_bin.insertions, None);
        assert_eq!(u_bin.deletions, None);
        assert!(u_bin.is_binary);

        assert!(cmp_work.files.iter().any(|f| f.path == "staged.txt"));

        // WORKING compare/diff on untracked text file & modified file
        let work_untracked_diff = service
            .git_compare_diff(&roots, "main", &base_sha, "WORKING", "untracked.txt", None)
            .unwrap();
        assert!(work_untracked_diff.head_is_working);
        assert_eq!(work_untracked_diff.head_sha, None);
        assert!(!work_untracked_diff.original_exists && work_untracked_diff.modified_exists);
        assert_eq!(
            work_untracked_diff.status,
            WorkspaceGitFileStatus::Untracked
        );
        assert_eq!(work_untracked_diff.modified_content, "u1\nu2\nu3\n");
        assert!(work_untracked_diff.unified_diff.contains("+u1"));

        let work_mod_diff = service
            .git_compare_diff(&roots, "main", &base_sha, "WORKING", "keep.txt", None)
            .unwrap();
        assert_eq!(work_mod_diff.original_content, "base line\nshared\n");
        assert_eq!(
            work_mod_diff.modified_content,
            "working line\nshared\nextra\n"
        );

        // Negative cases: lowercase "working", traversal, .git, missing file
        let err_head = service
            .git_compare(&roots, "main", &base_sha, "working")
            .unwrap_err();
        assert_eq!(err_head.code, "workspace_git_invalid_ref");
        assert_eq!(err_head.status_code, 422);

        let err_trav = service
            .git_compare_diff(&roots, "main", &base_sha, "WORKING", "../outside.txt", None)
            .unwrap_err();
        assert_eq!(err_trav.code, "workspace_path_invalid");
        assert_eq!(err_trav.status_code, 422);

        let err_git = service
            .git_compare_diff(&roots, "main", &base_sha, "WORKING", ".git/config", None)
            .unwrap_err();
        assert_eq!(err_git.code, "workspace_path_forbidden");
        assert_eq!(err_git.status_code, 403);

        let err_missing = service
            .git_compare_diff(&roots, "main", &base_sha, "WORKING", "missing.txt", None)
            .unwrap_err();
        assert_eq!(err_missing.code, "workspace_file_not_found");
        assert_eq!(err_missing.status_code, 404);

        #[cfg(unix)]
        {
            let outside = outer.path().join("secret.txt");
            fs::write(&outside, "secret1\nsecret2\n").unwrap();
            std::os::unix::fs::symlink(&outside, repo.join("escape_link.txt")).unwrap();
            let cmp_sym = service
                .git_compare(&roots, "main", &base_sha, "WORKING")
                .unwrap();
            if let Some(link_entry) = cmp_sym.files.iter().find(|f| f.path == "escape_link.txt") {
                assert_eq!(link_entry.insertions, None);
                assert_eq!(link_entry.deletions, None);
            }
            let err_sym = service
                .git_compare_diff(
                    &roots,
                    "main",
                    &base_sha,
                    "WORKING",
                    "escape_link.txt",
                    None,
                )
                .unwrap_err();
            assert_eq!(err_sym.code, "workspace_path_forbidden");
            assert_eq!(err_sym.status_code, 403);
        }
    }

    #[test]
    fn checked_out_worktree_metadata_covers_main_channel_external_and_omits_others() {
        let outer = tempdir().unwrap();
        let bare = outer.path().join("origin.git");
        let repo = outer.path().join("my-repo");
        let ch_wt = outer.path().join("my-repo-feat-ch");
        let ext_wt = outer.path().join("ext-manual-wt");
        let detached_wt = outer.path().join("detached-wt");
        fs::create_dir_all(&repo).unwrap();

        git_out(
            outer.path(),
            &["init", "--bare", "-b", "main", "origin.git"],
        );
        init_repo_base(&repo);
        fs::write(repo.join("readme.md"), "hello\n").unwrap();
        git_out(&repo, &["add", "."]);
        git_out(&repo, &["commit", "-m", "initial"]);
        let head_sha = git_out(&repo, &["rev-parse", "HEAD"]);
        git_out(&repo, &["remote", "add", "origin", &bare.to_string_lossy()]);
        git_out(&repo, &["push", "-u", "origin", "main"]);
        git_out(&repo, &["tag", "v1.0", &head_sha]);
        git_out(&repo, &["branch", "idle-local", &head_sha]);

        // Linked worktree mapped to a Conflua channel, an unregistered external worktree, and a detached worktree.
        git_out(
            &repo,
            &[
                "worktree",
                "add",
                "-b",
                "conflua/feat-ch",
                &ch_wt.to_string_lossy(),
            ],
        );
        git_out(
            &repo,
            &[
                "worktree",
                "add",
                "-b",
                "ext-branch",
                &ext_wt.to_string_lossy(),
            ],
        );
        git_out(
            &repo,
            &[
                "worktree",
                "add",
                "--detach",
                &detached_wt.to_string_lossy(),
                &head_sha,
            ],
        );

        let service = WorkspaceFilesService::default();
        let ch_ref = crate::models::WorkspaceChannelRef {
            id: "ch-wt-1".into(),
            name: "Feature Channel".into(),
            status: "active".into(),
            working_path: ch_wt.to_string_lossy().into_owned(),
            branch: Some("conflua/feat-ch".into()),
        };
        // Intentionally omit `ext_wt` from `roots` to verify external unregistered linked worktree fallback.
        let roots = build_workspace_roots(&repo.to_string_lossy(), &[ch_ref], &[]);

        // 1. Main root perspective across git_refs, git_log, git_commit_detail.
        let main_refs = service.git_refs(&roots, "main").unwrap();
        let ref_main = main_refs.refs.iter().find(|r| r.name == "main").unwrap();
        assert_eq!(
            ref_main.checked_out_worktree,
            Some(WorkspaceGitCheckedOutWorktree {
                root_id: Some("main".into()),
                channel_id: None,
                channel_name: None,
                label: "my-repo".into(),
                is_main: true,
                is_current_root: true,
            })
        );

        let ref_ch = main_refs
            .refs
            .iter()
            .find(|r| r.name == "conflua/feat-ch")
            .unwrap();
        assert_eq!(
            ref_ch.checked_out_worktree,
            Some(WorkspaceGitCheckedOutWorktree {
                root_id: Some("channel:ch-wt-1".into()),
                channel_id: Some("ch-wt-1".into()),
                channel_name: Some("Feature Channel".into()),
                label: "Feature Channel".into(),
                is_main: false,
                is_current_root: false,
            })
        );

        let ref_ext = main_refs
            .refs
            .iter()
            .find(|r| r.name == "ext-branch")
            .unwrap();
        assert_eq!(
            ref_ext.checked_out_worktree,
            Some(WorkspaceGitCheckedOutWorktree {
                root_id: None,
                channel_id: None,
                channel_name: None,
                label: "ext-manual-wt".into(),
                is_main: false,
                is_current_root: false,
            })
        );
        let ext_json = serde_json::to_value(ref_ext).unwrap();
        let ext_label = ext_json["checkedOutWorktree"]["label"].as_str().unwrap();
        assert_eq!(ext_label, "ext-manual-wt");
        assert!(!ext_label.contains('/') && !ext_label.contains('\\'));

        // Unchecked-out local branch, remote branch, and tag omit checkedOutWorktree in JSON.
        for (name, kind) in [
            ("idle-local", WorkspaceGitRefKind::Local),
            ("origin/main", WorkspaceGitRefKind::Remote),
            ("v1.0", WorkspaceGitRefKind::Tag),
        ] {
            let item = main_refs
                .refs
                .iter()
                .find(|r| r.name == name && r.kind == kind)
                .unwrap();
            assert_eq!(item.checked_out_worktree, None, "ref={name}");
            let serialized = serde_json::to_value(item).unwrap();
            assert!(
                serialized.get("checkedOutWorktree").is_none(),
                "ref={name} must omit checkedOutWorktree key"
            );
        }

        // Verify git_log and git_commit_detail also carry checkedOutWorktree consistently.
        let main_log = service
            .git_log(&roots, "main", &WorkspaceGitLogOptions::default())
            .unwrap();
        let log_commit = &main_log.commits[0];
        assert_eq!(
            log_commit
                .refs
                .iter()
                .find(|r| r.name == "conflua/feat-ch")
                .unwrap()
                .checked_out_worktree
                .as_ref()
                .and_then(|w| w.channel_id.as_deref()),
            Some("ch-wt-1")
        );
        assert!(log_commit
            .refs
            .iter()
            .find(|r| r.name == "idle-local")
            .unwrap()
            .checked_out_worktree
            .is_none());
        assert!(log_commit
            .refs
            .iter()
            .find(|r| r.name == "origin/main")
            .unwrap()
            .checked_out_worktree
            .is_none());
        assert!(log_commit
            .refs
            .iter()
            .find(|r| r.name == "v1.0")
            .unwrap()
            .checked_out_worktree
            .is_none());

        let detail = service
            .git_commit_detail(&roots, "main", &head_sha, 0)
            .unwrap();
        assert_eq!(
            detail
                .refs
                .iter()
                .find(|r| r.name == "ext-branch")
                .unwrap()
                .checked_out_worktree
                .as_ref()
                .map(|w| (w.root_id.is_none(), w.label.as_str())),
            Some((true, "ext-manual-wt"))
        );

        // 2. Worktree channel root perspective flips is_current_root cleanly.
        let wt_refs = service.git_refs(&roots, "channel:ch-wt-1").unwrap();
        let wt_self = wt_refs
            .refs
            .iter()
            .find(|r| r.name == "conflua/feat-ch")
            .unwrap()
            .checked_out_worktree
            .as_ref()
            .unwrap();
        assert!(wt_self.is_current_root && !wt_self.is_main);
        assert_eq!(wt_self.root_id.as_deref(), Some("channel:ch-wt-1"));
        assert_eq!(wt_self.channel_id.as_deref(), Some("ch-wt-1"));

        let wt_main = wt_refs
            .refs
            .iter()
            .find(|r| r.name == "main")
            .unwrap()
            .checked_out_worktree
            .as_ref()
            .unwrap();
        assert!(wt_main.is_main && !wt_main.is_current_root);
        assert_eq!(wt_main.root_id.as_deref(), Some("main"));
    }
}
