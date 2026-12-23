use crate::messages::Locale;
use crate::{perform_exit, prompt_native_confirm, AppState};
use serde::Serialize;
use tauri::{AppHandle, State};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellInfo {
    pub kind: &'static str,
    pub api_version: u32,
    pub version: &'static str,
    pub platform: &'static str,
    pub tray_available: bool,
}

#[tauri::command]
pub fn exit_app(app: AppHandle, state: State<'_, AppState>) {
    perform_exit(app, state.inner().clone());
}

#[tauri::command]
pub fn cancel_exit(app: AppHandle, state: State<'_, AppState>, fallback_native: Option<bool>) {
    if fallback_native == Some(true) {
        prompt_native_confirm(app, state.inner().clone());
        return;
    }
    let mut guard = state.close_state.lock().unwrap_or_else(|p| p.into_inner());
    guard.cancel_dialog();
}

#[tauri::command]
pub fn shell_set_unread(state: State<'_, AppState>, has_unread: bool, count: Option<u64>) {
    let mut tray = state.tray.lock().unwrap_or_else(|p| p.into_inner());
    tray.set_unread(has_unread, count.unwrap_or(0));
}

#[tauri::command]
pub fn shell_sync_language(state: State<'_, AppState>, locale: String) {
    let parsed = Locale::parse(&locale);
    let mut tray = state.tray.lock().unwrap_or_else(|p| p.into_inner());
    tray.set_locale(parsed);
}

#[tauri::command]
pub fn shell_info(state: State<'_, AppState>) -> ShellInfo {
    let tray_available = state
        .tray
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .is_available();
    ShellInfo {
        kind: "tauri",
        api_version: 1,
        version: env!("CARGO_PKG_VERSION"),
        platform: std::env::consts::OS,
        tray_available,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn main_capability_grants_all_app_commands_and_restricts_remote_urls_to_loopback() {
        let raw = include_str!("../capabilities/main.json");
        let parsed: serde_json::Value = serde_json::from_str(raw).expect("valid capability json");
        let perms: Vec<&str> = parsed["permissions"]
            .as_array()
            .expect("permissions array")
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        for required in [
            "allow-exit-app",
            "allow-cancel-exit",
            "allow-shell-set-unread",
            "allow-shell-sync-language",
            "allow-shell-info",
            "dialog:allow-open",
            "dialog:allow-message",
            "dialog:allow-confirm",
        ] {
            assert!(
                perms.contains(&required),
                "capabilities/main.json missing permission {required}"
            );
        }

        let urls: Vec<&str> = parsed["remote"]["urls"]
            .as_array()
            .expect("remote.urls array")
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert_eq!(urls, vec!["http://127.0.0.1:*/**", "http://localhost:*/**"]);
    }
}
