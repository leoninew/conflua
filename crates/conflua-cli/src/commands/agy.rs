use clap::{Args, Subcommand};
use serde_json::Value;
use uuid::Uuid;

use super::OutputFormat;
use crate::client::{ApiResult, ConfluaClientError};
use crate::local::{agy as agy_local, sanitize_display};

#[derive(Debug, Args)]
pub struct AgyArgs {
    #[command(subcommand)]
    pub command: AgyCommand,
}

#[derive(Debug, Subcommand)]
pub enum AgyCommand {
    /// 查询本机 Antigravity CLI 可用模型及推理强度
    Models,

    /// 本机 Antigravity 会话查询
    Session {
        #[command(subcommand)]
        command: AgySessionCommand,
    },
}

#[derive(Debug, Subcommand)]
pub enum AgySessionCommand {
    /// 列出指定目录在本机 Antigravity 中的会话
    List {
        #[arg(long, default_value = ".")]
        cwd: String,
    },

    /// 按完整 UUID 查看本机单个 Antigravity 会话
    Get {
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

pub fn run(args: AgyArgs, output: OutputFormat) -> Result<Option<ApiResult>, ConfluaClientError> {
    match args.command {
        AgyCommand::Models => {
            let rows = agy_local::list_models()?;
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
        AgyCommand::Session { command } => match command {
            AgySessionCommand::List { cwd } => {
                let rows = agy_local::list_sessions(&cwd)?;
                if output == OutputFormat::Json {
                    return Ok(Some(ApiResult::new(rows, None)));
                }
                println!("{:<36}  {:<10}  NAME", "ID", "STATUS");
                if let Some(list) = rows.as_array() {
                    for row in list {
                        let id = sanitize_display(row.get("id").and_then(Value::as_str));
                        let status = sanitize_display(row.get("status").and_then(Value::as_str));
                        let name = truncate_name(&sanitize_display(
                            row.get("name").and_then(Value::as_str),
                        ));
                        println!("{id:<36}  {status:<10}  {name}");
                    }
                }
                Ok(None)
            }
            AgySessionCommand::Get { session_id, cwd } => {
                let data = agy_local::get_session(session_id, cwd.as_deref())?;
                if output == OutputFormat::Json {
                    return Ok(Some(ApiResult::new(data, None)));
                }
                for (label, key) in [
                    ("ID", "id"),
                    ("NAME", "name"),
                    ("CWD", "cwd"),
                    ("RUNTIME", "runtime"),
                    ("PROVIDER", "provider"),
                    ("STATUS", "status"),
                ] {
                    let val = sanitize_display(data.get(key).and_then(Value::as_str));
                    println!("{label:<8}  {val}");
                }
                Ok(None)
            }
        },
    }
}
