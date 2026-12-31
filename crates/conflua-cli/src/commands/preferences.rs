use clap::{Args, Subcommand, ValueEnum};

use crate::client::rooms::PreferencesUpdate;
use crate::client::{ClientResult, ConfluaClient};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LanguagePrefArg {
    System,
    #[value(name = "zh-CN")]
    ZhCn,
    En,
}

impl LanguagePrefArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::ZhCn => "zh-CN",
            Self::En => "en",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ThemePrefArg {
    System,
    Light,
    Dark,
}

impl ThemePrefArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CodexPermissionArg {
    #[value(name = "full-access")]
    FullAccess,
    #[value(name = "workspace-write")]
    WorkspaceWrite,
    #[value(name = "read-only")]
    ReadOnly,
}

impl CodexPermissionArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::FullAccess => "full-access",
            Self::WorkspaceWrite => "workspace-write",
            Self::ReadOnly => "read-only",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum AntigravityPermissionArg {
    #[value(name = "full-access")]
    FullAccess,
    #[value(name = "sandbox-auto")]
    SandboxAuto,
    #[value(name = "accept-edits")]
    AcceptEdits,
    Plan,
}

impl AntigravityPermissionArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::FullAccess => "full-access",
            Self::SandboxAuto => "sandbox-auto",
            Self::AcceptEdits => "accept-edits",
            Self::Plan => "plan",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum GrokPermissionArg {
    #[value(name = "full-access")]
    FullAccess,
    Default,
}

impl GrokPermissionArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::FullAccess => "full-access",
            Self::Default => "default",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ClaudePermissionArg {
    #[value(name = "full-access")]
    FullAccess,
    #[value(name = "accept-edits")]
    AcceptEdits,
    Default,
}

impl ClaudePermissionArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::FullAccess => "full-access",
            Self::AcceptEdits => "accept-edits",
            Self::Default => "default",
        }
    }
}

fn parse_models(value: Option<String>) -> Option<Vec<String>> {
    value.map(|v| {
        if v.is_empty() {
            Vec::new()
        } else {
            v.split(',').map(ToOwned::to_owned).collect()
        }
    })
}

#[derive(Debug, Args)]
pub struct PreferencesArgs {
    #[command(subcommand)]
    pub command: PreferencesCommand,
}

#[derive(Debug, Args)]
pub struct PreferencesUpdateArgs {
    #[arg(long, value_enum)]
    pub language: Option<LanguagePrefArg>,
    #[arg(long, value_enum)]
    pub theme: Option<ThemePrefArg>,
    #[arg(long = "user-name")]
    pub user_name: Option<String>,
    #[arg(long = "codex-path")]
    pub codex_path: Option<String>,
    #[arg(long = "codex-permission", value_enum)]
    pub codex_permission: Option<CodexPermissionArg>,
    #[arg(long = "codex-models")]
    pub codex_models: Option<String>,
    #[arg(long = "codex-https-proxy")]
    pub codex_https_proxy: Option<String>,
    #[arg(long = "antigravity-path")]
    pub antigravity_path: Option<String>,
    #[arg(long = "antigravity-permission", value_enum)]
    pub antigravity_permission: Option<AntigravityPermissionArg>,
    #[arg(long = "antigravity-models")]
    pub antigravity_models: Option<String>,
    #[arg(long = "antigravity-https-proxy")]
    pub antigravity_https_proxy: Option<String>,
    #[arg(long = "grok-path")]
    pub grok_path: Option<String>,
    #[arg(long = "grok-permission", value_enum)]
    pub grok_permission: Option<GrokPermissionArg>,
    #[arg(long = "grok-models")]
    pub grok_models: Option<String>,
    #[arg(long = "grok-https-proxy")]
    pub grok_https_proxy: Option<String>,
    #[arg(long = "claude-path")]
    pub claude_path: Option<String>,
    #[arg(long = "claude-permission", value_enum)]
    pub claude_permission: Option<ClaudePermissionArg>,
    #[arg(long = "claude-models")]
    pub claude_models: Option<String>,
    #[arg(long = "claude-https-proxy")]
    pub claude_https_proxy: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum PreferencesCommand {
    /// 读取全局偏好与智能体路径、权限、可用模型和 HTTPS_PROXY
    Get,

    /// 更新语言、主题或智能体路径、权限、可用模型和 HTTPS_PROXY
    Update(Box<PreferencesUpdateArgs>),

    /// 确认后重启共享 Codex daemon，应用已保存的 HTTPS_PROXY
    #[command(name = "apply-codex-proxy")]
    ApplyCodexProxy {
        #[arg(long = "confirm", default_value_t = false)]
        confirm: bool,
    },
}

pub async fn run(client: &ConfluaClient, args: PreferencesArgs) -> ClientResult {
    match args.command {
        PreferencesCommand::Get => client.preferences_get().await,
        PreferencesCommand::Update(update) => {
            client
                .preferences_update(PreferencesUpdate {
                    language: update.language.map(|v| v.as_str().to_string()),
                    theme: update.theme.map(|v| v.as_str().to_string()),
                    user_name: update.user_name,
                    codex_path: update.codex_path,
                    codex_permission: update.codex_permission.map(|v| v.as_str().to_string()),
                    codex_models: parse_models(update.codex_models),
                    codex_https_proxy: update.codex_https_proxy,
                    antigravity_path: update.antigravity_path,
                    antigravity_permission: update
                        .antigravity_permission
                        .map(|v| v.as_str().to_string()),
                    antigravity_models: parse_models(update.antigravity_models),
                    antigravity_https_proxy: update.antigravity_https_proxy,
                    grok_path: update.grok_path,
                    grok_permission: update.grok_permission.map(|v| v.as_str().to_string()),
                    grok_models: parse_models(update.grok_models),
                    grok_https_proxy: update.grok_https_proxy,
                    claude_path: update.claude_path,
                    claude_permission: update.claude_permission.map(|v| v.as_str().to_string()),
                    claude_models: parse_models(update.claude_models),
                    claude_https_proxy: update.claude_https_proxy,
                })
                .await
        }
        PreferencesCommand::ApplyCodexProxy { confirm } => {
            client.preferences_apply_codex_proxy(confirm).await
        }
    }
}
