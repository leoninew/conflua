use clap::{Args, Subcommand};
use serde_json::{json, Value};
use uuid::Uuid;

use super::OutputFormat;
use crate::client::{ApiResult, ConfluaClientError};
use crate::local::{codex as codex_local, sanitize_display};

#[derive(Debug, Args)]
pub struct CodexArgs {
    #[command(subcommand)]
    pub command: CodexCommand,
}

#[derive(Debug, Subcommand)]
pub enum CodexCommand {
    /// 查询本机共享 Codex daemon 可用模型及推理强度
    Models,

    /// 本机共享 Codex daemon 会话查询
    Session {
        #[command(subcommand)]
        command: CodexSessionCommand,
    },

    /// 本机 Codex daemon 等待队列，不是 Conflua 投递队列
    Queue {
        #[command(subcommand)]
        command: CodexQueueCommand,
    },
}

#[derive(Debug, Subcommand)]
pub enum CodexSessionCommand {
    /// 列出指定目录未归档的 Codex 会话及其状态
    List {
        #[arg(long, default_value = ".")]
        cwd: String,
    },

    /// 按完整 UUID 查看本机单个 Codex 会话及状态来源
    Get {
        #[arg(id = "target_session_id", value_name = "SESSION_ID")]
        session_id: Uuid,
        #[arg(long)]
        cwd: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum CodexQueueCommand {
    /// 按完整会话 UUID 列出 Codex 等待项，不输出正文
    List {
        #[arg(id = "target_session_id", value_name = "SESSION_ID")]
        session_id: Uuid,
        #[arg(long)]
        cwd: Option<String>,
    },
}

fn truncate_name(value: &str) -> String {
    if value.chars().count() > 50 {
        let prefix: String = value.chars().take(47).collect();
        format!("{prefix}...")
    } else {
        value.to_string()
    }
}

pub fn run(args: CodexArgs, output: OutputFormat) -> Result<Option<ApiResult>, ConfluaClientError> {
    match args.command {
        CodexCommand::Models => {
            let rows = codex_local::list_models()?;
            if output == OutputFormat::Json {
                return Ok(Some(ApiResult::new(rows, None)));
            }
            let list = rows.as_array().cloned().unwrap_or_default();
            if list.is_empty() {
                println!("暂无可用模型");
                return Ok(None);
            }
            println!("{:<32}  {:<24}  NAME", "MODEL", "EFFORTS");
            for row in list {
                let efforts = row
                    .get("supportedReasoningEfforts")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        let s: Vec<String> = arr
                            .iter()
                            .map(|v| {
                                v.as_str()
                                    .map(ToOwned::to_owned)
                                    .unwrap_or_else(|| v.to_string())
                            })
                            .collect();
                        if s.is_empty() {
                            "-".to_string()
                        } else {
                            s.join(",")
                        }
                    })
                    .unwrap_or_else(|| "-".to_string());
                let model = sanitize_display(row.get("model").and_then(Value::as_str));
                let name = sanitize_display(row.get("displayName").and_then(Value::as_str));
                println!("{model:<32}  {efforts:<24}  {name}");
            }
            Ok(None)
        }
        CodexCommand::Session { command } => match command {
            CodexSessionCommand::List { cwd } => {
                let rows = codex_local::list_sessions(&cwd)?;
                if output == OutputFormat::Json {
                    return Ok(Some(ApiResult::new(rows, None)));
                }
                println!("{:<36}  {:<10}  {:<10}  NAME", "ID", "DAEMON", "STATUS");
                if let Some(list) = rows.as_array() {
                    for row in list {
                        let id = row.get("id").and_then(Value::as_str).unwrap_or("");
                        let daemon = row
                            .get("daemonStatus")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let status = row.get("status").and_then(Value::as_str).unwrap_or("");
                        let name = truncate_name(&sanitize_display(
                            row.get("name").and_then(Value::as_str),
                        ));
                        println!("{id:<36}  {daemon:<10}  {status:<10}  {name}");
                    }
                }
                Ok(None)
            }
            CodexSessionCommand::Get { session_id, cwd } => {
                let data = codex_local::get_session(session_id, cwd.as_deref())?;
                if output == OutputFormat::Json {
                    return Ok(Some(ApiResult::new(data, None)));
                }
                for (label, key) in [
                    ("ID", "id"),
                    ("NAME", "name"),
                    ("CWD", "cwd"),
                    ("DAEMON", "daemonStatus"),
                    ("STATUS", "status"),
                    ("SOURCE", "statusSource"),
                    ("PROVIDER", "modelProvider"),
                    ("MODEL", "model"),
                    ("EFFORT", "reasoningEffort"),
                ] {
                    let val = sanitize_display(data.get(key).and_then(Value::as_str));
                    println!("{label:<8}  {val}");
                }
                Ok(None)
            }
        },
        CodexCommand::Queue { command } => match command {
            CodexQueueCommand::List { session_id, cwd } => {
                let entries = codex_local::list_queue(session_id, cwd.as_deref())?;
                if output == OutputFormat::Json {
                    return Ok(Some(ApiResult::new(
                        json!({
                            "sessionId": session_id.to_string(),
                            "items": entries,
                        }),
                        None,
                    )));
                }
                let list = entries.as_array().cloned().unwrap_or_default();
                if list.is_empty() {
                    println!("暂无等待项");
                    return Ok(None);
                }
                println!("{:<36}  CLIENT USER MESSAGE ID", "QUEUED ID");
                for entry in list {
                    let qid = sanitize_display(entry.get("id").and_then(Value::as_str));
                    let cid =
                        sanitize_display(entry.get("clientUserMessageId").and_then(Value::as_str));
                    println!("{qid:<36}  {cid}");
                }
                Ok(None)
            }
        },
    }
}
