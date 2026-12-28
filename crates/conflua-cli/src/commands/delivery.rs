use clap::{Args, Subcommand, ValueEnum};

use super::validate_positive_i64;
use crate::client::{ClientResult, ConfluaClient, ConfluaClientError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DeliveryStatusArg {
    Pending,
    Submitting,
    Queued,
    Received,
    Rejected,
    Unknown,
}

impl DeliveryStatusArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Submitting => "submitting",
            Self::Queued => "queued",
            Self::Received => "received",
            Self::Rejected => "rejected",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Args)]
pub struct DeliveryArgs {
    #[command(subcommand)]
    pub command: DeliveryCommand,
}

#[derive(Debug, Subcommand)]
pub enum DeliveryCommand {
    /// 列出消息的历史投递（status 不代表当前队列）
    List {
        message_id: Option<String>,
        #[arg(long = "message-seq", value_parser = validate_positive_i64)]
        message_seq: Option<i64>,
        #[arg(long, value_enum)]
        status: Option<DeliveryStatusArg>,
        #[arg(long = "member-id")]
        member_id: Option<String>,
    },

    /// 查询单条历史投递（MESSAGE_ID DELIVERY_ID，或 DELIVERY_ID --message-seq SEQ）
    Get {
        first_id: String,
        second_id: Option<String>,
        #[arg(long = "message-seq", value_parser = validate_positive_i64)]
        message_seq: Option<i64>,
    },
}

pub async fn run(client: &ConfluaClient, args: DeliveryArgs) -> ClientResult {
    match args.command {
        DeliveryCommand::List {
            message_id,
            message_seq,
            status,
            member_id,
        } => {
            client
                .delivery_list(
                    message_id.as_deref(),
                    status.map(DeliveryStatusArg::as_str),
                    member_id.as_deref(),
                    message_seq,
                )
                .await
        }
        DeliveryCommand::Get {
            first_id,
            second_id,
            message_seq,
        } => {
            if let Some(seq) = message_seq {
                if second_id.is_some() {
                    return Err(ConfluaClientError::new(
                        2,
                        "invalid_arguments",
                        "使用 --message-seq 时只能提供单个投递 ID",
                    ));
                }
                client.delivery_get(None, &first_id, Some(seq)).await
            } else {
                let Some(delivery_id) = second_id else {
                    return Err(ConfluaClientError::new(
                        2,
                        "invalid_arguments",
                        "请提供 MESSAGE_ID 和 DELIVERY_ID，或使用 DELIVERY_ID --message-seq",
                    ));
                };
                client
                    .delivery_get(Some(&first_id), &delivery_id, None)
                    .await
            }
        }
    }
}
