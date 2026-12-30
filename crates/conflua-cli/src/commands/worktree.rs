use std::path::PathBuf;

use clap::{Args, Subcommand};

use crate::client::{ApiResult, ClientResult, ConfluaClientError};
use crate::local::worktree::create_sibling_worktree;

#[derive(Debug, Args)]
pub struct WorktreeArgs {
    #[command(subcommand)]
    pub command: WorktreeCommand,
}

#[derive(Debug, Subcommand)]
pub enum WorktreeCommand {
    /// 在主仓库同级目录创建 <repo>-<name> worktree（默认以当前 checkout HEAD 为起点）
    Create {
        name: String,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        #[arg(long)]
        branch: Option<String>,
        #[arg(long = "base-branch")]
        base_branch: Option<String>,
    },
}

pub fn run(args: WorktreeArgs) -> ClientResult {
    match args.command {
        WorktreeCommand::Create {
            name,
            repo,
            branch,
            base_branch,
        } => {
            if !repo.is_dir() {
                return Err(ConfluaClientError::new(
                    2,
                    "invalid_arguments",
                    format!("仓库目录不存在或不是目录: {}", repo.display()),
                ));
            }
            let canonical = std::fs::canonicalize(&repo).unwrap_or(repo);
            let clean_repo = PathBuf::from(crate::local::normalize_workspace_path(
                &canonical.to_string_lossy(),
            ));
            let data = create_sibling_worktree(
                &name,
                &clean_repo,
                branch.as_deref(),
                base_branch.as_deref(),
            )?;
            Ok(ApiResult::new(data, None))
        }
    }
}
