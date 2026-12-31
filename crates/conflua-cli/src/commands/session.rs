use clap::{Args, Subcommand};
use uuid::Uuid;

use super::AgentRuntimeArg;
use crate::client::{ClientResult, ConfluaClient};

#[derive(Debug, Args)]
pub struct SessionArgs {
    #[command(subcommand)]
    pub command: SessionCommand,
}

#[derive(Debug, Subcommand)]
pub enum SessionCommand {
    /// 通过服务端创建指定运行时的智能体会话（省略 --model 时按默认模型解析）
    Create {
        #[arg(long)]
        cwd: String,
        #[arg(short = 'm', long = "model")]
        model: Option<String>,
        #[arg(long, value_enum, default_value_t = AgentRuntimeArg::Codex)]
        runtime: AgentRuntimeArg,
        #[arg(long = "reasoning-effort")]
        reasoning_effort: Option<String>,
    },

    /// 列出指定运行时可用于添加会话的模型及推理强度
    Models {
        #[arg(long, value_enum, default_value_t = AgentRuntimeArg::Codex)]
        runtime: AgentRuntimeArg,
        #[arg(long = "all", default_value_t = false)]
        include_all: bool,
    },

    /// 向 Conflua 服务查询单个会话的状态、运行时、模型与推理强度
    Get {
        #[arg(id = "target_session_id", value_name = "SESSION_ID")]
        session_id: Uuid,
        #[arg(long, value_enum)]
        runtime: Option<AgentRuntimeArg>,
    },

    /// 修改支持改名的服务端会话名称
    Rename {
        #[arg(id = "target_session_id", value_name = "SESSION_ID")]
        session_id: Uuid,
        #[arg(long)]
        name: String,
    },

    /// 关闭未绑定的服务端智能体会话并保留历史
    Close {
        #[arg(id = "target_session_id", value_name = "SESSION_ID")]
        session_id: Uuid,
    },

    /// 查询指定会话在所有频道中的活动绑定
    Bindings {
        #[arg(id = "target_session_id", value_name = "SESSION_ID")]
        session_id: Uuid,
    },
}

pub async fn run(client: &ConfluaClient, args: SessionArgs) -> ClientResult {
    match args.command {
        SessionCommand::Create {
            cwd,
            model,
            runtime,
            reasoning_effort,
        } => {
            client
                .session_create(
                    &cwd,
                    model.as_deref(),
                    runtime.as_str(),
                    reasoning_effort.as_deref(),
                )
                .await
        }
        SessionCommand::Models {
            runtime,
            include_all,
        } => client.session_models(runtime.as_str(), include_all).await,
        SessionCommand::Get {
            session_id,
            runtime,
        } => {
            client
                .session_get(
                    &session_id.to_string(),
                    runtime.map(AgentRuntimeArg::as_str),
                )
                .await
        }
        SessionCommand::Rename { session_id, name } => {
            client.session_rename(&session_id.to_string(), &name).await
        }
        SessionCommand::Close { session_id } => client.session_close(&session_id.to_string()).await,
        SessionCommand::Bindings { session_id } => {
            client.session_bindings(&session_id.to_string()).await
        }
    }
}
