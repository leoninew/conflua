use clap::{Args, Subcommand};
use serde_json::{json, Value};

use super::{validate_keyword, validate_limit, validate_positive_i64};
use crate::client::{ClientResult, ConfluaClient, ConfluaClientError};

fn valid_capability_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > 256 {
        return false;
    }
    let first = bytes[0];
    if !(first.is_ascii_alphanumeric() || first == b'_') {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'@' | b'-'))
}

pub(crate) fn parse_capability(raw: &str, kind: &str) -> Result<Value, ConfluaClientError> {
    let (raw_id, raw_name) = match raw.split_once('=') {
        Some((id, name)) => (id.trim(), name.trim()),
        None => (raw.trim(), raw.trim()),
    };
    if !valid_capability_id(raw_id) || raw_name.is_empty() || raw_name.chars().count() > 256 {
        return Err(ConfluaClientError::new(
            2,
            "invalid_arguments",
            format!("无效的能力引用：{raw}"),
        ));
    }
    Ok(json!({
        "type": kind,
        "id": raw_id,
        "name": raw_name,
    }))
}

#[derive(Debug, Args)]
pub struct MessageArgs {
    #[command(subcommand)]
    pub command: MessageCommand,
}

#[derive(Debug, Subcommand)]
pub enum MessageCommand {
    /// 查询消息页
    List {
        #[arg(long = "member-id")]
        member_id: Option<String>,
        #[arg(long, value_parser = validate_keyword)]
        keyword: Option<String>,
        #[arg(long = "before-seq", value_parser = validate_positive_i64)]
        before_seq: Option<i64>,
        #[arg(long, value_parser = validate_limit, default_value_t = 50)]
        limit: i64,
    },

    /// 查询单条消息（按消息 ID 或 --message-seq）
    Get {
        message_id: Option<String>,
        #[arg(long = "message-seq", value_parser = validate_positive_i64)]
        message_seq: Option<i64>,
    },

    /// 按 ID 批量获取消息更新
    Updates {
        #[arg(long = "message-id", required = true)]
        message_ids: Vec<String>,
        #[arg(long = "retained-id")]
        retained_ids: Vec<String>,
        #[arg(long = "member-id")]
        member_id: Option<String>,
        #[arg(long, value_parser = validate_keyword)]
        keyword: Option<String>,
    },

    /// 显式发布消息
    Publish {
        #[arg(long = "publication-id")]
        publication_id: String,
        #[arg(long)]
        content: String,
        #[arg(long = "mention")]
        mention: Vec<String>,
        #[arg(long = "group")]
        groups: Vec<String>,
        #[arg(long = "reply-to")]
        reply_to: Option<String>,
        #[arg(long = "reply-to-seq", value_parser = validate_positive_i64)]
        reply_to_seq: Option<i64>,
        #[arg(long = "skill")]
        skills: Vec<String>,
        #[arg(long = "mcp-server")]
        mcp_servers: Vec<String>,
        #[arg(long = "as-member")]
        as_member: Option<String>,
        #[arg(long = "source-channel-id")]
        source_channel_id: Option<String>,
    },

    /// 按稳定编号找回发布
    Publication {
        publication_id: String,
        #[arg(long = "as-member")]
        as_member: Option<String>,
        #[arg(long = "source-channel-id")]
        source_channel_id: Option<String>,
    },

    /// 删除单条消息（按消息 ID 或 --message-seq）
    Delete {
        message_id: Option<String>,
        #[arg(long = "message-seq", value_parser = validate_positive_i64)]
        message_seq: Option<i64>,
    },
}

pub async fn run(client: &ConfluaClient, args: MessageArgs) -> ClientResult {
    match args.command {
        MessageCommand::List {
            member_id,
            keyword,
            before_seq,
            limit,
        } => {
            client
                .message_list(member_id.as_deref(), before_seq, limit, keyword.as_deref())
                .await
        }
        MessageCommand::Get {
            message_id,
            message_seq,
        } => client.message_get(message_id.as_deref(), message_seq).await,
        MessageCommand::Updates {
            message_ids,
            retained_ids,
            member_id,
            keyword,
        } => {
            client
                .message_updates(
                    &message_ids,
                    &retained_ids,
                    member_id.as_deref(),
                    keyword.as_deref(),
                )
                .await
        }
        MessageCommand::Publish {
            publication_id,
            content,
            mention,
            groups,
            reply_to,
            reply_to_seq,
            skills,
            mcp_servers,
            as_member,
            source_channel_id,
        } => {
            let mut capabilities = Vec::new();
            for s in &skills {
                capabilities.push(parse_capability(s, "skill")?);
            }
            for m in &mcp_servers {
                capabilities.push(parse_capability(m, "mcp_server")?);
            }
            let caps_opt = if capabilities.is_empty() {
                None
            } else {
                Some(capabilities.as_slice())
            };
            client
                .message_publish(
                    &publication_id,
                    &content,
                    &mention,
                    reply_to.as_deref(),
                    as_member.as_deref(),
                    &groups,
                    reply_to_seq,
                    caps_opt,
                    source_channel_id.as_deref(),
                )
                .await
        }
        MessageCommand::Publication {
            publication_id,
            as_member,
            source_channel_id,
        } => {
            client
                .message_publication_get(
                    &publication_id,
                    as_member.as_deref(),
                    source_channel_id.as_deref(),
                )
                .await
        }
        MessageCommand::Delete {
            message_id,
            message_seq,
        } => {
            client
                .message_delete(message_id.as_deref(), message_seq)
                .await
        }
    }
}
