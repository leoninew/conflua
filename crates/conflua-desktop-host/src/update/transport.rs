use crate::update::archive::{ArchiveVerificationError, DOWNLOAD_CHUNK_BYTES};
use crate::update::release::{
    extract_desktop_release_candidate, is_trusted_github_url, parse_sha256_text,
    select_desktop_release_from_list, DesktopPlatformTarget, ReleaseAssetCandidate,
    GITHUB_API_LATEST_URL, GITHUB_API_RELEASES_URL,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};
use thiserror::Error;
use tracing::debug;

pub const REQUEST_TIMEOUT_SECONDS: u64 = 15;
pub const DOWNLOAD_TIMEOUT_SECONDS: u64 = 30;
pub const DOWNLOAD_STREAM_MAX_ATTEMPTS: usize = 4;
pub const DOWNLOAD_RETRY_DELAY_MS: u64 = 250;
pub const MAX_JSON_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_SHA256_RESPONSE_BYTES: usize = 8 * 1024;

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("GitHub API returned HTTP {status}")]
    HttpStatus { status: u16, url: String },
    #[error("Timed out communicating with GitHub Releases")]
    Timeout,
    #[error("Download stream ended early ({downloaded} of {expected} bytes received)")]
    IncompleteDownload { downloaded: u64, expected: u64 },
    #[error("Refused untrusted URL: {0}")]
    UntrustedUrl(String),
    #[error("Transient network error: {0}")]
    TransientNetwork(String),
    #[error("{0}")]
    Network(String),
    #[error("{0}")]
    InvalidResponse(String),
    #[error(transparent)]
    Verification(#[from] ArchiveVerificationError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl TransportError {
    pub fn is_transient(&self) -> bool {
        matches!(
            self,
            Self::TransientNetwork(_) | Self::IncompleteDownload { .. }
        )
    }
}

pub struct HttpRequest {
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub timeout: Duration,
}

pub trait HttpResponseStream: Send {
    fn status(&self) -> u16;
    fn header(&self, name: &str) -> Option<String>;
    fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, TransportError>;
}

/// Pluggable HTTP transport for GitHub Releases, enabling deterministic zero-network unit tests.
pub trait UpdateHttpTransport: Send + Sync {
    fn get(&self, request: HttpRequest) -> Result<Box<dyn HttpResponseStream>, TransportError>;
}

fn block_on_runtime<F, T>(runtime: &tokio::runtime::Handle, fut: F) -> T
where
    F: std::future::Future<Output = T> + Send,
    T: Send,
{
    match tokio::runtime::Handle::try_current() {
        Ok(curr) if curr.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(|| runtime.block_on(fut))
        }
        Ok(_) => {
            let h = runtime.clone();
            std::thread::scope(|s| {
                s.spawn(move || h.block_on(fut))
                    .join()
                    .expect("desktop update HTTP transport thread panicked")
            })
        }
        Err(_) => runtime.block_on(fut),
    }
}

fn error_chain_contains(err: &(dyn std::error::Error + 'static), needle: &str) -> bool {
    let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(err);
    while let Some(e) = cur {
        if e.to_string().contains(needle) {
            return true;
        }
        cur = e.source();
    }
    false
}

/// Production `reqwest` + `rustls` (ring) transport enforcing trusted GitHub redirects.
pub struct ReqwestHttpTransport {
    client: reqwest::Client,
    runtime: tokio::runtime::Handle,
}

impl ReqwestHttpTransport {
    pub fn new(runtime: tokio::runtime::Handle) -> Result<Self, TransportError> {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let _guard = runtime.enter();
        let redirect = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 10 {
                return attempt.error("Too many redirects");
            }
            let target_url = attempt.url().to_string();
            if !is_trusted_github_url(&target_url) {
                return attempt.error(format!("Refused redirect to untrusted host: {target_url}"));
            }
            attempt.follow()
        });
        let client = reqwest::Client::builder()
            .redirect(redirect)
            .use_rustls_tls()
            .build()
            .map_err(|e| TransportError::Network(e.to_string()))?;
        Ok(Self { client, runtime })
    }
}

struct ReqwestStream {
    status: u16,
    headers: reqwest::header::HeaderMap,
    response: Option<reqwest::Response>,
    timeout: Duration,
    runtime: tokio::runtime::Handle,
}

impl Drop for ReqwestStream {
    fn drop(&mut self) {
        if let Some(resp) = self.response.take() {
            let _guard = self.runtime.enter();
            drop(resp);
        }
    }
}

impl HttpResponseStream for ReqwestStream {
    fn status(&self) -> u16 {
        self.status
    }

    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(ToOwned::to_owned)
    }

    fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        let Some(resp) = self.response.as_mut() else {
            return Ok(None);
        };
        let timeout = self.timeout;
        let res = block_on_runtime(&self.runtime, async {
            tokio::time::timeout(timeout, resp.chunk()).await
        });
        match res {
            Err(_) => Err(TransportError::Timeout),
            Ok(Ok(Some(bytes))) => Ok(Some(bytes.to_vec())),
            Ok(Ok(None)) => Ok(None),
            Ok(Err(err)) => {
                if err.is_timeout() {
                    Err(TransportError::Timeout)
                } else {
                    Err(TransportError::TransientNetwork(err.to_string()))
                }
            }
        }
    }
}

impl UpdateHttpTransport for ReqwestHttpTransport {
    fn get(&self, request: HttpRequest) -> Result<Box<dyn HttpResponseStream>, TransportError> {
        let client = self.client.clone();
        let timeout = request.timeout;
        let url_for_err = request.url.clone();
        let url = request.url;
        let headers = request.headers;
        // Evaluate `builder.send()` inside the async block so reqwest/tokio timers and I/O
        // reactor hooks execute within the Tokio runtime context even from plain OS threads.
        let response = block_on_runtime(&self.runtime, async move {
            let mut builder = client.get(&url);
            for (k, v) in headers {
                builder = builder.header(&k, &v);
            }
            tokio::time::timeout(timeout, builder.send()).await
        })
        .map_err(|_| TransportError::Timeout)?
        .map_err(|err| {
            let msg = err.to_string();
            if error_chain_contains(&err, "Refused redirect to untrusted host") {
                TransportError::UntrustedUrl(msg)
            } else if err.is_timeout() {
                TransportError::Timeout
            } else if err.is_connect() || err.is_request() {
                TransportError::TransientNetwork(msg)
            } else {
                TransportError::Network(msg)
            }
        })?;
        let status = response.status().as_u16();
        let resp_headers = response.headers().clone();
        if status >= 400 {
            return Err(TransportError::HttpStatus {
                status,
                url: url_for_err,
            });
        }
        Ok(Box::new(ReqwestStream {
            status,
            headers: resp_headers,
            response: Some(response),
            timeout,
            runtime: self.runtime.clone(),
        }))
    }
}

fn parse_content_length(stream: &dyn HttpResponseStream) -> Option<u64> {
    stream
        .header("content-length")
        .and_then(|s| s.trim().parse::<u64>().ok())
}

/// Parse HTTP `Content-Range: bytes START-END/TOTAL|*`.
pub fn parse_content_range(header: &str) -> Option<(u64, u64, Option<u64>)> {
    let trimmed = header.trim();
    let rest = trimmed
        .get(..6)
        .filter(|p| p.eq_ignore_ascii_case("bytes "))
        .map(|_| trimmed[6..].trim())?;
    let (range_part, total_part) = rest.split_once('/')?;
    let (start_s, end_s) = range_part.split_once('-')?;
    let start = start_s.parse::<u64>().ok()?;
    let end = end_s.parse::<u64>().ok()?;
    let total = if total_part == "*" {
        None
    } else {
        Some(total_part.parse::<u64>().ok()?)
    };
    if end < start {
        return None;
    }
    if let Some(t) = total {
        if end >= t {
            return None;
        }
    }
    Some((start, end, total))
}

fn build_github_request(
    url: &str,
    current_version: &str,
    extra_headers: &[(&str, &str)],
    timeout: Duration,
) -> Result<HttpRequest, TransportError> {
    if !is_trusted_github_url(url) {
        return Err(TransportError::UntrustedUrl(url.to_string()));
    }
    let mut headers = BTreeMap::new();
    headers.insert(
        "User-Agent".to_string(),
        format!("Conflua-Desktop/{current_version}"),
    );
    for (k, v) in extra_headers {
        headers.insert((*k).to_string(), (*v).to_string());
    }
    Ok(HttpRequest {
        url: url.to_string(),
        headers,
        timeout,
    })
}

fn read_bounded(
    stream: &mut dyn HttpResponseStream,
    max_bytes: usize,
) -> Result<Vec<u8>, TransportError> {
    let mut buf = Vec::new();
    while let Some(chunk) = stream.next_chunk()? {
        buf.extend_from_slice(&chunk);
        if buf.len() > max_bytes {
            return Ok(buf);
        }
    }
    Ok(buf)
}

fn fetch_with_retry<T>(
    transport: &dyn UpdateHttpTransport,
    url: &str,
    current_version: &str,
    extra_headers: &[(&str, &str)],
    mut read_fn: impl FnMut(&mut dyn HttpResponseStream) -> Result<T, TransportError>,
) -> Result<T, TransportError> {
    for attempt in 0..2 {
        let req = build_github_request(
            url,
            current_version,
            extra_headers,
            Duration::from_secs(REQUEST_TIMEOUT_SECONDS),
        )?;
        match transport.get(req).and_then(|mut s| read_fn(s.as_mut())) {
            Ok(val) => return Ok(val),
            Err(err) if attempt == 0 && err.is_transient() => {
                debug!("Retrying GitHub request after transient error: {err}");
                std::thread::sleep(Duration::from_millis(DOWNLOAD_RETRY_DELAY_MS));
            }
            Err(err) => return Err(err),
        }
    }
    unreachable!()
}

pub fn fetch_json(
    transport: &dyn UpdateHttpTransport,
    url: &str,
    current_version: &str,
) -> Result<Value, TransportError> {
    let raw = fetch_with_retry(
        transport,
        url,
        current_version,
        &[
            ("Accept", "application/vnd.github+json"),
            ("Connection", "close"),
        ],
        |stream| read_bounded(stream, MAX_JSON_RESPONSE_BYTES),
    )?;
    if raw.len() > MAX_JSON_RESPONSE_BYTES {
        return Err(TransportError::InvalidResponse(
            "GitHub API response exceeded size limit".to_string(),
        ));
    }
    serde_json::from_slice(&raw).map_err(|e| TransportError::InvalidResponse(e.to_string()))
}

pub fn fetch_sha256(
    transport: &dyn UpdateHttpTransport,
    url: &str,
    current_version: &str,
) -> Result<String, TransportError> {
    if !is_trusted_github_url(url) {
        return Err(TransportError::Verification(ArchiveVerificationError::new(
            format!("Refused untrusted SHA-256 URL: {url}"),
        )));
    }
    let raw = fetch_with_retry(transport, url, current_version, &[], |stream| {
        read_bounded(stream, MAX_SHA256_RESPONSE_BYTES)
    })?;
    if raw.len() > MAX_SHA256_RESPONSE_BYTES {
        return Err(TransportError::Verification(ArchiveVerificationError::new(
            "SHA-256 checksum asset exceeded size limit",
        )));
    }
    let text = String::from_utf8_lossy(&raw);
    parse_sha256_text(&text).ok_or_else(|| {
        TransportError::Verification(ArchiveVerificationError::new(
            "SHA-256 checksum asset did not contain a valid digest",
        ))
    })
}

pub fn fetch_latest_candidate(
    transport: &dyn UpdateHttpTransport,
    target: DesktopPlatformTarget,
    current_version: &str,
) -> Result<Option<ReleaseAssetCandidate>, TransportError> {
    match fetch_json(transport, GITHUB_API_LATEST_URL, current_version) {
        Ok(payload) => {
            if let Some(candidate) = extract_desktop_release_candidate(&payload, target) {
                return Ok(Some(candidate));
            }
        }
        Err(TransportError::HttpStatus { status: 404, .. }) => {}
        Err(err) => return Err(err),
    }

    let releases_payload = fetch_json(transport, GITHUB_API_RELEASES_URL, current_version)?;
    Ok(select_desktop_release_from_list(&releases_payload, target))
}

#[allow(clippy::too_many_arguments)]
pub fn download_archive_stream(
    transport: &dyn UpdateHttpTransport,
    url: &str,
    dest_path: &Path,
    current_version: &str,
    expected_size: Option<u64>,
    cancel_check: &dyn Fn() -> bool,
    on_progress: &dyn Fn(u64, Option<u64>),
    progress_interval: Duration,
    max_attempts: usize,
    retry_delay: Duration,
) -> Result<Option<(u64, String, Option<u64>)>, TransportError> {
    let attempts = max_attempts.max(1);
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut total = expected_size;
    let mut last_emit = Instant::now();

    for attempt in 0..attempts {
        if cancel_check() {
            let _ = std::fs::remove_file(dest_path);
            return Ok(None);
        }

        let can_resume = downloaded > 0
            && expected_size.is_none_or(|exp| downloaded < exp)
            && dest_path.is_file()
            && std::fs::metadata(dest_path)
                .map(|m| m.len() == downloaded)
                .unwrap_or(false);
        if !can_resume {
            downloaded = 0;
            hasher = Sha256::new();
        }
        let resume_offset = if can_resume { downloaded } else { 0 };
        let range_val = format!("bytes={resume_offset}-");
        let extra: Vec<(&str, &str)> = if resume_offset > 0 {
            vec![("Range", &range_val)]
        } else {
            Vec::new()
        };
        let req = build_github_request(
            url,
            current_version,
            &extra,
            Duration::from_secs(DOWNLOAD_TIMEOUT_SECONDS),
        )?;

        let attempt_res = (|| -> Result<Option<(u64, String, Option<u64>)>, TransportError> {
            let mut stream = transport.get(req)?;
            let status_code = stream.status();
            let content_len = parse_content_length(stream.as_ref());
            let content_range = stream
                .header("content-range")
                .and_then(|h| parse_content_range(&h));

            let mut resuming = false;
            let mut expected_attempt_bytes = content_len;

            if resume_offset > 0 && status_code == 206 {
                if let Some((r_start, r_end, r_total)) = content_range {
                    let range_ok = r_start == resume_offset
                        && expected_size.is_none_or(|exp| r_total.is_none_or(|rt| rt == exp));
                    let range_len = r_end - r_start + 1;
                    if range_ok && content_len.is_none_or(|cl| cl == range_len) {
                        resuming = true;
                        expected_attempt_bytes = Some(range_len);
                        if let Some(rt) = r_total {
                            total = Some(rt);
                        } else if total.is_none() {
                            total = Some(r_end + 1);
                        }
                    } else {
                        return Err(TransportError::IncompleteDownload {
                            downloaded: 0,
                            expected: expected_size.unwrap_or(0),
                        });
                    }
                } else {
                    return Err(TransportError::IncompleteDownload {
                        downloaded: 0,
                        expected: expected_size.unwrap_or(0),
                    });
                }
            }

            if !resuming {
                downloaded = 0;
                hasher = Sha256::new();
                if let Some(cl) = content_len {
                    total = Some(cl);
                }
                expected_attempt_bytes = content_len;
            }

            let mut output: File = if resuming {
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dest_path)?
            } else {
                File::create(dest_path)?
            };

            let mut attempt_bytes: u64 = 0;
            while let Some(chunk) = stream.next_chunk()? {
                if cancel_check() {
                    drop(output);
                    let _ = std::fs::remove_file(dest_path);
                    return Ok(None);
                }
                if chunk.is_empty() {
                    continue;
                }
                for slice in chunk.chunks(DOWNLOAD_CHUNK_BYTES) {
                    output.write_all(slice)?;
                    hasher.update(slice);
                    let len = slice.len() as u64;
                    attempt_bytes += len;
                    downloaded += len;
                    if last_emit.elapsed() >= progress_interval {
                        last_emit = Instant::now();
                        on_progress(downloaded, total);
                    }
                }
            }
            output.flush()?;

            if cancel_check() {
                drop(output);
                let _ = std::fs::remove_file(dest_path);
                return Ok(None);
            }

            if let Some(exp_attempt) = expected_attempt_bytes {
                if attempt_bytes < exp_attempt {
                    let exp_total = total.unwrap_or(resume_offset + exp_attempt);
                    return Err(TransportError::IncompleteDownload {
                        downloaded,
                        expected: exp_total,
                    });
                }
            } else if let Some(exp_total) = expected_size {
                if downloaded < exp_total {
                    return Err(TransportError::IncompleteDownload {
                        downloaded,
                        expected: exp_total,
                    });
                }
            }

            Ok(Some((
                downloaded,
                hex::encode(hasher.clone().finalize()),
                total,
            )))
        })();

        match attempt_res {
            Ok(done) => return Ok(done),
            Err(TransportError::HttpStatus { status: 416, .. })
                if resume_offset > 0 && attempt + 1 < attempts =>
            {
                downloaded = 0;
                hasher = Sha256::new();
                let _ = std::fs::remove_file(dest_path);
                continue;
            }
            Err(TransportError::IncompleteDownload { downloaded: 0, .. })
                if resume_offset > 0 && attempt + 1 < attempts =>
            {
                downloaded = 0;
                hasher = Sha256::new();
                let _ = std::fs::remove_file(dest_path);
                continue;
            }
            Err(err) => {
                if cancel_check() {
                    let _ = std::fs::remove_file(dest_path);
                    return Ok(None);
                }
                if attempt + 1 < attempts && err.is_transient() {
                    if !retry_delay.is_zero() && !cancel_check() {
                        std::thread::sleep(retry_delay * (attempt as u32 + 1));
                    }
                    continue;
                }
                return Err(err);
            }
        }
    }
    unreachable!()
}
