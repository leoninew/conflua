use std::sync::atomic::{AtomicBool, Ordering};
use tauri::window::Color;
use tauri::{AppHandle, Manager, WebviewWindow, WebviewWindowBuilder};

use crate::geometry::RestoredGeometry;

pub const MAIN_WINDOW_LABEL: &str = "main";

/// Pure window construction options applied to the programmatic main `WebviewWindowBuilder`.
///
/// `disable_drag_drop_handler` stays enabled so the webview retains native HTML5 drag-and-drop
/// and external file drops across Windows WebView2 and macOS WKWebView.
#[derive(Debug, Clone, PartialEq)]
pub struct MainWindowOptions {
    pub label: &'static str,
    pub title: &'static str,
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
    pub resizable: bool,
    pub visible: bool,
    pub background_color: Color,
    pub disable_drag_drop_handler: bool,
    pub position: Option<(f64, f64)>,
    pub center: bool,
}

pub fn build_main_window_options(
    restored: &RestoredGeometry,
    min_width: u32,
    min_height: u32,
    background_color: &str,
) -> MainWindowOptions {
    let position = restored
        .x
        .zip(restored.y)
        .map(|(x, y)| (f64::from(x), f64::from(y)));
    MainWindowOptions {
        label: MAIN_WINDOW_LABEL,
        title: "Conflua",
        width: f64::from(restored.width),
        height: f64::from(restored.height),
        min_width: f64::from(min_width),
        min_height: f64::from(min_height),
        resizable: true,
        visible: false,
        background_color: parse_hex_color(background_color),
        disable_drag_drop_handler: true,
        position,
        center: position.is_none() && restored.center,
    }
}

pub fn apply_main_window_options<'a, R: tauri::Runtime, M: Manager<R>>(
    mut builder: WebviewWindowBuilder<'a, R, M>,
    options: &MainWindowOptions,
) -> WebviewWindowBuilder<'a, R, M> {
    builder = builder
        .title(options.title)
        .inner_size(options.width, options.height)
        .min_inner_size(options.min_width, options.min_height)
        .resizable(options.resizable)
        .visible(options.visible)
        .background_color(options.background_color);
    if options.disable_drag_drop_handler {
        builder = builder.disable_drag_drop_handler();
    }
    if let Some((x, y)) = options.position {
        builder = builder.position(x, y);
    } else if options.center {
        builder = builder.center();
    }
    builder
}

/// Parse `#RRGGBB` or `#RGB` into a Tauri `Color`, defaulting to `#f5f7fa`.
pub fn parse_hex_color(raw: &str) -> Color {
    let hex = raw.trim().trim_start_matches('#');
    if hex.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&hex[0..2], 16),
            u8::from_str_radix(&hex[2..4], 16),
            u8::from_str_radix(&hex[4..6], 16),
        ) {
            return Color(r, g, b, 255);
        }
    } else if hex.len() == 3 {
        let mut chars = hex.chars();
        if let (Some(rc), Some(gc), Some(bc)) = (chars.next(), chars.next(), chars.next()) {
            let expand = |c: char| -> Option<u8> {
                let digit = c.to_digit(16)? as u8;
                Some(digit * 17)
            };
            if let (Some(r), Some(g), Some(b)) = (expand(rc), expand(gc), expand(bc)) {
                return Color(r, g, b, 255);
            }
        }
    }
    Color(0xf5, 0xf7, 0xfa, 255)
}

pub fn reveal_main_window_once(window: &WebviewWindow, reveal_done: &AtomicBool, maximize: bool) {
    if reveal_done.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = window.show();
    let _ = window.eval(
        "if (document.activeElement instanceof HTMLElement && \
         document.activeElement.classList.contains('app-brand')) \
         document.activeElement.blur();",
    );
    if maximize {
        let _ = window.maximize();
    }
}

pub fn activate_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) else {
        return;
    };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();

    #[cfg(windows)]
    activate_win32_window(&window);
}

#[cfg(windows)]
fn activate_win32_window(window: &WebviewWindow) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
        SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };

    let Ok(raw_hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = raw_hwnd.0 as HWND;
    if hwnd.is_null() {
        return;
    }

    // SAFETY: `hwnd` is a live window handle obtained from Tauri on the same process.
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        } else {
            ShowWindow(hwnd, SW_SHOW);
        }
        let foreground = GetForegroundWindow();
        if !foreground.is_null() && foreground != hwnd {
            let fg_thread = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
            let current_thread = GetCurrentThreadId();
            let attached = fg_thread != 0
                && current_thread != 0
                && fg_thread != current_thread
                && AttachThreadInput(current_thread, fg_thread, 1) != 0;
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
            if attached {
                AttachThreadInput(current_thread, fg_thread, 0);
            }
        } else {
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn parses_hex_colors() {
        assert_eq!(parse_hex_color("#101216"), Color(0x10, 0x12, 0x16, 255));
        assert_eq!(parse_hex_color("#abc"), Color(0xaa, 0xbb, 0xcc, 255));
        assert_eq!(parse_hex_color("invalid"), Color(0xf5, 0xf7, 0xfa, 255));
    }

    #[test]
    fn main_window_options_disables_native_drag_drop_and_respects_geometry() {
        let positioned = build_main_window_options(
            &RestoredGeometry {
                width: 1440,
                height: 900,
                x: Some(120),
                y: Some(80),
                center: true,
                maximized: false,
            },
            900,
            600,
            "#101216",
        );
        assert_eq!(positioned.label, MAIN_WINDOW_LABEL);
        assert_eq!(positioned.title, "Conflua");
        assert_eq!(positioned.width, 1440.0);
        assert_eq!(positioned.height, 900.0);
        assert_eq!(positioned.min_width, 900.0);
        assert_eq!(positioned.min_height, 600.0);
        assert!(positioned.resizable);
        assert!(!positioned.visible);
        assert!(
            positioned.disable_drag_drop_handler,
            "main window must disable Tauri native drag-drop handler so HTML5 drag-and-drop works"
        );
        assert_eq!(positioned.background_color, Color(0x10, 0x12, 0x16, 255));
        assert_eq!(positioned.position, Some((120.0, 80.0)));
        assert!(!positioned.center);

        let centered = build_main_window_options(
            &RestoredGeometry {
                width: 1200,
                height: 800,
                x: None,
                y: None,
                center: true,
                maximized: true,
            },
            900,
            600,
            "invalid",
        );
        assert!(centered.disable_drag_drop_handler);
        assert_eq!(centered.position, None);
        assert!(centered.center);
        assert_eq!(centered.background_color, Color(0xf5, 0xf7, 0xfa, 255));
    }

    #[test]
    fn tauri_conf_declares_no_static_windows_bypassing_builder() {
        let raw = include_str!("../tauri.conf.json");
        let parsed: Value = serde_json::from_str(raw).expect("valid desktop/tauri.conf.json");
        let windows = parsed
            .pointer("/app/windows")
            .and_then(Value::as_array)
            .expect("app.windows array in tauri.conf.json");
        assert!(
            windows.is_empty(),
            "windows must be created programmatically via WebviewWindowBuilder so .disable_drag_drop_handler() applies"
        );
    }
}
