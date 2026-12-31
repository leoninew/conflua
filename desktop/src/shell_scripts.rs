use crate::updater::UpdaterMode;
use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
pub enum CloseBehavior {
    #[default]
    #[serde(rename = "ask")]
    Ask,
    #[serde(rename = "minimize_to_tray")]
    MinimizeToTray,
    #[serde(rename = "exit")]
    Exit,
}

impl CloseBehavior {
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "minimize_to_tray" => Self::MinimizeToTray,
            "exit" => Self::Exit,
            _ => Self::Ask,
        }
    }
}

impl From<conflua_desktop_host::CloseBehavior> for CloseBehavior {
    fn from(value: conflua_desktop_host::CloseBehavior) -> Self {
        match value {
            conflua_desktop_host::CloseBehavior::Ask => Self::Ask,
            conflua_desktop_host::CloseBehavior::MinimizeToTray => Self::MinimizeToTray,
            conflua_desktop_host::CloseBehavior::Exit => Self::Exit,
        }
    }
}

/// Build the initialization script that injects `window.__confluaDesktopShell`
/// only when running on the expected loopback origin (apiVersion 2, zero HTTP token).
pub fn build_init_script(expected_origin: &str, updater_mode: UpdaterMode) -> String {
    let origin_json = serde_json::to_string(expected_origin).expect("string serializes");
    let updater_mode_json =
        serde_json::to_string(updater_mode.as_str()).expect("string serializes");
    format!(
        "(function(){{\
if(window.location.origin!=={origin_json})return;\
if(window.__confluaDesktopShell)return;\
var m=Object.freeze({{kind:\"tauri\",apiVersion:2,updaterMode:{updater_mode_json}}});\
Object.defineProperty(window,\"__confluaDesktopShell\",{{value:m,writable:false,configurable:false,enumerable:true}});\
}})();"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_close_behavior_variants_and_defaults_to_ask() {
        assert_eq!(
            CloseBehavior::parse("minimize_to_tray"),
            CloseBehavior::MinimizeToTray
        );
        assert_eq!(CloseBehavior::parse("exit"), CloseBehavior::Exit);
        assert_eq!(CloseBehavior::parse("ask"), CloseBehavior::Ask);
        assert_eq!(CloseBehavior::parse("unknown"), CloseBehavior::Ask);
        assert_eq!(
            CloseBehavior::from(conflua_desktop_host::CloseBehavior::MinimizeToTray),
            CloseBehavior::MinimizeToTray
        );
    }

    #[test]
    fn init_script_uses_api_version_2_escapes_origin_and_omits_token() {
        let script = build_init_script("http://127.0.0.1:8080", UpdaterMode::Tauri);
        assert!(script.contains("\"http://127.0.0.1:8080\""));
        assert!(script.contains("kind:\"tauri\",apiVersion:2"));
        assert!(script.contains("updaterMode:\"tauri\""));
        assert!(!script.contains("token"));

        let bridge_script = build_init_script("http://127.0.0.1:8080", UpdaterMode::Bridge);
        assert!(bridge_script.contains("updaterMode:\"bridge\""));
        assert!(!bridge_script.contains("token"));
    }
}
