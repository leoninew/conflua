use std::io::Write;

use axum::body::{to_bytes, Body, HttpBody};
use axum::extract::Request;
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use flate2::write::GzEncoder;
use flate2::Compression;

/// Minimum response body size (bytes) eligible for on-the-fly gzip compression.
pub const MIN_GZIP_BYTES: usize = 1024;

/// Upper bound on buffered response body size for on-the-fly compression (16 MiB).
const MAX_GZIP_BUFFER_BYTES: usize = 16 * 1024 * 1024;

/// Threshold above which synchronous gzip encoding is offloaded to `spawn_blocking`.
const BLOCKING_COMPRESS_THRESHOLD_BYTES: usize = 64 * 1024;

/// Return `true` when the request's `Accept-Encoding` headers permit `gzip` with `q > 0`.
pub fn request_accepts_gzip(headers: &HeaderMap) -> bool {
    for raw_val in headers.get_all(header::ACCEPT_ENCODING) {
        let Ok(text) = raw_val.to_str() else {
            continue;
        };
        for item in text.split(',') {
            let mut parts = item.split(';');
            let Some(encoding) = parts.next().map(|s| s.trim().to_ascii_lowercase()) else {
                continue;
            };
            if encoding != "gzip" && encoding != "x-gzip" {
                continue;
            }
            let mut q: f32 = 1.0;
            for param in parts {
                let param = param.trim();
                if let Some((k, v)) = param.split_once('=') {
                    if k.trim().eq_ignore_ascii_case("q") {
                        if let Ok(parsed) = v.trim().parse::<f32>() {
                            q = parsed;
                        }
                    }
                }
            }
            if q > 0.0 {
                return true;
            }
        }
    }
    false
}

/// Return `true` when a response `Content-Type` is eligible for gzip compression.
pub fn is_compressible_content_type(content_type: &str) -> bool {
    let media_type = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if media_type.is_empty() || media_type == "text/event-stream" {
        return false;
    }
    if media_type == "application/json"
        || media_type == "application/javascript"
        || media_type == "application/x-javascript"
        || media_type == "image/svg+xml"
        || media_type.starts_with("text/")
    {
        return true;
    }
    if let Some((type_part, subtype)) = media_type.split_once('/') {
        return !type_part.is_empty()
            && !subtype.contains('/')
            && subtype.ends_with("+json")
            && subtype.len() > "+json".len();
    }
    false
}

fn response_already_encoded(headers: &HeaderMap) -> bool {
    headers.get(header::CONTENT_ENCODING).is_some_and(|val| {
        val.to_str()
            .map(|s| {
                let trimmed = s.trim();
                !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("identity")
            })
            .unwrap_or(true)
    })
}

fn append_vary_accept_encoding(headers: &mut HeaderMap) {
    let already_present = headers.get_all(header::VARY).iter().any(|val| {
        val.to_str().is_ok_and(|s| {
            s.split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("accept-encoding"))
        })
    });
    if already_present {
        return;
    }
    if let Some(existing) = headers.get(header::VARY).and_then(|v| v.to_str().ok()) {
        let merged = format!("{}, Accept-Encoding", existing.trim());
        if let Ok(hv) = HeaderValue::from_str(&merged) {
            headers.insert(header::VARY, hv);
            return;
        }
    }
    headers.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
}

fn gzip_bytes(raw: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::with_capacity(raw.len() / 2), Compression::fast());
    encoder.write_all(raw)?;
    encoder.finish()
}

/// Lightweight Axum gzip response compression middleware powered by `flate2`.
///
/// Compresses eligible text/JSON/JS/SVG responses >= 1024 bytes when the client sends
/// `Accept-Encoding: gzip`, while streaming through SSE, WebSocket upgrades (`101`),
/// already-encoded responses, and binary images untouched without buffering.
pub async fn gzip_compression_middleware(request: Request, next: Next) -> Response {
    let is_head = request.method() == Method::HEAD;
    let accepts_gzip = !is_head && request_accepts_gzip(request.headers());
    let response = next.run(request).await;

    if !accepts_gzip {
        return response;
    }

    let status = response.status();
    if status.is_informational()
        || status == StatusCode::NO_CONTENT
        || status == StatusCode::NOT_MODIFIED
    {
        return response;
    }

    if response_already_encoded(response.headers()) {
        return response;
    }

    let is_compressible = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(is_compressible_content_type);
    if !is_compressible {
        return response;
    }

    match response.headers().get(header::CONTENT_LENGTH) {
        Some(raw_len) => {
            let Some(len) = raw_len
                .to_str()
                .ok()
                .and_then(|s| s.trim().parse::<usize>().ok())
            else {
                return response;
            };
            if !(MIN_GZIP_BYTES..=MAX_GZIP_BUFFER_BYTES).contains(&len) {
                return response;
            }
            if response.body().size_hint().lower() > MAX_GZIP_BUFFER_BYTES as u64 {
                return response;
            }
        }
        None => {
            let hint = response.body().size_hint();
            if hint.lower() > MAX_GZIP_BUFFER_BYTES as u64 {
                return response;
            }
            match hint.upper() {
                // Unknown-length streaming response without Content-Length: pass through
                // untouched so we never buffer unbounded streams or risk dropping the body.
                None => return response,
                Some(upper) if upper > MAX_GZIP_BUFFER_BYTES as u64 => return response,
                Some(upper) if upper < MIN_GZIP_BYTES as u64 => return response,
                Some(_) => {}
            }
        }
    }

    let (mut parts, body) = response.into_parts();
    let Ok(raw_bytes) = to_bytes(body, MAX_GZIP_BUFFER_BYTES).await else {
        return Response::from_parts(parts, Body::empty());
    };

    if raw_bytes.len() < MIN_GZIP_BYTES {
        return Response::from_parts(parts, Body::from(raw_bytes));
    }

    let compressed_res = if raw_bytes.len() >= BLOCKING_COMPRESS_THRESHOLD_BYTES {
        let owned = raw_bytes.clone();
        tokio::task::spawn_blocking(move || gzip_bytes(&owned))
            .await
            .ok()
            .and_then(Result::ok)
    } else {
        gzip_bytes(&raw_bytes).ok()
    };

    let Some(compressed) = compressed_res else {
        return Response::from_parts(parts, Body::from(raw_bytes));
    };

    if compressed.len() >= raw_bytes.len() {
        return Response::from_parts(parts, Body::from(raw_bytes));
    }

    parts
        .headers
        .insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    append_vary_accept_encoding(&mut parts.headers);
    parts.headers.remove(header::CONTENT_LENGTH);
    if let Ok(len_val) = HeaderValue::from_str(&compressed.len().to_string()) {
        parts.headers.insert(header::CONTENT_LENGTH, len_val);
    }

    Response::from_parts(parts, Body::from(compressed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Bytes;
    use axum::middleware;
    use axum::response::IntoResponse;
    use axum::routing::get;
    use axum::Router;
    use flate2::read::GzDecoder;
    use futures_util::stream;
    use std::convert::Infallible;
    use std::io::Read;
    use tower::ServiceExt;

    fn test_app() -> Router {
        let large_json = serde_json::json!({
            "items": (0..120).map(|i| format!("message-payload-entry-{i:04}")).collect::<Vec<_>>()
        })
        .to_string();
        let large_js = "export const message = 'hello conflua world';\n".repeat(80);
        let large_png = vec![0x89u8; 4096];

        Router::new()
            .route(
                "/json-large",
                get({
                    let payload = large_json.clone();
                    move || async move {
                        (
                            [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
                            payload,
                        )
                    }
                }),
            )
            .route(
                "/json-small",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE, "application/json")],
                        r#"{"ok":true}"#,
                    )
                }),
            )
            .route(
                "/app.js",
                get({
                    let js = large_js.clone();
                    move || async move { ([(header::CONTENT_TYPE, "application/javascript")], js) }
                }),
            )
            .route(
                "/image.png",
                get({
                    let png = large_png.clone();
                    move || async move { ([(header::CONTENT_TYPE, "image/png")], png) }
                }),
            )
            .route(
                "/precompressed",
                get({
                    let payload = large_json;
                    move || async move {
                        (
                            [
                                (header::CONTENT_TYPE, "application/json"),
                                (header::CONTENT_ENCODING, "br"),
                            ],
                            payload,
                        )
                    }
                }),
            )
            .route(
                "/sse",
                get(|| async {
                    let s = stream::iter(vec![Ok::<Bytes, Infallible>(Bytes::from(
                        "data: ".to_string() + &"x".repeat(2048) + "\n\n",
                    ))]);
                    Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
                        .body(Body::from_stream(s))
                        .unwrap()
                        .into_response()
                }),
            )
            .layer(middleware::from_fn(gzip_compression_middleware))
    }

    #[tokio::test]
    async fn compresses_large_json_and_js_when_gzip_accepted() {
        let app = test_app();

        for path in ["/json-large", "/app.js"] {
            let plain_resp = app
                .clone()
                .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(plain_resp.status(), StatusCode::OK);
            assert!(plain_resp.headers().get(header::CONTENT_ENCODING).is_none());
            let plain_bytes = to_bytes(plain_resp.into_body(), usize::MAX).await.unwrap();
            assert!(plain_bytes.len() >= MIN_GZIP_BYTES);

            let gzip_resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(path)
                        .header(header::ACCEPT_ENCODING, "br, gzip;q=0.8")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(gzip_resp.status(), StatusCode::OK);
            assert_eq!(
                gzip_resp
                    .headers()
                    .get(header::CONTENT_ENCODING)
                    .and_then(|v| v.to_str().ok()),
                Some("gzip")
            );
            assert_eq!(
                gzip_resp
                    .headers()
                    .get(header::VARY)
                    .and_then(|v| v.to_str().ok()),
                Some("Accept-Encoding")
            );
            let compressed_bytes = to_bytes(gzip_resp.into_body(), usize::MAX).await.unwrap();
            assert!(compressed_bytes.len() < plain_bytes.len());

            let mut decoder = GzDecoder::new(&compressed_bytes[..]);
            let mut decoded = Vec::new();
            decoder.read_to_end(&mut decoded).unwrap();
            assert_eq!(decoded, plain_bytes.as_ref());
        }
    }

    #[tokio::test]
    async fn skips_small_bodies_images_sse_precompressed_and_q_zero() {
        let app = test_app();

        // Small JSON (< 1024 bytes) stays uncompressed
        let small = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/json-small")
                    .header(header::ACCEPT_ENCODING, "gzip")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(small.headers().get(header::CONTENT_ENCODING).is_none());

        // PNG image stays uncompressed
        let img = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/image.png")
                    .header(header::ACCEPT_ENCODING, "gzip")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(img.headers().get(header::CONTENT_ENCODING).is_none());

        // SSE stream stays uncompressed
        let sse = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/sse")
                    .header(header::ACCEPT_ENCODING, "gzip")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(sse.headers().get(header::CONTENT_ENCODING).is_none());

        // Pre-compressed response keeps original encoding
        let pre = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/precompressed")
                    .header(header::ACCEPT_ENCODING, "gzip")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            pre.headers()
                .get(header::CONTENT_ENCODING)
                .and_then(|v| v.to_str().ok()),
            Some("br")
        );

        // gzip;q=0 disables compression
        let q0 = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/json-large")
                    .header(header::ACCEPT_ENCODING, "gzip;q=0")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(q0.headers().get(header::CONTENT_ENCODING).is_none());
    }

    #[tokio::test]
    async fn streams_unknown_length_and_oversized_bodies_intact_without_truncation() {
        use axum::body::Bytes;

        let large_stream_chunk = Bytes::from(vec![b'x'; 2048]);
        let oversized_len = MAX_GZIP_BUFFER_BYTES + 4096;

        let app = Router::new()
            .route(
                "/stream-unknown",
                get({
                    let chunk = large_stream_chunk.clone();
                    move || {
                        let c1 = chunk.clone();
                        let c2 = chunk.clone();
                        async move {
                            let stream = futures_util::stream::iter(vec![
                                Ok::<Bytes, std::io::Error>(c1),
                                Ok::<Bytes, std::io::Error>(c2),
                            ]);
                            Response::builder()
                                .status(StatusCode::OK)
                                .header(header::CONTENT_TYPE, "application/json")
                                .body(Body::from_stream(stream))
                                .unwrap()
                        }
                    }
                }),
            )
            .route(
                "/stream-with-content-length",
                get({
                    let chunk = large_stream_chunk.clone();
                    move || {
                        let c1 = chunk.clone();
                        let c2 = chunk.clone();
                        async move {
                            let total = c1.len() + c2.len();
                            let stream = futures_util::stream::iter(vec![
                                Ok::<Bytes, std::io::Error>(c1),
                                Ok::<Bytes, std::io::Error>(c2),
                            ]);
                            Response::builder()
                                .status(StatusCode::OK)
                                .header(header::CONTENT_TYPE, "application/javascript")
                                .header(header::CONTENT_LENGTH, total.to_string())
                                .body(Body::from_stream(stream))
                                .unwrap()
                        }
                    }
                }),
            )
            .route(
                "/oversized-no-cl",
                get(move || async move {
                    let payload = vec![b'a'; oversized_len];
                    Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(payload))
                        .unwrap()
                }),
            )
            .route(
                "/oversized-stream",
                get(move || async move {
                    let chunk_size = 1024 * 1024;
                    let chunk_count = (MAX_GZIP_BUFFER_BYTES / chunk_size) + 1;
                    let stream = futures_util::stream::iter((0..chunk_count).map(move |_| {
                        Ok::<Bytes, std::io::Error>(Bytes::from(vec![b'z'; chunk_size]))
                    }));
                    Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from_stream(stream))
                        .unwrap()
                }),
            )
            .layer(middleware::from_fn(gzip_compression_middleware));

        // 1. Unknown-length stream without Content-Length passes through uncompressed and intact
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/stream-unknown")
                    .header(header::ACCEPT_ENCODING, "gzip")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(resp.headers().get(header::CONTENT_ENCODING).is_none());
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        assert_eq!(body.len(), large_stream_chunk.len() * 2);
        assert!(body.iter().all(|&b| b == b'x'));

        // 2. Bounded stream WITH Content-Length (e.g. ServeDir static assets) still compresses
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/stream-with-content-length")
                    .header(header::ACCEPT_ENCODING, "gzip")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::CONTENT_ENCODING)
                .and_then(|v| v.to_str().ok()),
            Some("gzip")
        );
        let compressed = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let mut decoder = GzDecoder::new(&compressed[..]);
        let mut decoded = Vec::new();
        decoder.read_to_end(&mut decoded).unwrap();
        assert_eq!(decoded.len(), large_stream_chunk.len() * 2);
        assert!(decoded.iter().all(|&b| b == b'x'));

        // 3. >16 MiB body without Content-Length passes through completely intact (never empty)
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/oversized-no-cl")
                    .header(header::ACCEPT_ENCODING, "gzip")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(resp.headers().get(header::CONTENT_ENCODING).is_none());
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        assert_eq!(body.len(), oversized_len);

        // 4. >16 MiB unknown-length stream passes through completely intact (never empty)
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/oversized-stream")
                    .header(header::ACCEPT_ENCODING, "gzip")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(resp.headers().get(header::CONTENT_ENCODING).is_none());
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        assert_eq!(body.len(), MAX_GZIP_BUFFER_BYTES + 1024 * 1024);
    }
}
