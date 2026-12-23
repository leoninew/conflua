use crate::backend::BackendClient;
use crate::messages::{format_tray_tooltip, Locale, NativeMessages, NativeMessagesOverride};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};

pub const MENU_ID_OPEN: &str = "tray_open";
pub const MENU_ID_QUIT: &str = "tray_quit";

const FALLBACK_ICON_PNG: &[u8] = include_bytes!("../icons/conflua.png");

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
    app_quit_item: Option<MenuItem<Wry>>,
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
            app_quit_item: None,
        }
    }

    #[cfg(target_os = "macos")]
    pub fn set_app_quit_item(&mut self, item: MenuItem<Wry>) {
        self.app_quit_item = Some(item);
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
        if let Some(ref app_quit_item) = self.app_quit_item {
            let _ = app_quit_item.set_text(&msgs.tray_quit);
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
            // rendered by `host/tray.py` remains visible instead of being flattened to monochrome.
            let _ = tray.set_icon_as_template(false);
        }
        let tooltip = format_tray_tooltip(&self.messages(), self.has_unread, self.unread_count);
        let _ = tray.set_tooltip(Some(tooltip));
    }
}

pub fn build_tray(
    app: &AppHandle,
    backend: &BackendClient,
    locale: Locale,
    overrides: Option<NativeMessagesOverride>,
    on_open: impl Fn(&AppHandle) + Send + Sync + 'static,
    on_quit: impl Fn(&AppHandle) + Send + Sync + 'static,
) -> TrayState {
    let normal_png = backend
        .fetch_tray_icon(false)
        .ok()
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| FALLBACK_ICON_PNG.to_vec());
    let unread_png = backend
        .fetch_tray_icon(true)
        .ok()
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| normal_png.clone());

    let effective_overrides =
        overrides.or_else(|| backend.fetch_shell_state().ok().and_then(|s| s.messages));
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
        // `host/tray.py` renders full-color `conflua.png` plus an orange (#f97316) unread dot;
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
            app_quit_item: None,
        },
        Err(err) => {
            eprintln!("warning: tray unavailable, falling back to ask/exit close behavior: {err}");
            TrayState::unavailable(locale, effective_overrides)
        }
    }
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
