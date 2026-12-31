use std::path::PathBuf;

use clap::{Args, Subcommand};

use crate::client::{ClientResult, ConfluaClient, ConfluaClientError};

#[derive(Debug, Args)]
pub struct ImageArgs {
    #[command(subcommand)]
    pub command: ImageCommand,
}

#[derive(Debug, Subcommand)]
pub enum ImageCommand {
    /// 上传本地图片并返回 URL 与 Markdown
    Upload {
        #[arg(long = "file")]
        file_path: PathBuf,
    },

    /// 返回服务端图片读取 URL，不打印二进制内容
    Read { image_id: String },
}

pub async fn run(client: &ConfluaClient, args: ImageArgs) -> ClientResult {
    match args.command {
        ImageCommand::Upload { file_path } => {
            if !file_path.is_file() {
                return Err(ConfluaClientError::new(
                    2,
                    "invalid_arguments",
                    format!("图片文件不存在或不是普通文件: {}", file_path.display()),
                ));
            }
            let canonical = std::fs::canonicalize(&file_path).unwrap_or(file_path);
            client.image_upload(&canonical.to_string_lossy()).await
        }
        ImageCommand::Read { image_id } => client.image_read(&image_id),
    }
}
