use crate::dialog_paths::find_executable_in_path;
use serde::{Deserialize, Serialize};
use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use url::Url;

const AUTO_EDITOR_ORDER: &[&str] = &["vscode", "cursor", "windsurf"];
const VSCODE_FAMILY_BASENAMES: &[&str] = &[
    "code",
    "code-insiders",
    "codium",
    "vscodium",
    "cursor",
    "windsurf",
];
#[cfg(target_os = "linux")]
const LINUX_TERMINAL_CANDIDATES: &[&str] = &[
    "x-terminal-emulator",
    "gnome-terminal",
    "konsole",
    "xfce4-terminal",
    "xterm",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExternalEditorPreference {
    #[default]
    Auto,
    Vscode,
    Cursor,
    Windsurf,
    Custom,
}

impl ExternalEditorPreference {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Vscode => "vscode",
            Self::Cursor => "cursor",
            Self::Windsurf => "windsurf",
            Self::Custom => "custom",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceActionResult {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl WorkspaceActionResult {
    pub fn ok() -> Self {
        Self {
            status: "ok".to_string(),
            code: None,
            editor: None,
            message: None,
        }
    }

    pub fn ok_editor(editor: impl Into<String>) -> Self {
        Self {
            status: "ok".to_string(),
            code: None,
            editor: Some(editor.into()),
            message: None,
        }
    }

    pub fn err(status: impl Into<String>, code: impl Into<String>) -> Self {
        Self {
            status: status.into(),
            code: Some(code.into()),
            editor: None,
            message: None,
        }
    }

    pub fn err_with_detail(
        status: impl Into<String>,
        code: impl Into<String>,
        editor: Option<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            status: status.into(),
            code: Some(code.into()),
            editor,
            message: Some(message.into()),
        }
    }
}

/// Port implemented by `T14` to resolve room/channel/worktree paths from storage & Git.
pub trait WorkspaceDirectoryResolver: Send + Sync {
    fn resolve_workspace_directory(
        &self,
        room_id: &str,
        channel_id: Option<&str>,
    ) -> Result<PathBuf, WorkspaceActionResult>;

    fn resolve_git_worktree_directory(
        &self,
        room_id: &str,
        worktree_root_id: &str,
    ) -> Result<PathBuf, WorkspaceActionResult>;

    fn editor_preferences(&self) -> (ExternalEditorPreference, String) {
        (ExternalEditorPreference::Auto, String::new())
    }
}

#[derive(Debug, Default)]
pub struct UnavailableWorkspaceResolver;

impl WorkspaceDirectoryResolver for UnavailableWorkspaceResolver {
    fn resolve_workspace_directory(
        &self,
        _room_id: &str,
        _channel_id: Option<&str>,
    ) -> Result<PathBuf, WorkspaceActionResult> {
        Err(WorkspaceActionResult::err("error", "database_unavailable"))
    }

    fn resolve_git_worktree_directory(
        &self,
        _room_id: &str,
        _worktree_root_id: &str,
    ) -> Result<PathBuf, WorkspaceActionResult> {
        Err(WorkspaceActionResult::err("error", "database_unavailable"))
    }
}

/// Strictly validate an external URL to allow only `http`/`https` with no control characters.
pub fn validate_external_url(raw_url: &str) -> Result<String, WorkspaceActionResult> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| (c as u32) < 0x20 || c == '\x7f') {
        return Err(WorkspaceActionResult::err("invalid_request", "invalid_url"));
    }
    let parsed = Url::parse(trimmed)
        .map_err(|_| WorkspaceActionResult::err("invalid_request", "invalid_url"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(WorkspaceActionResult::err(
            "invalid_request",
            "unsupported_url_scheme",
        ));
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err(WorkspaceActionResult::err("invalid_request", "invalid_url"));
    }
    Ok(parsed.to_string())
}

/// Open a validated `http`/`https` URL in the OS default browser without invoking a shell.
pub fn open_external_url(raw_url: &str) -> WorkspaceActionResult {
    let normalized = match validate_external_url(raw_url) {
        Ok(u) => u,
        Err(err) => return err,
    };
    let res = spawn_open_url(&normalized);
    match res {
        Ok(()) => WorkspaceActionResult::ok(),
        Err(err) => {
            tracing::warn!("Failed to open external URL: {err}");
            WorkspaceActionResult::err("error", "open_failed")
        }
    }
}

fn spawn_open_url(normalized_url: &str) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        Command::new("/usr/bin/open")
            .arg(normalized_url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", normalized_url])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        Command::new("xdg-open")
            .arg(normalized_url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    }
}

pub fn is_valid_git_worktree_root_id(root_id: &str) -> bool {
    let Some(hex_part) = root_id.strip_prefix("worktree:") else {
        return false;
    };
    hex_part.len() == 12
        && hex_part
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn has_windows_drive_prefix(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn is_vscode_family_executable(executable: &str) -> bool {
    let raw_name = Path::new(executable)
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let stripped = raw_name
        .strip_suffix(".exe")
        .or_else(|| raw_name.strip_suffix(".cmd"))
        .or_else(|| raw_name.strip_suffix(".bat"))
        .unwrap_or(&raw_name);
    VSCODE_FAMILY_BASENAMES.contains(&stripped)
}

pub fn build_editor_command(
    executable: &str,
    root_dir: &Path,
    target_path: &Path,
    is_file_target: bool,
    editor_id: &str,
    line: Option<u32>,
    column: Option<u32>,
) -> Vec<String> {
    let is_vscode =
        AUTO_EDITOR_ORDER.contains(&editor_id) || is_vscode_family_executable(executable);
    if is_vscode && is_file_target {
        let mut goto = target_path.to_string_lossy().into_owned();
        if let Some(l) = line {
            if let Some(c) = column {
                goto = format!("{goto}:{l}:{c}");
            } else {
                goto = format!("{goto}:{l}");
            }
        }
        return vec![
            executable.to_string(),
            root_dir.to_string_lossy().into_owned(),
            "--goto".to_string(),
            goto,
        ];
    }
    vec![
        executable.to_string(),
        target_path.to_string_lossy().into_owned(),
    ]
}

pub fn resolve_root_target(
    channel_id: Option<&str>,
    root_id: Option<&str>,
) -> Result<(Option<String>, Option<String>), WorkspaceActionResult> {
    if let Some(raw_root) = root_id {
        let clean = raw_root.trim();
        if !clean.is_empty() {
            if clean == "main" {
                return Ok((None, None));
            }
            if let Some(rest) = clean.strip_prefix("channel:") {
                let parsed = rest.trim();
                if parsed.is_empty() {
                    return Err(WorkspaceActionResult::err(
                        "invalid_request",
                        "invalid_root",
                    ));
                }
                return Ok((Some(parsed.to_string()), None));
            }
            if clean.starts_with("worktree:") {
                if !is_valid_git_worktree_root_id(clean) {
                    return Err(WorkspaceActionResult::err(
                        "invalid_request",
                        "invalid_root",
                    ));
                }
                return Ok((None, Some(clean.to_string())));
            }
            return Err(WorkspaceActionResult::err(
                "invalid_request",
                "invalid_root",
            ));
        }
    }
    let normalized_channel = channel_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    Ok((normalized_channel, None))
}

/// Resolve and security-check a relative target path within `root_dir`.
pub fn resolve_target_path(
    root_dir: &Path,
    relative_path: Option<&str>,
) -> Result<(PathBuf, bool), WorkspaceActionResult> {
    let Some(raw) = relative_path else {
        return Ok((root_dir.to_path_buf(), false));
    };
    if raw.chars().any(|c| (c as u32) < 32 || c == '\x7f') {
        return Err(WorkspaceActionResult::err(
            "invalid_path",
            "invalid_relative_path",
        ));
    }
    if raw.trim().is_empty() {
        return Ok((root_dir.to_path_buf(), false));
    }
    if raw.starts_with('/') || raw.starts_with('\\') || has_windows_drive_prefix(raw) {
        return Err(WorkspaceActionResult::err(
            "invalid_path",
            "invalid_relative_path",
        ));
    }
    let normalized = raw.replace('\\', "/");
    let raw_parts: Vec<&str> = normalized.split('/').collect();
    if raw_parts.contains(&"..") {
        return Err(WorkspaceActionResult::err(
            "invalid_path",
            "invalid_relative_path",
        ));
    }
    let clean_parts: Vec<&str> = raw_parts
        .into_iter()
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if clean_parts.is_empty() {
        return Ok((root_dir.to_path_buf(), false));
    }

    let root_resolved = root_dir
        .canonicalize()
        .map_err(|_| WorkspaceActionResult::err("invalid_path", "invalid_relative_path"))?;
    let mut joined = root_resolved.clone();
    for part in clean_parts {
        joined.push(part);
    }
    if !joined.exists() {
        return Err(WorkspaceActionResult::err("missing_path", "file_not_found"));
    }
    let resolved = joined
        .canonicalize()
        .map_err(|_| WorkspaceActionResult::err("invalid_path", "invalid_relative_path"))?;
    if !resolved.starts_with(&root_resolved) {
        return Err(WorkspaceActionResult::err("invalid_path", "path_escape"));
    }
    let is_file = resolved.is_file();
    Ok((crate::strip_windows_verbatim_prefix(resolved), is_file))
}

fn expand_home_path(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(home) = env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(raw)
}

fn locate_known_editor(editor_id: &str) -> Option<String> {
    let cli_names: &[&str] = match (editor_id, std::env::consts::OS) {
        ("vscode", "windows") => &["code.cmd", "code", "Code.exe"],
        ("vscode", _) => &["code"],
        ("cursor", "windows") => &["cursor.cmd", "cursor", "Cursor.exe"],
        ("cursor", _) => &["cursor"],
        ("windsurf", "windows") => &["windsurf.cmd", "windsurf", "Windsurf.exe"],
        ("windsurf", _) => &["windsurf"],
        _ => &[],
    };
    for name in cli_names {
        if let Some(found) = find_executable_in_path(name) {
            return Some(found.to_string_lossy().into_owned());
        }
    }

    #[cfg(target_os = "macos")]
    {
        let candidates: &[&str] = match editor_id {
            "vscode" => &[
                "/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code",
                "~/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code",
            ],
            "cursor" => &[
                "/Applications/Cursor.app/Contents/Resources/app/bin/cursor",
                "~/Applications/Cursor.app/Contents/Resources/app/bin/cursor",
            ],
            "windsurf" => &[
                "/Applications/Windsurf.app/Contents/Resources/app/bin/windsurf",
                "~/Applications/Windsurf.app/Contents/Resources/app/bin/windsurf",
            ],
            _ => &[],
        };
        for raw in candidates {
            let p = expand_home_path(raw);
            if p.is_file() {
                return Some(p.to_string_lossy().into_owned());
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        let subpaths: &[(&str, &str)] = match editor_id {
            "vscode" => &[
                ("LOCALAPPDATA", r"Programs\Microsoft VS Code\Code.exe"),
                ("LOCALAPPDATA", r"Programs\Microsoft VS Code\bin\code.cmd"),
                ("ProgramFiles", r"Microsoft VS Code\Code.exe"),
                ("ProgramFiles", r"Microsoft VS Code\bin\code.cmd"),
                ("ProgramFiles(x86)", r"Microsoft VS Code\Code.exe"),
                ("ProgramFiles(x86)", r"Microsoft VS Code\bin\code.cmd"),
            ],
            "cursor" => &[
                ("LOCALAPPDATA", r"Programs\cursor\Cursor.exe"),
                (
                    "LOCALAPPDATA",
                    r"Programs\cursor\resources\app\bin\cursor.cmd",
                ),
                ("ProgramFiles", r"Cursor\Cursor.exe"),
                ("ProgramFiles", r"Cursor\resources\app\bin\cursor.cmd"),
            ],
            "windsurf" => &[
                ("LOCALAPPDATA", r"Programs\Windsurf\Windsurf.exe"),
                ("LOCALAPPDATA", r"Programs\Windsurf\bin\windsurf.cmd"),
                ("ProgramFiles", r"Windsurf\Windsurf.exe"),
                ("ProgramFiles", r"Windsurf\bin\windsurf.cmd"),
            ],
            _ => &[],
        };
        for (env_key, subpath) in subpaths {
            if let Some(base) = env::var_os(env_key).filter(|v| !v.is_empty()) {
                let candidate = PathBuf::from(base).join(subpath);
                if candidate.is_file() {
                    return Some(candidate.to_string_lossy().into_owned());
                }
            }
        }
    }

    None
}

fn resolve_editor_executable(
    preference: ExternalEditorPreference,
    custom_command: &str,
) -> Result<(String, String), WorkspaceActionResult> {
    if preference == ExternalEditorPreference::Custom {
        let cmd = custom_command.trim();
        if cmd.is_empty() || cmd.chars().any(|c| (c as u32) < 32) {
            return Err(WorkspaceActionResult::err_with_detail(
                "unsupported",
                "editor_unavailable",
                Some("custom".to_string()),
                "Custom external editor command is not configured.",
            ));
        }
        let expanded = expand_home_path(cmd);
        if expanded.is_file() {
            return Ok((
                "custom".to_string(),
                expanded.to_string_lossy().into_owned(),
            ));
        }
        if let Some(found) = find_executable_in_path(cmd) {
            return Ok(("custom".to_string(), found.to_string_lossy().into_owned()));
        }
        return Err(WorkspaceActionResult::err_with_detail(
            "unsupported",
            "editor_unavailable",
            Some("custom".to_string()),
            format!("Custom external editor executable not found: {cmd}"),
        ));
    }

    let candidates: &[&str] = match preference {
        ExternalEditorPreference::Auto => AUTO_EDITOR_ORDER,
        ExternalEditorPreference::Vscode => &["vscode"],
        ExternalEditorPreference::Cursor => &["cursor"],
        ExternalEditorPreference::Windsurf => &["windsurf"],
        ExternalEditorPreference::Custom => &["vscode"],
    };

    for &editor_id in candidates {
        if let Some(exe) = locate_known_editor(editor_id) {
            return Ok((editor_id.to_string(), exe));
        }
    }

    Err(WorkspaceActionResult::err_with_detail(
        "unsupported",
        "editor_unavailable",
        Some(preference.as_str().to_string()),
        format!(
            "No supported external editor executable was found (tried: {}). Install VS Code, Cursor, or Windsurf, or configure a custom editor command.",
            candidates.join(", ")
        ),
    ))
}

fn resolve_safe_directory(
    root_dir: &Path,
    target_path: &Path,
    is_file_target: bool,
) -> Result<PathBuf, WorkspaceActionResult> {
    let root_resolved = root_dir
        .canonicalize()
        .map_err(|_| WorkspaceActionResult::err("missing_path", "workspace_path_not_found"))?;
    if !root_resolved.is_dir() {
        return Err(WorkspaceActionResult::err(
            "missing_path",
            "workspace_path_not_found",
        ));
    }
    let candidate = if is_file_target {
        target_path
            .parent()
            .ok_or_else(|| WorkspaceActionResult::err("invalid_path", "path_escape"))?
    } else {
        target_path
    };
    if !candidate.exists() {
        return Err(WorkspaceActionResult::err("missing_path", "file_not_found"));
    }
    let resolved = candidate
        .canonicalize()
        .map_err(|_| WorkspaceActionResult::err("invalid_path", "invalid_relative_path"))?;
    if !resolved.is_dir() {
        return Err(WorkspaceActionResult::err(
            "invalid_path",
            "invalid_relative_path",
        ));
    }
    if !resolved.starts_with(&root_resolved) {
        return Err(WorkspaceActionResult::err("invalid_path", "path_escape"));
    }
    Ok(crate::strip_windows_verbatim_prefix(resolved))
}

/// Resolve the validated working directory for opening a terminal at a workspace target.
/// File targets fall back to their parent directory inside `root_dir`.
pub fn resolve_terminal_working_dir(
    root_dir: &Path,
    target_path: &Path,
    is_file_target: bool,
) -> Result<PathBuf, WorkspaceActionResult> {
    resolve_safe_directory(root_dir, target_path, is_file_target)
}

/// Build the exact Win32 `raw_arg` string passed to `explorer.exe` for revealing a file.
pub fn build_windows_explorer_select_raw_arg(
    target_path: &Path,
) -> Result<String, WorkspaceActionResult> {
    let cleaned = crate::strip_windows_verbatim_prefix(target_path.to_path_buf());
    let raw = cleaned.to_string_lossy();
    if raw.trim().is_empty() || raw.contains('"') || raw.chars().any(char::is_control) {
        return Err(WorkspaceActionResult::err(
            "invalid_path",
            "invalid_relative_path",
        ));
    }
    Ok(format!("/select,\"{raw}\""))
}

/// Build `/usr/bin/open` arguments for opening a directory or revealing a file in Finder.
pub fn build_macos_explorer_args(target_path: &Path, is_file_target: bool) -> Vec<String> {
    let cleaned = crate::strip_windows_verbatim_prefix(target_path.to_path_buf());
    let path_str = cleaned.to_string_lossy().into_owned();
    if is_file_target {
        vec!["-R".to_string(), path_str]
    } else {
        vec![path_str]
    }
}

/// Resolve the directory target passed to `xdg-open` on Linux.
/// File targets safely fall back to their parent directory inside `root_dir`.
pub fn resolve_linux_explorer_target(
    root_dir: &Path,
    target_path: &Path,
    is_file_target: bool,
) -> Result<PathBuf, WorkspaceActionResult> {
    resolve_safe_directory(root_dir, target_path, is_file_target)
}

/// Safely open registered room/channel/worktree directories in OS tools without shell injection.
pub struct DesktopWorkspaceActionService<R: WorkspaceDirectoryResolver> {
    resolver: R,
}

impl<R: WorkspaceDirectoryResolver> DesktopWorkspaceActionService<R> {
    pub fn new(resolver: R) -> Self {
        Self { resolver }
    }

    pub fn open_in_explorer(
        &self,
        room_id: &str,
        channel_id: Option<&str>,
        root_id: Option<&str>,
        relative_path: Option<&str>,
    ) -> WorkspaceActionResult {
        let (root_dir, target_path, is_file_target) =
            match self.resolve_workspace_target(room_id, channel_id, root_id, relative_path) {
                Ok(v) => v,
                Err(err) => return err,
            };
        let result = {
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                let _ = &root_dir;
                let mut cmd = Command::new("explorer.exe");
                if is_file_target {
                    let raw_arg = match build_windows_explorer_select_raw_arg(&target_path) {
                        Ok(arg) => arg,
                        Err(err) => return err,
                    };
                    cmd.raw_arg(raw_arg);
                } else {
                    cmd.arg(&target_path);
                }
                cmd.creation_flags(CREATE_NO_WINDOW).spawn()
            }
            #[cfg(target_os = "macos")]
            {
                let _ = &root_dir;
                Command::new("/usr/bin/open")
                    .args(build_macos_explorer_args(&target_path, is_file_target))
                    .spawn()
            }
            #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
            {
                let resolved_dir =
                    match resolve_linux_explorer_target(&root_dir, &target_path, is_file_target) {
                        Ok(dir) => dir,
                        Err(err) => return err,
                    };
                Command::new("xdg-open").arg(&resolved_dir).spawn()
            }
        };
        match result {
            Ok(_) => WorkspaceActionResult::ok(),
            Err(err) => {
                tracing::error!("Failed to open workspace target in explorer: {err}");
                WorkspaceActionResult::err("error", "open_failed")
            }
        }
    }

    pub fn open_in_terminal(
        &self,
        room_id: &str,
        channel_id: Option<&str>,
        root_id: Option<&str>,
        relative_path: Option<&str>,
    ) -> WorkspaceActionResult {
        let (root_dir, target_path, is_file_target) =
            match self.resolve_workspace_target(room_id, channel_id, root_id, relative_path) {
                Ok(v) => v,
                Err(err) => return err,
            };
        let resolved = match resolve_terminal_working_dir(&root_dir, &target_path, is_file_target) {
            Ok(dir) => dir,
            Err(err) => return err,
        };
        #[cfg(target_os = "macos")]
        {
            let mut cmd = Command::new("/usr/bin/open");
            cmd.args(["-a", "Terminal"]).arg(&resolved);
            conflua_domain::host_env::strip_host_terminal_env_from_command(
                &mut cmd,
                env::vars_os(),
            );
            match cmd.spawn() {
                Ok(_) => WorkspaceActionResult::ok(),
                Err(err) => {
                    tracing::error!("Failed to open workspace directory in terminal: {err}");
                    WorkspaceActionResult::err("error", "open_failed")
                }
            }
        }
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
            let candidates: &[(&[&str], &[&str], bool)] = &[
                (&["wt.exe"], &["-d"], false),
                (&["pwsh.exe", "pwsh"], &["-NoExit"], false),
                (&["powershell.exe"], &["-NoExit"], false),
                (&["cmd.exe"], &["/K"], true),
            ];
            for (names, args, allow_comspec) in candidates {
                let mut exe = names.iter().find_map(|name| find_executable_in_path(name));
                if exe.is_none() && *allow_comspec {
                    exe = env::var_os("COMSPEC").map(PathBuf::from);
                }
                if let Some(program) = exe {
                    let mut cmd = Command::new(program);
                    cmd.args(*args);
                    if args == &["-d"] {
                        cmd.arg(&resolved);
                    }
                    cmd.current_dir(&resolved)
                        .creation_flags(CREATE_NEW_CONSOLE);
                    conflua_domain::host_env::strip_host_terminal_env_from_command(
                        &mut cmd,
                        env::vars_os(),
                    );
                    return match cmd.spawn() {
                        Ok(_) => WorkspaceActionResult::ok(),
                        Err(err) => {
                            tracing::error!("Failed to open Windows terminal: {err}");
                            WorkspaceActionResult::err("error", "open_failed")
                        }
                    };
                }
            }
            WorkspaceActionResult::err("unsupported", "terminal_unavailable")
        }
        #[cfg(target_os = "linux")]
        {
            for candidate in LINUX_TERMINAL_CANDIDATES {
                if let Some(exe) = find_executable_in_path(candidate) {
                    let mut cmd = Command::new(exe);
                    cmd.current_dir(&resolved);
                    conflua_domain::host_env::strip_host_terminal_env_from_command(
                        &mut cmd,
                        env::vars_os(),
                    );
                    return match cmd.spawn() {
                        Ok(_) => WorkspaceActionResult::ok(),
                        Err(err) => {
                            tracing::error!("Failed to open Linux terminal: {err}");
                            WorkspaceActionResult::err("error", "open_failed")
                        }
                    };
                }
            }
            WorkspaceActionResult::err("unsupported", "terminal_unavailable")
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = resolved;
            WorkspaceActionResult::err("unsupported", "terminal_unavailable")
        }
    }

    pub fn open_in_editor(
        &self,
        room_id: &str,
        channel_id: Option<&str>,
        root_id: Option<&str>,
        relative_path: Option<&str>,
        line: Option<u32>,
        column: Option<u32>,
    ) -> WorkspaceActionResult {
        if line == Some(0) || column == Some(0) {
            return WorkspaceActionResult::err("invalid_request", "invalid_position");
        }
        let (root_dir, target_path, is_file_target) =
            match self.resolve_workspace_target(room_id, channel_id, root_id, relative_path) {
                Ok(v) => v,
                Err(err) => return err,
            };

        let (pref, custom_cmd) = self.resolver.editor_preferences();
        let (editor_id, executable) = match resolve_editor_executable(pref, &custom_cmd) {
            Ok(v) => v,
            Err(err) => return err,
        };

        let cmd_args = build_editor_command(
            &executable,
            &root_dir,
            &target_path,
            is_file_target,
            &editor_id,
            line,
            column,
        );
        let mut command = Command::new(&cmd_args[0]);
        command
            .args(&cmd_args[1..])
            .current_dir(&root_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        conflua_domain::host_env::strip_host_terminal_env_from_command(
            &mut command,
            env::vars_os(),
        );
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        match command.spawn() {
            Ok(_) => WorkspaceActionResult::ok_editor(editor_id),
            Err(err) => {
                tracing::error!("Failed to open workspace target in external editor: {err}");
                WorkspaceActionResult::err("error", "open_failed")
            }
        }
    }

    fn resolve_workspace_target(
        &self,
        room_id: &str,
        channel_id: Option<&str>,
        root_id: Option<&str>,
        relative_path: Option<&str>,
    ) -> Result<(PathBuf, PathBuf, bool), WorkspaceActionResult> {
        let (effective_channel, worktree_root_id) = resolve_root_target(channel_id, root_id)?;
        let root_dir = if let Some(wt_id) = worktree_root_id {
            let clean_room = room_id.trim();
            if clean_room.is_empty() {
                return Err(WorkspaceActionResult::err("not_found", "room_not_found"));
            }
            let dir = self
                .resolver
                .resolve_git_worktree_directory(clean_room, &wt_id)?;
            ensure_existing_dir(dir)?
        } else {
            self.resolve_existing_dir(room_id, effective_channel.as_deref())?
        };
        let (target_path, is_file_target) = resolve_target_path(&root_dir, relative_path)?;
        Ok((root_dir, target_path, is_file_target))
    }

    fn resolve_existing_dir(
        &self,
        room_id: &str,
        channel_id: Option<&str>,
    ) -> Result<PathBuf, WorkspaceActionResult> {
        let clean_room = room_id.trim();
        if clean_room.is_empty() {
            return Err(WorkspaceActionResult::err("not_found", "room_not_found"));
        }
        let clean_channel = channel_id.map(str::trim).filter(|s| !s.is_empty());
        let path = self
            .resolver
            .resolve_workspace_directory(clean_room, clean_channel)?;
        ensure_existing_dir(path)
    }
}

fn ensure_existing_dir(path: PathBuf) -> Result<PathBuf, WorkspaceActionResult> {
    let raw = path.to_string_lossy();
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err(WorkspaceActionResult::err(
            "missing_path",
            "workspace_path_not_found",
        ));
    }
    let resolved = path
        .canonicalize()
        .map_err(|_| WorkspaceActionResult::err("missing_path", "workspace_path_not_found"))?;
    if !resolved.is_dir() {
        return Err(WorkspaceActionResult::err(
            "missing_path",
            "workspace_path_not_found",
        ));
    }
    Ok(crate::strip_windows_verbatim_prefix(resolved))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn validate_external_url_allows_only_http_https_without_injection() {
        assert_eq!(
            validate_external_url("https://github.com/leoninew/conflua").unwrap(),
            "https://github.com/leoninew/conflua"
        );
        assert!(validate_external_url("http://127.0.0.1:8080/health").is_ok());

        for bad in [
            "",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,hi",
            "ftp://example.com/a",
            "https://example.com/a\nb",
            "https://example.com/a\0b",
            "not a url",
        ] {
            assert!(
                validate_external_url(bad).is_err(),
                "should reject: {bad:?}"
            );
        }
    }

    #[test]
    fn resolve_target_path_blocks_traversal_abs_and_symlink_escape() {
        let root = TempDir::new().expect("root");
        #[cfg(unix)]
        let outside = TempDir::new().expect("outside");
        let inside_file = root.path().join("src").join("main.rs");
        std::fs::create_dir_all(inside_file.parent().unwrap()).expect("mkdir");
        std::fs::write(&inside_file, "fn main() {}").expect("write");

        let (resolved, is_file) =
            resolve_target_path(root.path(), Some("src/main.rs")).expect("inside file");
        assert!(is_file);
        assert_eq!(
            resolved,
            crate::strip_windows_verbatim_prefix(inside_file.canonicalize().unwrap())
        );
        #[cfg(windows)]
        assert!(
            !resolved.to_string_lossy().starts_with(r"\\?\"),
            "resolved shell path should not keep Windows verbatim prefix: {resolved:?}"
        );

        for bad in [
            "../secret",
            "src/../../etc/passwd",
            "/etc/passwd",
            "\\Windows\\System32",
            "C:\\Windows",
            "src/main.rs\0.txt",
            "src/main\nrs",
            "src/main\x7frs",
        ] {
            assert!(
                resolve_target_path(root.path(), Some(bad)).is_err(),
                "should reject: {bad:?}"
            );
        }

        let missing_err = resolve_target_path(root.path(), Some("src/missing.rs")).unwrap_err();
        assert_eq!(missing_err.status, "missing_path");
        assert_eq!(missing_err.code.as_deref(), Some("file_not_found"));

        #[cfg(unix)]
        {
            let secret = outside.path().join("secret.txt");
            std::fs::write(&secret, "top-secret").expect("write");
            let link = root.path().join("escape.txt");
            std::os::unix::fs::symlink(&secret, &link).expect("symlink");
            let err = resolve_target_path(root.path(), Some("escape.txt")).unwrap_err();
            assert_eq!(err.code.as_deref(), Some("path_escape"));
        }
    }

    #[test]
    fn root_target_and_editor_command_match_python_contract() {
        assert_eq!(
            resolve_root_target(Some("ch1"), Some("main")).unwrap(),
            (None, None)
        );
        assert_eq!(
            resolve_root_target(None, Some("channel:ch2")).unwrap(),
            (Some("ch2".to_string()), None)
        );
        assert_eq!(
            resolve_root_target(None, Some("worktree:0123456789ab")).unwrap(),
            (None, Some("worktree:0123456789ab".to_string()))
        );
        assert!(resolve_root_target(None, Some("worktree:BAD")).is_err());
        assert!(resolve_root_target(None, Some("unknown:x")).is_err());

        let cmd = build_editor_command(
            "/usr/local/bin/code",
            Path::new("/repo"),
            Path::new("/repo/src/lib.rs"),
            true,
            "vscode",
            Some(12),
            Some(4),
        );
        assert_eq!(
            cmd,
            vec![
                "/usr/local/bin/code",
                "/repo",
                "--goto",
                "/repo/src/lib.rs:12:4"
            ]
        );
    }

    struct MultiRootStubResolver {
        main_dir: PathBuf,
        channel_dir: PathBuf,
        worktree_dir: PathBuf,
    }

    impl WorkspaceDirectoryResolver for MultiRootStubResolver {
        fn resolve_workspace_directory(
            &self,
            room_id: &str,
            channel_id: Option<&str>,
        ) -> Result<PathBuf, WorkspaceActionResult> {
            if room_id != "r1" {
                return Err(WorkspaceActionResult::err("not_found", "room_not_found"));
            }
            match channel_id {
                None => Ok(self.main_dir.clone()),
                Some("ch1") => Ok(self.channel_dir.clone()),
                Some(_) => Err(WorkspaceActionResult::err("not_found", "channel_not_found")),
            }
        }

        fn resolve_git_worktree_directory(
            &self,
            room_id: &str,
            worktree_root_id: &str,
        ) -> Result<PathBuf, WorkspaceActionResult> {
            if room_id == "r1" && worktree_root_id == "worktree:0123456789ab" {
                Ok(self.worktree_dir.clone())
            } else {
                Err(WorkspaceActionResult::err(
                    "not_found",
                    "workspace_root_not_found",
                ))
            }
        }
    }

    #[test]
    fn windows_explorer_select_raw_arg_formats_and_rejects_unsafe_paths() {
        assert_eq!(
            build_windows_explorer_select_raw_arg(Path::new(r"C:\项目\my repo\src\file (1).rs"))
                .unwrap(),
            r#"/select,"C:\项目\my repo\src\file (1).rs""#
        );

        #[cfg(windows)]
        assert_eq!(
            build_windows_explorer_select_raw_arg(Path::new(r"\\?\C:\repo\src\main.rs")).unwrap(),
            r#"/select,"C:\repo\src\main.rs""#
        );

        for bad in [
            "",
            "   ",
            r#"C:\repo\"evil".rs"#,
            "C:\\repo\\bad\0file.rs",
            "C:\\repo\\bad\nfile.rs",
            "C:\\repo\\bad\x7ffile.rs",
        ] {
            let err = build_windows_explorer_select_raw_arg(Path::new(bad)).unwrap_err();
            assert_eq!(err.status, "invalid_path");
            assert_eq!(err.code.as_deref(), Some("invalid_relative_path"));
        }
    }

    #[test]
    fn macos_explorer_args_switches_between_reveal_and_directory_open() {
        assert_eq!(
            build_macos_explorer_args(Path::new("/repo/src/main.rs"), true),
            vec!["-R", "/repo/src/main.rs"]
        );
        assert_eq!(
            build_macos_explorer_args(Path::new("/repo/src"), false),
            vec!["/repo/src"]
        );
    }

    #[test]
    fn terminal_and_linux_explorer_resolve_safe_directory_inside_root() {
        let root = TempDir::new().expect("root");
        let outside = TempDir::new().expect("outside");
        let root_file = root.path().join("README.md");
        let subdir = root.path().join("src").join("nested");
        let sub_file = subdir.join("lib.rs");
        let outside_file = outside.path().join("secret.txt");
        std::fs::create_dir_all(&subdir).expect("mkdir");
        std::fs::write(&root_file, "# root").expect("write root file");
        std::fs::write(&sub_file, "pub fn ok() {}").expect("write sub file");
        std::fs::write(&outside_file, "secret").expect("write outside file");

        let clean_root = crate::strip_windows_verbatim_prefix(root.path().canonicalize().unwrap());
        let clean_subdir = crate::strip_windows_verbatim_prefix(subdir.canonicalize().unwrap());

        assert_eq!(
            resolve_terminal_working_dir(root.path(), &sub_file, true).unwrap(),
            clean_subdir
        );
        assert_eq!(
            resolve_terminal_working_dir(root.path(), &root_file, true).unwrap(),
            clean_root
        );
        assert_eq!(
            resolve_terminal_working_dir(root.path(), &subdir, false).unwrap(),
            clean_subdir
        );
        assert_eq!(
            resolve_linux_explorer_target(root.path(), &sub_file, true).unwrap(),
            clean_subdir
        );
        assert_eq!(
            resolve_linux_explorer_target(root.path(), &subdir, false).unwrap(),
            clean_subdir
        );

        let escape_err =
            resolve_terminal_working_dir(root.path(), &outside_file, true).unwrap_err();
        assert_eq!(escape_err.status, "invalid_path");
        assert_eq!(escape_err.code.as_deref(), Some("path_escape"));

        let linux_escape_err =
            resolve_linux_explorer_target(root.path(), &outside_file, true).unwrap_err();
        assert_eq!(linux_escape_err.status, "invalid_path");
        assert_eq!(linux_escape_err.code.as_deref(), Some("path_escape"));

        let missing_err =
            resolve_terminal_working_dir(root.path(), &root.path().join("missing"), false)
                .unwrap_err();
        assert_eq!(missing_err.status, "missing_path");
        assert_eq!(missing_err.code.as_deref(), Some("file_not_found"));
    }

    #[test]
    fn workspace_action_service_resolves_multi_root_and_blocks_sandbox_escapes() {
        let main_dir = TempDir::new().expect("main");
        let channel_dir = TempDir::new().expect("channel");
        let worktree_dir = TempDir::new().expect("worktree");
        let main_file = main_dir.path().join("README.md");
        let ch_subdir = channel_dir.path().join("docs");
        let wt_file = worktree_dir.path().join("src").join("main.rs");
        std::fs::write(&main_file, "main").expect("write main");
        std::fs::create_dir_all(&ch_subdir).expect("mkdir ch");
        std::fs::create_dir_all(wt_file.parent().unwrap()).expect("mkdir wt");
        std::fs::write(&wt_file, "fn main() {}").expect("write wt");

        let service = DesktopWorkspaceActionService::new(MultiRootStubResolver {
            main_dir: main_dir.path().to_path_buf(),
            channel_dir: channel_dir.path().to_path_buf(),
            worktree_dir: worktree_dir.path().to_path_buf(),
        });

        // main root overrides channel_id
        let (root, target, is_file) = service
            .resolve_workspace_target("r1", Some("ch1"), Some("main"), Some("README.md"))
            .expect("main file");
        assert_eq!(
            root,
            crate::strip_windows_verbatim_prefix(main_dir.path().canonicalize().unwrap())
        );
        assert_eq!(
            target,
            crate::strip_windows_verbatim_prefix(main_file.canonicalize().unwrap())
        );
        assert!(is_file);

        // channel:<id>
        let (root, target, is_file) = service
            .resolve_workspace_target("r1", None, Some("channel:ch1"), Some("docs"))
            .expect("channel dir");
        assert_eq!(
            root,
            crate::strip_windows_verbatim_prefix(channel_dir.path().canonicalize().unwrap())
        );
        assert_eq!(
            target,
            crate::strip_windows_verbatim_prefix(ch_subdir.canonicalize().unwrap())
        );
        assert!(!is_file);

        // worktree:<12hex>
        let (root, target, is_file) = service
            .resolve_workspace_target(
                "r1",
                Some("ch1"),
                Some("worktree:0123456789ab"),
                Some("src/main.rs"),
            )
            .expect("worktree file");
        assert_eq!(
            root,
            crate::strip_windows_verbatim_prefix(worktree_dir.path().canonicalize().unwrap())
        );
        assert_eq!(
            target,
            crate::strip_windows_verbatim_prefix(wt_file.canonicalize().unwrap())
        );
        assert!(is_file);

        // omitted relative_path resolves to root dir
        let (root, target, is_file) = service
            .resolve_workspace_target("r1", None, None, None)
            .expect("default root");
        assert_eq!(root, target);
        assert!(!is_file);

        // empty room_id rejected even for worktree root
        let empty_room = service.open_in_explorer("   ", None, Some("worktree:0123456789ab"), None);
        assert_eq!(empty_room.status, "not_found");
        assert_eq!(empty_room.code.as_deref(), Some("room_not_found"));

        // invalid roots / path errors fail cleanly without spawning any external process
        for (root_id, rel, expected_status, expected_code) in [
            (Some("unknown:x"), None, "invalid_request", "invalid_root"),
            (
                Some("worktree:BAD"),
                None,
                "invalid_request",
                "invalid_root",
            ),
            (Some("channel:   "), None, "invalid_request", "invalid_root"),
            (
                Some("main"),
                Some("../secret"),
                "invalid_path",
                "invalid_relative_path",
            ),
            (
                Some("main"),
                Some("/etc/passwd"),
                "invalid_path",
                "invalid_relative_path",
            ),
            (
                Some("main"),
                Some("src/bad\0.rs"),
                "invalid_path",
                "invalid_relative_path",
            ),
            (
                Some("worktree:0123456789ab"),
                Some("src/missing.rs"),
                "missing_path",
                "file_not_found",
            ),
        ] {
            let exp_res = service.open_in_explorer("r1", Some("ch1"), root_id, rel);
            assert_eq!(
                exp_res.status, expected_status,
                "explorer {root_id:?} {rel:?}"
            );
            assert_eq!(
                exp_res.code.as_deref(),
                Some(expected_code),
                "explorer {root_id:?} {rel:?}"
            );

            let term_res = service.open_in_terminal("r1", Some("ch1"), root_id, rel);
            assert_eq!(
                term_res.status, expected_status,
                "terminal {root_id:?} {rel:?}"
            );
            assert_eq!(
                term_res.code.as_deref(),
                Some(expected_code),
                "terminal {root_id:?} {rel:?}"
            );
        }

        #[cfg(unix)]
        {
            let outside = TempDir::new().expect("outside");
            let secret = outside.path().join("secret.txt");
            std::fs::write(&secret, "top-secret").expect("write secret");
            let link = main_dir.path().join("escape.txt");
            std::os::unix::fs::symlink(&secret, &link).expect("symlink");

            let exp_res = service.open_in_explorer("r1", None, Some("main"), Some("escape.txt"));
            assert_eq!(exp_res.status, "invalid_path");
            assert_eq!(exp_res.code.as_deref(), Some("path_escape"));

            let term_res = service.open_in_terminal("r1", None, Some("main"), Some("escape.txt"));
            assert_eq!(term_res.status, "invalid_path");
            assert_eq!(term_res.code.as_deref(), Some("path_escape"));
        }
    }
}
