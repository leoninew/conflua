#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod capabilities;
mod close_flow;
mod commands;
mod geometry;
mod messages;
mod native_dialog;
mod navigation;
mod shell_scripts;
mod startup;
mod tray;
mod updater;
mod window_ops;

use close_flow::{should_intercept_exit_request, CloseDecision, CloseInput, CloseState};
use conflua_desktop_host::{
    DesktopHostService, UpdaterMode as HostUpdaterMode, WindowGeometryRequest,
};
use conflua_desktop_runtime::{
    start_embedded_desktop, DesktopLaunchError, DesktopLaunchInfo, DesktopRuntimeOptions,
    EmbeddedDesktopHandle,
};
use geometry::{
    resolve_restored_geometry, GeometryTracker, ScreenRect, StoredGeometryInput, GEOMETRY_DEBOUNCE,
    MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH,
};
use messages::{Locale, NativeMessages, NativeMessagesOverride};
use navigation::{NavigationDecision, NavigationPolicy, NewWindowAction};
use shell_scripts::{build_init_script, CloseBehavior};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_opener::OpenerExt;
use tray::TrayState;
use updater::{
    extract_updater_pubkey, resolve_updater_mode, run_prepare_update_install, UpdaterMode,
    UPDATER_MODE_ENV_VAR,
};
use url::Url;
use window_ops::{
    activate_main_window, parse_hex_color, reveal_main_window_once, MAIN_WINDOW_LABEL,
};

#[derive(Clone)]
pub struct AppState {
    pub launch: Arc<DesktopLaunchInfo>,
    pub service: Arc<DesktopHostService>,
    pub embedded: Arc<Mutex<Option<EmbeddedDesktopHandle>>>,
    pub close_state: Arc<Mutex<CloseState>>,
    pub geometry: Arc<GeometryTracker>,
    pub tray: Arc<Mutex<TrayState>>,
    pub reveal_done: Arc<AtomicBool>,
    pub shutdown_started: Arc<AtomicBool>,
    pub exit_requested: Arc<AtomicBool>,
    pub updater_mode: UpdaterMode,
}

fn to_host_updater_mode(mode: UpdaterMode) -> HostUpdaterMode {
    match mode {
        UpdaterMode::Tauri => HostUpdaterMode::Tauri,
        UpdaterMode::Bridge => HostUpdaterMode::Bridge,
    }
}

#[cfg(target_os = "macos")]
const MENU_ID_APP_QUIT: &str = "app_quit";

#[cfg(target_os = "macos")]
fn install_macos_app_menu(
    app: &tauri::App,
    locale: Locale,
    quit_label: &str,
) -> tauri::Result<tray::MacosAppMenu> {
    use messages::MacosMenuLabels;
    use tauri::menu::{
        AboutMetadata, Menu, MenuItem, PredefinedMenuItem, Submenu, HELP_SUBMENU_ID,
        WINDOW_SUBMENU_ID,
    };

    let app_handle = app.handle();
    let pkg_info = app_handle.package_info();
    let app_name = pkg_info.name.clone();
    let labels = MacosMenuLabels::for_locale(locale, &app_name);
    let config = app_handle.config();
    let about_metadata = AboutMetadata {
        name: Some(app_name.clone()),
        version: Some(pkg_info.version.to_string()),
        copyright: config.bundle.copyright.clone(),
        authors: config.bundle.publisher.clone().map(|p| vec![p]),
        ..Default::default()
    };

    let about_item =
        PredefinedMenuItem::about(app_handle, Some(&labels.about), Some(about_metadata))?;
    let services_item = PredefinedMenuItem::services(app_handle, Some(&labels.services))?;
    let hide_item = PredefinedMenuItem::hide(app_handle, Some(&labels.hide))?;
    let hide_others_item = PredefinedMenuItem::hide_others(app_handle, Some(&labels.hide_others))?;
    let quit_item = MenuItem::with_id(
        app_handle,
        MENU_ID_APP_QUIT,
        quit_label,
        true,
        Some("CmdOrCtrl+Q"),
    )?;

    let app_submenu = Submenu::with_items(
        app_handle,
        app_name.clone(),
        true,
        &[
            &about_item,
            &PredefinedMenuItem::separator(app_handle)?,
            &services_item,
            &PredefinedMenuItem::separator(app_handle)?,
            &hide_item,
            &hide_others_item,
            &PredefinedMenuItem::separator(app_handle)?,
            &quit_item,
        ],
    )?;

    let file_close_item = PredefinedMenuItem::close_window(app_handle, Some(&labels.close_window))?;
    let file_submenu = Submenu::with_items(app_handle, &labels.file, true, &[&file_close_item])?;

    let undo_item = PredefinedMenuItem::undo(app_handle, Some(&labels.undo))?;
    let redo_item = PredefinedMenuItem::redo(app_handle, Some(&labels.redo))?;
    let cut_item = PredefinedMenuItem::cut(app_handle, Some(&labels.cut))?;
    let copy_item = PredefinedMenuItem::copy(app_handle, Some(&labels.copy))?;
    let paste_item = PredefinedMenuItem::paste(app_handle, Some(&labels.paste))?;
    let select_all_item = PredefinedMenuItem::select_all(app_handle, Some(&labels.select_all))?;
    let edit_submenu = Submenu::with_items(
        app_handle,
        &labels.edit,
        true,
        &[
            &undo_item,
            &redo_item,
            &PredefinedMenuItem::separator(app_handle)?,
            &cut_item,
            &copy_item,
            &paste_item,
            &select_all_item,
        ],
    )?;

    let fullscreen_item = PredefinedMenuItem::fullscreen(app_handle, Some(&labels.fullscreen))?;
    let view_submenu = Submenu::with_items(app_handle, &labels.view, true, &[&fullscreen_item])?;

    let minimize_item = PredefinedMenuItem::minimize(app_handle, Some(&labels.minimize))?;
    let maximize_item = PredefinedMenuItem::maximize(app_handle, Some(&labels.zoom))?;
    let window_close_item =
        PredefinedMenuItem::close_window(app_handle, Some(&labels.close_window))?;
    let window_submenu = Submenu::with_id_and_items(
        app_handle,
        WINDOW_SUBMENU_ID,
        &labels.window,
        true,
        &[
            &minimize_item,
            &maximize_item,
            &PredefinedMenuItem::separator(app_handle)?,
            &window_close_item,
        ],
    )?;

    let help_submenu =
        Submenu::with_id_and_items(app_handle, HELP_SUBMENU_ID, &labels.help, true, &[])?;

    let menu = Menu::with_items(
        app_handle,
        &[
            &app_submenu,
            &file_submenu,
            &edit_submenu,
            &view_submenu,
            &window_submenu,
            &help_submenu,
        ],
    )?;
    app.set_menu(menu)?;
    Ok(tray::MacosAppMenu {
        app_name,
        about_item,
        services_item,
        hide_item,
        hide_others_item,
        quit_item,
        file_submenu,
        file_close_item,
        edit_submenu,
        undo_item,
        redo_item,
        cut_item,
        copy_item,
        paste_item,
        select_all_item,
        view_submenu,
        fullscreen_item,
        window_submenu,
        minimize_item,
        maximize_item,
        window_close_item,
        help_submenu,
    })
}

fn open_external_url(app: &AppHandle, url: String) {
    if let Err(err) = app.opener().open_url(url, None::<&str>) {
        eprintln!("warning: failed to open external URL: {err}");
    }
}

fn format_error_dialog_text(locale: Locale, message: &str, log_path: Option<&str>) -> String {
    let msgs = NativeMessages::defaults(locale);
    match log_path.filter(|p| !p.trim().is_empty()) {
        Some(path) => format!("{message}\n\n{}: {path}", msgs.log_file),
        None => message.to_string(),
    }
}

const REQUEST_DESKTOP_EXIT_EVENT_NAME: &str = "conflua-request-desktop-exit";
const PAGE_EXIT_ACK_TIMEOUT: Duration = Duration::from_millis(600);

pub fn handle_close_request(app: AppHandle, state: AppState, from_tray_quit: bool) {
    let tray_available = state
        .tray
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .is_available();
    let close_behavior = CloseBehavior::parse(&state.service.get_shell_info().close_behavior);
    let active_session_count =
        if close_behavior == CloseBehavior::MinimizeToTray && tray_available && !from_tray_quit {
            None
        } else {
            Some(state.service.get_active_exit_sessions().count as u64)
        };

    let (decision, exit_request_seq) = {
        let mut guard = state.close_state.lock().unwrap_or_else(|p| p.into_inner());
        let decision = guard.decide(CloseInput {
            tray_available,
            close_behavior,
            active_session_count,
            from_tray_quit,
        });
        let seq = match decision {
            CloseDecision::AskPage { .. } => Some(guard.begin_page_exit_request()),
            CloseDecision::AskNative => {
                guard.mark_dialog_open();
                None
            }
            _ => None,
        };
        (decision, seq)
    };

    match decision {
        CloseDecision::AllowClose => {
            perform_exit(app, state);
        }
        CloseDecision::IgnoreAndShow => {
            activate_main_window(&app);
        }
        CloseDecision::HideToTray => {
            state.geometry.flush();
            if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
                let _ = window.hide();
            }
        }
        CloseDecision::DirectExit => {
            perform_exit(app, state);
        }
        CloseDecision::AskPage {
            active_session_count,
        } => {
            activate_main_window(&app);
            let payload = serde_json::json!({ "activeSessionCount": active_session_count });
            if app.emit(REQUEST_DESKTOP_EXIT_EVENT_NAME, payload).is_err() {
                prompt_native_confirm(app, state);
                return;
            }
            if let Some(seq) = exit_request_seq {
                let watchdog_app = app.clone();
                let watchdog_state = state.clone();
                let _ = thread::Builder::new()
                    .name("conflua-exit-ack-watchdog".to_string())
                    .spawn(move || {
                        thread::sleep(PAGE_EXIT_ACK_TIMEOUT);
                        let should_fallback = watchdog_state
                            .close_state
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .should_fallback_to_native_after_timeout(seq);
                        if should_fallback {
                            prompt_native_confirm(watchdog_app, watchdog_state);
                        }
                    });
            }
        }
        CloseDecision::AskNative => {
            activate_main_window(&app);
            prompt_native_confirm(app, state);
        }
    }
}

pub fn prompt_native_confirm(app: AppHandle, state: AppState) {
    let should_prompt = {
        let mut guard = state.close_state.lock().unwrap_or_else(|p| p.into_inner());
        guard.begin_native_confirm()
    };
    if !should_prompt {
        return;
    }
    let msgs = state
        .tray
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .messages();

    thread::spawn(move || {
        let confirmed = native_dialog::show_confirm_dialog_with_labels(
            &msgs.exit_title,
            &msgs.exit_body,
            &msgs.dialog_ok,
            &msgs.dialog_cancel,
        );
        {
            let mut guard = state.close_state.lock().unwrap_or_else(|p| p.into_inner());
            guard.end_native_confirm();
        }
        if confirmed {
            perform_exit(app, state);
        }
    });
}

pub fn perform_exit(app: AppHandle, state: AppState) {
    // Shell-initiated normal exits pass notify_offline: false; the page handles
    // offline notifications separately during confirm_exit(false).
    perform_exit_with_notify(app, state, false);
}

pub fn perform_exit_with_notify(app: AppHandle, state: AppState, notify_offline: bool) {
    {
        let mut guard = state.close_state.lock().unwrap_or_else(|p| p.into_inner());
        guard.mark_confirmed();
    }
    if state.exit_requested.swap(true, Ordering::SeqCst) {
        return;
    }

    let should_shutdown_backend = !state.shutdown_started.swap(true, Ordering::SeqCst);
    thread::spawn(move || {
        if should_shutdown_backend {
            state.geometry.stop_and_flush();
            let mut embedded_guard = state.embedded.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(handle) = embedded_guard.take() {
                handle.shutdown_blocking(notify_offline, Duration::from_secs(8));
            }
        }
        app.exit(0);
    });
}

pub fn prepare_update_install_sync(state: &AppState) -> Result<(), String> {
    run_prepare_update_install(
        &state.shutdown_started,
        || {
            let mut guard = state.close_state.lock().unwrap_or_else(|p| p.into_inner());
            guard.mark_confirmed();
        },
        || state.geometry.stop_and_flush(),
        || {
            let mut embedded_guard = state.embedded.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(handle) = embedded_guard.take() {
                if !handle.shutdown_blocking(true, Duration::from_secs(8)) {
                    return Err("embedded desktop backend shutdown timed out".to_string());
                }
            }
            Ok(())
        },
    )
}

fn collect_logical_screens(app: &tauri::App) -> Vec<ScreenRect> {
    let to_rect = |monitor: &tauri::Monitor| -> ScreenRect {
        let scale = monitor.scale_factor();
        let area = monitor.work_area();
        let pos: tauri::LogicalPosition<i32> = area.position.to_logical(scale);
        let size: tauri::LogicalSize<u32> = area.size.to_logical(scale);
        ScreenRect {
            x: pos.x,
            y: pos.y,
            width: size.width,
            height: size.height,
        }
    };

    let mut screens = Vec::new();
    if let Ok(Some(primary)) = app.primary_monitor() {
        screens.push(to_rect(&primary));
    }
    if let Ok(monitors) = app.available_monitors() {
        for monitor in monitors {
            let rect = to_rect(&monitor);
            if !screens.contains(&rect) {
                screens.push(rect);
            }
        }
    }
    screens
}

fn shutdown_embedded_if_initialized(state_cell: &OnceLock<AppState>, timeout: Duration) {
    if let Some(state) = state_cell.get() {
        if !state.shutdown_started.swap(true, Ordering::SeqCst) {
            state.geometry.stop_and_flush();
        }
        let mut guard = state.embedded.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(handle) = guard.take() {
            handle.shutdown_blocking(false, timeout);
        }
    }
}

fn main() {
    startup::strip_current_process_host_terminal_env();

    if std::env::args_os()
        .skip(1)
        .any(|arg| arg == "--smoke-embedded")
    {
        let current_exe = match std::env::current_exe() {
            Ok(path) => path,
            Err(err) => {
                eprintln!("Unable to resolve executable path: {err}");
                std::process::exit(1);
            }
        };
        startup::detach_cwd_from_install_dir(&current_exe);
        match conflua_desktop_runtime::run_embedded_smoke(current_exe) {
            Ok(report) => {
                println!("{report}");
                std::process::exit(0);
            }
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(1);
            }
        }
    }

    let context = tauri::generate_context!();
    let current_exe = match std::env::current_exe() {
        Ok(path) => path,
        Err(err) => {
            native_dialog::show_error_dialog(
                "Conflua",
                &format!("Unable to resolve executable path: {err}"),
            );
            std::process::exit(1);
        }
    };
    startup::detach_cwd_from_install_dir(&current_exe);

    let updater_pubkey = extract_updater_pubkey(&context.config().plugins.0);
    let updater_mode_override = std::env::var(UPDATER_MODE_ENV_VAR).ok();
    let updater_mode = resolve_updater_mode(
        updater_mode_override.as_deref(),
        updater_pubkey.as_deref(),
        &current_exe,
    );

    let shared_state: Arc<OnceLock<AppState>> = Arc::new(OnceLock::new());
    let state_cell_for_setup = Arc::clone(&shared_state);
    let state_cell_for_run = Arc::clone(&shared_state);

    // Disable opener's injected JS click interceptor (`init-iife.js`): our minimal
    // dynamic capability intentionally omits `opener:allow-open-url`, so JS interception
    // would `preventDefault()` and fail ACL silently. Disabling it lets `target="_blank"`
    // and `window.open` flow through `on_new_window` and `NavigationPolicy`.
    let opener_plugin = tauri_plugin_opener::Builder::new()
        .open_js_links_on_click(false)
        .build();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            activate_main_window(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(opener_plugin)
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::exit_app,
            commands::cancel_exit,
            commands::shell_set_unread,
            commands::shell_sync_language,
            commands::shell_info,
            commands::prepare_update_install,
            commands::desktop_shell_get_state,
            commands::desktop_shell_set_close_behavior,
            commands::desktop_shell_dismiss_portable_migration,
            commands::desktop_exit_close_sessions,
            commands::desktop_exit_notify_offline,
            commands::desktop_exit_ack,
            commands::desktop_update_get_state,
            commands::desktop_update_check,
            commands::desktop_update_download,
            commands::desktop_update_cancel,
            commands::desktop_update_install,
            commands::desktop_update_open_download,
            commands::desktop_open_workspace_explorer,
            commands::desktop_open_workspace_terminal,
            commands::desktop_open_workspace_editor,
            commands::desktop_resolve_initial_directory,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let tokio_handle = tauri::async_runtime::handle().inner().clone();

            let activate_handle = handle.clone();
            let on_activate = Arc::new(move || {
                activate_main_window(&activate_handle);
            });

            let update_exit_handle = handle.clone();
            let update_exit_state_cell = Arc::clone(&state_cell_for_setup);
            let on_update_exit = Arc::new(move || {
                if let Some(app_state) = update_exit_state_cell.get().cloned() {
                    perform_exit_with_notify(update_exit_handle.clone(), app_state, true);
                } else {
                    update_exit_handle.exit(0);
                }
            });

            let ui_event_handle = handle.clone();
            let on_ui_event = Arc::new(move |event_name: &str, detail: serde_json::Value| {
                if let Err(err) = ui_event_handle.emit(event_name, detail) {
                    eprintln!("warning: failed to emit desktop UI event '{event_name}': {err}");
                }
            });

            let embedded = match start_embedded_desktop(
                DesktopRuntimeOptions {
                    updater_mode: to_host_updater_mode(updater_mode),
                    cli_port: None,
                    current_exe: Some(current_exe.clone()),
                    tray_available: Some(true),
                    on_activate: Some(on_activate),
                    on_update_exit: Some(on_update_exit),
                    on_ui_event: Some(on_ui_event),
                    ..Default::default()
                },
                tokio_handle,
            ) {
                Ok(embedded_handle) => embedded_handle,
                Err(DesktopLaunchError::Failed {
                    message, log_path, ..
                }) => {
                    let locale = Locale::detect_system();
                    let msgs = NativeMessages::defaults(locale);
                    let body = format_error_dialog_text(locale, &message, log_path.as_deref());
                    native_dialog::show_error_dialog_with_label("Conflua", &body, &msgs.dialog_ok);
                    std::process::exit(1);
                }
            };

            let launch = Arc::new(embedded.launch_info().clone());
            let service = embedded.service();

            let nav_policy = match NavigationPolicy::from_ready_url(&launch.url) {
                Ok(policy) => policy,
                Err(err) => {
                    native_dialog::show_error_dialog("Conflua", &err);
                    embedded.shutdown_blocking(false, Duration::from_secs(2));
                    std::process::exit(1);
                }
            };
            let app_url = match Url::parse(&launch.app_url()) {
                Ok(url) => url,
                Err(err) => {
                    native_dialog::show_error_dialog("Conflua", &format!("Invalid app URL: {err}"));
                    embedded.shutdown_blocking(false, Duration::from_secs(2));
                    std::process::exit(1);
                }
            };

            let initial_maximized = launch.window.maximized;
            let service_for_geometry = Arc::clone(&service);
            let geometry = Arc::new(GeometryTracker::new(
                initial_maximized,
                GEOMETRY_DEBOUNCE,
                move |snapshot| {
                    let req = WindowGeometryRequest {
                        width: snapshot.width.map(i64::from),
                        height: snapshot.height.map(i64::from),
                        x: snapshot.x.map(i64::from),
                        y: snapshot.y.map(i64::from),
                        maximized: Some(snapshot.maximized),
                    };
                    let _ = service_for_geometry.update_window_geometry(&req);
                },
            ));

            let initial_locale = Locale::parse(launch.language.as_str());
            let initial_overrides = Some(NativeMessagesOverride::from_map(&launch.messages));

            let state = AppState {
                launch: Arc::clone(&launch),
                service: Arc::clone(&service),
                embedded: Arc::new(Mutex::new(Some(embedded))),
                close_state: Arc::new(Mutex::new(CloseState::default())),
                geometry,
                tray: Arc::new(Mutex::new(TrayState::unavailable(
                    initial_locale,
                    initial_overrides.clone(),
                ))),
                reveal_done: Arc::new(AtomicBool::new(false)),
                shutdown_started: Arc::new(AtomicBool::new(false)),
                exit_requested: Arc::new(AtomicBool::new(false)),
                updater_mode,
            };

            let _ = state_cell_for_setup.set(state.clone());
            app.manage(state.clone());

            let dynamic_capability =
                capabilities::build_dynamic_capability(&nav_policy.origin_string())
                    .map_err(std::io::Error::other)?;
            app.add_capability(dynamic_capability)?;

            let quit_state = state.clone();
            let tray_state = tray::build_tray(
                &handle,
                initial_locale,
                initial_overrides,
                activate_main_window,
                move |app_handle| {
                    let h = app_handle.clone();
                    let s = quit_state.clone();
                    thread::spawn(move || handle_close_request(h, s, true));
                },
            );
            *state.tray.lock().unwrap_or_else(|p| p.into_inner()) = tray_state;

            #[cfg(target_os = "macos")]
            {
                let (menu_locale, quit_label) = {
                    let tray_guard = state.tray.lock().unwrap_or_else(|p| p.into_inner());
                    (tray_guard.locale(), tray_guard.messages().tray_quit)
                };
                match install_macos_app_menu(app, menu_locale, &quit_label) {
                    Ok(macos_menu) => {
                        state
                            .tray
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .set_macos_menu(macos_menu);
                        let menu_quit_state = state.clone();
                        app.on_menu_event(move |app_handle, event| {
                            if event.id().as_ref() == MENU_ID_APP_QUIT {
                                let h = app_handle.clone();
                                let s = menu_quit_state.clone();
                                thread::spawn(move || handle_close_request(h, s, true));
                            }
                        });
                    }
                    Err(err) => {
                        eprintln!("warning: failed to install macOS app menu: {err}");
                    }
                }
            }

            let min_w = if state.launch.window.min_width > 0 {
                state.launch.window.min_width
            } else {
                MIN_WINDOW_WIDTH
            };
            let min_h = if state.launch.window.min_height > 0 {
                state.launch.window.min_height
            } else {
                MIN_WINDOW_HEIGHT
            };
            let screens = collect_logical_screens(app);
            let restored = resolve_restored_geometry(
                StoredGeometryInput {
                    width: Some(state.launch.window.width),
                    height: Some(state.launch.window.height),
                    x: state.launch.window.x,
                    y: state.launch.window.y,
                    maximized: initial_maximized,
                    min_width: min_w,
                    min_height: min_h,
                },
                &screens,
            );

            let init_script = build_init_script(&nav_policy.origin_string(), state.updater_mode);
            let bg_color = parse_hex_color(&state.launch.background_color);

            let nav_handle = handle.clone();
            let nav_policy_clone = nav_policy.clone();
            let new_win_handle = handle.clone();
            let new_win_policy = nav_policy.clone();
            let load_state = state.clone();
            let load_maximize = restored.maximized;

            // Disable Tauri's internal drag-drop handler so the webview retains native
            // HTML5 drag-and-drop and external file drops. On Windows, Wry otherwise calls
            // `SetAllowExternalDrop(false)` and `RevokeDragDrop` on WebView2; on macOS,
            // `tauri-runtime-wry` returns `true` and swallows `WKWebView` drop callbacks.
            // Neither the shell nor the frontend consumes Tauri `DragDropEvent`.
            let mut builder =
                WebviewWindowBuilder::new(app, MAIN_WINDOW_LABEL, WebviewUrl::External(app_url))
                    .title("Conflua")
                    .inner_size(f64::from(restored.width), f64::from(restored.height))
                    .min_inner_size(f64::from(min_w), f64::from(min_h))
                    .resizable(true)
                    .visible(false)
                    .background_color(bg_color)
                    .disable_drag_drop_handler()
                    .initialization_script(&init_script)
                    .on_navigation(
                        move |target_url| match nav_policy_clone.evaluate(target_url) {
                            NavigationDecision::Allow => true,
                            NavigationDecision::OpenExternal(external) => {
                                open_external_url(&nav_handle, external);
                                false
                            }
                            NavigationDecision::Block => false,
                        },
                    )
                    .on_new_window(move |target_url, _features| {
                        if let NewWindowAction::OpenExternal(external) =
                            new_win_policy.evaluate_new_window(&target_url)
                        {
                            open_external_url(&new_win_handle, external);
                        }
                        NewWindowResponse::Deny
                    })
                    .on_page_load(move |window, payload| {
                        if matches!(payload.event(), PageLoadEvent::Finished) {
                            load_state
                                .close_state
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .mark_page_loaded();
                            reveal_main_window_once(
                                &window,
                                &load_state.reveal_done,
                                load_maximize,
                            );
                        }
                    });

            if let (Some(x), Some(y)) = (restored.x, restored.y) {
                builder = builder.position(f64::from(x), f64::from(y));
            } else if restored.center {
                builder = builder.center();
            }

            let data_dir = state.launch.webview_data_dir.clone();
            if std::fs::create_dir_all(&data_dir).is_ok() {
                builder = builder.data_directory(data_dir);
            }

            let window = builder.build()?;

            // Render themed/unread tray icons in-process on a background thread after main window
            // construction so cold-start WebView loading begins without waiting for PNG encoding.
            tray::spawn_tray_icon_refresh(
                handle.clone(),
                Arc::clone(&state.service),
                Arc::clone(&state.tray),
            );

            let evt_handle = handle.clone();
            let evt_state = state.clone();
            let evt_window = window.clone();
            window.on_window_event(move |event| match event {
                WindowEvent::Moved(pos) => {
                    let minimized = evt_window.is_minimized().unwrap_or(false);
                    evt_state.geometry.record_minimized(minimized);
                    if !minimized {
                        let scale = evt_window.scale_factor().unwrap_or(1.0);
                        let logical: tauri::LogicalPosition<i32> = pos.to_logical(scale);
                        evt_state.geometry.record_move(logical.x, logical.y);
                    }
                }
                WindowEvent::Resized(size) => {
                    let minimized = evt_window.is_minimized().unwrap_or(false);
                    evt_state.geometry.record_minimized(minimized);
                    if !minimized {
                        let maximized = evt_window.is_maximized().unwrap_or(false);
                        evt_state.geometry.record_maximized(maximized);
                        if !maximized {
                            let scale = evt_window.scale_factor().unwrap_or(1.0);
                            let logical: tauri::LogicalSize<u32> = size.to_logical(scale);
                            evt_state
                                .geometry
                                .record_resize(logical.width, logical.height);
                        }
                    }
                }
                WindowEvent::CloseRequested { api, .. } => {
                    if evt_state
                        .close_state
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .close_confirmed
                    {
                        return;
                    }
                    api.prevent_close();
                    let h = evt_handle.clone();
                    let s = evt_state.clone();
                    thread::spawn(move || handle_close_request(h, s, false));
                }
                _ => {}
            });

            let reveal_timeout = Duration::from_secs_f64(state.launch.reveal_timeout_seconds);
            let reveal_window = window.clone();
            let reveal_flag = Arc::clone(&state.reveal_done);
            let reveal_maximize = restored.maximized;
            let _ = thread::Builder::new()
                .name("conflua-window-reveal".to_string())
                .spawn(move || {
                    thread::sleep(reveal_timeout);
                    reveal_main_window_once(&reveal_window, &reveal_flag, reveal_maximize);
                });

            Ok(())
        })
        .build(context);

    match app {
        Ok(app) => {
            app.run(move |app_handle, event| match event {
                RunEvent::ExitRequested { api, code, .. } => {
                    if let Some(state) = state_cell_for_run.get() {
                        let close_confirmed = state
                            .close_state
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .close_confirmed;
                        if should_intercept_exit_request(
                            code,
                            state.exit_requested.load(Ordering::SeqCst),
                            state.shutdown_started.load(Ordering::SeqCst),
                            close_confirmed,
                        ) {
                            api.prevent_exit();
                            let h = app_handle.clone();
                            let s = state.clone();
                            thread::spawn(move || handle_close_request(h, s, true));
                        }
                    }
                }
                RunEvent::Exit => {
                    shutdown_embedded_if_initialized(&state_cell_for_run, Duration::from_secs(3));
                }
                #[cfg(target_os = "macos")]
                RunEvent::Reopen { .. } => {
                    activate_main_window(app_handle);
                }
                _ => {}
            });
        }
        Err(err) => {
            native_dialog::show_error_dialog(
                "Conflua",
                &format!("Failed to initialize Tauri shell: {err}"),
            );
            shutdown_embedded_if_initialized(&shared_state, Duration::from_secs(2));
            std::process::exit(1);
        }
    }
}
