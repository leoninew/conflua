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
/// only when running on the expected loopback origin.
pub fn build_init_script(
    expected_origin: &str,
    desktop_token: &str,
    updater_mode: UpdaterMode,
) -> String {
    let origin_json = serde_json::to_string(expected_origin).expect("string serializes");
    let token_json = serde_json::to_string(desktop_token).expect("string serializes");
    let updater_mode_json =
        serde_json::to_string(updater_mode.as_str()).expect("string serializes");
    format!(
        "(function(){{\
if(window.location.origin!=={origin_json})return;\
if(window.__confluaDesktopShell)return;\
var m=Object.freeze({{kind:\"tauri\",apiVersion:1,token:{token_json},updaterMode:{updater_mode_json}}});\
Object.defineProperty(window,\"__confluaDesktopShell\",{{value:m,writable:false,configurable:false,enumerable:true}});\
}})();"
    )
}

/// Build the JavaScript snippet invoked on window close when active sessions exist.
/// If the page handler is missing or returns anything other than `true`, invokes
/// `cancel_exit` with `fallbackNative: true` so Rust shows the native confirmation dialog.
pub fn build_exit_request_script(active_session_count: u64) -> String {
    format!(
        "(function(){{\
var fn=window.__confluaRequestDesktopExit;\
if(typeof fn===\"function\"){{\
try{{if(fn({{activeSessionCount:{active_session_count}}})===true)return;}}catch(_e){{}}\
}}\
if(window.__TAURI_INTERNALS__&&typeof window.__TAURI_INTERNALS__.invoke===\"function\"){{\
window.__TAURI_INTERNALS__.invoke(\"cancel_exit\",{{fallbackNative:true}});\
}}\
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
    fn init_script_escapes_origin_and_token_and_includes_updater_mode() {
        let script = build_init_script("http://127.0.0.1:8080", "tok\"'\\test", UpdaterMode::Tauri);
        assert!(script.contains("\"http://127.0.0.1:8080\""));
        assert!(script.contains("kind:\"tauri\",apiVersion:1"));
        assert!(script.contains("\"tok\\\"'\\\\test\""));
        assert!(script.contains("updaterMode:\"tauri\""));

        let bridge_script = build_init_script("http://127.0.0.1:8080", "t", UpdaterMode::Bridge);
        assert!(bridge_script.contains("updaterMode:\"bridge\""));
    }

    #[test]
    fn exit_request_script_passes_active_session_count() {
        let script = build_exit_request_script(4);
        assert!(script.contains("window.__confluaRequestDesktopExit"));
        assert!(script.contains("{activeSessionCount:4}"));
        assert!(script.contains("fallbackNative:true"));
    }
}
