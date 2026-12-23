use crate::messages::Locale;
use crate::{perform_exit, prepare_update_install_sync, prompt_native_confirm, AppState};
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
    pub updater_mode: &'static str,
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
        updater_mode: state.updater_mode.as_str(),
    }
}

#[tauri::command]
pub async fn prepare_update_install(state: State<'_, AppState>) -> Result<(), String> {
    let app_state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || prepare_update_install_sync(&app_state))
        .await
        .map_err(|err| format!("Failed to join prepare_update_install task: {err}"))?
}

#[cfg(test)]
mod tests {
    use crate::capabilities::build_dynamic_capability_spec;

    #[test]
    fn dynamic_capability_grants_all_app_commands_for_exact_loopback_origin() {
        let spec =
            build_dynamic_capability_spec("http://127.0.0.1:41234").expect("valid loopback origin");
        for required in [
            "allow-exit-app",
            "allow-cancel-exit",
            "allow-shell-set-unread",
            "allow-shell-sync-language",
            "allow-shell-info",
            "allow-prepare-update-install",
            "dialog:allow-open",
            "dialog:allow-message",
            "dialog:allow-confirm",
            "updater:allow-check",
            "updater:allow-download",
            "updater:allow-install",
            "updater:allow-download-and-install",
            "process:allow-restart",
            "core:resources:allow-close",
        ] {
            assert!(
                spec.permissions.contains(&required),
                "dynamic capability missing permission {required}"
            );
        }
        assert_eq!(spec.remote_url_pattern, "http://127.0.0.1:41234/**");
    }
}
