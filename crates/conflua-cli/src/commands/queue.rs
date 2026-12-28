use clap::{Args, Subcommand};

use super::{validate_limit, validate_positive_i64};
use crate::client::{ClientResult, ConfluaClient};

#[derive(Debug, Args)]
pub struct QueueArgs {
    #[command(subcommand)]
    pub command: QueueCommand,
}

#[derive(Debug, Subcommand)]
pub enum QueueCommand {
    /// 查询尚未完成投递的消息
    List {
        #[arg(long = "member-id")]
        member_id: Option<String>,
        #[arg(long = "before-seq", value_parser = validate_positive_i64)]
        before_seq: Option<i64>,
        #[arg(long, value_parser = validate_limit, default_value_t = 50)]
        limit: i64,
    },

    /// 清空范围内的 Conflua 队列，可选删除 Codex 等待项
    Clear {
        #[arg(long = "member-id")]
        member_id: Option<String>,
        #[arg(long = "clear-codex", default_value_t = false)]
        clear_codex: bool,
    },

    /// 清空单条消息的未完成投递，保留历史
    Delete {
        message_id: Option<String>,
        #[arg(long = "message-seq", value_parser = validate_positive_i64)]
        message_seq: Option<i64>,
    },
}

pub async fn run(client: &ConfluaClient, args: QueueArgs) -> ClientResult {
    match args.command {
        QueueCommand::List {
            member_id,
            before_seq,
            limit,
        } => {
            client
                .queue_list(member_id.as_deref(), before_seq, limit)
                .await
        }
        QueueCommand::Clear {
            member_id,
            clear_codex,
        } => client.queue_clear(member_id.as_deref(), clear_codex).await,
        QueueCommand::Delete {
            message_id,
            message_seq,
        } => {
            client
                .queue_delete(message_id.as_deref(), message_seq)
                .await
        }
    }
}
