use std::sync::atomic::{AtomicBool, Ordering};
use tauri::window::Color;
use tauri::{AppHandle, Manager, WebviewWindow};

pub const MAIN_WINDOW_LABEL: &str = "main";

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
    fn main_window_builder_disables_native_drag_drop_handler() {
        let main_rs = include_str!("main.rs");
        let code_lines: String = main_rs
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");

        let marker = "WebviewWindowBuilder::new(";
        let start = code_lines
            .find(marker)
            .expect("main.rs must construct the main window via WebviewWindowBuilder::new");
        assert!(
            !code_lines[start + marker.len()..].contains(marker),
            "unexpected extra WebviewWindowBuilder::new call; ensure every webview window disables the native drag-drop handler"
        );
        let builder_end = code_lines[start..]
            .find("builder.build()?")
            .map(|offset| start + offset)
            .expect("expected builder.build()? after WebviewWindowBuilder::new");
        let builder_section = &code_lines[start..builder_end];

        assert!(
            builder_section.contains(".disable_drag_drop_handler()"),
            "WebviewWindowBuilder must call .disable_drag_drop_handler() so HTML5 drag-and-drop and file drops work on Windows WebView2 and macOS WKWebView"
        );
        assert!(
            !builder_section.contains(".drag_and_drop(false)"),
            "must not disable window-level drag_and_drop on Windows"
        );
        assert!(
            !code_lines.contains("DragDropEvent"),
            "shell does not consume Tauri native DragDropEvent"
        );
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
