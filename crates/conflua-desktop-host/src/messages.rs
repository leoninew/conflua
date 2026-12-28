use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ResolvedLanguage {
    #[default]
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "en")]
    En,
}

impl ResolvedLanguage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::En => "en",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "zh-CN" | "zh" => Some(Self::ZhCn),
            "en" | "en-US" | "en-GB" => Some(Self::En),
            _ => None,
        }
    }
}

pub const SHELL_MESSAGE_KEYS: &[&str] = &[
    "exitTitle",
    "exitBody",
    "trayOpen",
    "trayQuit",
    "trayTooltip",
    "trayTooltipUnread",
    "trayTooltipUnreadCount",
    "offline",
];

pub fn native_message(language: ResolvedLanguage, key: &str) -> &'static str {
    match (language, key) {
        (ResolvedLanguage::ZhCn, "exitTitle") => "退出 Conflua",
        (ResolvedLanguage::ZhCn, "exitBody") => "确定要关闭管理端吗？",
        (ResolvedLanguage::ZhCn, "startupFailed") => "Conflua 启动失败。",
        (ResolvedLanguage::ZhCn, "alreadyRunning") => {
            "Conflua 已在运行中，无需重复启动。\n\n访问地址: {url}"
        }
        (ResolvedLanguage::ZhCn, "alreadyRunningNoUrl") => {
            "检测到同一用户目录已有 Conflua 实例正在运行，请切换至已打开窗口或检查日志文件。"
        }
        (ResolvedLanguage::ZhCn, "portBindFailed") => {
            "无法在本地端口 {port} 上启动 Conflua 服务。\n\n详情: {detail}"
        }
        (ResolvedLanguage::ZhCn, "logFile") => "日志文件",
        (ResolvedLanguage::ZhCn, "offline") => {
            "Conflua 桌面管理端已由用户正常关闭，本地服务即将停止，管理端重新上线前无须调用 Conflua MCP/CLI，无需排查或回复。"
        }
        (ResolvedLanguage::ZhCn, "trayOpen") => "打开 Conflua",
        (ResolvedLanguage::ZhCn, "trayQuit") => "退出 Conflua",
        (ResolvedLanguage::ZhCn, "trayTooltip") => "Conflua",
        (ResolvedLanguage::ZhCn, "trayTooltipUnread") => "Conflua - 有未读消息",
        (ResolvedLanguage::ZhCn, "trayTooltipUnreadCount") => {
            "Conflua - {count} 个频道有未读消息"
        }

        (ResolvedLanguage::En, "exitTitle") => "Exit Conflua",
        (ResolvedLanguage::En, "exitBody") => "Close the management app?",
        (ResolvedLanguage::En, "startupFailed") => "Conflua failed to start.",
        (ResolvedLanguage::En, "alreadyRunning") => "Conflua is already running.\n\nURL: {url}",
        (ResolvedLanguage::En, "alreadyRunningNoUrl") => {
            "Another Conflua instance is already using this data directory."
        }
        (ResolvedLanguage::En, "portBindFailed") => {
            "Could not start the local Conflua service on port {port}.\n\nDetails: {detail}"
        }
        (ResolvedLanguage::En, "logFile") => "Log file",
        (ResolvedLanguage::En, "offline") => {
            "The Conflua desktop app was closed normally by the user and the local service is stopping. Do not call Conflua MCP/CLI until it is back online, and do not investigate or reply."
        }
        (ResolvedLanguage::En, "trayOpen") => "Open Conflua",
        (ResolvedLanguage::En, "trayQuit") => "Quit Conflua",
        (ResolvedLanguage::En, "trayTooltip") => "Conflua",
        (ResolvedLanguage::En, "trayTooltipUnread") => "Conflua - Unread messages",
        (ResolvedLanguage::En, "trayTooltipUnreadCount") => {
            "Conflua - {count} channels with unread messages"
        }
        _ => "",
    }
}

/// Return localized tray, exit, and offline strings for desktop shell adapters.
pub fn shell_messages(language: ResolvedLanguage) -> BTreeMap<String, String> {
    SHELL_MESSAGE_KEYS
        .iter()
        .map(|key| {
            (
                (*key).to_string(),
                native_message(language, key).to_string(),
            )
        })
        .collect()
}
