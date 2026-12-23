#[cfg(windows)]
fn to_wide_null(text: &str) -> Vec<u16> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn show_error_dialog(title: &str, message: &str) {
    eprintln!("[{title}] {message}");
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            MessageBoxW, MB_ICONERROR, MB_OK, MB_TOPMOST,
        };
        let wide_title = to_wide_null(title);
        let wide_msg = to_wide_null(message);
        // SAFETY: Both strings are valid NUL-terminated UTF-16 buffers.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                wide_msg.as_ptr(),
                wide_title.as_ptr(),
                MB_OK | MB_ICONERROR | MB_TOPMOST,
            );
        }
    }
}

pub fn show_confirm_dialog(title: &str, message: &str) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            MessageBoxW, IDOK, MB_ICONQUESTION, MB_OKCANCEL, MB_TOPMOST,
        };
        let wide_title = to_wide_null(title);
        let wide_msg = to_wide_null(message);
        // SAFETY: Both strings are valid NUL-terminated UTF-16 buffers.
        let result = unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                wide_msg.as_ptr(),
                wide_title.as_ptr(),
                MB_OKCANCEL | MB_ICONQUESTION | MB_TOPMOST,
            )
        };
        result == IDOK
    }
    #[cfg(not(windows))]
    {
        eprintln!("[{title}] {message} (non-Windows confirm fallback returns false)");
        false
    }
}
