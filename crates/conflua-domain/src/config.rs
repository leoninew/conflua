use std::path::{Path, PathBuf};

/// Resolved base directories used by Conflua runtime components.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub user_root: PathBuf,
    pub env_file: PathBuf,
    pub logs_dir: PathBuf,
    pub webview_data_dir: PathBuf,
    pub data_dir: PathBuf,
    pub chats_dir: PathBuf,
}

impl AppPaths {
    pub fn from_user_root(user_root: PathBuf) -> Self {
        let env_file = user_root.join(".env");
        let logs_dir = user_root.join("logs");
        let webview_data_dir = user_root.join("desktop").join("webview");
        let data_dir = user_root.join("data");
        let chats_dir = user_root.join("chats");
        Self {
            user_root,
            env_file,
            logs_dir,
            webview_data_dir,
            data_dir,
            chats_dir,
        }
    }
}

/// Resolve user home directory from platform environment variables.
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                let drive = std::env::var_os("HOMEDRIVE")?;
                let path = std::env::var_os("HOMEPATH")?;
                let mut combined = PathBuf::from(drive);
                combined.push(path);
                Some(combined)
            })
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
}

/// Default Conflua user data root (`~/.conflua`).
pub fn default_user_data_root() -> Option<PathBuf> {
    home_dir().map(|home| home.join(".conflua"))
}

/// Resolve a possibly relative path (with optional leading `~`) against `root`.
pub fn resolve_path(path: &Path, root: &Path) -> PathBuf {
    if let Ok(stripped) = path.strip_prefix("~") {
        if let Some(home) = home_dir() {
            return home.join(stripped);
        }
    }
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_path_handles_absolute_and_relative() {
        let root = Path::new("/tmp/conflua-root");
        assert_eq!(
            resolve_path(Path::new("./data/conflua.db"), root),
            PathBuf::from("/tmp/conflua-root/./data/conflua.db")
        );
        assert_eq!(
            resolve_path(Path::new("/var/lib/conflua.db"), root),
            PathBuf::from("/var/lib/conflua.db")
        );
    }

    #[test]
    fn app_paths_derives_standard_layout() {
        let paths = AppPaths::from_user_root(PathBuf::from("/home/u/.conflua"));
        assert_eq!(paths.env_file, PathBuf::from("/home/u/.conflua/.env"));
        assert_eq!(paths.logs_dir, PathBuf::from("/home/u/.conflua/logs"));
        assert_eq!(
            paths.webview_data_dir,
            PathBuf::from("/home/u/.conflua/desktop/webview")
        );
        assert_eq!(paths.data_dir, PathBuf::from("/home/u/.conflua/data"));
        assert_eq!(paths.chats_dir, PathBuf::from("/home/u/.conflua/chats"));
    }
}
