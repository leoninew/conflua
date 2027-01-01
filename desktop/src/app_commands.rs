/// Single source of truth for custom Tauri IPC command names exposed by the desktop shell.
/// Shared between `desktop/build.rs` (`AppManifest::new().commands`) and `desktop/src/capabilities.rs`
/// so manifest declarations and dynamic ACL permissions stay strictly aligned.
pub const APP_COMMANDS: &[&str] = &[
    "exit_app",
    "cancel_exit",
    "shell_set_unread",
    "shell_sync_language",
    "shell_info",
    "prepare_update_install",
    "desktop_shell_get_state",
    "desktop_shell_set_close_behavior",
    "desktop_shell_dismiss_portable_migration",
    "desktop_exit_close_sessions",
    "desktop_exit_notify_offline",
    "desktop_exit_ack",
    "desktop_update_get_state",
    "desktop_update_check",
    "desktop_update_download",
    "desktop_update_cancel",
    "desktop_update_install",
    "desktop_update_open_download",
    "desktop_open_workspace_explorer",
    "desktop_open_workspace_terminal",
    "desktop_open_workspace_editor",
    "desktop_resolve_initial_directory",
];
