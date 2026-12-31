use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DEFAULT_WINDOW_WIDTH: u32 = 1200;
pub const DEFAULT_WINDOW_HEIGHT: u32 = 800;
pub const MIN_WINDOW_WIDTH: u32 = 900;
pub const MIN_WINDOW_HEIGHT: u32 = 600;
pub const DEFAULT_BACKGROUND_COLOR: &str = "#f5f7fa";
pub const DEFAULT_WINDOW_REVEAL_TIMEOUT_SECONDS: f64 = 3.0;
pub const DEFAULT_CLOSE_BEHAVIOR: &str = "ask";
pub const DEFAULT_LANGUAGE: &str = "zh-CN";

/// Window geometry block inside the D02 `ready` payload.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WindowGeometry {
    pub width: u32,
    pub height: u32,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub maximized: bool,
    pub min_width: u32,
    pub min_height: u32,
}

impl Default for WindowGeometry {
    fn default() -> Self {
        Self {
            width: DEFAULT_WINDOW_WIDTH,
            height: DEFAULT_WINDOW_HEIGHT,
            x: None,
            y: None,
            maximized: false,
            min_width: MIN_WINDOW_WIDTH,
            min_height: MIN_WINDOW_HEIGHT,
        }
    }
}

/// D02 `ready` handshake payload matching Python `build_ready_payload`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReadyPayload {
    pub url: String,
    pub activation_token: String,
    pub desktop_token: String,
    pub user_root: String,
    pub webview_data_dir: String,
    pub background_color: String,
    pub window: WindowGeometry,
    pub close_behavior: String,
    pub language: String,
    pub window_reveal_timeout_seconds: f64,
    pub messages: BTreeMap<String, String>,
}

/// D02 `error` handshake payload matching Python `build_error_payload`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ErrorPayload {
    pub code: String,
    pub message: String,
    pub log_path: String,
}

/// D02 sidecar JSON Lines events emitted on stdout.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum SidecarEvent {
    Ready(Box<ReadyPayload>),
    Error(ErrorPayload),
    Activate,
    Stopped,
}

impl SidecarEvent {
    /// Format as a single compact UTF-8 JSON line terminated with `\n`.
    pub fn to_json_line(&self) -> Result<String, serde_json::Error> {
        let mut line = serde_json::to_string(self)?;
        line.push('\n');
        Ok(line)
    }
}

/// Localized desktop shell messages matching `src/conflua/bootstrap/desktop/host/messages.py`.
pub fn shell_messages(language: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    if language.eq_ignore_ascii_case("en") {
        map.insert("exitTitle".into(), "Exit Conflua".into());
        map.insert("exitBody".into(), "Close the management app?".into());
        map.insert("trayOpen".into(), "Open Conflua".into());
        map.insert("trayQuit".into(), "Quit Conflua".into());
        map.insert("trayTooltip".into(), "Conflua".into());
        map.insert(
            "trayTooltipUnread".into(),
            "Conflua - Unread messages".into(),
        );
        map.insert(
            "trayTooltipUnreadCount".into(),
            "Conflua - {count} channels with unread messages".into(),
        );
        map.insert(
            "offline".into(),
            "The Conflua desktop app was closed normally by the user and the local service is stopping. Do not call Conflua MCP/CLI until it is back online, and do not investigate or reply.".into(),
        );
    } else {
        map.insert("exitTitle".into(), "退出 Conflua".into());
        map.insert("exitBody".into(), "确定要关闭管理端吗？".into());
        map.insert("trayOpen".into(), "打开 Conflua".into());
        map.insert("trayQuit".into(), "退出 Conflua".into());
        map.insert("trayTooltip".into(), "Conflua".into());
        map.insert("trayTooltipUnread".into(), "Conflua - 有未读消息".into());
        map.insert(
            "trayTooltipUnreadCount".into(),
            "Conflua - {count} 个频道有未读消息".into(),
        );
        map.insert(
            "offline".into(),
            "Conflua 桌面管理端已由用户正常关闭，本地服务即将停止，管理端重新上线前无须调用 Conflua MCP/CLI，无需排查或回复。".into(),
        );
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_event_serializes_compact_single_line_with_required_keys() {
        let event = SidecarEvent::Ready(Box::new(ReadyPayload {
            url: "http://127.0.0.1:4123".into(),
            activation_token: "act-1".into(),
            desktop_token: "tok-1".into(),
            user_root: "/tmp/user".into(),
            webview_data_dir: "/tmp/user/desktop/webview".into(),
            background_color: DEFAULT_BACKGROUND_COLOR.into(),
            window: WindowGeometry::default(),
            close_behavior: DEFAULT_CLOSE_BEHAVIOR.into(),
            language: DEFAULT_LANGUAGE.into(),
            window_reveal_timeout_seconds: DEFAULT_WINDOW_REVEAL_TIMEOUT_SECONDS,
            messages: shell_messages(DEFAULT_LANGUAGE),
        }));
        let line = event.to_json_line().expect("serialize");
        assert!(line.ends_with('\n'));
        assert_eq!(line.trim_end().lines().count(), 1);
        let parsed: serde_json::Value = serde_json::from_str(&line).expect("parse");
        for key in [
            "event",
            "url",
            "activationToken",
            "desktopToken",
            "userRoot",
            "webviewDataDir",
            "backgroundColor",
            "window",
            "closeBehavior",
            "language",
            "windowRevealTimeoutSeconds",
            "messages",
        ] {
            assert!(parsed.get(key).is_some(), "missing key {key}");
        }
        assert_eq!(parsed["event"], "ready");
    }

    #[test]
    fn stopped_event_matches_d02() {
        let line = SidecarEvent::Stopped.to_json_line().expect("serialize");
        assert_eq!(line, "{\"event\":\"stopped\"}\n");
    }

    #[test]
    fn shell_messages_contains_all_required_keys_for_zh_and_en() {
        let expected = [
            "exitTitle",
            "exitBody",
            "trayOpen",
            "trayQuit",
            "trayTooltip",
            "trayTooltipUnread",
            "trayTooltipUnreadCount",
            "offline",
        ];
        for lang in ["zh-CN", "en"] {
            let msgs = shell_messages(lang);
            for key in expected {
                assert!(msgs.contains_key(key), "missing {key} for {lang}");
            }
        }
    }
}
