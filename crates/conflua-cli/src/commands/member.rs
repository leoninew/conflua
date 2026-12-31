use clap::{Args, Subcommand};
use serde_json::{json, Map, Value};

use super::{
    validate_limit, validate_non_negative_i64, validate_positive_i64, AgentRuntimeArg,
    HostingModeArg,
};
use crate::client::{ClientResult, ConfluaClient, ConfluaClientError};

#[derive(Debug, Args)]
pub struct MemberArgs {
    #[command(subcommand)]
    pub command: MemberCommand,
}

#[derive(Debug, Subcommand)]
pub enum MemberCommand {
    /// 列出当前频道成员
    List,

    /// 列出指定运行时在频道工作目录中的候选会话
    Sessions {
        #[arg(long, value_enum, default_value_t = AgentRuntimeArg::Codex)]
        runtime: AgentRuntimeArg,
    },

    /// 读取频道成员树
    Tree,

    /// 管理成员分组
    Group {
        #[command(subcommand)]
        command: MemberGroupCommand,
    },

    /// 创建并绑定成员（支持绑定已有会话或新建托管会话）
    Add {
        #[arg(long)]
        name: String,
        #[arg(long = "group-id")]
        group_id: Option<String>,
        /// 绑定已有会话 ID（与 --new / --model 互斥）
        #[arg(id = "target_session_id", long = "session-id")]
        session_id: Option<String>,
        /// 新建托管会话（可省略 --model，自动采用设置页默认模型或第 1 个已启用/可选模型）
        #[arg(long = "new", default_value_t = false)]
        new_session: bool,
        /// 新建托管会话使用的模型（省略时配合 --new 自动解析默认模型）
        #[arg(short = 'm', long = "model")]
        model: Option<String>,
        #[arg(long, value_enum, default_value_t = AgentRuntimeArg::Codex)]
        runtime: AgentRuntimeArg,
        #[arg(long = "reasoning-effort")]
        reasoning_effort: Option<String>,
        /// 托管模式：managed（Conflua 托管）或 external（外部终端非托管，仅限已有会话）
        #[arg(long = "hosting-mode", value_enum)]
        hosting_mode: Option<HostingModeArg>,
    },

    /// 创建未绑定会话的成员
    Create {
        #[arg(long)]
        name: String,
        #[arg(long = "group-id")]
        group_id: Option<String>,
    },

    /// 将已有会话绑定到未绑定成员
    Bind {
        member_id: String,
        #[arg(id = "target_session_id", long = "session-id")]
        session_id: String,
        #[arg(long, value_enum, default_value_t = AgentRuntimeArg::Codex)]
        runtime: AgentRuntimeArg,
        /// 托管模式：managed（Conflua 托管）或 external（外部终端非托管）
        #[arg(long = "hosting-mode", value_enum)]
        hosting_mode: Option<HostingModeArg>,
    },

    /// 解绑成员与智能体会话，保留成员和会话
    Unbind { member_id: String },

    /// 修改成员名称、分组、托管模式或迁移到同目录活跃频道，不改变会话绑定
    Update {
        member_id: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long = "group-id")]
        group_id: Option<String>,
        #[arg(long = "ungroup", default_value_t = false)]
        ungroup: bool,
        #[arg(long = "target-channel-id")]
        target_channel_id: Option<String>,
        /// 托管模式：managed（Conflua 托管）或 external（外部终端非托管）
        #[arg(long = "hosting-mode", value_enum)]
        hosting_mode: Option<HostingModeArg>,
    },

    /// 删除成员，保留历史且不关闭会话
    Delete { member_id: String },

    /// 中断成员当前运行轮次
    Interrupt { member_id: String },

    /// 恢复成员已绑定的既有会话
    Resume { member_id: String },

    /// 关闭空闲成员当前运行的会话，保留成员与绑定关系
    #[command(name = "close-session")]
    CloseSession { member_id: String },

    /// 读取成员会话模型目录、当前模型与推理强度
    Model { member_id: String },

    /// 设置成员后续轮次使用的模型及推理强度
    #[command(name = "model-update")]
    ModelUpdate {
        member_id: String,
        #[arg(id = "target_session_id", long = "session-id")]
        session_id: String,
        #[arg(short = 'm', long = "model")]
        model: String,
        #[arg(long = "reasoning-effort")]
        reasoning_effort: Option<String>,
    },

    /// 查询成员会话可用的 MCP 服务目录
    Mcp { member_id: String },

    /// 查看聊天室和同伴
    Catalog { member_id: Option<String> },

    /// 查阅成员最近可见消息，可筛选；记录提供内容，不代表已读
    Context {
        member_id: Option<String>,
        #[arg(long = "message-id")]
        message_id: Option<String>,
        #[arg(long = "message-seq", value_parser = validate_positive_i64)]
        message_seq: Option<i64>,
        #[arg(long)]
        keyword: Option<String>,
        #[arg(long = "before-seq", value_parser = validate_positive_i64)]
        before_seq: Option<i64>,
        #[arg(long = "after-seq", value_parser = validate_non_negative_i64)]
        after_seq: Option<i64>,
        #[arg(long, value_parser = validate_limit, default_value_t = 50)]
        limit: i64,
    },
}

#[derive(Debug, Subcommand)]
pub enum MemberGroupCommand {
    /// 创建分组
    Create {
        #[arg(long)]
        name: String,
        #[arg(long = "parent-group-id")]
        parent_group_id: Option<String>,
    },

    /// 重命名或移动分组
    Update {
        group_id: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long = "parent-group-id")]
        parent_group_id: Option<String>,
        #[arg(long = "root", default_value_t = false)]
        root: bool,
    },

    /// 删除分组（默认只删除空分组）
    Delete {
        group_id: String,
        #[arg(long = "confirm-contents", default_value_t = false)]
        confirm_contents: bool,
        #[arg(long = "close-session", default_value_t = true, action = clap::ArgAction::SetTrue)]
        close_session: bool,
        #[arg(long = "no-close-session", overrides_with = "close_session")]
        no_close_session: bool,
    },
}

pub async fn run(client: &ConfluaClient, args: MemberArgs) -> ClientResult {
    match args.command {
        MemberCommand::List => client.member_list().await,
        MemberCommand::Sessions { runtime } => client.member_sessions(runtime.as_str()).await,
        MemberCommand::Tree => client.member_tree().await,
        MemberCommand::Group { command } => match command {
            MemberGroupCommand::Create {
                name,
                parent_group_id,
            } => {
                client
                    .member_group_create(&name, parent_group_id.as_deref())
                    .await
            }
            MemberGroupCommand::Update {
                group_id,
                name,
                parent_group_id,
                root,
            } => {
                client
                    .member_group_update(
                        &group_id,
                        name.as_deref(),
                        parent_group_id.as_deref(),
                        root,
                    )
                    .await
            }
            MemberGroupCommand::Delete {
                group_id,
                confirm_contents,
                close_session,
                no_close_session,
            } => {
                client
                    .member_group_delete(
                        &group_id,
                        confirm_contents,
                        close_session && !no_close_session,
                    )
                    .await
            }
        },
        MemberCommand::Add {
            name,
            group_id,
            session_id,
            new_session,
            model,
            runtime,
            reasoning_effort,
            hosting_mode,
        } => {
            if session_id.is_some() && (new_session || model.is_some()) {
                return Err(ConfluaClientError::new(
                    2,
                    "conflicting_session_options",
                    "不能同时指定 --session-id 和 --new/--model",
                ));
            }
            let session_payload = if let Some(sid) = session_id {
                let mut map = Map::new();
                map.insert("kind".into(), json!("existing"));
                map.insert("id".into(), json!(sid));
                map.insert("runtime".into(), json!(runtime.as_str()));
                if let Some(hm) = hosting_mode {
                    map.insert("hostingMode".into(), json!(hm.as_str()));
                }
                Some(Value::Object(map))
            } else if new_session || model.is_some() {
                let mut map = Map::new();
                map.insert("kind".into(), json!("new"));
                if let Some(m) = model {
                    map.insert("model".into(), json!(m));
                }
                map.insert("runtime".into(), json!(runtime.as_str()));
                if let Some(effort) = reasoning_effort {
                    map.insert("reasoningEffort".into(), json!(effort));
                }
                if let Some(hm) = hosting_mode {
                    map.insert("hostingMode".into(), json!(hm.as_str()));
                }
                Some(Value::Object(map))
            } else {
                None
            };
            client
                .member_add(
                    &name,
                    session_payload.as_ref(),
                    group_id.as_deref(),
                    hosting_mode.map(HostingModeArg::as_str),
                )
                .await
        }
        MemberCommand::Create { name, group_id } => {
            client.member_create(&name, group_id.as_deref()).await
        }
        MemberCommand::Bind {
            member_id,
            session_id,
            runtime,
            hosting_mode,
        } => {
            client
                .member_bind(
                    &member_id,
                    &session_id,
                    runtime.as_str(),
                    hosting_mode.map(HostingModeArg::as_str),
                )
                .await
        }
        MemberCommand::Unbind { member_id } => client.member_unbind(&member_id).await,
        MemberCommand::Update {
            member_id,
            name,
            group_id,
            ungroup,
            target_channel_id,
            hosting_mode,
        } => {
            client
                .member_update(
                    &member_id,
                    name.as_deref(),
                    group_id.as_deref(),
                    ungroup,
                    None,
                    target_channel_id.as_deref(),
                    hosting_mode.map(HostingModeArg::as_str),
                )
                .await
        }
        MemberCommand::Delete { member_id } => client.member_delete(&member_id).await,
        MemberCommand::Interrupt { member_id } => client.member_interrupt(&member_id).await,
        MemberCommand::Resume { member_id } => client.member_resume(&member_id).await,
        MemberCommand::CloseSession { member_id } => client.member_close_session(&member_id).await,
        MemberCommand::Model { member_id } => client.member_model(&member_id).await,
        MemberCommand::ModelUpdate {
            member_id,
            session_id,
            model,
            reasoning_effort,
        } => {
            client
                .member_model_update(&member_id, &session_id, &model, reasoning_effort.as_deref())
                .await
        }
        MemberCommand::Mcp { member_id } => client.member_mcp(&member_id).await,
        MemberCommand::Catalog { member_id } => client.member_catalog(member_id.as_deref()).await,
        MemberCommand::Context {
            member_id,
            message_id,
            message_seq,
            keyword,
            before_seq,
            after_seq,
            limit,
        } => {
            client
                .member_context(
                    member_id.as_deref(),
                    message_id.as_deref(),
                    keyword.as_deref(),
                    before_seq,
                    after_seq,
                    limit,
                    message_seq,
                )
                .await
        }
    }
}
