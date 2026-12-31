use clap::{Args, Subcommand};

use crate::client::{ClientResult, ConfluaClient};

#[derive(Debug, Args)]
pub struct RoomArgs {
    #[command(subcommand)]
    pub command: RoomCommand,
}

#[derive(Debug, Subcommand)]
pub enum RoomCommand {
    /// 列出聊天室
    List,

    /// 创建聊天室
    Create {
        #[arg(long)]
        name: String,
        #[arg(long = "workspace-path")]
        workspace_path: String,
    },

    /// 更新聊天室名称和工作目录
    Update {
        room_id: String,
        #[arg(long)]
        name: String,
        #[arg(long = "workspace-path")]
        workspace_path: Option<String>,
    },

    /// 删除聊天室及其持久资源
    Delete {
        room_id: String,
        #[arg(long = "close-session", default_value_t = true, action = clap::ArgAction::SetTrue)]
        close_session: bool,
        #[arg(long = "no-close-session", overrides_with = "close_session")]
        no_close_session: bool,
    },

    /// 查询聊天室主目录的 Git 仓库状态与可用基准分支
    #[command(name = "worktree-context")]
    WorktreeContext { room_id: String },
}

pub async fn run(client: &ConfluaClient, args: RoomArgs) -> ClientResult {
    match args.command {
        RoomCommand::List => client.room_list().await,
        RoomCommand::Create {
            name,
            workspace_path,
        } => client.room_create(&name, &workspace_path).await,
        RoomCommand::Update {
            room_id,
            name,
            workspace_path,
        } => {
            client
                .room_update(&room_id, &name, workspace_path.as_deref())
                .await
        }
        RoomCommand::Delete {
            room_id,
            close_session,
            no_close_session,
        } => {
            client
                .room_delete(&room_id, close_session && !no_close_session)
                .await
        }
        RoomCommand::WorktreeContext { room_id } => client.room_worktree_context(&room_id).await,
    }
}
