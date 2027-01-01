//! Shared desktop shell configuration defaults, window geometry, and localized shell strings.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const DEFAULT_WINDOW_WIDTH: u32 = 1200;
pub const DEFAULT_WINDOW_HEIGHT: u32 = 800;
pub const MIN_WINDOW_WIDTH: u32 = 900;
pub const MIN_WINDOW_HEIGHT: u32 = 600;
pub const DEFAULT_BACKGROUND_COLOR: &str = "#f5f7fa";
pub const DEFAULT_WINDOW_REVEAL_TIMEOUT_SECONDS: f64 = 3.0;
pub const DEFAULT_LANGUAGE: &str = "zh-CN";

/// Initial and persisted main window geometry for the Tauri desktop shell.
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

/// Localized desktop shell messages (`zh-CN` default, `en` when English is selected).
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
    fn window_geometry_default_serializes_with_camel_case_keys() {
        let geom = WindowGeometry::default();
        let val = serde_json::to_value(&geom).expect("serialize");
        assert_eq!(val["width"], DEFAULT_WINDOW_WIDTH);
        assert_eq!(val["height"], DEFAULT_WINDOW_HEIGHT);
        assert_eq!(val["x"], serde_json::Value::Null);
        assert_eq!(val["y"], serde_json::Value::Null);
        assert_eq!(val["maximized"], false);
        assert_eq!(val["minWidth"], MIN_WINDOW_WIDTH);
        assert_eq!(val["minHeight"], MIN_WINDOW_HEIGHT);
        let roundtrip: WindowGeometry = serde_json::from_value(val).expect("deserialize");
        assert_eq!(roundtrip, geom);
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
            assert_eq!(msgs.len(), expected.len());
            for key in expected {
                assert!(msgs.contains_key(key), "missing {key} for {lang}");
            }
        }
    }
}
