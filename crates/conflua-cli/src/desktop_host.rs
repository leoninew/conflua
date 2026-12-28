use std::io::{self, BufRead, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use conflua_domain::config::{default_user_data_root, AppPaths};
use conflua_domain::sidecar::{
    shell_messages, ErrorPayload, ReadyPayload, SidecarEvent, WindowGeometry,
    DEFAULT_BACKGROUND_COLOR, DEFAULT_CLOSE_BEHAVIOR, DEFAULT_LANGUAGE,
    DEFAULT_WINDOW_REVEAL_TIMEOUT_SECONDS,
};
use conflua_domain::VERSION;
use serde::Deserialize;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::Notify;
use url::Url;

const DESKTOP_TOKEN_HEADER: &str = "x-conflua-desktop-token";
const EXIT_OK: i32 = 0;
const EXIT_ERROR: i32 = 1;
const EXIT_INVALID_ARGS: i32 = 2;
const SHUTDOWN_REPLY_GRACE_MS: u64 = 50;
const WATCHDOG_INTERVAL_MS: u64 = 1000;

#[derive(Clone)]
struct AppState {
    desktop_token: Arc<str>,
    language: Arc<str>,
    background_color: Arc<str>,
    close_behavior: Arc<str>,
    shutdown: Arc<ShutdownSignal>,
}

struct ShutdownSignal {
    requested: OnceLock<()>,
    notify: Notify,
}

impl ShutdownSignal {
    fn new() -> Self {
        Self {
            requested: OnceLock::new(),
            notify: Notify::new(),
        }
    }

    fn request(&self) {
        if self.requested.set(()).is_ok() {
            self.notify.notify_waiters();
        }
    }

    async fn wait(&self) {
        if self.requested.get().is_some() {
            return;
        }
        self.notify.notified().await;
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ShutdownBody {
    #[serde(default)]
    #[allow(dead_code)]
    notify_offline: bool,
}

fn generate_hex_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).map_err(|err| format!("failed to generate token: {err}"))?;
    let mut out = String::with_capacity(64);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    Ok(out)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn is_loopback_hostname(host: &str) -> bool {
    matches!(
        host.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "::1" | "localhost"
    )
}

fn extract_host_header_hostname(host_value: &str) -> Option<&str> {
    let trimmed = host_value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(after_bracket) = trimmed.strip_prefix('[') {
        let (ipv6, rest) = after_bracket.split_once(']')?;
        if rest.is_empty() {
            return Some(ipv6);
        }
        let port = rest.strip_prefix(':')?;
        if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) {
            return Some(ipv6);
        }
        return None;
    }
    if let Some((host, port)) = trimmed.rsplit_once(':') {
        if !host.contains(':') && !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) {
            return Some(host);
        }
        return None;
    }
    Some(trimmed)
}

fn is_loopback_origin(origin: &str) -> bool {
    let Ok(parsed) = Url::parse(origin.trim()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    // `url::Url::host_str()` keeps brackets around IPv6 addresses.
    let bare = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    is_loopback_hostname(bare)
}

/// Validate all four desktop API security guards:
/// 1. loopback peer IP
/// 2. loopback Host header
/// 3. loopback Origin header(s) when present
/// 4. constant-time match of X-Conflua-Desktop-Token
pub fn validate_desktop_request(
    peer: SocketAddr,
    headers: &HeaderMap,
    expected_token: &str,
) -> Result<(), &'static str> {
    if expected_token.is_empty() {
        return Err("Desktop token is missing or invalid.");
    }
    if !peer.ip().is_loopback() {
        return Err("Desktop administration requires a local loopback connection.");
    }
    let host_values: Vec<_> = headers.get_all("host").iter().collect();
    if host_values.len() != 1 {
        return Err("Invalid or missing Host header.");
    }
    let host_str = host_values[0]
        .to_str()
        .map_err(|_| "Invalid or missing Host header.")?;
    let Some(hostname) = extract_host_header_hostname(host_str) else {
        return Err("Invalid or missing Host header.");
    };
    if !is_loopback_hostname(hostname) {
        return Err("Non-loopback Host header is forbidden.");
    }
    for origin_val in headers.get_all("origin") {
        let origin_str = origin_val
            .to_str()
            .map_err(|_| "Cross-origin desktop administration is forbidden.")?;
        if !is_loopback_origin(origin_str) {
            return Err("Cross-origin desktop administration is forbidden.");
        }
    }
    let provided = headers
        .get(DESKTOP_TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if provided.is_empty() || !constant_time_eq(provided.as_bytes(), expected_token.as_bytes()) {
        return Err("Desktop token is missing or invalid.");
    }
    Ok(())
}

async fn desktop_guard_middleware(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    if let Err(detail) = validate_desktop_request(peer, request.headers(), &state.desktop_token) {
        return (StatusCode::FORBIDDEN, Json(json!({ "detail": detail }))).into_response();
    }
    next.run(request).await
}

fn platform_id() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

async fn healthz() -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "version": VERSION
    }))
}

async fn get_shell(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(json!({
        "trayAvailable": true,
        "closeBehavior": state.close_behavior.as_ref(),
        "platform": platform_id(),
        "language": state.language.as_ref(),
        "backgroundColor": state.background_color.as_ref(),
        "messages": shell_messages(&state.language),
    }))
}

async fn post_shutdown(
    State(state): State<AppState>,
    body: Option<Json<ShutdownBody>>,
) -> Json<serde_json::Value> {
    let _ = body;
    let shutdown = Arc::clone(&state.shutdown);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(SHUTDOWN_REPLY_GRACE_MS)).await;
        shutdown.request();
    });
    Json(json!({ "status": "stopping" }))
}

fn build_router(state: AppState) -> Router {
    let local_desktop = Router::new()
        .route("/shell", get(get_shell))
        .route("/shutdown", post(post_shutdown))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            desktop_guard_middleware,
        ));

    Router::new()
        .route("/healthz", get(healthz))
        .nest("/local/desktop", local_desktop)
        .with_state(state)
}

fn emit_event(event: &SidecarEvent) {
    if let Ok(line) = event.to_json_line() {
        let stdout = io::stdout();
        let mut handle = stdout.lock();
        let _ = handle.write_all(line.as_bytes());
        let _ = handle.flush();
    }
}

fn resolve_port(cli_port: Option<u16>) -> Result<u16, String> {
    if let Some(port) = cli_port {
        return Ok(port);
    }
    match std::env::var("CONFLUA_SERVER__PORT") {
        Ok(raw) if !raw.trim().is_empty() => raw
            .trim()
            .parse::<u16>()
            .map_err(|_| format!("Invalid CONFLUA_SERVER__PORT: {raw}")),
        _ => Ok(0),
    }
}

fn load_window_close_behavior(user_root: &Path) -> String {
    let path = user_root.join("desktop-window.json");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return DEFAULT_CLOSE_BEHAVIOR.to_string();
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return DEFAULT_CLOSE_BEHAVIOR.to_string();
    };
    match val
        .get("closeBehavior")
        .or_else(|| val.get("close_behavior"))
        .and_then(|v| v.as_str())
    {
        Some("minimize_to_tray") => "minimize_to_tray".to_string(),
        Some("exit") => "exit".to_string(),
        _ => DEFAULT_CLOSE_BEHAVIOR.to_string(),
    }
}

fn spawn_stdin_watcher(shutdown: Arc<ShutdownSignal>) {
    std::thread::Builder::new()
        .name("conflua-stdin-watch".into())
        .spawn(move || {
            let stdin = io::stdin();
            let mut reader = stdin.lock();
            let mut buf = String::new();
            loop {
                buf.clear();
                match reader.read_line(&mut buf) {
                    Ok(0) | Err(_) => {
                        tracing::info!("sidecar stdin closed/EOF; shutting down");
                        shutdown.request();
                        return;
                    }
                    Ok(_) => {}
                }
            }
        })
        .ok();
}

#[cfg(unix)]
fn is_process_alive(pid: u32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    // SAFETY: signal 0 performs only existence/permission check.
    let rc = unsafe { kill(pid as i32, 0) };
    if rc == 0 {
        return true;
    }
    // EPERM means process exists under another user.
    std::io::Error::last_os_error().raw_os_error() == Some(1)
}

#[cfg(not(unix))]
fn is_process_alive(_pid: u32) -> bool {
    true
}

fn spawn_parent_watchdog(parent_pid: u32, shutdown: Arc<ShutdownSignal>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(WATCHDOG_INTERVAL_MS));
        interval.tick().await;
        loop {
            interval.tick().await;
            if shutdown.requested.get().is_some() {
                return;
            }
            if !is_process_alive(parent_pid) {
                tracing::info!(parent_pid, "parent process exited; shutting down");
                shutdown.request();
                return;
            }
        }
    });
}

pub async fn run(
    shell: &str,
    parent_pid: Option<u32>,
    updater_mode: &str,
    cli_port: Option<u16>,
) -> i32 {
    if shell != "tauri" {
        eprintln!("Unsupported desktop host shell: {shell:?} (expected \"tauri\")");
        return EXIT_INVALID_ARGS;
    }
    if !matches!(updater_mode, "bridge" | "tauri") {
        eprintln!(
            "Unsupported desktop updater mode: {updater_mode:?} (expected \"bridge\" or \"tauri\")"
        );
        return EXIT_INVALID_ARGS;
    }
    if parent_pid == Some(0) {
        eprintln!("Invalid parent PID: must be >= 1");
        return EXIT_INVALID_ARGS;
    }

    let user_root = match default_user_data_root() {
        Some(path) => path,
        None => {
            eprintln!("Unable to determine user data root (~/.conflua)");
            return EXIT_ERROR;
        }
    };
    let paths = AppPaths::from_user_root(user_root);
    let log_path = paths.logs_dir.join("conflua.log");

    let port = match resolve_port(cli_port) {
        Ok(p) => p,
        Err(msg) => {
            emit_event(&SidecarEvent::Error(ErrorPayload {
                code: "startup_failed".into(),
                message: msg,
                log_path: log_path.display().to_string(),
            }));
            return EXIT_INVALID_ARGS;
        }
    };

    let desktop_token = match generate_hex_token() {
        Ok(t) => t,
        Err(msg) => {
            emit_event(&SidecarEvent::Error(ErrorPayload {
                code: "startup_failed".into(),
                message: msg,
                log_path: log_path.display().to_string(),
            }));
            return EXIT_ERROR;
        }
    };
    let activation_token = match generate_hex_token() {
        Ok(t) => t,
        Err(msg) => {
            emit_event(&SidecarEvent::Error(ErrorPayload {
                code: "startup_failed".into(),
                message: msg,
                log_path: log_path.display().to_string(),
            }));
            return EXIT_ERROR;
        }
    };

    let bind_addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = match TcpListener::bind(bind_addr).await {
        Ok(l) => l,
        Err(err) => {
            emit_event(&SidecarEvent::Error(ErrorPayload {
                code: "port_bind_failed".into(),
                message: format!("Could not start local service on port {port}: {err}"),
                log_path: log_path.display().to_string(),
            }));
            return EXIT_ERROR;
        }
    };

    let local_addr = match listener.local_addr() {
        Ok(addr) => addr,
        Err(err) => {
            emit_event(&SidecarEvent::Error(ErrorPayload {
                code: "port_bind_failed".into(),
                message: format!("Failed to read bound local address: {err}"),
                log_path: log_path.display().to_string(),
            }));
            return EXIT_ERROR;
        }
    };

    let url = format!("http://127.0.0.1:{}", local_addr.port());
    let close_behavior = load_window_close_behavior(&paths.user_root);
    let language = DEFAULT_LANGUAGE.to_string();
    let background_color = DEFAULT_BACKGROUND_COLOR.to_string();
    let shutdown = Arc::new(ShutdownSignal::new());

    let state = AppState {
        desktop_token: Arc::from(desktop_token.as_str()),
        language: Arc::from(language.as_str()),
        background_color: Arc::from(background_color.as_str()),
        close_behavior: Arc::from(close_behavior.as_str()),
        shutdown: Arc::clone(&shutdown),
    };

    let app = build_router(state).into_make_service_with_connect_info::<SocketAddr>();

    emit_event(&SidecarEvent::Ready(Box::new(ReadyPayload {
        url,
        activation_token,
        desktop_token,
        user_root: paths.user_root.display().to_string(),
        webview_data_dir: paths.webview_data_dir.display().to_string(),
        background_color,
        window: WindowGeometry::default(),
        close_behavior,
        language: language.clone(),
        window_reveal_timeout_seconds: DEFAULT_WINDOW_REVEAL_TIMEOUT_SECONDS,
        messages: shell_messages(&language),
    })));

    spawn_stdin_watcher(Arc::clone(&shutdown));
    if let Some(pid) = parent_pid {
        spawn_parent_watchdog(pid, Arc::clone(&shutdown));
    }

    let ctrl_c_shutdown = Arc::clone(&shutdown);
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            ctrl_c_shutdown.request();
        }
    });

    let serve_result = axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown.wait().await;
        })
        .await;

    emit_event(&SidecarEvent::Stopped);

    if let Err(err) = serve_result {
        tracing::error!(error = %err, "desktop host HTTP server error");
        return EXIT_ERROR;
    }

    EXIT_OK
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn loopback_addr() -> SocketAddr {
        "127.0.0.1:45678".parse().unwrap()
    }

    fn base_headers(token: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static("127.0.0.1:9081"));
        headers.insert(DESKTOP_TOKEN_HEADER, HeaderValue::from_str(token).unwrap());
        headers
    }

    #[test]
    fn guard_accepts_valid_loopback_request() {
        let mut headers = base_headers("secret-tok");
        headers.insert("origin", HeaderValue::from_static("http://127.0.0.1:9081"));
        assert!(validate_desktop_request(loopback_addr(), &headers, "secret-tok").is_ok());

        headers.insert("host", HeaderValue::from_static("[::1]:9081"));
        headers.insert("origin", HeaderValue::from_static("http://[::1]:9081"));
        assert!(
            validate_desktop_request("[::1]:1234".parse().unwrap(), &headers, "secret-tok").is_ok()
        );
    }

    #[test]
    fn guard_rejects_non_loopback_ip_host_origin_and_bad_token() {
        let headers = base_headers("secret-tok");

        // 1. Non-loopback client IP
        assert!(validate_desktop_request(
            "192.168.1.5:1234".parse().unwrap(),
            &headers,
            "secret-tok"
        )
        .is_err());

        // 2. Evil Host header
        let mut bad_host = base_headers("secret-tok");
        bad_host.insert("host", HeaderValue::from_static("evil.example.com:9081"));
        assert!(validate_desktop_request(loopback_addr(), &bad_host, "secret-tok").is_err());

        // 3. Missing Host header
        let mut no_host = base_headers("secret-tok");
        no_host.remove("host");
        assert!(validate_desktop_request(loopback_addr(), &no_host, "secret-tok").is_err());

        // 4. Evil Origin header
        let mut bad_origin = base_headers("secret-tok");
        bad_origin.insert(
            "origin",
            HeaderValue::from_static("https://evil.example.com"),
        );
        assert!(validate_desktop_request(loopback_addr(), &bad_origin, "secret-tok").is_err());

        // 5. Wrong token
        assert!(validate_desktop_request(loopback_addr(), &headers, "other-tok").is_err());

        // 6. Missing token
        let mut no_tok = headers.clone();
        no_tok.remove(DESKTOP_TOKEN_HEADER);
        assert!(validate_desktop_request(loopback_addr(), &no_tok, "secret-tok").is_err());
    }

    #[test]
    fn constant_time_eq_works() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }

    #[test]
    fn host_header_parsing_handles_ipv4_ipv6_and_ports() {
        assert_eq!(
            extract_host_header_hostname("127.0.0.1:8080"),
            Some("127.0.0.1")
        );
        assert_eq!(extract_host_header_hostname("localhost"), Some("localhost"));
        assert_eq!(extract_host_header_hostname("[::1]:9081"), Some("::1"));
        assert_eq!(extract_host_header_hostname("[::1]"), Some("::1"));
        assert_eq!(extract_host_header_hostname(""), None);
        assert_eq!(extract_host_header_hostname("127.0.0.1:notaport"), None);
    }
}
