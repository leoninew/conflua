use clap::{Args, Subcommand};

use super::{validate_limit, validate_positive_i64};
use crate::client::{ClientResult, ConfluaClient};

#[derive(Debug, Args)]
pub struct InboxArgs {
    #[command(subcommand)]
    pub command: InboxCommand,
}

#[derive(Debug, Subcommand)]
pub enum InboxCommand {
    /// 拉取当前外部成员在频道收件箱中的待处理投递
    Pull {
        /// 可选显式指定成员 ID；省略时按当前会话 ID 自动解析
        #[arg(long = "member-id")]
        member_id: Option<String>,
        #[arg(long, value_parser = validate_limit, default_value_t = 50)]
        limit: i64,
        /// 是否包含已确认（received）的收件箱投递
        #[arg(long = "include-acked", default_value_t = false)]
        include_acked: bool,
    },

    /// 幂等确认收件箱投递（按投递 ID 或消息序号上界）
    Ack {
        /// 可选显式指定成员 ID；省略时按当前会话 ID 自动解析
        #[arg(long = "member-id")]
        member_id: Option<String>,
        /// 要确认的投递 ID（可重复指定）
        #[arg(long = "delivery-id")]
        delivery_id: Vec<String>,
        /// 确认该消息序号（含）及之前的全部待确认投递
        #[arg(long = "up-to-seq", value_parser = validate_positive_i64)]
        up_to_seq: Option<i64>,
    },

    /// 两段式事件驱动等待新收件箱消息（及可选任务终态），命中或超时即退出（exit 0）
    Wait {
        /// 可选显式指定成员 ID；省略时按当前会话 ID 自动解析
        #[arg(long = "member-id")]
        member_id: Option<String>,
        /// 最长等待秒数（超时输出 reason=timeout 且以 0 退出）
        #[arg(id = "wait_timeout", long = "timeout", default_value_t = 300.0)]
        timeout: f64,
        /// 同时监听频道任务进入终态（done / blocked）
        #[arg(long = "watch-tasks", default_value_t = false)]
        watch_tasks: bool,
        /// 仅监听指定任务 ID 进入终态（可重复指定，隐含开启 --watch-tasks）
        #[arg(long = "task-id")]
        task_id: Vec<String>,
        /// 命中收件箱消息后自动调用 inbox ack 确认
        #[arg(long = "auto-ack", default_value_t = false)]
        auto_ack: bool,
    },
}

pub async fn run(client: &ConfluaClient, args: InboxArgs) -> ClientResult {
    match args.command {
        InboxCommand::Pull {
            member_id,
            limit,
            include_acked,
        } => {
            client
                .inbox_pull(member_id.as_deref(), limit, include_acked)
                .await
        }
        InboxCommand::Ack {
            member_id,
            delivery_id,
            up_to_seq,
        } => {
            client
                .inbox_ack(member_id.as_deref(), &delivery_id, up_to_seq)
                .await
        }
        InboxCommand::Wait {
            member_id,
            timeout,
            watch_tasks,
            task_id,
            auto_ack,
        } => {
            client
                .inbox_wait(
                    member_id.as_deref(),
                    timeout,
                    watch_tasks,
                    &task_id,
                    auto_ack,
                )
                .await
        }
    }
}
