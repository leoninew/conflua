use clap::{Args, Subcommand, ValueEnum};

use super::{
    validate_keyword, validate_limit, validate_non_negative_i64, validate_positive_i64,
    AgentRuntimeArg,
};
use crate::client::{ClientResult, ConfluaClient};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ChannelListStatusArg {
    Active,
    Archived,
    All,
}

impl ChannelListStatusArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Archived => "archived",
            Self::All => "all",
        }
    }
}

#[derive(Debug, Args)]
pub struct ChannelArgs {
    #[command(subcommand)]
    pub command: ChannelCommand,
}

#[derive(Debug, Subcommand)]
pub enum ChannelCommand {
    /// 列出指定聊天室的频道
    List {
        room_id: String,
        #[arg(long, value_enum, default_value_t = ChannelListStatusArg::Active)]
        status: ChannelListStatusArg,
        #[arg(long, value_parser = validate_keyword)]
        keyword: Option<String>,
        #[arg(long, value_parser = validate_limit)]
        limit: Option<i64>,
        #[arg(long, value_parser = validate_non_negative_i64)]
        offset: Option<i64>,
    },

    /// 在指定聊天室创建频道
    Create {
        room_id: String,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "")]
        description: String,
        #[arg(long = "worktree", default_value_t = false)]
        worktree: bool,
        #[arg(long = "no-worktree", overrides_with = "worktree")]
        no_worktree: bool,
        #[arg(long = "worktree-name")]
        worktree_name: Option<String>,
        #[arg(long = "base-branch")]
        base_branch: Option<String>,
    },

    /// 读取频道信息
    Get { channel_id: String },

    /// 只读预检 worktree 频道的目录、脏状态与分支合并情况
    #[command(name = "worktree-preview")]
    WorktreePreview { channel_id: String },

    /// 归档非默认频道
    Archive {
        channel_id: String,
        #[arg(long = "close-session", default_value_t = true, action = clap::ArgAction::SetTrue)]
        close_session: bool,
        #[arg(long = "no-close-session", overrides_with = "close_session")]
        no_close_session: bool,
    },

    /// 恢复已归档的非默认频道
    Unarchive {
        channel_id: String,
        #[arg(long)]
        name: Option<String>,
    },

    /// 修改频道名称和描述
    Update {
        channel_id: String,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "")]
        description: String,
    },

    /// 删除非默认频道
    Delete {
        channel_id: String,
        #[arg(long = "close-session", default_value_t = true, action = clap::ArgAction::SetTrue)]
        close_session: bool,
        #[arg(long = "no-close-session", overrides_with = "close_session")]
        no_close_session: bool,
        #[arg(long = "remove-worktree", default_value_t = false)]
        remove_worktree: bool,
        #[arg(long = "no-remove-worktree", overrides_with = "remove_worktree")]
        no_remove_worktree: bool,
        #[arg(long = "delete-branch", default_value_t = false)]
        delete_branch: bool,
        #[arg(long = "no-delete-branch", overrides_with = "delete_branch")]
        no_delete_branch: bool,
        #[arg(long = "force-delete-branch", default_value_t = false)]
        force_delete_branch: bool,
    },

    /// 读取指定频道的资源快照和消息页
    Snapshot {
        #[arg(long = "member-id")]
        member_id: Option<String>,
        #[arg(long, value_parser = validate_keyword)]
        keyword: Option<String>,
        #[arg(long = "before-seq", value_parser = validate_positive_i64)]
        before_seq: Option<i64>,
        #[arg(long, value_parser = validate_limit, default_value_t = 50)]
        limit: i64,
    },

    /// 读取当前频道资源和统计
    Metadata,

    /// 读取当前频道活动摘要和事件游标
    Activity,

    /// 补取当前频道事件
    Events {
        #[arg(long = "after-event-id", default_value_t = 0)]
        after_event_id: i64,
        #[arg(long, value_parser = validate_limit, default_value_t = 200)]
        limit: i64,
    },

    /// 清空当前频道消息和不可用成员
    Clear,

    /// 查询指定运行时在当前频道工作目录可用的技能
    Skills {
        #[arg(long = "force-reload", default_value_t = false)]
        force_reload: bool,
        #[arg(long = "runtime", value_enum)]
        runtime: Vec<AgentRuntimeArg>,
    },
}

pub async fn run(client: &ConfluaClient, args: ChannelArgs) -> ClientResult {
    match args.command {
        ChannelCommand::List {
            room_id,
            status,
            keyword,
            limit,
            offset,
        } => {
            client
                .channel_list(&room_id, status.as_str(), keyword.as_deref(), limit, offset)
                .await
        }
        ChannelCommand::Create {
            room_id,
            name,
            description,
            worktree,
            no_worktree,
            worktree_name,
            base_branch,
        } => {
            client
                .channel_create(
                    &room_id,
                    &name,
                    worktree && !no_worktree,
                    &description,
                    None,
                    worktree_name.as_deref(),
                    base_branch.as_deref(),
                )
                .await
        }
        ChannelCommand::Get { channel_id } => client.channel_get(&channel_id).await,
        ChannelCommand::WorktreePreview { channel_id } => {
            client.channel_worktree_removal_preview(&channel_id).await
        }
        ChannelCommand::Archive {
            channel_id,
            close_session,
            no_close_session,
        } => {
            client
                .channel_archive(&channel_id, close_session && !no_close_session)
                .await
        }
        ChannelCommand::Unarchive { channel_id, name } => {
            client.channel_unarchive(&channel_id, name.as_deref()).await
        }
        ChannelCommand::Update {
            channel_id,
            name,
            description,
        } => {
            client
                .channel_update(&channel_id, &name, &description)
                .await
        }
        ChannelCommand::Delete {
            channel_id,
            close_session,
            no_close_session,
            remove_worktree,
            no_remove_worktree,
            delete_branch,
            no_delete_branch,
            force_delete_branch,
        } => {
            client
                .channel_delete(
                    &channel_id,
                    close_session && !no_close_session,
                    remove_worktree && !no_remove_worktree,
                    delete_branch && !no_delete_branch,
                    force_delete_branch,
                )
                .await
        }
        ChannelCommand::Snapshot {
            member_id,
            keyword,
            before_seq,
            limit,
        } => {
            client
                .channel_snapshot(member_id.as_deref(), before_seq, limit, keyword.as_deref())
                .await
        }
        ChannelCommand::Metadata => client.channel_metadata().await,
        ChannelCommand::Activity => client.channel_activity().await,
        ChannelCommand::Events {
            after_event_id,
            limit,
        } => client.channel_events(after_event_id, limit).await,
        ChannelCommand::Clear => client.channel_clear().await,
        ChannelCommand::Skills {
            force_reload,
            runtime,
        } => {
            let mut unique = Vec::new();
            for item in runtime {
                let s = item.as_str().to_string();
                if !unique.contains(&s) {
                    unique.push(s);
                }
            }
            if unique.len() > 1 {
                client
                    .channel_skills(force_reload, None, Some(&unique))
                    .await
            } else {
                client
                    .channel_skills(force_reload, unique.first().map(String::as_str), None)
                    .await
            }
        }
    }
}
