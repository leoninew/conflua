fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "exit_app",
            "cancel_exit",
            "shell_set_unread",
            "shell_sync_language",
            "shell_info",
            "prepare_update_install",
        ]),
    ))
    .expect("failed to build tauri application");
}
