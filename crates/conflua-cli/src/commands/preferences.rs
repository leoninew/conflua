use std::collections::BTreeMap;

use clap::{Args, Subcommand, ValueEnum};

use crate::client::rooms::PreferencesUpdate;
use crate::client::{ClientResult, ConfluaClient, ConfluaClientError};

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

fn parse_model_reasoning_efforts(
    flag: &str,
    value: Option<String>,
) -> Result<Option<BTreeMap<String, String>>, ConfluaClientError> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Some(BTreeMap::new()));
    }
    let parsed: serde_json::Value = serde_json::from_str(trimmed).map_err(|err| {
        ConfluaClientError::new(
            2,
            "validation_error",
            format!(
                "{flag} 需要合法的 JSON 对象（例如 '{{\"gpt-5\":\"high\"}}' 或 '{{}}'）: {err}"
            ),
        )
    })?;
    let Some(obj) = parsed.as_object() else {
        return Err(ConfluaClientError::new(
            2,
            "validation_error",
            format!("{flag} 必须是 JSON 对象"),
        ));
    };
    let mut map = BTreeMap::new();
    for (k, v) in obj {
        let Some(s) = v.as_str() else {
            return Err(ConfluaClientError::new(
                2,
                "validation_error",
                format!("{flag}.{k} 必须是字符串"),
            ));
        };
        map.insert(k.clone(), s.to_string());
    }
    Ok(Some(map))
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
    /// Codex 默认模型（传 "" 清空）
    #[arg(long = "codex-default-model")]
    pub codex_default_model: Option<String>,
    /// Codex 各模型默认推理强度 JSON 映射（传 "" 或 "{}" 清空）
    #[arg(long = "codex-model-reasoning-efforts")]
    pub codex_model_reasoning_efforts: Option<String>,
    #[arg(long = "codex-https-proxy")]
    pub codex_https_proxy: Option<String>,
    #[arg(long = "antigravity-path")]
    pub antigravity_path: Option<String>,
    #[arg(long = "antigravity-permission", value_enum)]
    pub antigravity_permission: Option<AntigravityPermissionArg>,
    #[arg(long = "antigravity-models")]
    pub antigravity_models: Option<String>,
    /// Antigravity 默认模型（传 "" 清空）
    #[arg(long = "antigravity-default-model")]
    pub antigravity_default_model: Option<String>,
    /// Antigravity 各模型默认推理强度 JSON 映射（传 "" 或 "{}" 清空）
    #[arg(long = "antigravity-model-reasoning-efforts")]
    pub antigravity_model_reasoning_efforts: Option<String>,
    #[arg(long = "antigravity-https-proxy")]
    pub antigravity_https_proxy: Option<String>,
    #[arg(long = "grok-path")]
    pub grok_path: Option<String>,
    #[arg(long = "grok-permission", value_enum)]
    pub grok_permission: Option<GrokPermissionArg>,
    #[arg(long = "grok-models")]
    pub grok_models: Option<String>,
    /// Grok 默认模型（传 "" 清空）
    #[arg(long = "grok-default-model")]
    pub grok_default_model: Option<String>,
    /// Grok 各模型默认推理强度 JSON 映射（传 "" 或 "{}" 清空）
    #[arg(long = "grok-model-reasoning-efforts")]
    pub grok_model_reasoning_efforts: Option<String>,
    #[arg(long = "grok-https-proxy")]
    pub grok_https_proxy: Option<String>,
    #[arg(long = "claude-path")]
    pub claude_path: Option<String>,
    #[arg(long = "claude-permission", value_enum)]
    pub claude_permission: Option<ClaudePermissionArg>,
    #[arg(long = "claude-models")]
    pub claude_models: Option<String>,
    /// Claude 默认模型（传 "" 清空）
    #[arg(long = "claude-default-model")]
    pub claude_default_model: Option<String>,
    /// Claude 各模型默认推理强度 JSON 映射（传 "" 或 "{}" 清空）
    #[arg(long = "claude-model-reasoning-efforts")]
    pub claude_model_reasoning_efforts: Option<String>,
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
                    codex_default_model: update.codex_default_model,
                    codex_model_reasoning_efforts: parse_model_reasoning_efforts(
                        "--codex-model-reasoning-efforts",
                        update.codex_model_reasoning_efforts,
                    )?,
                    codex_https_proxy: update.codex_https_proxy,
                    antigravity_path: update.antigravity_path,
                    antigravity_permission: update
                        .antigravity_permission
                        .map(|v| v.as_str().to_string()),
                    antigravity_models: parse_models(update.antigravity_models),
                    antigravity_default_model: update.antigravity_default_model,
                    antigravity_model_reasoning_efforts: parse_model_reasoning_efforts(
                        "--antigravity-model-reasoning-efforts",
                        update.antigravity_model_reasoning_efforts,
                    )?,
                    antigravity_https_proxy: update.antigravity_https_proxy,
                    grok_path: update.grok_path,
                    grok_permission: update.grok_permission.map(|v| v.as_str().to_string()),
                    grok_models: parse_models(update.grok_models),
                    grok_default_model: update.grok_default_model,
                    grok_model_reasoning_efforts: parse_model_reasoning_efforts(
                        "--grok-model-reasoning-efforts",
                        update.grok_model_reasoning_efforts,
                    )?,
                    grok_https_proxy: update.grok_https_proxy,
                    claude_path: update.claude_path,
                    claude_permission: update.claude_permission.map(|v| v.as_str().to_string()),
                    claude_models: parse_models(update.claude_models),
                    claude_default_model: update.claude_default_model,
                    claude_model_reasoning_efforts: parse_model_reasoning_efforts(
                        "--claude-model-reasoning-efforts",
                        update.claude_model_reasoning_efforts,
                    )?,
                    claude_https_proxy: update.claude_https_proxy,
                })
                .await
        }
        PreferencesCommand::ApplyCodexProxy { confirm } => {
            client.preferences_apply_codex_proxy(confirm).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_model_reasoning_efforts_handles_valid_empty_and_invalid_inputs() {
        assert_eq!(parse_model_reasoning_efforts("--flag", None).unwrap(), None);
        assert_eq!(
            parse_model_reasoning_efforts("--flag", Some(String::new())).unwrap(),
            Some(BTreeMap::new())
        );
        assert_eq!(
            parse_model_reasoning_efforts("--flag", Some("{}".into())).unwrap(),
            Some(BTreeMap::new())
        );
        let parsed =
            parse_model_reasoning_efforts("--flag", Some(r#"{"gpt-5":"xhigh","o3":""}"#.into()))
                .unwrap()
                .unwrap();
        assert_eq!(parsed.get("gpt-5").map(String::as_str), Some("xhigh"));
        assert_eq!(parsed.get("o3").map(String::as_str), Some(""));

        assert!(parse_model_reasoning_efforts("--flag", Some("not-json".into())).is_err());
        assert!(parse_model_reasoning_efforts("--flag", Some("[]".into())).is_err());
        assert!(parse_model_reasoning_efforts("--flag", Some(r#"{"gpt-5":123}"#.into())).is_err());
    }
}
