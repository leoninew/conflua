//! Pure target device routing resolution and raw request path helpers (zero HTTP framework deps).

use crate::errors::{is_valid_server_device_id, ErrorCode, DEVICE_QUERY_PARAM};

/// Extract the raw request path before any `?query` component without percent-decoding.
///
/// Mirrors Go `v1.RawRequestPath(r *http.Request)`: preserves encoded characters and falls back
/// to `"/"` when the input is empty or starts directly with `'?'`.
pub fn raw_request_path(request_uri_or_path: &str) -> &str {
    let raw = match request_uri_or_path.split_once('?') {
        Some((path, _)) => path,
        None => request_uri_or_path,
    };
    if raw.is_empty() {
        "/"
    } else {
        raw
    }
}

/// Resolve the target `serverDeviceId` from `X-Conflua-Device` header values and `device` query values.
///
/// Matches Go `v1.ResolveTargetDevice`:
/// - More than one `X-Conflua-Device` header -> `Err(ErrorCode::InvalidDeviceRouting)`
/// - Present header that trims to empty -> `Err(ErrorCode::InvalidDeviceRouting)`
/// - More than one `device` query parameter -> `Err(ErrorCode::InvalidDeviceRouting)`
/// - Both header and query present with differing values -> `Err(ErrorCode::InvalidDeviceRouting)`
/// - Resolved identifier fails `is_valid_server_device_id` -> `Err(ErrorCode::InvalidDeviceRouting)`
pub fn resolve_target_device(
    header_values: &[&str],
    query_values: &[&str],
) -> Result<String, ErrorCode> {
    if header_values.len() > 1 {
        return Err(ErrorCode::InvalidDeviceRouting);
    }
    let header_val = if let Some(raw_header) = header_values.first() {
        let trimmed = raw_header.trim();
        if trimmed.is_empty() {
            return Err(ErrorCode::InvalidDeviceRouting);
        }
        Some(trimmed)
    } else {
        None
    };

    if query_values.len() > 1 {
        return Err(ErrorCode::InvalidDeviceRouting);
    }
    let query_val = query_values.first().copied();

    if let (Some(header), Some(query)) = (header_val, query_val) {
        if header != query {
            return Err(ErrorCode::InvalidDeviceRouting);
        }
    }

    let target = header_val.or(query_val).unwrap_or("");
    if !is_valid_server_device_id(target) {
        return Err(ErrorCode::InvalidDeviceRouting);
    }
    Ok(target.to_string())
}

/// Extract all `device` query parameter values from a raw query string (with or without leading `?`).
///
/// Matches Go `url.ParseQuery` semantics for `&`-delimited pairs (`+` decodes to space and `%XX`
/// sequences are percent-decoded; malformed percent escapes skip the malformed pair just like
/// Go's `r.URL.Query()`).
pub fn extract_device_query_values(query: &str) -> Vec<String> {
    let trimmed = query.strip_prefix('?').unwrap_or(query);
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut values = Vec::new();
    for segment in trimmed.split('&') {
        if segment.is_empty() {
            continue;
        }
        let (raw_key, raw_val) = match segment.split_once('=') {
            Some((k, v)) => (k, v),
            None => (segment, ""),
        };
        let Ok(key) = query_unescape(raw_key) else {
            continue;
        };
        if key != DEVICE_QUERY_PARAM {
            continue;
        }
        let Ok(val) = query_unescape(raw_val) else {
            continue;
        };
        values.push(val);
    }
    values
}

fn decode_hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn query_unescape(input: &str) -> Result<String, ()> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                if i + 2 >= bytes.len() {
                    return Err(());
                }
                let hi = decode_hex_nibble(bytes[i + 1]).ok_or(())?;
                let lo = decode_hex_nibble(bytes[i + 2]).ok_or(())?;
                out.push((hi << 4) | lo);
                i += 3;
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| ())
}
