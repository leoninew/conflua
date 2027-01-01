#[cfg(target_os = "macos")]
use crate::messages::MacosMenuLabels;
use crate::messages::{format_tray_tooltip, Locale, NativeMessages, NativeMessagesOverride};
use conflua_desktop_host::DesktopHostService;
use std::sync::{Arc, Mutex};
use std::thread;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
#[cfg(target_os = "macos")]
use tauri::menu::{PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};

pub const MENU_ID_OPEN: &str = "tray_open";
pub const MENU_ID_QUIT: &str = "tray_quit";

const FALLBACK_ICON_PNG: &[u8] = include_bytes!("../icons/conflua.png");

#[cfg(target_os = "macos")]
pub struct MacosAppMenu {
    pub app_name: String,
    pub about_item: PredefinedMenuItem<Wry>,
    pub services_item: PredefinedMenuItem<Wry>,
    pub hide_item: PredefinedMenuItem<Wry>,
    pub hide_others_item: PredefinedMenuItem<Wry>,
    pub quit_item: MenuItem<Wry>,
    pub file_submenu: Submenu<Wry>,
    pub file_close_item: PredefinedMenuItem<Wry>,
    pub edit_submenu: Submenu<Wry>,
    pub undo_item: PredefinedMenuItem<Wry>,
    pub redo_item: PredefinedMenuItem<Wry>,
    pub cut_item: PredefinedMenuItem<Wry>,
    pub copy_item: PredefinedMenuItem<Wry>,
    pub paste_item: PredefinedMenuItem<Wry>,
    pub select_all_item: PredefinedMenuItem<Wry>,
    pub view_submenu: Submenu<Wry>,
    pub fullscreen_item: PredefinedMenuItem<Wry>,
    pub window_submenu: Submenu<Wry>,
    pub minimize_item: PredefinedMenuItem<Wry>,
    pub maximize_item: PredefinedMenuItem<Wry>,
    pub window_close_item: PredefinedMenuItem<Wry>,
    pub help_submenu: Submenu<Wry>,
}

#[cfg(target_os = "macos")]
impl MacosAppMenu {
    pub fn apply_locale(&self, locale: Locale, quit_label: &str) {
        let labels = MacosMenuLabels::for_locale(locale, &self.app_name);
        let _ = self.about_item.set_text(&labels.about);
        let _ = self.services_item.set_text(&labels.services);
        let _ = self.hide_item.set_text(&labels.hide);
        let _ = self.hide_others_item.set_text(&labels.hide_others);
        let _ = self.quit_item.set_text(quit_label);
        let _ = self.file_submenu.set_text(&labels.file);
        let _ = self.file_close_item.set_text(&labels.close_window);
        let _ = self.edit_submenu.set_text(&labels.edit);
        let _ = self.undo_item.set_text(&labels.undo);
        let _ = self.redo_item.set_text(&labels.redo);
        let _ = self.cut_item.set_text(&labels.cut);
        let _ = self.copy_item.set_text(&labels.copy);
        let _ = self.paste_item.set_text(&labels.paste);
        let _ = self.select_all_item.set_text(&labels.select_all);
        let _ = self.view_submenu.set_text(&labels.view);
        let _ = self.fullscreen_item.set_text(&labels.fullscreen);
        let _ = self.window_submenu.set_text(&labels.window);
        let _ = self.minimize_item.set_text(&labels.minimize);
        let _ = self.maximize_item.set_text(&labels.zoom);
        let _ = self.window_close_item.set_text(&labels.close_window);
        let _ = self.help_submenu.set_text(&labels.help);
    }
}

pub struct TrayState {
    available: bool,
    locale: Locale,
    has_unread: bool,
    unread_count: u64,
    normal_png: Vec<u8>,
    unread_png: Vec<u8>,
    overrides: Option<NativeMessagesOverride>,
    tray_icon: Option<TrayIcon<Wry>>,
    open_item: Option<MenuItem<Wry>>,
    quit_item: Option<MenuItem<Wry>>,
    #[cfg(target_os = "macos")]
    macos_menu: Option<MacosAppMenu>,
}

impl TrayState {
    pub fn unavailable(locale: Locale, overrides: Option<NativeMessagesOverride>) -> Self {
        Self {
            available: false,
            locale,
            has_unread: false,
            unread_count: 0,
            normal_png: FALLBACK_ICON_PNG.to_vec(),
            unread_png: FALLBACK_ICON_PNG.to_vec(),
            overrides,
            tray_icon: None,
            open_item: None,
            quit_item: None,
            #[cfg(target_os = "macos")]
            macos_menu: None,
        }
    }

    #[cfg(target_os = "macos")]
    pub fn set_macos_menu(&mut self, menu: MacosAppMenu) {
        self.macos_menu = Some(menu);
    }

    pub fn is_available(&self) -> bool {
        self.available
    }

    pub fn locale(&self) -> Locale {
        self.locale
    }

    pub fn messages(&self) -> NativeMessages {
        NativeMessages::for_locale(self.locale, self.overrides.as_ref())
    }

    pub fn update_icons(&mut self, normal_png: Vec<u8>, unread_png: Vec<u8>) {
        if !normal_png.is_empty() {
            self.normal_png = normal_png;
        }
        if !unread_png.is_empty() {
            self.unread_png = unread_png;
        }
        self.apply_icon_and_tooltip();
    }

    pub fn set_unread(&mut self, has_unread: bool, count: u64) {
        self.has_unread = has_unread;
        self.unread_count = if has_unread { count } else { 0 };
        self.apply_icon_and_tooltip();
    }

    pub fn set_locale(&mut self, locale: Locale) {
        if locale != self.locale {
            self.overrides = None;
        }
        self.locale = locale;
        let msgs = self.messages();
        if let Some(ref open_item) = self.open_item {
            let _ = open_item.set_text(&msgs.tray_open);
        }
        if let Some(ref quit_item) = self.quit_item {
            let _ = quit_item.set_text(&msgs.tray_quit);
        }
        #[cfg(target_os = "macos")]
        if let Some(ref macos_menu) = self.macos_menu {
            macos_menu.apply_locale(self.locale, &msgs.tray_quit);
        }
        self.apply_icon_and_tooltip();
    }

    fn apply_icon_and_tooltip(&self) {
        let Some(ref tray) = self.tray_icon else {
            return;
        };
        let bytes = if self.has_unread {
            &self.unread_png
        } else {
            &self.normal_png
        };
        if let Ok(img) = Image::from_bytes(bytes) {
            let _ = tray.set_icon(Some(img));
            // Keep full-color RGBA rendering on macOS menu bar so the orange unread badge dot
            // rendered by `conflua-desktop-host` remains visible instead of being flattened to monochrome.
            let _ = tray.set_icon_as_template(false);
        }
        let tooltip = format_tray_tooltip(&self.messages(), self.has_unread, self.unread_count);
        let _ = tray.set_tooltip(Some(tooltip));
    }
}

pub fn build_tray(
    app: &AppHandle,
    locale: Locale,
    overrides: Option<NativeMessagesOverride>,
    on_open: impl Fn(&AppHandle) + Send + Sync + 'static,
    on_quit: impl Fn(&AppHandle) + Send + Sync + 'static,
) -> TrayState {
    // Use the bundled fallback icon synchronously so main-window creation never blocks on
    // PNG encoding; themed/unread icons are rendered in a background thread right afterwards.
    let normal_png = FALLBACK_ICON_PNG.to_vec();
    let unread_png = FALLBACK_ICON_PNG.to_vec();

    let effective_overrides = overrides;
    let msgs = NativeMessages::for_locale(locale, effective_overrides.as_ref());
    let icon = match Image::from_bytes(&normal_png) {
        Ok(img) => img,
        Err(err) => {
            eprintln!("warning: failed to decode tray icon: {err}");
            return TrayState::unavailable(locale, effective_overrides);
        }
    };

    let open_item = match MenuItem::with_id(app, MENU_ID_OPEN, &msgs.tray_open, true, None::<&str>)
    {
        Ok(item) => item,
        Err(err) => {
            eprintln!("warning: failed to create tray open menu item: {err}");
            return TrayState::unavailable(locale, effective_overrides);
        }
    };
    let quit_item = match MenuItem::with_id(app, MENU_ID_QUIT, &msgs.tray_quit, true, None::<&str>)
    {
        Ok(item) => item,
        Err(err) => {
            eprintln!("warning: failed to create tray quit menu item: {err}");
            return TrayState::unavailable(locale, effective_overrides);
        }
    };
    let menu = match Menu::with_items(app, &[&open_item, &quit_item]) {
        Ok(m) => m,
        Err(err) => {
            eprintln!("warning: failed to create tray menu: {err}");
            return TrayState::unavailable(locale, effective_overrides);
        }
    };

    let tooltip = format_tray_tooltip(&msgs, false, 0);
    let on_open_menu = std::sync::Arc::new(on_open);
    let on_open_click = std::sync::Arc::clone(&on_open_menu);
    let on_quit_menu = std::sync::Arc::new(on_quit);

    let builder = TrayIconBuilder::with_id("conflua-tray")
        .icon(icon)
        // `conflua-desktop-host` renders full-color `conflua.png` plus an orange (#f97316) unread dot;
        // `icon_as_template(false)` prevents macOS AppKit from painting the icon solid black/white.
        .icon_as_template(false)
        .tooltip(tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app_handle, event| match event.id.as_ref() {
            MENU_ID_OPEN => on_open_menu(app_handle),
            MENU_ID_QUIT => on_quit_menu(app_handle),
            _ => {}
        })
        .on_tray_icon_event(move |tray, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => on_open_click(tray.app_handle()),
            _ => {}
        });

    match builder.build(app) {
        Ok(tray_icon) => TrayState {
            available: true,
            locale,
            has_unread: false,
            unread_count: 0,
            normal_png,
            unread_png,
            overrides: effective_overrides,
            tray_icon: Some(tray_icon),
            open_item: Some(open_item),
            quit_item: Some(quit_item),
            #[cfg(target_os = "macos")]
            macos_menu: None,
        },
        Err(err) => {
            eprintln!("warning: tray unavailable, falling back to ask/exit close behavior: {err}");
            TrayState::unavailable(locale, effective_overrides)
        }
    }
}

/// Render themed normal and unread tray icons in-process via `DesktopHostService` on a
/// background thread and hot-update the tray icon on the main UI thread without delaying
/// window creation.
pub fn spawn_tray_icon_refresh(
    app: AppHandle,
    service: Arc<DesktopHostService>,
    tray_state: Arc<Mutex<TrayState>>,
) {
    let _ = thread::Builder::new()
        .name("conflua-tray-icon-sync".to_string())
        .spawn(move || {
            let normal_png = service
                .render_tray_icon(false)
                .ok()
                .filter(|b| !b.is_empty());
            let unread_png = service
                .render_tray_icon(true)
                .ok()
                .filter(|b| !b.is_empty());
            let (Some(normal), unread) = (normal_png, unread_png) else {
                return;
            };
            let unread = unread.unwrap_or_else(|| normal.clone());
            let tray_ref = Arc::clone(&tray_state);
            let _ = app.run_on_main_thread(move || {
                let mut guard = tray_ref.lock().unwrap_or_else(|p| p.into_inner());
                guard.update_icons(normal, unread);
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_locale_clears_startup_overrides_and_updates_messages() {
        let startup_overrides = NativeMessagesOverride {
            exit_title: Some("退出 Conflua".to_string()),
            exit_body: Some("确定要关闭管理端吗？".to_string()),
            startup_failed: None,
            log_file: None,
            tray_open: Some("打开 Conflua".to_string()),
            tray_quit: Some("退出 Conflua".to_string()),
            tray_tooltip: Some("Conflua".to_string()),
            tray_tooltip_unread: Some("Conflua - 有未读消息".to_string()),
            tray_tooltip_unread_count: Some("Conflua - {count} 个频道有未读消息".to_string()),
        };

        let mut tray = TrayState::unavailable(Locale::ZhCn, Some(startup_overrides));
        assert_eq!(tray.messages().tray_open, "打开 Conflua");
        assert_eq!(tray.messages().exit_title, "退出 Conflua");

        // Switching to English must clear startup Chinese overrides.
        tray.set_locale(Locale::En);
        let en = tray.messages();
        assert_eq!(tray.locale(), Locale::En);
        assert_eq!(en.tray_open, "Open Conflua");
        assert_eq!(en.tray_quit, "Quit Conflua");
        assert_eq!(en.exit_title, "Exit Conflua");
        assert_eq!(en.exit_body, "Close the management app?");
        assert_eq!(
            format_tray_tooltip(&en, true, 2),
            "Conflua - 2 channels with unread messages"
        );

        // Switching back to zh-CN restores Chinese defaults cleanly.
        tray.set_locale(Locale::ZhCn);
        let zh = tray.messages();
        assert_eq!(zh.tray_open, "打开 Conflua");
        assert_eq!(zh.exit_title, "退出 Conflua");
        assert_eq!(
            format_tray_tooltip(&zh, true, 2),
            "Conflua - 2 个频道有未读消息"
        );
    }
}
