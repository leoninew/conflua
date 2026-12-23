use serde::Deserialize;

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

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::En => "en",
        }
    }
}

/// Optional localized message overrides passed by sidecar `ready` payload.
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

#[derive(Debug, Clone)]
pub struct NativeMessages {
    pub exit_title: String,
    pub exit_body: String,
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
