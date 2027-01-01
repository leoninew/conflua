pub mod members;
pub mod messages;
pub mod rooms;

use std::collections::BTreeMap;
use std::error::Error as StdError;
use std::fs::{File, OpenOptions};
use std::path::Path;
use std::sync::{Arc, Once};
use std::time::Duration;

use conflua_domain::config::default_user_data_root;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, CONTENT_TYPE};
use reqwest::{multipart, redirect, Client, Method};
use serde_json::{json, Map, Value};
use url::{form_urlencoded, Url};

pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:9081";

const LOCK_FILENAME: &str = "desktop.lock";
const RUNTIME_FILENAME: &str = "runtime.json";

const DESKTOP_EXITED_MESSAGE: &str = "Conflua 已退出。请等应用重新打开后再试，无需排查或反复重试。";
pub(crate) const DESKTOP_EXITED_PUBLISH_MESSAGE: &str =
    "Conflua 已退出。请等应用重新打开后再发布，无需排查或反复重试。";

const SEGMENT_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

static RUSTLS_INIT: Once = Once::new();

fn ensure_rustls_provider() {
    RUSTLS_INIT.call_once(|| {
        // Share the workspace's existing `ring` crypto provider with Tauri/sqlx (no aws-lc-rs/OpenSSL).
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpTimeoutProfile {
    Fast,
    Runtime,
    BatchRuntime,
}

impl HttpTimeoutProfile {
    pub fn default_seconds(self) -> f64 {
        match self {
            Self::Fast => 15.0,
            Self::Runtime => 60.0,
            Self::BatchRuntime => 120.0,
        }
    }

    pub fn resolve(self, override_secs: Option<f64>) -> f64 {
        override_secs.unwrap_or_else(|| self.default_seconds())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ApiResult {
    pub data: Value,
    pub request_id: Option<String>,
}

impl ApiResult {
    pub fn new(data: Value, request_id: Option<String>) -> Self {
        Self { data, request_id }
    }

    pub fn to_json_envelope(&self) -> Value {
        json!({
            "requestId": self.request_id,
            "data": self.data,
        })
    }
}

#[derive(Debug, Clone)]
pub struct ConfluaClientError {
    pub exit_code: i32,
    pub request_id: Option<String>,
    pub error: Map<String, Value>,
}

impl ConfluaClientError {
    pub fn new(exit_code: i32, code: impl Into<String>, message: impl Into<String>) -> Self {
        let mut error = Map::new();
        error.insert("code".into(), Value::String(code.into()));
        error.insert("message".into(), Value::String(message.into()));
        Self {
            exit_code,
            request_id: None,
            error,
        }
    }

    pub fn with_request_id(mut self, request_id: Option<String>) -> Self {
        self.request_id = request_id;
        self
    }

    pub fn with_http_status(mut self, http_status: u16) -> Self {
        self.error
            .insert("httpStatus".into(), Value::Number(http_status.into()));
        self
    }

    pub fn with_outcome(mut self, outcome: impl Into<String>) -> Self {
        self.error
            .insert("outcome".into(), Value::String(outcome.into()));
        self
    }

    pub fn code(&self) -> &str {
        self.error
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or("unknown_error")
    }

    pub fn message(&self) -> &str {
        self.error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("请求失败")
    }

    pub fn outcome(&self) -> Option<&str> {
        self.error.get("outcome").and_then(Value::as_str)
    }

    pub fn to_json_envelope(&self) -> Value {
        json!({
            "requestId": self.request_id,
            "error": Value::Object(self.error.clone()),
        })
    }
}

impl std::fmt::Display for ConfluaClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl StdError for ConfluaClientError {}

pub type ClientResult<T = ApiResult> = Result<T, ConfluaClientError>;
pub type DesktopExitedFn = Arc<dyn Fn() -> bool + Send + Sync>;

pub(crate) fn segment(value: &str) -> String {
    utf8_percent_encode(value, SEGMENT_ENCODE_SET).to_string()
}

pub(crate) fn nonempty_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(ToOwned::to_owned)
}

pub fn validate_base_url(base_url: &str) -> Result<String, ConfluaClientError> {
    let parsed = Url::parse(base_url)
        .map_err(|_| ConfluaClientError::new(2, "invalid_base_url", "服务地址格式无效"))?;
    let has_credentials = !parsed.username().is_empty() || parsed.password().is_some();
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || has_credentials
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(ConfluaClientError::new(
            2,
            "invalid_base_url",
            "服务地址只能包含 HTTP(S) scheme、主机和路径",
        ));
    }
    Ok(base_url.trim_end_matches('/').to_string())
}

fn is_loopback_url(base_url: &str) -> bool {
    let Ok(parsed) = Url::parse(base_url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let bare = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    matches!(
        bare.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1"
    )
}

pub fn default_session_id() -> Option<String> {
    for key in ["CODEX_THREAD_ID", "ANTIGRAVITY_CONVERSATION_ID"] {
        if let Ok(value) = std::env::var(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

#[cfg(unix)]
fn is_process_alive(pid: u32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    // SAFETY: signal 0 performs existence/permission check only.
    let rc = unsafe { kill(pid as i32, 0) };
    if rc == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(1)
}

#[cfg(windows)]
fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const ERROR_ACCESS_DENIED: u32 = 5;
    const STILL_ACTIVE: u32 = 259;

    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn GetExitCodeProcess(handle: isize, exit_code: *mut u32) -> i32;
        fn CloseHandle(handle: isize) -> i32;
        fn GetLastError() -> u32;
    }

    // SAFETY: Standard Win32 process query with checked handle cleanup.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle == 0 {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let mut exit_code: u32 = 0;
        let ok = GetExitCodeProcess(handle, &mut exit_code);
        let _ = CloseHandle(handle);
        ok != 0 && exit_code == STILL_ACTIVE
    }
}

#[cfg(not(any(unix, windows)))]
fn is_process_alive(_pid: u32) -> bool {
    true
}

pub fn read_runtime_endpoint(user_root: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(user_root.join(RUNTIME_FILENAME)).ok()?;
    let payload: Value = serde_json::from_str(&raw).ok()?;
    let pid = payload.get("pid")?.as_u64()?;
    if pid == 0 || pid > u32::MAX as u64 || !is_process_alive(pid as u32) {
        return None;
    }
    let url = payload.get("url")?.as_str()?.trim().trim_end_matches('/');
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return None;
    }
    Some(url.to_string())
}

pub fn is_desktop_lock_held(user_root: &Path) -> bool {
    let path = user_root.join(LOCK_FILENAME);
    if !path.is_file() {
        return false;
    }
    let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) else {
        return false;
    };
    lock_is_contended(&file)
}

fn lock_is_contended(file: &File) -> bool {
    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            false
        }
        Err(std::fs::TryLockError::WouldBlock) => true,
        Err(std::fs::TryLockError::Error(_)) => false,
    }
}

pub fn is_desktop_exited(user_root: &Path) -> bool {
    if read_runtime_endpoint(user_root).is_some() {
        return false;
    }
    if !user_root.join(LOCK_FILENAME).is_file() {
        return false;
    }
    !is_desktop_lock_held(user_root)
}

pub fn resolve_base_url(base_url: Option<&str>) -> String {
    if let Some(explicit) = base_url {
        return explicit.to_string();
    }
    if let Some(user_root) = default_user_data_root() {
        if let Some(discovered) = read_runtime_endpoint(&user_root) {
            return discovered;
        }
    }
    DEFAULT_BASE_URL.to_string()
}

fn model_recovery_message(recovery: &str) -> Option<&'static str> {
    match recovery {
        "check_codex_cli" => Some(
            "无法启动 Codex CLI。请检查 Conflua 服务进程的 PATH，或在智能体设置中指定可执行文件的完整路径，并确认有执行权限。",
        ),
        "check_antigravity_cli" => Some(
            "无法启动 Antigravity CLI。请检查 Conflua 服务进程的 PATH，或在智能体设置中指定可执行文件的完整路径，并确认有执行权限。",
        ),
        "check_grok_cli" => Some(
            "无法启动 Grok Build CLI。请检查 Conflua 服务进程的 PATH，或在智能体设置中指定可执行文件的完整路径，并确认有执行权限。",
        ),
        "check_grok_login" => Some("Grok Build 认证失败，请检查 CLI 登录状态"),
        "check_claude_cli" => Some(
            "无法启动 Claude Code CLI。请检查 Conflua 服务进程的 PATH，或在智能体设置中指定可执行文件的完整路径，并确认有执行权限。",
        ),
        "check_claude_login" => Some("Claude Code 认证失败，请检查 CLI 登录状态"),
        _ => None,
    }
}

fn desktop_exited_message(method: &Method, path: &str) -> &'static str {
    if *method == Method::POST && path.trim_end_matches('/').ends_with("/message") {
        DESKTOP_EXITED_PUBLISH_MESSAGE
    } else {
        DESKTOP_EXITED_MESSAGE
    }
}

fn is_connection_refused_error(err: &reqwest::Error) -> bool {
    let mut source = err.source();
    while let Some(current) = source {
        if let Some(io_err) = current.downcast_ref::<std::io::Error>() {
            if io_err.kind() == std::io::ErrorKind::ConnectionRefused {
                return true;
            }
            #[cfg(windows)]
            if io_err.raw_os_error() == Some(10061) {
                return true;
            }
        }
        source = current.source();
    }
    let debug = format!("{err:?}");
    debug.contains("ConnectionRefused")
}

fn guess_media_type(filename: &str) -> &'static str {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("bmp") => "image/bmp",
        Some("ico") => "image/x-icon",
        Some("tif" | "tiff") => "image/tiff",
        Some("avif") => "image/avif",
        Some("heic") => "image/heic",
        Some("heif") => "image/heif",
        Some("pdf") => "application/pdf",
        _ => "application/octet-stream",
    }
}

fn decode_json_bytes(body: &[u8]) -> Result<Value, serde_json::Error> {
    if body.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(body)
}

#[derive(Clone)]
pub struct ConfluaClient {
    pub base_url: String,
    pub timeout: Option<f64>,
    pub session_id: Option<String>,
    pub channel_id: Option<String>,
    http: Client,
    desktop_exited: DesktopExitedFn,
}

impl ConfluaClient {
    pub fn new(
        base_url: impl Into<String>,
        timeout: Option<f64>,
        session_id: Option<String>,
        channel_id: Option<String>,
        validate_url: bool,
    ) -> Result<Self, ConfluaClientError> {
        let default_exited: DesktopExitedFn = Arc::new(|| {
            default_user_data_root()
                .map(|root| is_desktop_exited(&root))
                .unwrap_or(false)
        });
        Self::with_desktop_exited(
            base_url,
            timeout,
            session_id,
            channel_id,
            validate_url,
            default_exited,
        )
    }

    pub fn with_desktop_exited(
        base_url: impl Into<String>,
        timeout: Option<f64>,
        session_id: Option<String>,
        channel_id: Option<String>,
        validate_url: bool,
        desktop_exited: DesktopExitedFn,
    ) -> Result<Self, ConfluaClientError> {
        if let Some(secs) = timeout {
            if !secs.is_finite() || secs <= 0.0 {
                return Err(ConfluaClientError::new(
                    2,
                    "invalid_timeout",
                    "HTTP 超时必须为大于 0 的有限数值",
                ));
            }
        }
        let raw_url = base_url.into();
        let normalized = if validate_url {
            validate_base_url(&raw_url)?
        } else {
            raw_url.trim_end_matches('/').to_string()
        };

        ensure_rustls_provider();
        let mut builder = Client::builder().redirect(redirect::Policy::none());
        if is_loopback_url(&normalized) {
            builder = builder.no_proxy();
        }
        let http = builder.build().map_err(|err| {
            ConfluaClientError::new(
                5,
                "transport_error",
                format!("无法初始化 HTTP 客户端: {err}"),
            )
        })?;

        Ok(Self {
            base_url: normalized,
            timeout,
            session_id,
            channel_id,
            http,
            desktop_exited,
        })
    }

    pub fn for_session(&self, session_id: impl Into<String>) -> Self {
        Self {
            base_url: self.base_url.clone(),
            timeout: self.timeout,
            session_id: Some(session_id.into()),
            channel_id: self.channel_id.clone(),
            http: self.http.clone(),
            desktop_exited: Arc::clone(&self.desktop_exited),
        }
    }

    pub fn for_channel(&self, channel_id: impl Into<String>) -> Self {
        Self {
            base_url: self.base_url.clone(),
            timeout: self.timeout,
            session_id: self.session_id.clone(),
            channel_id: Some(channel_id.into()),
            http: self.http.clone(),
            desktop_exited: Arc::clone(&self.desktop_exited),
        }
    }

    pub async fn request(
        &self,
        method: Method,
        path: &str,
        params: Option<&[(&str, String)]>,
        body: Option<&Value>,
        timeout_profile: HttpTimeoutProfile,
        timeout_override: Option<f64>,
    ) -> ClientResult {
        let encoded_body = match body {
            Some(val) => Some(serde_json::to_vec(val).map_err(|err| {
                ConfluaClientError::new(2, "invalid_request", format!("请求体序列化失败: {err}"))
            })?),
            None => None,
        };
        let content_type = if encoded_body.is_some() {
            Some("application/json")
        } else {
            None
        };
        self.request_encoded(
            method,
            path,
            params,
            encoded_body,
            content_type,
            timeout_profile,
            timeout_override,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn request_encoded(
        &self,
        method: Method,
        path: &str,
        params: Option<&[(&str, String)]>,
        body: Option<Vec<u8>>,
        content_type: Option<&str>,
        timeout_profile: HttpTimeoutProfile,
        timeout_override: Option<f64>,
    ) -> ClientResult {
        let base_url = validate_base_url(&self.base_url)?;
        let mut full_url = format!("{base_url}/{}", path.trim_start_matches('/'));
        if let Some(items) = params {
            if !items.is_empty() {
                let mut serializer = form_urlencoded::Serializer::new(String::new());
                for (k, v) in items {
                    serializer.append_pair(k, v);
                }
                let query = serializer.finish();
                if !query.is_empty() {
                    if full_url.contains('?') {
                        full_url.push('&');
                    } else {
                        full_url.push('?');
                    }
                    full_url.push_str(&query);
                }
            }
        }

        let is_write = !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS);
        let effective_timeout = timeout_profile.resolve(timeout_override.or(self.timeout));

        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert("X-Conflua-Image-Paths", HeaderValue::from_static("local"));
        if let Some(sid) = &self.session_id {
            if let Ok(val) = HeaderValue::from_str(sid) {
                headers.insert("X-Conflua-Session-Id", val);
            }
        }
        if body.is_some() {
            if let Some(ct) = content_type {
                if let Ok(val) = HeaderValue::from_str(ct) {
                    headers.insert(CONTENT_TYPE, val);
                }
            }
        }

        let mut builder = self
            .http
            .request(method.clone(), &full_url)
            .headers(headers)
            .timeout(Duration::from_secs_f64(effective_timeout));
        if let Some(bytes) = body {
            builder = builder.body(bytes);
        }

        self.execute_builder(builder, method, path, &base_url, is_write)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn request_multipart(
        &self,
        method: Method,
        path: &str,
        field_name: &str,
        filename: &str,
        content: Vec<u8>,
        media_type: Option<&str>,
        timeout_profile: HttpTimeoutProfile,
    ) -> ClientResult {
        let base_url = validate_base_url(&self.base_url)?;
        let full_url = format!("{base_url}/{}", path.trim_start_matches('/'));
        let is_write = !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS);
        let effective_timeout = timeout_profile.resolve(self.timeout);

        let part_type = media_type.unwrap_or_else(|| guess_media_type(filename));
        let clean_name = Path::new(filename)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("upload.bin")
            .to_string();
        let part = multipart::Part::bytes(content)
            .file_name(clean_name)
            .mime_str(part_type)
            .map_err(|err| {
                ConfluaClientError::new(2, "invalid_media_type", format!("无效的媒体类型: {err}"))
            })?;
        let form = multipart::Form::new().part(field_name.to_string(), part);

        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert("X-Conflua-Image-Paths", HeaderValue::from_static("local"));
        if let Some(sid) = &self.session_id {
            if let Ok(val) = HeaderValue::from_str(sid) {
                headers.insert("X-Conflua-Session-Id", val);
            }
        }

        let builder = self
            .http
            .request(method.clone(), &full_url)
            .headers(headers)
            .timeout(Duration::from_secs_f64(effective_timeout))
            .multipart(form);

        self.execute_builder(builder, method, path, &base_url, is_write)
            .await
    }

    async fn execute_builder(
        &self,
        builder: reqwest::RequestBuilder,
        method: Method,
        path: &str,
        base_url: &str,
        is_write: bool,
    ) -> ClientResult {
        let response = match builder.send().await {
            Ok(resp) => resp,
            Err(err) => {
                if is_connection_refused_error(&err)
                    && is_loopback_url(base_url)
                    && (self.desktop_exited)()
                {
                    let mut failure = ConfluaClientError::new(
                        5,
                        "conflua_exited",
                        desktop_exited_message(&method, path),
                    );
                    if is_write {
                        failure = failure.with_outcome("rejected");
                    }
                    return Err(failure);
                }
                let mut failure = ConfluaClientError::new(
                    5,
                    "transport_error",
                    if is_write {
                        "无法取得 Conflua HTTP 响应；写入结果请先查询服务记录"
                    } else {
                        "无法取得 Conflua HTTP 响应，请检查服务地址和运行状态"
                    },
                );
                if is_write {
                    failure = failure.with_outcome("unknown");
                }
                return Err(failure);
            }
        };

        let status = response.status().as_u16();
        let header_request_id = response
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .map(ToOwned::to_owned);

        let body_bytes = match response.bytes().await {
            Ok(bytes) => bytes,
            Err(_) => {
                let mut failure = ConfluaClientError::new(
                    5,
                    "transport_error",
                    if is_write {
                        "无法取得 Conflua HTTP 响应；写入结果请先查询服务记录"
                    } else {
                        "无法取得 Conflua HTTP 响应，请检查服务地址和运行状态"
                    },
                )
                .with_request_id(header_request_id);
                if is_write {
                    failure = failure.with_outcome("unknown");
                }
                return Err(failure);
            }
        };

        if !(200..300).contains(&status) {
            return Err(parse_http_error(
                status,
                &body_bytes,
                header_request_id,
                is_write,
            ));
        }

        let data = decode_json_bytes(&body_bytes).map_err(|_| {
            let mut failure =
                ConfluaClientError::new(4, "invalid_response", "Conflua 返回的响应不是有效 JSON")
                    .with_request_id(header_request_id.clone())
                    .with_http_status(status);
            if is_write {
                failure = failure.with_outcome("unknown");
            }
            failure
        })?;

        Ok(ApiResult::new(data, header_request_id))
    }

    pub(crate) fn channel_path(&self) -> Result<String, ConfluaClientError> {
        let cid = self
            .channel_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ConfluaClientError::new(2, "channel_required", "请显式指定频道 ID"))?;
        Ok(format!("/api/channel/{}", segment(cid)))
    }

    pub(crate) fn member_path(&self, member_id: &str) -> Result<String, ConfluaClientError> {
        Ok(format!(
            "{}/member/{}",
            self.channel_path()?,
            segment(member_id)
        ))
    }

    pub(crate) fn rows<'a>(
        result: &'a ApiResult,
        field: &str,
    ) -> Result<&'a Vec<Value>, ConfluaClientError> {
        let obj = result.data.as_object().ok_or_else(|| {
            ConfluaClientError::new(4, "invalid_response", "Conflua 返回的 JSON 结构无效")
                .with_request_id(result.request_id.clone())
        })?;
        let arr = obj
            .get(field)
            .and_then(Value::as_array)
            .filter(|items| items.iter().all(Value::is_object))
            .ok_or_else(|| {
                ConfluaClientError::new(4, "invalid_response", "Conflua 返回的 JSON 列表无效")
                    .with_request_id(result.request_id.clone())
            })?;
        Ok(arr)
    }
}

pub(crate) fn parse_http_error(
    status: u16,
    response_body: &[u8],
    header_request_id: Option<String>,
    is_write: bool,
) -> ConfluaClientError {
    let payload = decode_json_bytes(response_body).ok();
    let error_obj = payload.as_ref().and_then(Value::as_object);

    let mut request_id = header_request_id;
    let parsed_code = error_obj.and_then(|m| nonempty_string(m.get("code")));
    let parsed_msg = error_obj.and_then(|m| nonempty_string(m.get("error")));
    let body_request_id = error_obj.and_then(|m| nonempty_string(m.get("requestId")));

    let (api_code, mut message) = match (parsed_code, parsed_msg, body_request_id) {
        (Some(code), Some(msg), Some(rid)) => {
            request_id = Some(rid);
            (code, msg)
        }
        _ => (
            "invalid_response".to_string(),
            format!("Conflua 返回 HTTP {status}，错误响应不符合约定"),
        ),
    };

    let recovery = error_obj.and_then(|m| nonempty_string(m.get("recovery")));
    if api_code == "session_model_unavailable" {
        if let Some(rec) = recovery.as_deref() {
            if let Some(translated) = model_recovery_message(rec) {
                message = translated.to_string();
            }
        }
    }

    let server_outcome = error_obj.and_then(|m| nonempty_string(m.get("outcome")));
    let rejected = (400..500).contains(&status);
    let mut failure =
        ConfluaClientError::new(if rejected { 3 } else { 4 }, api_code.clone(), message)
            .with_request_id(request_id)
            .with_http_status(status);

    if is_write {
        let outcome = server_outcome.unwrap_or_else(|| {
            if rejected {
                "rejected".to_string()
            } else {
                "unknown".to_string()
            }
        });
        failure = failure.with_outcome(outcome);
    }

    if let Some(obj) = error_obj {
        for key in ["sessionId", "recovery", "roomId", "channelId", "groupId"] {
            if let Some(val) = nonempty_string(obj.get(key)) {
                failure.error.insert(key.into(), Value::String(val));
            }
        }
        for key in ["bindings", "sessionCloseFailures"] {
            if let Some(val) = obj.get(key).filter(|v| v.is_array()) {
                failure.error.insert(key.into(), val.clone());
            }
        }
        for key in ["member", "sessionClose", "channel"] {
            if let Some(val) = obj.get(key).filter(|v| v.is_object()) {
                failure.error.insert(key.into(), val.clone());
            }
        }
        if api_code == "member_update_partial" {
            if let Some(details) = obj.get("details").filter(|v| v.is_object()) {
                failure.error.insert("details".into(), details.clone());
            }
        }
    }

    failure
}

pub(crate) fn format_params(pairs: Vec<(&str, Option<String>)>) -> Vec<(&str, String)> {
    pairs
        .into_iter()
        .filter_map(|(k, v)| v.map(|val| (k, val)))
        .collect()
}

pub(crate) fn agent_preferences_patch(
    path: Option<&str>,
    permission: Option<&str>,
    models: Option<&[String]>,
    default_model: Option<&str>,
    model_reasoning_efforts: Option<&BTreeMap<String, String>>,
    https_proxy: Option<&str>,
) -> Option<Value> {
    let mut map = BTreeMap::new();
    if let Some(v) = path {
        map.insert("path", json!(v));
    }
    if let Some(v) = permission {
        map.insert("permission", json!(v));
    }
    if let Some(v) = models {
        map.insert("models", json!(v));
    }
    if let Some(v) = default_model {
        map.insert("defaultModel", json!(v));
    }
    if let Some(v) = model_reasoning_efforts {
        map.insert("modelReasoningEfforts", json!(v));
    }
    if let Some(v) = https_proxy {
        map.insert("HTTPS_PROXY", json!(v));
    }
    if map.is_empty() {
        None
    } else {
        Some(serde_json::to_value(map).expect("map serializes"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn read_http_request(
        socket: &mut tokio::net::TcpStream,
    ) -> (
        String,
        String,
        std::collections::HashMap<String, String>,
        Vec<u8>,
    ) {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let header_end = loop {
            let n = socket.read(&mut tmp).await.unwrap();
            assert!(n > 0, "unexpected EOF reading HTTP headers");
            buf.extend_from_slice(&tmp[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos;
            }
        };
        let header_text = String::from_utf8_lossy(&buf[..header_end]).into_owned();
        let mut lines = header_text.split("\r\n");
        let req_line = lines.next().unwrap_or("");
        let mut parts = req_line.split_whitespace();
        let method = parts.next().unwrap_or("").to_string();
        let path = parts.next().unwrap_or("").to_string();
        let mut headers = std::collections::HashMap::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        let content_len: usize = headers
            .get("content-length")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let mut body = buf[header_end + 4..].to_vec();
        while body.len() < content_len {
            let n = socket.read(&mut tmp).await.unwrap();
            assert!(n > 0, "unexpected EOF reading HTTP body");
            body.extend_from_slice(&tmp[..n]);
        }
        body.truncate(content_len);
        (method, path, headers, body)
    }

    async fn spawn_mock_server() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let (method, path, headers, body) = read_http_request(&mut socket).await;
                    let response = match (method.as_str(), path.as_str()) {
                        ("GET", "/api/room") => {
                            assert_eq!(
                                headers.get("x-conflua-session-id").map(String::as_str),
                                Some("sess-abc")
                            );
                            assert_eq!(
                                headers.get("x-conflua-image-paths").map(String::as_str),
                                Some("local")
                            );
                            let json_body = serde_json::to_string(&json!({ "rooms": [] })).unwrap();
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Request-Id: req-room-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                json_body.len(),
                                json_body
                            )
                        }
                        ("GET", "/redirect") => {
                            "HTTP/1.1 302 Found\r\nLocation: /api/room\r\nContent-Length: 8\r\nConnection: close\r\n\r\nredirect".to_string()
                        }
                        ("POST", "/api/channel/ch1/image") => {
                            let ct = headers.get("content-type").map(String::as_str).unwrap_or("");
                            assert!(ct.starts_with("multipart/form-data; boundary="));
                            let text = String::from_utf8_lossy(&body);
                            assert!(text.contains("name=\"file\""));
                            assert!(text.contains("filename=\"pic.png\""));
                            assert!(text.contains("image/png"));
                            assert!(text.contains("PNGDATA"));
                            let json_body = serde_json::to_string(
                                &json!({ "imageId": "img-1", "url": "/img-1" }),
                            )
                            .unwrap();
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                json_body.len(),
                                json_body
                            )
                        }
                        _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_string(),
                    };
                    let _ = socket.write_all(response.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        format!("http://127.0.0.1:{}", addr.port())
    }

    #[test]
    fn validate_base_url_enforces_strict_rules() {
        assert_eq!(
            validate_base_url("http://127.0.0.1:9081/").unwrap(),
            "http://127.0.0.1:9081"
        );
        assert_eq!(
            validate_base_url("https://example.com/conflua").unwrap(),
            "https://example.com/conflua"
        );
        assert_eq!(
            validate_base_url("ftp://127.0.0.1").unwrap_err().exit_code,
            2
        );
        assert_eq!(
            validate_base_url("http://user:pass@127.0.0.1:9081")
                .unwrap_err()
                .exit_code,
            2
        );
        assert_eq!(
            validate_base_url("http://127.0.0.1:9081?a=1")
                .unwrap_err()
                .exit_code,
            2
        );
        assert_eq!(
            validate_base_url("http://127.0.0.1:9081#frag")
                .unwrap_err()
                .exit_code,
            2
        );
    }

    #[test]
    fn invalid_timeout_rejected_with_exit_code_2() {
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let err = ConfluaClient::new("http://127.0.0.1:9081", Some(bad), None, None, true)
                .err()
                .expect("should fail");
            assert_eq!(err.exit_code, 2);
            assert_eq!(err.code(), "invalid_timeout");
        }
    }

    #[test]
    fn parse_http_error_maps_exit_codes_and_recovery_messages() {
        let body = serde_json::to_vec(&json!({
            "code": "session_model_unavailable",
            "error": "raw",
            "requestId": "req-123",
            "recovery": "check_codex_cli",
            "sessionId": "sess-1"
        }))
        .unwrap();
        let err = parse_http_error(409, &body, None, true);
        assert_eq!(err.exit_code, 3);
        assert_eq!(err.request_id.as_deref(), Some("req-123"));
        assert_eq!(err.outcome(), Some("rejected"));
        assert!(err.message().contains("Codex CLI"));
        assert_eq!(
            err.error.get("sessionId").and_then(Value::as_str),
            Some("sess-1")
        );

        let server_err = parse_http_error(502, b"not json", Some("hdr-1".into()), true);
        assert_eq!(server_err.exit_code, 4);
        assert_eq!(server_err.code(), "invalid_response");
        assert_eq!(server_err.outcome(), Some("unknown"));
        assert_eq!(server_err.request_id.as_deref(), Some("hdr-1"));
    }

    #[tokio::test]
    async fn client_handles_headers_no_redirect_and_multipart() {
        let url = spawn_mock_server().await;
        let client = ConfluaClient::new(
            url,
            Some(5.0),
            Some("sess-abc".into()),
            Some("ch1".into()),
            true,
        )
        .unwrap();

        let rooms = client.room_list().await.unwrap();
        assert_eq!(rooms.request_id.as_deref(), Some("req-room-1"));
        assert_eq!(rooms.data, json!({ "rooms": [] }));

        // Redirects must NOT be followed.
        let redir_err = client
            .request(
                Method::GET,
                "/redirect",
                None,
                None,
                HttpTimeoutProfile::Fast,
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(
            redir_err.error.get("httpStatus").and_then(Value::as_u64),
            Some(302)
        );

        // Multipart upload works cleanly.
        let uploaded = client
            .request_multipart(
                Method::POST,
                "/api/channel/ch1/image",
                "file",
                "pic.png",
                b"PNGDATA".to_vec(),
                None,
                HttpTimeoutProfile::Runtime,
            )
            .await
            .unwrap();
        assert_eq!(uploaded.data["imageId"], "img-1");
    }

    #[tokio::test]
    async fn loopback_refused_with_desktop_exited_returns_friendly_error() {
        // Reserve and immediately release an ephemeral port so connection is refused.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let client = ConfluaClient::with_desktop_exited(
            format!("http://127.0.0.1:{port}"),
            Some(5.0),
            None,
            Some("ch1".into()),
            true,
            Arc::new(|| true),
        )
        .unwrap();

        let err = client.room_list().await.unwrap_err();
        assert_eq!(err.exit_code, 5);
        assert_eq!(err.code(), "conflua_exited");
        assert_eq!(err.message(), DESKTOP_EXITED_MESSAGE);

        let pub_err = client
            .request(
                Method::POST,
                "/api/channel/ch1/message",
                None,
                Some(&json!({})),
                HttpTimeoutProfile::Fast,
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(pub_err.code(), "conflua_exited");
        assert_eq!(pub_err.outcome(), Some("rejected"));
        assert_eq!(pub_err.message(), DESKTOP_EXITED_PUBLISH_MESSAGE);
    }

    #[test]
    fn desktop_exited_marker_detection() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_desktop_exited(dir.path()));
        std::fs::write(dir.path().join(LOCK_FILENAME), b"").unwrap();
        assert!(is_desktop_exited(dir.path()));

        // Active runtime.json with our own live PID overrides exited state.
        let rt = json!({ "pid": std::process::id(), "url": "http://127.0.0.1:9081" });
        std::fs::write(dir.path().join(RUNTIME_FILENAME), rt.to_string()).unwrap();
        assert!(!is_desktop_exited(dir.path()));
        assert_eq!(
            read_runtime_endpoint(dir.path()).as_deref(),
            Some("http://127.0.0.1:9081")
        );
    }
}
