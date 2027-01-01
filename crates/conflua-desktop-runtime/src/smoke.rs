use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use conflua_desktop_host::{is_desktop_exited, UpdaterMode, RUNTIME_FILENAME};
use conflua_domain::VERSION;
use conflua_runtimes::resolve_cli_executable;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::{start_embedded_desktop, DesktopRuntimeOptions};

const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const HTTP_PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// Options controlling headless embedded smoke verification.
pub struct EmbeddedSmokeOptions {
    pub current_exe: PathBuf,
    pub user_root_override: Option<PathBuf>,
    pub init_logging: bool,
    pub ignore_process_env: bool,
    pub require_packaged_cli: bool,
}

impl EmbeddedSmokeOptions {
    pub fn for_executable(current_exe: PathBuf) -> Self {
        Self {
            current_exe,
            user_root_override: None,
            init_logging: true,
            ignore_process_env: false,
            require_packaged_cli: true,
        }
    }
}

/// Run the headless single-process embedded desktop smoke check for `current_exe`.
///
/// Intended to be invoked via `conflua --smoke-embedded` in an isolated `HOME`/`USERPROFILE`
/// before any GUI window or `tauri_plugin_single_instance` registration occurs.
pub fn run_embedded_smoke(current_exe: PathBuf) -> Result<serde_json::Value, String> {
    run_embedded_smoke_with_options(EmbeddedSmokeOptions::for_executable(current_exe))
}

/// Execute headless embedded smoke verification with explicit testability options.
pub fn run_embedded_smoke_with_options(
    options: EmbeddedSmokeOptions,
) -> Result<serde_json::Value, String> {
    let started = Instant::now();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|err| format!("failed to build Tokio runtime: {err}"))?;

    let handle = start_embedded_desktop(
        DesktopRuntimeOptions {
            updater_mode: UpdaterMode::Bridge,
            cli_port: Some(0),
            current_exe: Some(options.current_exe.clone()),
            tray_available: Some(true),
            user_root_override: options.user_root_override,
            init_logging: options.init_logging,
            ignore_process_env: options.ignore_process_env,
            enable_plugin_sync: false,
            ..Default::default()
        },
        rt.handle().clone(),
    )
    .map_err(|err| format!("failed to start embedded desktop runtime: {err}"))?;

    let ready_ms = round2(started.elapsed().as_secs_f64() * 1000.0);
    let url = handle.launch_info().url.clone();
    let user_root = handle.launch_info().user_root.clone();

    let probe_result: Result<(String, Option<f64>), String> = (|| {
        let host_port = url
            .strip_prefix("http://")
            .ok_or_else(|| format!("unexpected embedded desktop URL: {url}"))?
            .trim_end_matches('/');

        let health_status = rt.block_on(http_get_status(host_port, "/healthz"))?;
        if health_status != 200 {
            return Err(format!("expected GET /healthz == 200, got {health_status}"));
        }

        let static_status = rt.block_on(http_get_status(host_port, "/static/"))?;
        if static_status != 200 {
            return Err(format!(
                "expected GET /static/ == 200 (packaged web/dist/index.html), got {static_status}"
            ));
        }

        let legacy_desktop_status =
            rt.block_on(http_get_status(host_port, "/local/desktop/shell"))?;
        if legacy_desktop_status != 404 {
            return Err(format!(
                "expected GET /local/desktop/shell == 404, got {legacy_desktop_status}"
            ));
        }

        let service = handle.service();
        for unread in [false, true] {
            let png = service
                .render_tray_icon(unread)
                .map_err(|err| format!("render_tray_icon({unread}) failed: {err}"))?;
            if !png.starts_with(PNG_MAGIC) {
                return Err(format!(
                    "render_tray_icon({unread}) did not return valid PNG bytes"
                ));
            }
        }

        let cli_executable = resolve_cli_executable(Some(&options.current_exe));
        if options.require_packaged_cli && !Path::new(&cli_executable).is_file() {
            return Err(format!(
                "resolved CLI executable does not exist on disk: {cli_executable}"
            ));
        }

        let rss_mib = sample_current_rss_mib();
        Ok((cli_executable, rss_mib))
    })();

    let shutdown_ok = handle.shutdown_blocking(false, SHUTDOWN_TIMEOUT);
    let (cli_executable, rss_mib) = probe_result?;

    if !shutdown_ok {
        return Err("embedded desktop runtime shutdown timed out".to_string());
    }
    if user_root.join(RUNTIME_FILENAME).exists() {
        return Err(format!(
            "runtime endpoint file was not removed on shutdown: {}",
            user_root.join(RUNTIME_FILENAME).display()
        ));
    }
    if !is_desktop_exited(&user_root) {
        return Err(format!(
            "desktop-exited marker missing after shutdown under {}",
            user_root.display()
        ));
    }
    if options.init_logging {
        let log_path = user_root.join("logs").join("conflua.log");
        let log_size = std::fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0);
        if !log_path.is_file() || log_size == 0 {
            return Err(format!(
                "embedded desktop log file missing or empty: {}",
                log_path.display()
            ));
        }
    }

    Ok(serde_json::json!({
        "status": "ok",
        "version": VERSION,
        "url": url,
        "cliExecutable": cli_executable,
        "readyMs": ready_ms,
        "rssMib": rss_mib,
    }))
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

async fn http_get_status(host_port: &str, path: &str) -> Result<u16, String> {
    tokio::time::timeout(HTTP_PROBE_TIMEOUT, async {
        let mut stream = TcpStream::connect(host_port)
            .await
            .map_err(|err| format!("failed to connect to {host_port} for GET {path}: {err}"))?;
        let req = format!("GET {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n\r\n");
        stream
            .write_all(req.as_bytes())
            .await
            .map_err(|err| format!("failed to send GET {path}: {err}"))?;

        let mut buf = Vec::with_capacity(512);
        let mut chunk = [0u8; 512];
        loop {
            let n = stream
                .read(&mut chunk)
                .await
                .map_err(|err| format!("failed to read GET {path} response: {err}"))?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
            if buf.windows(2).any(|w| w == b"\r\n") || buf.len() >= 4096 {
                break;
            }
        }
        let status_line = String::from_utf8_lossy(&buf);
        let first_line = status_line.lines().next().unwrap_or("").trim();
        let code_str = first_line
            .split_whitespace()
            .nth(1)
            .ok_or_else(|| format!("malformed HTTP response for GET {path}: {first_line:?}"))?;
        code_str
            .parse::<u16>()
            .map_err(|err| format!("invalid HTTP status code {code_str:?} for GET {path}: {err}"))
    })
    .await
    .map_err(|_| {
        format!(
            "GET {path} timed out after {}s",
            HTTP_PROBE_TIMEOUT.as_secs()
        )
    })?
}

#[cfg(any(windows, test))]
fn parse_windows_tasklist_csv_rss_kib(output: &str) -> Option<u64> {
    let line = output
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with('"') && line.ends_with('"'))?;
    let inner = line.strip_prefix('"')?.strip_suffix('"')?;
    let cols: Vec<&str> = inner.split("\",\"").collect();
    if cols.len() < 5 {
        return None;
    }
    let mem_col = cols.last()?;
    let digits: String = mem_col.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u64>().ok()
}

fn sample_current_rss_mib() -> Option<f64> {
    #[cfg(unix)]
    {
        let pid = std::process::id().to_string();
        let output = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &pid])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let kib = text.trim().parse::<u64>().ok()?;
        Some(round2(kib as f64 / 1024.0))
    }
    #[cfg(windows)]
    {
        let filter = format!("PID eq {}", std::process::id());
        let output = std::process::Command::new("tasklist")
            .args(["/FI", &filter, "/FO", "CSV", "/NH"])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let kib = parse_windows_tasklist_csv_rss_kib(&text)?;
        Some(round2(kib as f64 / 1024.0))
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn embedded_smoke_verifies_packaged_macos_layout_routes_tray_cli_and_cleanup() {
        let dir = tempdir().unwrap();
        let app_contents = dir.path().join("Conflua.app").join("Contents");
        let exe_path = app_contents.join("MacOS").join("conflua");
        let backend_dir = app_contents.join("Resources").join("backend");
        let packaged_cli = backend_dir.join("conflua-cli");
        let packaged_web = backend_dir
            .join("_internal")
            .join("resources")
            .join("web")
            .join("dist");
        std::fs::create_dir_all(exe_path.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&packaged_web).unwrap();
        std::fs::write(&exe_path, b"fake-desktop").unwrap();
        std::fs::write(&packaged_cli, b"fake-cli").unwrap();
        std::fs::write(
            packaged_web.join("index.html"),
            "<!doctype html><html><body>Conflua</body></html>",
        )
        .unwrap();

        let user_root = dir.path().join("isolated-home");
        let report = run_embedded_smoke_with_options(EmbeddedSmokeOptions {
            current_exe: exe_path,
            user_root_override: Some(user_root.clone()),
            init_logging: false,
            ignore_process_env: true,
            require_packaged_cli: true,
        })
        .expect("embedded smoke should succeed for packaged macOS layout");

        assert_eq!(report["status"], "ok");
        assert_eq!(report["version"], VERSION);
        assert!(report["url"]
            .as_str()
            .unwrap()
            .starts_with("http://127.0.0.1:"));
        assert_eq!(
            PathBuf::from(report["cliExecutable"].as_str().unwrap()),
            packaged_cli
        );
        assert!(report["readyMs"].as_f64().unwrap() >= 0.0);
        #[cfg(any(unix, windows))]
        assert!(report["rssMib"].as_f64().unwrap() > 1.0);
        assert!(!user_root.join(RUNTIME_FILENAME).exists());
        assert!(is_desktop_exited(&user_root));
    }

    #[test]
    fn parse_windows_tasklist_csv_rss_kib_handles_commas_spaces_and_no_tasks() {
        assert_eq!(
            parse_windows_tasklist_csv_rss_kib(
                "\"conflua.exe\",\"1234\",\"Console\",\"1\",\"45,180 K\"\r\n"
            ),
            Some(45_180)
        );
        assert_eq!(
            parse_windows_tasklist_csv_rss_kib(
                "\"conflua.exe\",\"1234\",\"Console\",\"1\",\"1,234,567 K\"\r\n"
            ),
            Some(1_234_567)
        );
        assert_eq!(
            parse_windows_tasklist_csv_rss_kib(
                "\"conflua.exe\",\"1234\",\"Console\",\"1\",\"850 K\"\n"
            ),
            Some(850)
        );
        assert_eq!(
            parse_windows_tasklist_csv_rss_kib(
                "\"conflua.exe\",\"1234\",\"Console\",\"1\",\"45 180 Ko\"\r\n"
            ),
            Some(45_180)
        );
        assert_eq!(
            parse_windows_tasklist_csv_rss_kib(
                "INFO: No tasks are running which match the specified criteria.\r\n"
            ),
            None
        );
        assert_eq!(parse_windows_tasklist_csv_rss_kib(""), None);
    }
}
