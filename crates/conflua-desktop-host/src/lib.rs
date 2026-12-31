//! Desktop host runtime, window state, tray badge rendering, shell actions, and updater.

pub mod dialog_paths;
pub mod events;
pub mod exit_flow;
pub mod messages;
pub mod runtime;
pub mod security;
pub mod service;
pub mod shell_actions;
pub mod tray;
pub mod update;
pub mod window_state;

/// Strip Windows verbatim path prefixes (`\\?\` and `\\?\UNC\`) from canonicalized paths
/// so external shells (PowerShell, Explorer, editors, terminals) and persisted JSON markers
/// receive standard Windows paths. No-op on non-Windows platforms.
pub(crate) fn strip_windows_verbatim_prefix(path: std::path::PathBuf) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        let raw = path.to_string_lossy();
        if let Some(rest) = raw.strip_prefix(r"\\?\") {
            if rest
                .as_bytes()
                .get(..4)
                .is_some_and(|p| p.eq_ignore_ascii_case(br"UNC\"))
            {
                return std::path::PathBuf::from(format!(r"\\{}", &rest[4..]));
            }
            return std::path::PathBuf::from(rest);
        }
    }
    path
}

pub(crate) fn canonicalize_clean(path: &std::path::Path) -> std::path::PathBuf {
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    strip_windows_verbatim_prefix(resolved)
}

pub use dialog_paths::resolve_initial_directory;
pub use events::{
    format_desktop_sse_frame, DesktopEventBus, DesktopEventSubscription, DesktopUiEvent,
    DesktopUiEventSink, NullDesktopEventSink, APP_UPDATE_EVENT_NAME,
    REMOTE_ACCESS_UPDATED_EVENT_NAME,
};
pub use exit_flow::{
    DesktopExitSessionFailure, ExitSessionPort, NullExitSessionPort,
    EXIT_NOTIFICATION_SUBMISSION_TIMEOUT_SECONDS,
};
pub use messages::{native_message, shell_messages, ResolvedLanguage};
pub use runtime::{
    clear_desktop_exited_marker, clear_runtime_endpoint, is_desktop_exited, is_desktop_lock_held,
    is_loopback_http_url, is_process_alive, read_runtime_endpoint, read_runtime_endpoint_info,
    request_existing_instance_activation, write_desktop_exited_marker, write_runtime_endpoint,
    DesktopInstanceLock, RuntimeEndpoint, RuntimeError, ACTIVATION_TOKEN_HEADER,
    DESKTOP_EXITED_FILENAME, LOCK_FILENAME, RUNTIME_FILENAME,
};
pub use security::{
    constant_time_eq, generate_desktop_token, is_loopback_host, is_loopback_origin,
    verify_activation_request, verify_desktop_api_request, DesktopAuthError, DESKTOP_TOKEN_HEADER,
};
pub use service::{
    ActiveExitSessionsResponse, CloseBehaviorRequest, CloseExitSessionsResponse,
    DesktopHostService, DesktopHostServiceBuilder, DesktopServiceError,
    DismissPortableMigrationResponse, InitialDirectoryRequest, InitialDirectoryResponse,
    ShellInfoResponse, ShellStateResponse, ShutdownRequest, StatusResponse, UpdateCheckRequest,
    UpdaterMode, WindowGeometryRequest, WorkspaceActionRequest, WorkspaceEditorRequest,
};
pub use shell_actions::{
    build_editor_command, is_valid_git_worktree_root_id, open_external_url, resolve_root_target,
    resolve_target_path, validate_external_url, DesktopWorkspaceActionService,
    ExternalEditorPreference, UnavailableWorkspaceResolver, WorkspaceActionResult,
    WorkspaceDirectoryResolver,
};
pub use tray::{
    format_tray_tooltip, render_tray_icon_png, resolve_tray_icon_path, DesktopTrayController,
    NullTrayController, TrayError, TRAY_TOOLTIP_MAX_LENGTH,
};
pub use window_state::{
    resolve_restored_window_geometry, resolve_restored_window_geometry_with_limits, CloseBehavior,
    DesktopWindowState, DesktopWindowStateStore, RestoredWindowGeometry, ScreenRect,
    WindowStateError, DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, MIN_WINDOW_HEIGHT,
    MIN_WINDOW_WIDTH, WINDOW_STATE_FILENAME,
};
