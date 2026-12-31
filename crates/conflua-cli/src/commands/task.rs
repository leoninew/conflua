use clap::{Args, Subcommand};

use super::{validate_positive_i64, TaskStatusArg};
use crate::client::messages::{TaskClearFlags, TaskFields};
use crate::client::{ClientResult, ConfluaClient, ConfluaClientError};

#[derive(Debug, Args)]
pub struct TaskArgs {
    #[command(subcommand)]
    pub command: TaskCommand,
}

#[derive(Debug, Subcommand)]
pub enum TaskCommand {
    /// 查询频道任务（默认包含已关闭任务）
    List {
        #[arg(long, value_enum)]
        status: Option<TaskStatusArg>,
        #[arg(long = "assignee-member-id")]
        assignee_member_id: Option<String>,
        #[arg(long = "parent-task-id")]
        parent_task_id: Option<String>,
        #[arg(long = "include-closed", default_value_t = true, action = clap::ArgAction::SetTrue)]
        include_closed: bool,
        #[arg(long = "no-include-closed", overrides_with = "include_closed")]
        no_include_closed: bool,
    },

    /// 按任务 ID 或 --task-seq 查询
    Get {
        task_id: Option<String>,
        #[arg(long = "task-seq", value_parser = validate_positive_i64)]
        task_seq: Option<i64>,
    },

    /// 创建频道任务
    Create {
        #[arg(long)]
        title: String,
        #[arg(long)]
        description: Option<String>,
        #[arg(long, value_enum)]
        status: Option<TaskStatusArg>,
        #[arg(long = "parent-task-id")]
        parent_task_id: Option<String>,
        #[arg(long = "depends-on")]
        depends_on: Vec<String>,
        #[arg(long = "assignee-member-id")]
        assignee_member_id: Option<String>,
        #[arg(long)]
        note: Option<String>,
        #[arg(long = "source-message-seq", value_parser = validate_positive_i64)]
        source_message_seq: Option<i64>,
    },

    /// 按任务 ID 或 --task-seq 更新
    Update {
        task_id: Option<String>,
        #[arg(long = "task-seq", value_parser = validate_positive_i64)]
        task_seq: Option<i64>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        description: Option<String>,
        #[arg(long, value_enum)]
        status: Option<TaskStatusArg>,
        #[arg(long = "parent-task-id")]
        parent_task_id: Option<String>,
        #[arg(long = "depends-on")]
        depends_on: Vec<String>,
        #[arg(long = "assignee-member-id")]
        assignee_member_id: Option<String>,
        #[arg(long)]
        note: Option<String>,
        #[arg(long = "source-message-seq", value_parser = validate_positive_i64)]
        source_message_seq: Option<i64>,
        #[arg(long = "clear-parent", default_value_t = false)]
        clear_parent: bool,
        #[arg(long = "clear-assignee", default_value_t = false)]
        clear_assignee: bool,
        #[arg(long = "clear-dependencies", default_value_t = false)]
        clear_dependencies: bool,
        #[arg(long = "clear-description", default_value_t = false)]
        clear_description: bool,
        #[arg(long = "clear-note", default_value_t = false)]
        clear_note: bool,
        #[arg(long = "clear-source-message-seq", default_value_t = false)]
        clear_source_message_seq: bool,
    },

    /// 按任务 ID 或 --task-seq 删除
    Delete {
        task_id: Option<String>,
        #[arg(long = "task-seq", value_parser = validate_positive_i64)]
        task_seq: Option<i64>,
    },

    /// 删除本频道指定状态的任务
    Clear {
        #[arg(long = "status", value_enum)]
        statuses: Vec<TaskStatusArg>,
    },
}

pub async fn run(client: &ConfluaClient, args: TaskArgs) -> ClientResult {
    match args.command {
        TaskCommand::List {
            status,
            assignee_member_id,
            parent_task_id,
            include_closed,
            no_include_closed,
        } => {
            client
                .list_tasks(
                    status.map(TaskStatusArg::as_str),
                    assignee_member_id.as_deref(),
                    parent_task_id.as_deref(),
                    include_closed && !no_include_closed,
                )
                .await
        }
        TaskCommand::Get { task_id, task_seq } => {
            client.get_task(task_id.as_deref(), task_seq).await
        }
        TaskCommand::Create {
            title,
            description,
            status,
            parent_task_id,
            depends_on,
            assignee_member_id,
            note,
            source_message_seq,
        } => {
            let fields = TaskFields {
                title: None,
                description,
                status: status.map(|s| s.as_str().to_string()),
                parent_task_id,
                depends_on_task_ids: if depends_on.is_empty() {
                    None
                } else {
                    Some(depends_on)
                },
                assignee_member_id,
                note,
                source_message_seq,
            };
            client.create_task(&title, fields).await
        }
        TaskCommand::Update {
            task_id,
            task_seq,
            title,
            description,
            status,
            parent_task_id,
            depends_on,
            assignee_member_id,
            note,
            source_message_seq,
            clear_parent,
            clear_assignee,
            clear_dependencies,
            clear_description,
            clear_note,
            clear_source_message_seq,
        } => {
            if clear_dependencies && !depends_on.is_empty() {
                return Err(ConfluaClientError::new(
                    2,
                    "invalid_arguments",
                    "不能同时使用 --depends-on 和 --clear-dependencies",
                ));
            }
            let fields = TaskFields {
                title,
                description,
                status: status.map(|s| s.as_str().to_string()),
                parent_task_id,
                depends_on_task_ids: if !depends_on.is_empty() || clear_dependencies {
                    Some(depends_on)
                } else {
                    None
                },
                assignee_member_id,
                note,
                source_message_seq,
            };
            let clear = TaskClearFlags {
                parent: clear_parent,
                assignee: clear_assignee,
                description: clear_description,
                note: clear_note,
                source_message_seq: clear_source_message_seq,
            };
            client
                .update_task(task_id.as_deref(), task_seq, fields, clear)
                .await
        }
        TaskCommand::Delete { task_id, task_seq } => {
            client.delete_task(task_id.as_deref(), task_seq).await
        }
        TaskCommand::Clear { statuses } => {
            let mapped: Vec<String> = statuses
                .into_iter()
                .map(|s| s.as_str().to_string())
                .collect();
            let opt = if mapped.is_empty() {
                None
            } else {
                Some(mapped.as_slice())
            };
            client.clear_tasks(opt).await
        }
    }
}
