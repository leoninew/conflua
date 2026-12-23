use crate::messages::{Locale, NativeMessages};

#[cfg(any(target_os = "macos", test))]
const OSASCRIPT_BIN: &str = "/usr/bin/osascript";

#[cfg(any(target_os = "macos", test))]
const OSASCRIPT_ERROR_SCRIPT: &str = r#"on run argv
    set dialogTitle to item 1 of argv
    set dialogMessage to item 2 of argv
    set okLabel to item 3 of argv
    display alert dialogTitle message dialogMessage as critical buttons {okLabel} default button okLabel
end run"#;

#[cfg(any(target_os = "macos", test))]
const OSASCRIPT_CONFIRM_SCRIPT: &str = r#"on run argv
    set dialogTitle to item 1 of argv
    set dialogMessage to item 2 of argv
    set cancelLabel to item 3 of argv
    set okLabel to item 4 of argv
    try
        set response to display alert dialogTitle message dialogMessage as informational buttons {cancelLabel, okLabel} default button okLabel cancel button cancelLabel
        if button returned of response is okLabel then
            return "ok"
        end if
        return "cancel"
    on error number -128
        return "cancel"
    end try
end run"#;

#[cfg(any(target_os = "macos", test))]
fn non_empty_label<'a>(label: &'a str, fallback: &'a str) -> &'a str {
    if label.trim().is_empty() {
        fallback
    } else {
        label
    }
}

#[cfg(any(target_os = "macos", test))]
fn build_error_alert_args(title: &str, message: &str, ok_label: &str) -> Vec<String> {
    vec![
        "-e".to_string(),
        OSASCRIPT_ERROR_SCRIPT.to_string(),
        "--".to_string(),
        title.to_string(),
        message.to_string(),
        non_empty_label(ok_label, "OK").to_string(),
    ]
}

#[cfg(any(target_os = "macos", test))]
fn build_confirm_alert_args(
    title: &str,
    message: &str,
    ok_label: &str,
    cancel_label: &str,
) -> Vec<String> {
    let ok = non_empty_label(ok_label, "OK");
    let cancel = non_empty_label(cancel_label, "Cancel");
    vec![
        "-e".to_string(),
        OSASCRIPT_CONFIRM_SCRIPT.to_string(),
        "--".to_string(),
        title.to_string(),
        message.to_string(),
        cancel.to_string(),
        ok.to_string(),
    ]
}

#[cfg(any(target_os = "macos", test))]
fn parse_osascript_confirm_output(success: bool, stdout: &str) -> bool {
    success && stdout.trim() == "ok"
}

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
    let msgs = NativeMessages::defaults(Locale::detect_system());
    show_error_dialog_with_label(title, message, &msgs.dialog_ok);
}

pub fn show_error_dialog_with_label(title: &str, message: &str, ok_label: &str) {
    eprintln!("[{title}] {message}");
    #[cfg(windows)]
    {
        let _ = ok_label;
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
    #[cfg(target_os = "macos")]
    {
        let args = build_error_alert_args(title, message, ok_label);
        match std::process::Command::new(OSASCRIPT_BIN)
            .args(&args)
            .output()
        {
            Ok(output) if !output.status.success() => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                if !stderr.trim().is_empty() {
                    eprintln!(
                        "warning: macOS error dialog exited abnormally: {}",
                        stderr.trim()
                    );
                }
            }
            Err(err) => {
                eprintln!("warning: failed to invoke {OSASCRIPT_BIN} for error dialog: {err}");
            }
            Ok(_) => {}
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = ok_label;
    }
}

pub fn show_confirm_dialog_with_labels(
    title: &str,
    message: &str,
    ok_label: &str,
    cancel_label: &str,
) -> bool {
    #[cfg(windows)]
    {
        let _ = (ok_label, cancel_label);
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
    #[cfg(target_os = "macos")]
    {
        let args = build_confirm_alert_args(title, message, ok_label, cancel_label);
        match std::process::Command::new(OSASCRIPT_BIN)
            .args(&args)
            .output()
        {
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    if !stderr.trim().is_empty() {
                        eprintln!(
                            "warning: macOS confirm dialog exited abnormally: {}",
                            stderr.trim()
                        );
                    }
                }
                parse_osascript_confirm_output(output.status.success(), &stdout)
            }
            Err(err) => {
                eprintln!("warning: failed to invoke {OSASCRIPT_BIN} for confirm dialog: {err}");
                false
            }
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (ok_label, cancel_label);
        eprintln!("[{title}] {message} (unsupported platform confirm fallback returns false)");
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_injection_safe_osascript_args_for_error_and_confirm_dialogs() {
        let hostile_title = "-weird \"title\" \\ $(id)";
        let hostile_message = "line1\nline2 \"quoted\" 'single' `whoami`";

        let err_args = build_error_alert_args(hostile_title, hostile_message, "确定");
        assert_eq!(err_args[0], "-e");
        assert_eq!(err_args[1], OSASCRIPT_ERROR_SCRIPT);
        assert_eq!(err_args[2], "--");
        assert_eq!(err_args[3], hostile_title);
        assert_eq!(err_args[4], hostile_message);
        assert_eq!(err_args[5], "确定");
        assert!(!err_args[1].contains(hostile_title));
        assert!(!err_args[1].contains(hostile_message));

        let confirm_args = build_confirm_alert_args(hostile_title, hostile_message, " ", "");
        assert_eq!(confirm_args[0], "-e");
        assert_eq!(confirm_args[1], OSASCRIPT_CONFIRM_SCRIPT);
        assert_eq!(confirm_args[2], "--");
        assert_eq!(confirm_args[3], hostile_title);
        assert_eq!(confirm_args[4], hostile_message);
        assert_eq!(confirm_args[5], "Cancel");
        assert_eq!(confirm_args[6], "OK");
        assert!(!confirm_args[1].contains(hostile_title));
        assert!(!confirm_args[1].contains(hostile_message));
    }

    #[test]
    fn parses_osascript_confirm_result_strictly() {
        assert!(parse_osascript_confirm_output(true, "ok\n"));
        assert!(parse_osascript_confirm_output(true, " ok "));
        assert!(!parse_osascript_confirm_output(true, "cancel\n"));
        assert!(!parse_osascript_confirm_output(true, ""));
        assert!(!parse_osascript_confirm_output(false, "ok\n"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn osascript_scripts_compile_cleanly_without_showing_dialogs() {
        for script in [OSASCRIPT_ERROR_SCRIPT, OSASCRIPT_CONFIRM_SCRIPT] {
            let output = std::process::Command::new("/usr/bin/osacompile")
                .args(["-o", "/dev/null", "-e", script])
                .output()
                .expect("osacompile must execute on macOS");
            assert!(
                output.status.success(),
                "osacompile failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}
