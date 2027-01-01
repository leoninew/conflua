use crate::messages::Locale;
use crate::{perform_exit, prepare_update_install_sync, prompt_native_confirm, AppState};
use conflua_desktop_host::update::UpdateSnapshot;
use conflua_desktop_host::{
    CloseExitSessionsResponse, DismissPortableMigrationResponse, InitialDirectoryRequest,
    InitialDirectoryResponse, ShellInfoResponse, ShellStateResponse, StatusResponse,
    WorkspaceActionRequest, WorkspaceActionResult, WorkspaceEditorRequest,
};
use serde::Serialize;
use std::sync::Arc;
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

fn validate_workspace_room_id(room_id: &str) -> Result<String, String> {
    let trimmed = room_id.trim();
    if trimmed.is_empty() {
        return Err("roomId must not be empty".to_string());
    }
    Ok(trimmed.to_string())
}

fn validate_optional_positive_u32(field: &str, value: Option<i64>) -> Result<Option<u32>, String> {
    match value {
        None => Ok(None),
        Some(v) if v >= 1 => u32::try_from(v)
            .map(Some)
            .map_err(|_| format!("{field} must be <= {}", u32::MAX)),
        Some(_) => Err(format!("{field} must be >= 1")),
    }
}

fn validate_workspace_action_request(
    room_id: String,
    channel_id: Option<String>,
    root_id: Option<String>,
    relative_path: Option<String>,
) -> Result<WorkspaceActionRequest, String> {
    Ok(WorkspaceActionRequest {
        room_id: validate_workspace_room_id(&room_id)?,
        channel_id,
        root_id,
        relative_path,
    })
}

fn validate_workspace_editor_request(
    room_id: String,
    channel_id: Option<String>,
    root_id: Option<String>,
    relative_path: Option<String>,
    line: Option<i64>,
    column: Option<i64>,
) -> Result<WorkspaceEditorRequest, String> {
    let room_id = validate_workspace_room_id(&room_id)?;
    let line = validate_optional_positive_u32("line", line)?;
    let column = validate_optional_positive_u32("column", column)?;
    Ok(WorkspaceEditorRequest {
        room_id,
        channel_id,
        root_id,
        relative_path,
        line,
        column,
    })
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
pub fn desktop_exit_ack(state: State<'_, AppState>) {
    let mut guard = state.close_state.lock().unwrap_or_else(|p| p.into_inner());
    guard.ack_page_exit_request();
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
        api_version: 2,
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

#[tauri::command]
pub async fn desktop_shell_get_state(
    state: State<'_, AppState>,
) -> Result<ShellInfoResponse, String> {
    let service = Arc::clone(&state.service);
    let tray_available = state
        .tray
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .is_available();
    tauri::async_runtime::spawn_blocking(move || {
        let mut info = service.get_shell_info();
        info.tray_available = tray_available;
        info
    })
    .await
    .map_err(|err| format!("Failed to join desktop_shell_get_state task: {err}"))
}

#[tauri::command]
pub async fn desktop_shell_set_close_behavior(
    state: State<'_, AppState>,
    behavior: String,
) -> Result<ShellStateResponse, String> {
    let service = Arc::clone(&state.service);
    let tray_available = state
        .tray
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .is_available();
    tauri::async_runtime::spawn_blocking(move || {
        let mut res = service
            .set_close_behavior(&behavior)
            .map_err(|err| err.to_string())?;
        res.tray_available = tray_available;
        Ok(res)
    })
    .await
    .map_err(|err| format!("Failed to join desktop_shell_set_close_behavior task: {err}"))?
}

#[tauri::command]
pub async fn desktop_shell_dismiss_portable_migration(
    state: State<'_, AppState>,
) -> Result<DismissPortableMigrationResponse, String> {
    let service = Arc::clone(&state.service);
    tauri::async_runtime::spawn_blocking(move || service.dismiss_portable_migration())
        .await
        .map_err(|err| {
            format!("Failed to join desktop_shell_dismiss_portable_migration task: {err}")
        })
}

#[tauri::command]
pub async fn desktop_exit_close_sessions(
    state: State<'_, AppState>,
) -> Result<CloseExitSessionsResponse, String> {
    let service = Arc::clone(&state.service);
    tauri::async_runtime::spawn_blocking(move || {
        service.close_exit_sessions().map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| format!("Failed to join desktop_exit_close_sessions task: {err}"))?
}

#[tauri::command]
pub async fn desktop_exit_notify_offline(
    state: State<'_, AppState>,
) -> Result<StatusResponse, String> {
    let service = Arc::clone(&state.service);
    tauri::async_runtime::spawn_blocking(move || service.notify_offline())
        .await
        .map_err(|err| format!("Failed to join desktop_exit_notify_offline task: {err}"))
}

#[tauri::command]
pub async fn desktop_update_get_state(
    state: State<'_, AppState>,
) -> Result<UpdateSnapshot, String> {
    let service = Arc::clone(&state.service);
    tauri::async_runtime::spawn_blocking(move || {
        service.update_state().map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| format!("Failed to join desktop_update_get_state task: {err}"))?
}

#[tauri::command]
pub async fn desktop_update_check(
    state: State<'_, AppState>,
    manual: Option<bool>,
) -> Result<UpdateSnapshot, String> {
    let service = Arc::clone(&state.service);
    let manual = manual.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        service.update_check(manual).map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| format!("Failed to join desktop_update_check task: {err}"))?
}

#[tauri::command]
pub async fn desktop_update_download(state: State<'_, AppState>) -> Result<UpdateSnapshot, String> {
    let service = Arc::clone(&state.service);
    tauri::async_runtime::spawn_blocking(move || {
        service.update_download().map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| format!("Failed to join desktop_update_download task: {err}"))?
}

#[tauri::command]
pub async fn desktop_update_cancel(state: State<'_, AppState>) -> Result<UpdateSnapshot, String> {
    let service = Arc::clone(&state.service);
    tauri::async_runtime::spawn_blocking(move || {
        service.update_cancel().map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| format!("Failed to join desktop_update_cancel task: {err}"))?
}

#[tauri::command]
pub async fn desktop_update_install(state: State<'_, AppState>) -> Result<UpdateSnapshot, String> {
    let service = Arc::clone(&state.service);
    tauri::async_runtime::spawn_blocking(move || {
        service.update_install().map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| format!("Failed to join desktop_update_install task: {err}"))?
}

#[tauri::command]
pub async fn desktop_update_open_download(
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let service = Arc::clone(&state.service);
    tauri::async_runtime::spawn_blocking(move || {
        service
            .update_open_download()
            .map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| format!("Failed to join desktop_update_open_download task: {err}"))?
}

#[tauri::command]
pub async fn desktop_open_workspace_explorer(
    state: State<'_, AppState>,
    room_id: String,
    channel_id: Option<String>,
    root_id: Option<String>,
    relative_path: Option<String>,
) -> Result<WorkspaceActionResult, String> {
    let req = validate_workspace_action_request(room_id, channel_id, root_id, relative_path)?;
    let service = Arc::clone(&state.service);
    tauri::async_runtime::spawn_blocking(move || service.open_workspace_in_explorer(&req))
        .await
        .map_err(|err| format!("Failed to join desktop_open_workspace_explorer task: {err}"))
}

#[tauri::command]
pub async fn desktop_open_workspace_terminal(
    state: State<'_, AppState>,
    room_id: String,
    channel_id: Option<String>,
    root_id: Option<String>,
    relative_path: Option<String>,
) -> Result<WorkspaceActionResult, String> {
    let req = validate_workspace_action_request(room_id, channel_id, root_id, relative_path)?;
    let service = Arc::clone(&state.service);
    tauri::async_runtime::spawn_blocking(move || service.open_workspace_in_terminal(&req))
        .await
        .map_err(|err| format!("Failed to join desktop_open_workspace_terminal task: {err}"))
}

#[tauri::command]
pub async fn desktop_open_workspace_editor(
    state: State<'_, AppState>,
    room_id: String,
    channel_id: Option<String>,
    root_id: Option<String>,
    relative_path: Option<String>,
    line: Option<i64>,
    column: Option<i64>,
) -> Result<WorkspaceActionResult, String> {
    let req = validate_workspace_editor_request(
        room_id,
        channel_id,
        root_id,
        relative_path,
        line,
        column,
    )?;
    let service = Arc::clone(&state.service);
    tauri::async_runtime::spawn_blocking(move || service.open_workspace_in_editor(&req))
        .await
        .map_err(|err| format!("Failed to join desktop_open_workspace_editor task: {err}"))
}

#[tauri::command]
pub async fn desktop_resolve_initial_directory(
    state: State<'_, AppState>,
    initial_path: Option<String>,
    resolve_command: Option<bool>,
) -> Result<InitialDirectoryResponse, String> {
    let req = InitialDirectoryRequest {
        initial_path: initial_path.unwrap_or_default(),
        resolve_command: resolve_command.unwrap_or(false),
    };
    let service = Arc::clone(&state.service);
    tauri::async_runtime::spawn_blocking(move || service.resolve_initial_directory(&req))
        .await
        .map_err(|err| format!("Failed to join desktop_resolve_initial_directory task: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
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
            "allow-desktop-shell-get-state",
            "allow-desktop-shell-set-close-behavior",
            "allow-desktop-shell-dismiss-portable-migration",
            "allow-desktop-exit-close-sessions",
            "allow-desktop-exit-notify-offline",
            "allow-desktop-exit-ack",
            "allow-desktop-update-get-state",
            "allow-desktop-update-check",
            "allow-desktop-update-download",
            "allow-desktop-update-cancel",
            "allow-desktop-update-install",
            "allow-desktop-update-open-download",
            "allow-desktop-open-workspace-explorer",
            "allow-desktop-open-workspace-terminal",
            "allow-desktop-open-workspace-editor",
            "allow-desktop-resolve-initial-directory",
            "dialog:allow-open",
            "dialog:allow-message",
            "dialog:allow-confirm",
            "updater:allow-check",
            "updater:allow-download",
            "updater:allow-install",
            "updater:allow-download-and-install",
            "process:allow-restart",
            "core:resources:allow-close",
            "core:event:allow-listen",
            "core:event:allow-unlisten",
        ] {
            assert!(
                spec.permissions.iter().any(|p| p == required),
                "dynamic capability missing permission {required}"
            );
        }
        assert_eq!(spec.remote_url_pattern, "http://127.0.0.1:41234/**");
    }

    #[test]
    fn workspace_command_validators_reject_empty_room_and_non_positive_line_or_column() {
        assert!(validate_workspace_room_id("").is_err());
        assert!(validate_workspace_room_id("   ").is_err());
        assert_eq!(validate_workspace_room_id(" room-1 ").unwrap(), "room-1");

        assert!(validate_workspace_action_request("".into(), None, None, None).is_err());
        assert!(
            validate_workspace_action_request("   ".into(), Some("c1".into()), None, None).is_err()
        );
        let legacy_action =
            validate_workspace_action_request(" r1 ".into(), Some("c1".into()), None, None)
                .expect("valid legacy action request");
        assert_eq!(legacy_action.room_id, "r1");
        assert_eq!(legacy_action.channel_id.as_deref(), Some("c1"));
        assert_eq!(legacy_action.root_id, None);
        assert_eq!(legacy_action.relative_path, None);

        let extended_action = validate_workspace_action_request(
            "r1".into(),
            Some("c1".into()),
            Some("worktree:0123456789ab".into()),
            Some("src/main.rs".into()),
        )
        .expect("valid extended action request");
        assert_eq!(
            extended_action.root_id.as_deref(),
            Some("worktree:0123456789ab")
        );
        assert_eq!(
            extended_action.relative_path.as_deref(),
            Some("src/main.rs")
        );

        assert!(
            validate_workspace_editor_request("".into(), None, None, None, None, None).is_err()
        );
        assert!(
            validate_workspace_editor_request("r1".into(), None, None, None, Some(0), None)
                .is_err()
        );
        assert!(
            validate_workspace_editor_request("r1".into(), None, None, None, Some(-3), None)
                .is_err()
        );
        assert!(
            validate_workspace_editor_request("r1".into(), None, None, None, Some(1), Some(0))
                .is_err()
        );
        assert!(validate_workspace_editor_request(
            "r1".into(),
            None,
            None,
            None,
            Some(i64::from(u32::MAX) + 1),
            None
        )
        .is_err());

        let valid = validate_workspace_editor_request(
            "r1".into(),
            Some("c1".into()),
            Some("worktree:0123456789ab".into()),
            Some("src/main.rs".into()),
            Some(42),
            Some(7),
        )
        .expect("valid editor request");
        assert_eq!(valid.room_id, "r1");
        assert_eq!(valid.line, Some(42));
        assert_eq!(valid.column, Some(7));
    }
}
