use std::env;
use std::path::{Path, PathBuf};

fn home_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(profile) = env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            return PathBuf::from(profile);
        }
        if let (Some(drive), Some(path)) = (env::var_os("HOMEDRIVE"), env::var_os("HOMEPATH")) {
            let mut combined = PathBuf::from(drive);
            combined.push(path);
            return combined;
        }
    }
    if let Some(home) = env::var_os("HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home);
    }
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn expand_tilde(text: &str) -> PathBuf {
    if text == "~" {
        return home_dir();
    }
    if let Some(rest) = text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\")) {
        return home_dir().join(rest);
    }
    PathBuf::from(text)
}

/// Locate an executable on `PATH`, optionally honoring Windows `PATHEXT`.
pub(crate) fn find_executable_in_path(command: &str) -> Option<PathBuf> {
    let trimmed = command.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    let path_var = env::var_os("PATH")?;
    let dirs = env::split_paths(&path_var);

    #[cfg(windows)]
    let extensions: Vec<String> = {
        let has_ext = Path::new(trimmed).extension().is_some();
        if has_ext {
            vec![String::new()]
        } else {
            let raw = env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string());
            let mut list: Vec<String> = raw
                .split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect();
            list.push(String::new());
            list
        }
    };

    for dir in dirs {
        #[cfg(windows)]
        {
            for ext in &extensions {
                let candidate = dir.join(format!("{trimmed}{ext}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        #[cfg(not(windows))]
        {
            let candidate = dir.join(trimmed);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111 != 0),
        Err(_) => false,
    }
}

/// Resolve a safe existing initial directory for native folder/file picker dialogs.
pub fn resolve_initial_directory(raw_path: &str, resolve_command: bool) -> String {
    let mut text = raw_path.trim();
    if text.len() >= 2 {
        let bytes = text.as_bytes();
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' || first == b'\'') && first == last {
            text = text[1..text.len() - 1].trim();
        }
    }
    let home = home_dir();
    if text.is_empty() || text.contains('\0') {
        return home.to_string_lossy().into_owned();
    }

    let mut effective = text.to_string();
    if resolve_command
        && !effective.contains('/')
        && !effective.contains('\\')
        && !Path::new(&effective).is_absolute()
    {
        if let Some(command_path) = find_executable_in_path(&effective) {
            if let Some(parent) = command_path.parent() {
                effective = parent.to_string_lossy().into_owned();
            }
        }
    }

    let candidate = expand_tilde(&effective);
    for directory in candidate.ancestors() {
        if directory.is_dir() {
            return directory.to_string_lossy().into_owned();
        }
    }
    home.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn resolve_initial_directory_walks_up_to_existing_dir() {
        let tmp = TempDir::new().expect("tempdir");
        let existing = tmp.path().join("a").join("b");
        std::fs::create_dir_all(&existing).expect("mkdir");
        let nested_missing = existing.join("missing").join("leaf.txt");

        assert_eq!(
            resolve_initial_directory(&nested_missing.to_string_lossy(), false),
            existing.to_string_lossy()
        );
    }

    #[test]
    fn resolve_initial_directory_strips_matching_quotes_and_rejects_nul() {
        let tmp = TempDir::new().expect("tempdir");
        let quoted = format!("\"{}\"", tmp.path().display());
        assert_eq!(
            resolve_initial_directory(&quoted, false),
            tmp.path().to_string_lossy()
        );

        let with_nul = format!("{}\0bad", tmp.path().display());
        let resolved = resolve_initial_directory(&with_nul, false);
        assert_eq!(resolved, home_dir().to_string_lossy());
    }
}
