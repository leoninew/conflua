use serde::Deserialize;
use std::collections::BTreeMap;

/// Maximum tray tooltip length matching WinForms `NotifyIcon.Text` (63 chars).
pub const TRAY_TOOLTIP_MAX_LENGTH: usize = 63;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    ZhCn,
    En,
}

impl Locale {
    pub fn parse(raw: &str) -> Self {
        let normalized = raw.trim().to_ascii_lowercase();
        if normalized.starts_with("en") {
            Self::En
        } else {
            Self::ZhCn
        }
    }

    pub fn parse_hint(raw: &str) -> Option<Self> {
        let normalized = raw.trim().to_ascii_lowercase();
        if normalized.is_empty()
            || normalized == "c"
            || normalized == "posix"
            || normalized.starts_with("c.")
            || normalized.starts_with("posix.")
        {
            return None;
        }
        if normalized.starts_with("zh") {
            Some(Self::ZhCn)
        } else {
            Some(Self::En)
        }
    }

    pub fn from_locale_hints<'a>(hints: impl IntoIterator<Item = Option<&'a str>>) -> Self {
        for hint in hints.into_iter().flatten() {
            if let Some(locale) = Self::parse_hint(hint) {
                return locale;
            }
        }
        Self::default()
    }

    pub fn detect_system() -> Self {
        let lc_all = std::env::var("LC_ALL").ok();
        let lc_messages = std::env::var("LC_MESSAGES").ok();
        let lang = std::env::var("LANG").ok();
        for hint in [lc_all.as_deref(), lc_messages.as_deref(), lang.as_deref()]
            .into_iter()
            .flatten()
        {
            if let Some(locale) = Self::parse_hint(hint) {
                return locale;
            }
        }

        #[cfg(target_os = "macos")]
        {
            if let Some(locale) = detect_macos_system_locale() {
                return locale;
            }
        }

        Self::default()
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::En => "en",
        }
    }
}

#[cfg(any(target_os = "macos", test))]
fn first_apple_language(raw: &str) -> Option<&str> {
    for line in raw.lines() {
        let trimmed = line.trim().trim_end_matches(',');
        if trimmed.is_empty() || trimmed == "(" || trimmed == ")" {
            continue;
        }
        let value = trimmed.trim_matches('"').trim();
        if !value.is_empty() {
            return Some(value);
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn detect_macos_system_locale() -> Option<Locale> {
    if let Ok(output) = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
    {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if let Some(first) = first_apple_language(&stdout) {
                if let Some(locale) = Locale::parse_hint(first) {
                    return Some(locale);
                }
            }
        }
    }

    if let Ok(output) = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLocale"])
        .output()
    {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            return Locale::parse_hint(&stdout);
        }
    }

    None
}

/// Optional localized message overrides passed from embedded desktop launch metadata.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMessagesOverride {
    #[serde(alias = "exit_title")]
    pub exit_title: Option<String>,
    #[serde(alias = "exit_body")]
    pub exit_body: Option<String>,
    #[serde(alias = "startup_failed")]
    pub startup_failed: Option<String>,
    #[serde(alias = "log_file")]
    pub log_file: Option<String>,
    #[serde(alias = "tray_open")]
    pub tray_open: Option<String>,
    #[serde(alias = "tray_quit")]
    pub tray_quit: Option<String>,
    #[serde(alias = "tray_tooltip")]
    pub tray_tooltip: Option<String>,
    #[serde(alias = "tray_tooltip_unread")]
    pub tray_tooltip_unread: Option<String>,
    #[serde(alias = "tray_tooltip_unread_count")]
    pub tray_tooltip_unread_count: Option<String>,
}

impl NativeMessagesOverride {
    pub fn from_map(map: &BTreeMap<String, String>) -> Self {
        let get = |camel: &str, snake: &str| map.get(camel).or_else(|| map.get(snake)).cloned();
        Self {
            exit_title: get("exitTitle", "exit_title"),
            exit_body: get("exitBody", "exit_body"),
            startup_failed: get("startupFailed", "startup_failed"),
            log_file: get("logFile", "log_file"),
            tray_open: get("trayOpen", "tray_open"),
            tray_quit: get("trayQuit", "tray_quit"),
            tray_tooltip: get("trayTooltip", "tray_tooltip"),
            tray_tooltip_unread: get("trayTooltipUnread", "tray_tooltip_unread"),
            tray_tooltip_unread_count: get("trayTooltipUnreadCount", "tray_tooltip_unread_count"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct NativeMessages {
    pub exit_title: String,
    pub exit_body: String,
    pub dialog_ok: String,
    pub dialog_cancel: String,
    pub startup_failed: String,
    pub log_file: String,
    pub tray_open: String,
    pub tray_quit: String,
    pub tray_tooltip: String,
    pub tray_tooltip_unread: String,
    pub tray_tooltip_unread_count: String,
}

impl NativeMessages {
    pub fn defaults(locale: Locale) -> Self {
        match locale {
            Locale::ZhCn => Self {
                exit_title: "退出 Conflua".to_string(),
                exit_body: "确定要关闭管理端吗？".to_string(),
                dialog_ok: "确定".to_string(),
                dialog_cancel: "取消".to_string(),
                startup_failed: "Conflua 启动失败。".to_string(),
                log_file: "日志文件".to_string(),
                tray_open: "打开 Conflua".to_string(),
                tray_quit: "退出 Conflua".to_string(),
                tray_tooltip: "Conflua".to_string(),
                tray_tooltip_unread: "Conflua - 有未读消息".to_string(),
                tray_tooltip_unread_count: "Conflua - {count} 个频道有未读消息".to_string(),
            },
            Locale::En => Self {
                exit_title: "Exit Conflua".to_string(),
                exit_body: "Close the management app?".to_string(),
                dialog_ok: "OK".to_string(),
                dialog_cancel: "Cancel".to_string(),
                startup_failed: "Conflua failed to start.".to_string(),
                log_file: "Log file".to_string(),
                tray_open: "Open Conflua".to_string(),
                tray_quit: "Quit Conflua".to_string(),
                tray_tooltip: "Conflua".to_string(),
                tray_tooltip_unread: "Conflua - Unread messages".to_string(),
                tray_tooltip_unread_count: "Conflua - {count} channels with unread messages"
                    .to_string(),
            },
        }
    }

    pub fn for_locale(locale: Locale, overrides: Option<&NativeMessagesOverride>) -> Self {
        let mut msgs = Self::defaults(locale);
        if let Some(ov) = overrides {
            apply_override(&mut msgs.exit_title, &ov.exit_title);
            apply_override(&mut msgs.exit_body, &ov.exit_body);
            apply_override(&mut msgs.startup_failed, &ov.startup_failed);
            apply_override(&mut msgs.log_file, &ov.log_file);
            apply_override(&mut msgs.tray_open, &ov.tray_open);
            apply_override(&mut msgs.tray_quit, &ov.tray_quit);
            apply_override(&mut msgs.tray_tooltip, &ov.tray_tooltip);
            apply_override(&mut msgs.tray_tooltip_unread, &ov.tray_tooltip_unread);
            apply_override(
                &mut msgs.tray_tooltip_unread_count,
                &ov.tray_tooltip_unread_count,
            );
        }
        msgs
    }
}

fn apply_override(target: &mut String, candidate: &Option<String>) {
    if let Some(value) = candidate {
        if !value.trim().is_empty() {
            *target = value.clone();
        }
    }
}

/// Build a localized tray tooltip truncated to `TRAY_TOOLTIP_MAX_LENGTH` Unicode scalar values.
pub fn format_tray_tooltip(
    messages: &NativeMessages,
    has_unread: bool,
    unread_count: u64,
) -> String {
    let text = if !has_unread {
        messages.tray_tooltip.clone()
    } else if unread_count > 0 {
        messages
            .tray_tooltip_unread_count
            .replace("{count}", &unread_count.to_string())
    } else {
        messages.tray_tooltip_unread.clone()
    };

    if text.chars().count() <= TRAY_TOOLTIP_MAX_LENGTH {
        text
    } else {
        let mut truncated: String = text.chars().take(TRAY_TOOLTIP_MAX_LENGTH - 3).collect();
        truncated.push_str("...");
        truncated
    }
}

#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacosMenuLabels {
    pub about: String,
    pub services: String,
    pub hide: String,
    pub hide_others: String,
    pub file: String,
    pub close_window: String,
    pub edit: String,
    pub undo: String,
    pub redo: String,
    pub cut: String,
    pub copy: String,
    pub paste: String,
    pub select_all: String,
    pub view: String,
    pub fullscreen: String,
    pub window: String,
    pub minimize: String,
    pub zoom: String,
    pub help: String,
}

#[cfg(any(target_os = "macos", test))]
impl MacosMenuLabels {
    pub fn for_locale(locale: Locale, app_name: &str) -> Self {
        match locale {
            Locale::ZhCn => Self {
                about: format!("关于 {app_name}"),
                services: "服务".to_string(),
                hide: format!("隐藏 {app_name}"),
                hide_others: "隐藏其他".to_string(),
                file: "文件".to_string(),
                close_window: "关闭窗口".to_string(),
                edit: "编辑".to_string(),
                undo: "撤销".to_string(),
                redo: "重做".to_string(),
                cut: "剪切".to_string(),
                copy: "复制".to_string(),
                paste: "粘贴".to_string(),
                select_all: "全选".to_string(),
                view: "显示".to_string(),
                fullscreen: "切换全屏幕".to_string(),
                window: "窗口".to_string(),
                minimize: "最小化".to_string(),
                zoom: "缩放".to_string(),
                help: "帮助".to_string(),
            },
            Locale::En => Self {
                about: format!("About {app_name}"),
                services: "Services".to_string(),
                hide: format!("Hide {app_name}"),
                hide_others: "Hide Others".to_string(),
                file: "File".to_string(),
                close_window: "Close Window".to_string(),
                edit: "Edit".to_string(),
                undo: "Undo".to_string(),
                redo: "Redo".to_string(),
                cut: "Cut".to_string(),
                copy: "Copy".to_string(),
                paste: "Paste".to_string(),
                select_all: "Select All".to_string(),
                view: "View".to_string(),
                fullscreen: "Toggle Full Screen".to_string(),
                window: "Window".to_string(),
                minimize: "Minimize".to_string(),
                zoom: "Zoom".to_string(),
                help: "Help".to_string(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_locale_variants() {
        assert_eq!(Locale::parse("zh-CN"), Locale::ZhCn);
        assert_eq!(Locale::parse("zh"), Locale::ZhCn);
        assert_eq!(Locale::parse("en"), Locale::En);
        assert_eq!(Locale::parse("en-US"), Locale::En);
        assert_eq!(Locale::parse("unknown"), Locale::ZhCn);
    }

    #[test]
    fn detects_locale_from_env_hints_and_ignores_posix_markers() {
        assert_eq!(
            Locale::from_locale_hints([Some("en_US.UTF-8"), Some("zh_CN.UTF-8")]),
            Locale::En
        );
        assert_eq!(
            Locale::from_locale_hints([Some("C.UTF-8"), Some("POSIX"), Some("zh_CN.UTF-8")]),
            Locale::ZhCn
        );
        assert_eq!(
            Locale::from_locale_hints([Some(""), Some("C"), Some("ja_JP.UTF-8")]),
            Locale::En
        );
        assert_eq!(
            Locale::from_locale_hints([None, Some("C"), Some("POSIX.UTF-8")]),
            Locale::ZhCn
        );
        assert_eq!(
            first_apple_language("(\n    \"en-CN\",\n    \"zh-Hans-CN\"\n)\n"),
            Some("en-CN")
        );
        assert_eq!(first_apple_language("(\n)\n"), None);
    }

    #[test]
    fn builds_localized_macos_menu_labels() {
        let zh = MacosMenuLabels::for_locale(Locale::ZhCn, "Conflua");
        assert_eq!(zh.about, "关于 Conflua");
        assert_eq!(zh.hide, "隐藏 Conflua");
        assert_eq!(zh.file, "文件");
        assert_eq!(zh.edit, "编辑");
        assert_eq!(zh.view, "显示");
        assert_eq!(zh.window, "窗口");
        assert_eq!(zh.help, "帮助");

        let en = MacosMenuLabels::for_locale(Locale::En, "Conflua");
        assert_eq!(en.about, "About Conflua");
        assert_eq!(en.hide, "Hide Conflua");
        assert_eq!(en.file, "File");
        assert_eq!(en.edit, "Edit");
        assert_eq!(en.view, "View");
        assert_eq!(en.window, "Window");
        assert_eq!(en.help, "Help");
    }

    #[test]
    fn formats_and_truncates_tray_tooltip() {
        let zh = NativeMessages::defaults(Locale::ZhCn);
        assert_eq!(format_tray_tooltip(&zh, false, 0), "Conflua");
        assert_eq!(format_tray_tooltip(&zh, true, 0), "Conflua - 有未读消息");
        assert_eq!(
            format_tray_tooltip(&zh, true, 3),
            "Conflua - 3 个频道有未读消息"
        );

        let mut en = NativeMessages::defaults(Locale::En);
        en.tray_tooltip_unread = "A".repeat(80);
        let truncated = format_tray_tooltip(&en, true, 0);
        assert_eq!(truncated.chars().count(), TRAY_TOOLTIP_MAX_LENGTH);
        assert!(truncated.ends_with("..."));
    }
}
