use crate::messages::{Locale, NativeMessagesOverride};
use crate::updater::UpdaterMode;
use serde::Deserialize;
use serde_json::Value;

pub const DEFAULT_BACKGROUND_COLOR: &str = "#f5f7fa";
pub const DEFAULT_REVEAL_TIMEOUT_SECONDS: f64 = 3.0;
pub const DEFAULT_STARTUP_TIMEOUT_SECONDS: f64 = 15.0;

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

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyWindowGeometry {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub maximized: Option<bool>,
    #[serde(alias = "min_width")]
    pub min_width: Option<u32>,
    #[serde(alias = "min_height")]
    pub min_height: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyPayload {
    pub url: String,
    #[serde(default, alias = "activation_token")]
    pub activation_token: String,
    #[serde(alias = "desktop_token")]
    pub desktop_token: String,
    #[serde(default, alias = "user_root")]
    pub user_root: String,
    #[serde(default, alias = "webview_data_dir")]
    pub webview_data_dir: Option<String>,
    #[serde(default, alias = "background_color")]
    pub background_color: Option<String>,
    #[serde(default)]
    pub window: Option<ReadyWindowGeometry>,
    #[serde(default, alias = "close_behavior")]
    pub close_behavior: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default, alias = "window_reveal_timeout_seconds")]
    pub window_reveal_timeout_seconds: Option<f64>,
    #[serde(default)]
    pub messages: Option<NativeMessagesOverride>,
}

impl ReadyPayload {
    pub fn locale(&self) -> Locale {
        self.language
            .as_deref()
            .map(Locale::parse)
            .unwrap_or(Locale::ZhCn)
    }

    pub fn close_behavior(&self) -> CloseBehavior {
        self.close_behavior
            .as_deref()
            .map(CloseBehavior::parse)
            .unwrap_or(CloseBehavior::Ask)
    }

    pub fn background_color(&self) -> &str {
        self.background_color
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(DEFAULT_BACKGROUND_COLOR)
    }

    pub fn reveal_timeout_seconds(&self) -> f64 {
        self.window_reveal_timeout_seconds
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(DEFAULT_REVEAL_TIMEOUT_SECONDS)
    }

    pub fn app_url(&self) -> String {
        let trimmed = self.url.trim_end_matches('/');
        if trimmed.ends_with("/static") {
            format!("{trimmed}/")
        } else {
            format!("{trimmed}/static/")
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorPayload {
    #[serde(default)]
    pub code: Option<String>,
    pub message: String,
    #[serde(default, alias = "log_path")]
    pub log_path: Option<String>,
}

#[derive(Debug, Clone)]
pub enum SidecarEvent {
    Ready(Box<ReadyPayload>),
    Error(ErrorPayload),
    Activate,
    Stopped,
}

/// Parse one JSON Lines event emitted by the desktop-host sidecar on stdout.
/// Accepts either `"event"` (primary per D02) or `"type"` as the discriminant field.
pub fn parse_sidecar_event(line: &str) -> Result<Option<SidecarEvent>, String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    let value: Value =
        serde_json::from_str(trimmed).map_err(|err| format!("Invalid sidecar JSON line: {err}"))?;
    let obj = value
        .as_object()
        .ok_or_else(|| "Sidecar JSON line must be an object".to_string())?;

    let kind = obj
        .get("event")
        .or_else(|| obj.get("type"))
        .and_then(Value::as_str)
        .ok_or_else(|| "Sidecar event missing 'event' field".to_string())?;

    match kind {
        "ready" => {
            let payload: ReadyPayload = serde_json::from_value(value)
                .map_err(|err| format!("Invalid 'ready' payload: {err}"))?;
            if payload.url.trim().is_empty() {
                return Err("Sidecar 'ready' payload missing 'url'".to_string());
            }
            if payload.desktop_token.trim().is_empty() {
                return Err("Sidecar 'ready' payload missing 'desktopToken'".to_string());
            }
            Ok(Some(SidecarEvent::Ready(Box::new(payload))))
        }
        "error" => {
            let payload: ErrorPayload = serde_json::from_value(value)
                .map_err(|err| format!("Invalid 'error' payload: {err}"))?;
            Ok(Some(SidecarEvent::Error(payload)))
        }
        "activate" => Ok(Some(SidecarEvent::Activate)),
        "stopped" => Ok(Some(SidecarEvent::Stopped)),
        other => Err(format!("Unknown sidecar event kind: {other}")),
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
    fn parses_ready_camel_case_and_app_url() {
        let line = r##"{"event":"ready","url":"http://127.0.0.1:4123","activationToken":"act","desktopToken":"tok","userRoot":"C:\\u","webviewDataDir":"C:\\u\\webview","backgroundColor":"#101216","window":{"width":1280,"height":820,"x":10,"y":20,"maximized":true},"closeBehavior":"minimize_to_tray","language":"en"}"##;
        let event = parse_sidecar_event(line).unwrap().unwrap();
        match event {
            SidecarEvent::Ready(r) => {
                assert_eq!(r.url, "http://127.0.0.1:4123");
                assert_eq!(r.app_url(), "http://127.0.0.1:4123/static/");
                assert_eq!(r.desktop_token, "tok");
                assert_eq!(r.activation_token, "act");
                assert_eq!(r.background_color(), "#101216");
                assert_eq!(r.close_behavior(), CloseBehavior::MinimizeToTray);
                assert_eq!(r.locale(), Locale::En);
                assert_eq!(r.window.as_ref().unwrap().maximized, Some(true));
            }
            other => panic!("expected Ready, got {other:?}"),
        }
    }

    #[test]
    fn parses_ready_snake_case_with_type_discriminant() {
        let line = r#"{"type":"ready","url":"http://127.0.0.1:5000/static/","desktop_token":"secret-tok","close_behavior":"exit"}"#;
        let event = parse_sidecar_event(line).unwrap().unwrap();
        match event {
            SidecarEvent::Ready(r) => {
                assert_eq!(r.app_url(), "http://127.0.0.1:5000/static/");
                assert_eq!(r.desktop_token, "secret-tok");
                assert_eq!(r.close_behavior(), CloseBehavior::Exit);
                assert_eq!(r.locale(), Locale::ZhCn);
                assert_eq!(r.background_color(), DEFAULT_BACKGROUND_COLOR);
            }
            other => panic!("expected Ready, got {other:?}"),
        }
    }

    #[test]
    fn parses_error_activate_stopped_and_blank() {
        assert!(parse_sidecar_event("   ").unwrap().is_none());

        let err_line = r#"{"event":"error","code":"PORT_BIND","message":"端口被占用","logPath":"C:\\logs\\app.log"}"#;
        match parse_sidecar_event(err_line).unwrap().unwrap() {
            SidecarEvent::Error(e) => {
                assert_eq!(e.code.as_deref(), Some("PORT_BIND"));
                assert_eq!(e.message, "端口被占用");
                assert_eq!(e.log_path.as_deref(), Some("C:\\logs\\app.log"));
            }
            other => panic!("expected Error, got {other:?}"),
        }

        assert!(matches!(
            parse_sidecar_event(r#"{"event":"activate"}"#).unwrap(),
            Some(SidecarEvent::Activate)
        ));
        assert!(matches!(
            parse_sidecar_event(r#"{"event":"stopped"}"#).unwrap(),
            Some(SidecarEvent::Stopped)
        ));
    }

    #[test]
    fn rejects_invalid_ready_and_unknown_events() {
        assert!(parse_sidecar_event(r#"{"event":"ready","url":"http://127.0.0.1:1"}"#).is_err());
        assert!(parse_sidecar_event(r#"{"event":"ready","url":"","desktopToken":"t"}"#).is_err());
        assert!(parse_sidecar_event(r#"{"event":"mystery"}"#).is_err());
        assert!(parse_sidecar_event("not json").is_err());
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
