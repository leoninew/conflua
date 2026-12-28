use thiserror::Error;
use url::Url;

pub const DESKTOP_TOKEN_HEADER: &str = "X-Conflua-Desktop-Token";
pub const LOOPBACK_HOSTS: &[&str] = &["127.0.0.1", "::1", "localhost", "testclient"];
const LOOPBACK_ORIGIN_HOSTS: &[&str] = &["127.0.0.1", "::1", "localhost"];

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DesktopAuthError {
    #[error("Desktop administration is restricted to local sessions.")]
    RemoteSessionForbidden,
    #[error("Desktop administration requires a local loopback connection.")]
    NonLoopbackClient,
    #[error("Cross-origin desktop administration is forbidden.")]
    CrossOriginForbidden,
    #[error("Desktop token is missing or invalid.")]
    InvalidToken,
}

/// Generate a per-run opaque URL-safe token (32 random bytes, hex-free base64url without padding).
pub fn generate_desktop_token() -> Result<String, getrandom::Error> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes)?;
    Ok(base64url_encode(&bytes))
}

fn base64url_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((input.len() * 4).div_ceil(3));
    let (chunks, rem) = input.as_chunks::<3>();
    for chunk in chunks {
        let n = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | (chunk[2] as u32);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push(TABLE[(n & 0x3f) as usize] as char);
    }
    match rem.len() {
        1 => {
            let n = (rem[0] as u32) << 16;
            out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        }
        2 => {
            let n = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
            out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        }
        _ => {}
    }
    out
}

/// Constant-time equality check matching `hmac.compare_digest` semantics.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn is_loopback_host(host: &str) -> bool {
    let normalized = host.trim().to_ascii_lowercase();
    let stripped = normalized
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&normalized);
    LOOPBACK_HOSTS.contains(&stripped)
}

pub fn is_loopback_origin(origin: &str) -> bool {
    let Ok(parsed) = Url::parse(origin.trim()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    let stripped = lower
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&lower);
    LOOPBACK_ORIGIN_HOSTS.contains(&stripped)
}

/// Verify the four-fold `/local/desktop/*` request guard.
pub fn verify_desktop_api_request(
    expected_token: &str,
    is_remote: bool,
    client_host: Option<&str>,
    origins: &[&str],
    provided_token: Option<&str>,
) -> Result<(), DesktopAuthError> {
    if expected_token.is_empty() {
        return Err(DesktopAuthError::InvalidToken);
    }
    if is_remote {
        return Err(DesktopAuthError::RemoteSessionForbidden);
    }
    let host = client_host.unwrap_or("");
    if !is_loopback_host(host) {
        return Err(DesktopAuthError::NonLoopbackClient);
    }
    for origin in origins {
        if !is_loopback_origin(origin) {
            return Err(DesktopAuthError::CrossOriginForbidden);
        }
    }
    let token = provided_token.unwrap_or("");
    if token.is_empty() || !constant_time_eq(token, expected_token) {
        return Err(DesktopAuthError::InvalidToken);
    }
    Ok(())
}

/// Verify loopback activation request (`POST /local/desktop/activate`).
pub fn verify_activation_request(
    expected_token: &str,
    is_remote: bool,
    client_host: Option<&str>,
    provided_token: Option<&str>,
) -> Result<(), DesktopAuthError> {
    if expected_token.is_empty() {
        return Err(DesktopAuthError::InvalidToken);
    }
    if is_remote {
        return Err(DesktopAuthError::RemoteSessionForbidden);
    }
    let host = client_host.unwrap_or("");
    if !is_loopback_host(host) {
        return Err(DesktopAuthError::NonLoopbackClient);
    }
    let token = provided_token.unwrap_or("");
    if token.is_empty() || !constant_time_eq(token, expected_token) {
        return Err(DesktopAuthError::InvalidToken);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_urlsafe_tokens_and_enforces_four_guards() {
        let token = generate_desktop_token().expect("token");
        assert_eq!(token.len(), 43);
        assert!(token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));

        assert!(verify_desktop_api_request(
            &token,
            false,
            Some("127.0.0.1"),
            &["http://127.0.0.1:8080"],
            Some(&token),
        )
        .is_ok());

        assert_eq!(
            verify_desktop_api_request(&token, true, Some("127.0.0.1"), &[], Some(&token)),
            Err(DesktopAuthError::RemoteSessionForbidden)
        );
        assert_eq!(
            verify_desktop_api_request(&token, false, Some("192.168.1.5"), &[], Some(&token)),
            Err(DesktopAuthError::NonLoopbackClient)
        );
        assert_eq!(
            verify_desktop_api_request(
                &token,
                false,
                Some("::1"),
                &["https://evil.example"],
                Some(&token),
            ),
            Err(DesktopAuthError::CrossOriginForbidden)
        );
        assert_eq!(
            verify_desktop_api_request(&token, false, Some("localhost"), &[], Some("wrong")),
            Err(DesktopAuthError::InvalidToken)
        );
    }
}
