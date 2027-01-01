//! Static SPA, bilingual Portal, and `/docs/` documentation hosting with per-file SHA-256 CSP.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{OnceLock, RwLock};
use std::time::UNIX_EPOCH;

use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, LOCATION};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode};
use axum::response::Response;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use conflua_protocol::DEVICE_QUERY_PARAM;
use percent_encoding::percent_decode_str;
use regex::bytes::Regex as BytesRegex;
use sha2::{Digest, Sha256};

const CF_ANALYTICS_SCRIPT_ORIGIN: &str = "https://static.cloudflareinsights.com";
const CF_ANALYTICS_CONNECT_ORIGIN: &str = "https://cloudflareinsights.com";

fn inline_script_re() -> &'static BytesRegex {
    static RE: OnceLock<BytesRegex> = OnceLock::new();
    RE.get_or_init(|| {
        BytesRegex::new(r"(?is)<script([^>]*)>(.*?)</script>").expect("valid inline script regex")
    })
}

fn script_src_attr_re() -> &'static BytesRegex {
    static RE: OnceLock<BytesRegex> = OnceLock::new();
    RE.get_or_init(|| BytesRegex::new(r"(?i)\bsrc\s*=").expect("valid script src regex"))
}

fn cf_analytics_script_src_re() -> &'static BytesRegex {
    static RE: OnceLock<BytesRegex> = OnceLock::new();
    RE.get_or_init(|| {
        BytesRegex::new(
            r#"(?i)\bsrc\s*=\s*(?:"https://static\.cloudflareinsights\.com/beacon\.min\.js(?:[/?#][^"]*)?"|'https://static\.cloudflareinsights\.com/beacon\.min\.js(?:[/?#][^']*)?')"#,
        )
        .expect("valid cf analytics regex")
    })
}

#[derive(Debug, Clone, Default)]
pub struct StaticOptions {
    pub static_dir: String,
    pub portal_dir: String,
    pub docs_dir: String,
}

#[derive(Debug, Clone)]
struct CspCacheEntry {
    mod_nanos: i128,
    size: u64,
    csp: String,
}

pub struct StaticHandler {
    root_abs: PathBuf,
    portal_abs: Option<PathBuf>,
    docs_abs: Option<PathBuf>,
    csp_cache: RwLock<HashMap<PathBuf, CspCacheEntry>>,
}

impl StaticHandler {
    pub fn new(static_dir: impl Into<String>) -> Result<Self, String> {
        Self::new_with_options(StaticOptions {
            static_dir: static_dir.into(),
            portal_dir: String::new(),
            docs_dir: String::new(),
        })
    }

    pub fn new_with_options(opts: StaticOptions) -> Result<Self, String> {
        let root_abs = to_abs_path(&opts.static_dir)?;
        let portal_abs = if opts.portal_dir.trim().is_empty() {
            None
        } else {
            Some(to_abs_path(opts.portal_dir.trim())?)
        };
        let docs_abs = if opts.docs_dir.trim().is_empty() {
            None
        } else {
            Some(to_abs_path(opts.docs_dir.trim())?)
        };
        Ok(Self {
            root_abs,
            portal_abs,
            docs_abs,
            csp_cache: RwLock::new(HashMap::new()),
        })
    }

    pub fn build_csp(&self) -> String {
        self.build_csp_for_file(&self.root_abs.join("index.html"))
    }

    pub fn build_csp_for_file(&self, html_path: &Path) -> String {
        let (mod_nanos, size) = match fs::metadata(html_path) {
            Ok(meta) => {
                let nanos = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos() as i128)
                    .unwrap_or(0);
                (nanos, meta.len())
            }
            Err(_) => (0, 0),
        };

        {
            let guard = self.csp_cache.read().unwrap_or_else(|p| p.into_inner());
            if let Some(entry) = guard.get(html_path) {
                if !entry.csp.is_empty() && entry.mod_nanos == mod_nanos && entry.size == size {
                    return entry.csp.clone();
                }
            }
        }

        let mut script_hashes = String::new();
        let mut allow_cf_analytics = false;
        if let Ok(raw) = fs::read(html_path) {
            let mut hashes = Vec::new();
            let mut seen = HashSet::new();
            for caps in inline_script_re().captures_iter(&raw) {
                let attrs = caps.get(1).map_or(&[][..], |m| m.as_bytes());
                let body = caps.get(2).map_or(&[][..], |m| m.as_bytes());
                if script_src_attr_re().is_match(attrs) {
                    if cf_analytics_script_src_re().is_match(attrs) {
                        allow_cf_analytics = true;
                    }
                    continue;
                }
                if body.is_empty() {
                    continue;
                }
                let sum = Sha256::digest(body);
                let token = format!("'sha256-{}'", STANDARD.encode(sum));
                if seen.insert(token.clone()) {
                    hashes.push(token);
                }
            }
            if !hashes.is_empty() {
                script_hashes = format!(" {}", hashes.join(" "));
            }
        }

        let mut script_src = format!("script-src 'self'{script_hashes}");
        let mut connect_src = "connect-src 'self' ws: wss:".to_string();
        if allow_cf_analytics {
            script_src.push(' ');
            script_src.push_str(CF_ANALYTICS_SCRIPT_ORIGIN);
            connect_src.push(' ');
            connect_src.push_str(CF_ANALYTICS_CONNECT_ORIGIN);
        }

        let csp = [
            "default-src 'self'",
            &script_src,
            "style-src 'self' 'unsafe-inline'",
            "img-src 'self' data: blob: https:",
            "font-src 'self' data:",
            &connect_src,
            "object-src 'none'",
            "base-uri 'self'",
            "form-action 'self'",
            "frame-ancestors 'none'",
        ]
        .join("; ");

        let mut guard = self.csp_cache.write().unwrap_or_else(|p| p.into_inner());
        guard.insert(
            html_path.to_path_buf(),
            CspCacheEntry {
                mod_nanos,
                size,
                csp: csp.clone(),
            },
        );
        csp
    }

    pub fn handle(&self, method: &Method, raw_escaped_path: &str, raw_query: &str) -> Response {
        let default_csp = self.build_csp();
        if *method != Method::GET && *method != Method::HEAD {
            let mut resp = Response::new(Body::empty());
            *resp.status_mut() = StatusCode::METHOD_NOT_ALLOWED;
            apply_security_headers(&mut resp, &default_csp);
            return resp;
        }

        let lower_escaped = raw_escaped_path.to_ascii_lowercase();
        if lower_escaped.contains("%2f")
            || lower_escaped.contains("%5c")
            || lower_escaped.contains("%00")
            || raw_escaped_path.contains('\\')
            || raw_escaped_path.contains('\0')
        {
            return not_found_response(&default_csp);
        }

        let Ok(decoded_path) = percent_decode_str(raw_escaped_path).decode_utf8() else {
            return not_found_response(&default_csp);
        };
        if decoded_path.contains('\\')
            || decoded_path.contains('\0')
            || decoded_path.split('/').any(|seg| seg == "..")
        {
            return not_found_response(&default_csp);
        }

        let req_path = clean_url_path(&decoded_path);
        let has_trailing_slash = decoded_path.ends_with('/');

        if let Some(ref docs_abs) = self.docs_abs {
            if req_path == "/docs" || req_path.starts_with("/docs/") {
                return self.serve_docs(
                    method,
                    docs_abs,
                    &req_path,
                    has_trailing_slash,
                    &default_csp,
                );
            }
        }

        if let Some(ref portal_abs) = self.portal_abs {
            if let Some(resp) = self.try_serve_portal(
                method,
                portal_abs,
                &req_path,
                raw_query,
                has_trailing_slash,
                &default_csp,
            ) {
                return resp;
            }
        }

        let mut rel = req_path.strip_prefix('/').unwrap_or(&req_path);
        if rel == "static" {
            rel = "";
        } else if let Some(stripped) = rel.strip_prefix("static/") {
            rel = stripped;
        }

        if !rel.is_empty() {
            let candidate = join_relative_slash(&self.root_abs, rel);
            if is_inside_dir(&self.root_abs, &candidate) && is_regular_file(&candidate) {
                if rel.eq_ignore_ascii_case("index.html") {
                    return self.serve_spa_index(method, &candidate, &default_csp);
                }
                let cache_control = if rel.starts_with("assets/") {
                    "public, max-age=31536000, immutable"
                } else if matches!(rel, "sw.js" | "manifest.webmanifest") {
                    "no-cache"
                } else {
                    "public, max-age=3600"
                };
                return self.serve_file(method, &candidate, cache_control, &default_csp);
            }
            if has_path_ext(rel) || rel == "assets" || rel.starts_with("assets/") {
                return not_found_response(&default_csp);
            }
        }

        let index_file = self.root_abs.join("index.html");
        if !is_regular_file(&index_file) {
            return not_found_response(&default_csp);
        }
        self.serve_spa_index(method, &index_file, &default_csp)
    }

    #[allow(clippy::too_many_arguments)]
    fn try_serve_portal(
        &self,
        method: &Method,
        portal_abs: &Path,
        req_path: &str,
        raw_query: &str,
        has_trailing_slash: bool,
        default_csp: &str,
    ) -> Option<Response> {
        if req_path == "/" && !has_query_param(raw_query, DEVICE_QUERY_PARAM) {
            let index_file = portal_abs.join("index.html");
            if is_regular_file(&index_file) {
                return Some(self.serve_file(method, &index_file, "no-cache", default_csp));
            }
            return None;
        }

        if req_path == "/en" {
            let index_file = portal_abs.join("en").join("index.html");
            if !is_regular_file(&index_file) {
                return None;
            }
            if !has_trailing_slash {
                return Some(redirect_301("/en/", default_csp));
            }
            return Some(self.serve_file(method, &index_file, "no-cache", default_csp));
        }

        if req_path == "/portal" || req_path.starts_with("/portal/") {
            let rel = req_path.strip_prefix('/').unwrap_or(req_path);
            let candidate = join_relative_slash(portal_abs, rel);
            if is_inside_dir(portal_abs, &candidate) && is_regular_file(&candidate) {
                let cc = if is_html_ext(&candidate) {
                    "no-cache"
                } else {
                    "public, max-age=3600"
                };
                return Some(self.serve_file(method, &candidate, cc, default_csp));
            }
            return Some(not_found_response(default_csp));
        }

        if req_path == "/robots.txt" || req_path == "/sitemap.xml" {
            let candidate = portal_abs.join(req_path.strip_prefix('/').unwrap_or(req_path));
            if is_inside_dir(portal_abs, &candidate) && is_regular_file(&candidate) {
                return Some(self.serve_file(
                    method,
                    &candidate,
                    "public, max-age=3600",
                    default_csp,
                ));
            }
            return None;
        }

        if req_path == "/manifest.webmanifest" || req_path == "/static/manifest.webmanifest" {
            let candidate = portal_abs.join("manifest.webmanifest");
            if is_inside_dir(portal_abs, &candidate) && is_regular_file(&candidate) {
                return Some(self.serve_file(method, &candidate, "no-cache", default_csp));
            }
            return None;
        }

        None
    }

    fn serve_docs(
        &self,
        method: &Method,
        docs_abs: &Path,
        req_path: &str,
        has_trailing_slash: bool,
        default_csp: &str,
    ) -> Response {
        if req_path == "/docs" && !has_trailing_slash {
            return redirect_301("/docs/", default_csp);
        }

        let sub = req_path
            .strip_prefix("/docs")
            .unwrap_or("")
            .trim_start_matches('/');
        if sub.is_empty() {
            let index_file = docs_abs.join("index.html");
            if is_regular_file(&index_file) {
                return self.serve_file(method, &index_file, "no-cache", default_csp);
            }
            return self.serve_docs_not_found(method, docs_abs, default_csp);
        }

        let candidate = join_relative_slash(docs_abs, sub);
        if !is_inside_dir(docs_abs, &candidate) {
            return not_found_response(default_csp);
        }

        if let Ok(meta) = fs::metadata(&candidate) {
            if meta.is_dir() {
                let index_file = candidate.join("index.html");
                if is_regular_file(&index_file) {
                    if !has_trailing_slash {
                        return redirect_301(&format!("{req_path}/"), default_csp);
                    }
                    return self.serve_file(method, &index_file, "no-cache", default_csp);
                }
                return self.serve_docs_not_found(method, docs_abs, default_csp);
            }
            let cc = if sub.starts_with("assets/") {
                "public, max-age=31536000, immutable"
            } else if is_html_ext(&candidate) {
                "no-cache"
            } else {
                "public, max-age=3600"
            };
            return self.serve_file(method, &candidate, cc, default_csp);
        }

        self.serve_docs_not_found(method, docs_abs, default_csp)
    }

    fn serve_docs_not_found(
        &self,
        method: &Method,
        docs_abs: &Path,
        default_csp: &str,
    ) -> Response {
        let not_found_file = docs_abs.join("404.html");
        if is_inside_dir(docs_abs, &not_found_file) && is_regular_file(&not_found_file) {
            if let Ok(raw) = fs::read(&not_found_file) {
                let csp = self.build_csp_for_file(&not_found_file);
                let body = if *method == Method::HEAD {
                    Body::empty()
                } else {
                    Body::from(raw)
                };
                let mut resp = Response::new(body);
                *resp.status_mut() = StatusCode::NOT_FOUND;
                apply_security_headers(&mut resp, &csp);
                resp.headers_mut()
                    .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
                resp.headers_mut().insert(
                    CONTENT_TYPE,
                    HeaderValue::from_static("text/html; charset=utf-8"),
                );
                return resp;
            }
        }
        not_found_response(default_csp)
    }

    fn serve_file(
        &self,
        method: &Method,
        file_path: &Path,
        cache_control: &str,
        default_csp: &str,
    ) -> Response {
        let Ok(raw) = fs::read(file_path) else {
            return not_found_response(default_csp);
        };
        let csp = if is_html_ext(file_path) {
            self.build_csp_for_file(file_path)
        } else {
            default_csp.to_string()
        };
        let content_type = content_type_for_path(file_path);
        let body = if *method == Method::HEAD {
            Body::empty()
        } else {
            Body::from(raw)
        };
        let mut resp = Response::new(body);
        *resp.status_mut() = StatusCode::OK;
        apply_security_headers(&mut resp, &csp);
        if let Ok(cc) = HeaderValue::from_str(cache_control) {
            resp.headers_mut().insert(CACHE_CONTROL, cc);
        }
        if let Ok(ct) = HeaderValue::from_str(&content_type) {
            resp.headers_mut().insert(CONTENT_TYPE, ct);
        }
        resp
    }

    fn serve_spa_index(&self, method: &Method, file_path: &Path, default_csp: &str) -> Response {
        let Ok(raw) = fs::read(file_path) else {
            return not_found_response(default_csp);
        };
        let csp = self.build_csp_for_file(file_path);
        let rendered = inject_access_mode_meta(&raw, "gate");
        let body = if *method == Method::HEAD {
            Body::empty()
        } else {
            Body::from(rendered)
        };
        let mut resp = Response::new(body);
        *resp.status_mut() = StatusCode::OK;
        apply_security_headers(&mut resp, &csp);
        resp.headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        resp.headers_mut().insert(
            CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        );
        resp
    }
}

fn inject_access_mode_meta(html: &[u8], mode: &str) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(html) else {
        return html.to_vec();
    };
    if text.contains(r#"name="conflua-access-mode""#) || text.contains("name='conflua-access-mode'")
    {
        return html.to_vec();
    }
    let tag = format!(r#"<meta name="conflua-access-mode" content="{mode}" />"#);
    let lower = text.to_ascii_lowercase();
    if let Some(pos) = lower.find("</head>") {
        let mut out = String::with_capacity(text.len() + tag.len());
        out.push_str(&text[..pos]);
        out.push_str(&tag);
        out.push_str(&text[pos..]);
        return out.into_bytes();
    }
    if let Some(pos) = lower.find("<head>") {
        let insert_at = pos + "<head>".len();
        let mut out = String::with_capacity(text.len() + tag.len());
        out.push_str(&text[..insert_at]);
        out.push_str(&tag);
        out.push_str(&text[insert_at..]);
        return out.into_bytes();
    }
    html.to_vec()
}

fn apply_security_headers(resp: &mut Response, csp: &str) {
    let hdr = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(csp) {
        hdr.insert(HeaderName::from_static("content-security-policy"), v);
    }
    hdr.insert(
        HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static("DENY"),
    );
    hdr.insert(
        HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("same-origin"),
    );
    hdr.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    hdr.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    );
}

fn not_found_response(csp: &str) -> Response {
    let mut resp = Response::new(Body::from("404 page not found\n"));
    *resp.status_mut() = StatusCode::NOT_FOUND;
    apply_security_headers(&mut resp, csp);
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    resp
}

fn redirect_301(location: &str, csp: &str) -> Response {
    let mut resp = Response::new(Body::empty());
    *resp.status_mut() = StatusCode::MOVED_PERMANENTLY;
    apply_security_headers(&mut resp, csp);
    if let Ok(loc) = HeaderValue::from_str(location) {
        resp.headers_mut().insert(LOCATION, loc);
    }
    resp
}

fn to_abs_path(raw: &str) -> Result<PathBuf, String> {
    let p = Path::new(raw);
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|err| format!("resolve current dir: {err}"))?
            .join(p)
    };
    Ok(normalize_lexical(&abs))
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn clean_url_path(raw: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in raw.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", parts.join("/"))
    }
}

fn join_relative_slash(base: &Path, rel: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for seg in rel.split('/') {
        if !seg.is_empty() {
            out.push(seg);
        }
    }
    normalize_lexical(&out)
}

fn is_regular_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_file())
}

fn is_inside_dir(base: &Path, target: &Path) -> bool {
    let norm_base = normalize_lexical(base);
    let norm_target = normalize_lexical(target);
    norm_target.starts_with(&norm_base)
}

fn is_html_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
}

fn has_path_ext(rel: &str) -> bool {
    let last = rel.rsplit('/').next().unwrap_or(rel);
    last.contains('.')
}

fn content_type_for_path(path: &Path) -> String {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "webmanifest" => "application/manifest+json; charset=utf-8".to_string(),
        "html" | "htm" => "text/html; charset=utf-8".to_string(),
        "js" | "mjs" => "text/javascript; charset=utf-8".to_string(),
        "css" => "text/css; charset=utf-8".to_string(),
        "json" => "application/json; charset=utf-8".to_string(),
        "svg" => "image/svg+xml".to_string(),
        "xml" => "application/xml; charset=utf-8".to_string(),
        "txt" => "text/plain; charset=utf-8".to_string(),
        _ => mime_guess::from_path(path)
            .first_or_octet_stream()
            .essence_str()
            .to_string(),
    }
}

fn has_query_param(raw_query: &str, target_key: &str) -> bool {
    if raw_query.is_empty() {
        return false;
    }
    for segment in raw_query.split('&') {
        if segment.is_empty() {
            continue;
        }
        let raw_key = segment.split_once('=').map_or(segment, |(k, _)| k);
        let decoded = percent_decode_str(&raw_key.replace('+', " "))
            .decode_utf8()
            .map(|c| c.into_owned())
            .unwrap_or_else(|_| raw_key.to_string());
        if decoded == target_key {
            return true;
        }
    }
    false
}
