use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

/// 20 MiB max log file size before rotation (matches `src/conflua/logging.yaml`).
pub const DEFAULT_LOG_MAX_BYTES: u64 = 20 * 1024 * 1024;

/// Retain up to 5 rotated backups (`conflua.log.1` .. `conflua.log.5`).
pub const DEFAULT_LOG_BACKUP_COUNT: usize = 5;

/// Default log level filter for `desktop-host` file logging when `RUST_LOG` is unset.
pub const DEFAULT_DESKTOP_HOST_FILE_FILTER: &str =
    "info,sqlx=warn,hyper=warn,hyper_util=warn,h2=warn,reqwest=warn,rustls=warn,tokio_tungstenite=warn,tungstenite=warn";

fn backup_path(base: &Path, index: usize) -> PathBuf {
    let mut name: OsString = base.as_os_str().to_os_string();
    name.push(format!(".{index}"));
    PathBuf::from(name)
}

struct RotatingFileState {
    path: PathBuf,
    max_bytes: u64,
    backup_count: usize,
    file: Option<File>,
    current_size: u64,
}

impl RotatingFileState {
    fn open_append(path: &Path) -> io::Result<(File, u64)> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        let size = file.metadata().map(|m| m.len()).unwrap_or(0);
        Ok((file, size))
    }

    fn new(path: PathBuf, max_bytes: u64, backup_count: usize) -> io::Result<Self> {
        let (file, current_size) = Self::open_append(&path)?;
        Ok(Self {
            path,
            max_bytes,
            backup_count,
            file: Some(file),
            current_size,
        })
    }

    fn rotate(&mut self) -> io::Result<()> {
        // Close active handle before renaming (required on Windows).
        self.file = None;
        if self.backup_count > 0 {
            let oldest = backup_path(&self.path, self.backup_count);
            let _ = fs::remove_file(&oldest);
            for idx in (1..self.backup_count).rev() {
                let src = backup_path(&self.path, idx);
                let dst = backup_path(&self.path, idx + 1);
                if src.exists() {
                    let _ = fs::remove_file(&dst);
                    let _ = fs::rename(&src, &dst);
                }
            }
            let first = backup_path(&self.path, 1);
            if self.path.exists() {
                let _ = fs::remove_file(&first);
                let _ = fs::rename(&self.path, &first);
            }
        }
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&self.path)
            .or_else(|_| {
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&self.path)
            })?;
        self.current_size = file.metadata().map(|m| m.len()).unwrap_or(0);
        self.file = Some(file);
        Ok(())
    }

    fn write_record(&mut self, bytes: &[u8]) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        if self.file.is_none() {
            let (file, size) = Self::open_append(&self.path)?;
            self.file = Some(file);
            self.current_size = size;
        }
        if self.max_bytes > 0
            && self.current_size > 0
            && self.current_size.saturating_add(bytes.len() as u64) > self.max_bytes
        {
            if let Err(err) = self.rotate() {
                // If rotation fails transiently, fall back to appending so logs are not dropped.
                if self.file.is_none() {
                    let (file, size) = Self::open_append(&self.path).map_err(|_| err)?;
                    self.file = Some(file);
                    self.current_size = size;
                }
            }
        }
        let file = self
            .file
            .as_mut()
            .ok_or_else(|| io::Error::other("log file handle unavailable"))?;
        file.write_all(bytes)?;
        file.flush()?;
        self.current_size = self.current_size.saturating_add(bytes.len() as u64);
        Ok(())
    }
}

/// Thread-safe append-and-rotate file writer implementing `tracing_subscriber::fmt::MakeWriter`.
#[derive(Clone)]
pub struct RotatingFileWriter {
    state: Arc<Mutex<RotatingFileState>>,
}

impl RotatingFileWriter {
    pub fn new(path: impl Into<PathBuf>, max_bytes: u64, backup_count: usize) -> io::Result<Self> {
        let state = RotatingFileState::new(path.into(), max_bytes, backup_count)?;
        Ok(Self {
            state: Arc::new(Mutex::new(state)),
        })
    }
}

pub struct RotatingFileGuard {
    state: Arc<Mutex<RotatingFileState>>,
    buf: Vec<u8>,
}

impl RotatingFileGuard {
    fn commit(&mut self) -> io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let res = guard.write_record(&self.buf);
        self.buf.clear();
        res
    }
}

impl Write for RotatingFileGuard {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.commit()
    }
}

impl Drop for RotatingFileGuard {
    fn drop(&mut self) {
        let _ = self.commit();
    }
}

impl<'a> MakeWriter<'a> for RotatingFileWriter {
    type Writer = RotatingFileGuard;

    fn make_writer(&'a self) -> Self::Writer {
        RotatingFileGuard {
            state: Arc::clone(&self.state),
            buf: Vec::with_capacity(256),
        }
    }
}

/// Configure stderr-only tracing for normal CLI and stdio MCP subcommands (keeps stdout pure).
pub fn init_stderr_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

/// Build the tracing subscriber for `desktop-host`:
/// - Writes INFO+ (or `file_filter`) logs to `log_path` with size rotation.
/// - Writes WARN+ (or `stderr_filter`) logs to `stderr` so Tauri's stderr tail captures errors.
/// - Never writes anything to `stdout` (reserved exclusively for D02 JSONL sidecar events).
pub fn build_desktop_host_subscriber_with_filters(
    log_path: &Path,
    max_bytes: u64,
    backup_count: usize,
    file_filter: EnvFilter,
    stderr_filter: EnvFilter,
) -> io::Result<impl tracing::Subscriber + Send + Sync> {
    let writer = RotatingFileWriter::new(log_path, max_bytes, backup_count)?;
    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .with_ansi(false)
        .with_target(true)
        .with_line_number(true)
        .with_filter(file_filter);
    let stderr_layer = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_filter(stderr_filter);
    Ok(tracing_subscriber::registry()
        .with(file_layer)
        .with(stderr_layer))
}

/// Initialize global logging for `desktop-host` writing to `<user_root>/logs/conflua.log`.
/// Falls back to stderr-only logging if the log file cannot be opened.
pub fn init_desktop_host_logging(log_path: &Path) {
    let file_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(DEFAULT_DESKTOP_HOST_FILE_FILTER));
    let stderr_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));

    match build_desktop_host_subscriber_with_filters(
        log_path,
        DEFAULT_LOG_MAX_BYTES,
        DEFAULT_LOG_BACKUP_COUNT,
        file_filter,
        stderr_filter,
    ) {
        Ok(subscriber) => {
            let _ = subscriber.try_init();
        }
        Err(err) => {
            init_stderr_logging();
            tracing::warn!(
                log_path = %log_path.display(),
                error = %err,
                "failed to open desktop host log file; falling back to stderr"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn rotating_file_writer_appends_and_rotates_backups() {
        let dir = tempdir().unwrap();
        let log_path = dir.path().join("logs").join("conflua.log");

        // Initial write + append across reopen preserves existing content.
        {
            let writer = RotatingFileWriter::new(&log_path, 40, 2).unwrap();
            let mut w = writer.make_writer();
            w.write_all(b"line-001\n").unwrap();
        }
        {
            let writer = RotatingFileWriter::new(&log_path, 40, 2).unwrap();
            let mut w = writer.make_writer();
            w.write_all(b"line-002\n").unwrap();
        }
        let after_append = fs::read_to_string(&log_path).unwrap();
        assert_eq!(after_append, "line-001\nline-002\n");

        // Trigger multiple rotations beyond backup_count = 2.
        let writer = RotatingFileWriter::new(&log_path, 25, 2).unwrap();
        for idx in 1..=5 {
            let mut w = writer.make_writer();
            w.write_all(format!("record-number-{idx:02}\n").as_bytes())
                .unwrap();
        }

        let current = fs::read_to_string(&log_path).unwrap();
        let bak1 = fs::read_to_string(backup_path(&log_path, 1)).unwrap();
        let bak2 = fs::read_to_string(backup_path(&log_path, 2)).unwrap();
        assert!(current.contains("record-number-05"));
        assert!(bak1.contains("record-number-04"));
        assert!(bak2.contains("record-number-03"));
        assert!(!backup_path(&log_path, 3).exists());
    }

    #[test]
    fn desktop_host_subscriber_writes_info_logs_to_configured_conflua_log() {
        let dir = tempdir().unwrap();
        let log_path = dir.path().join("logs").join("conflua.log");
        let subscriber = build_desktop_host_subscriber_with_filters(
            &log_path,
            DEFAULT_LOG_MAX_BYTES,
            DEFAULT_LOG_BACKUP_COUNT,
            EnvFilter::new(DEFAULT_DESKTOP_HOST_FILE_FILTER),
            EnvFilter::new("error"),
        )
        .unwrap();

        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(shell = "tauri", "desktop host test startup log");
            tracing::warn!("desktop host test warning log");
        });

        let contents = fs::read_to_string(&log_path).unwrap();
        assert!(
            contents.contains("desktop host test startup log"),
            "expected info log in conflua.log, got: {contents}"
        );
        assert!(
            contents.contains("desktop host test warning log"),
            "expected warn log in conflua.log, got: {contents}"
        );
    }
}
