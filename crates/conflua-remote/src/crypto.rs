use crate::types::{
    is_valid_client_device_id, validate_server_device_id, AccessMode, RemoteAccessError,
    KEY_ALGORITHM, PAIRING_PROOF_CLOCK_SKEW_SECONDS,
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, SecondsFormat, Utc};
use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{DerSignature, SigningKey, VerifyingKey};
use p256::pkcs8::{
    DecodePrivateKey, DecodePublicKey, EncodePrivateKey, EncodePublicKey, LineEnding,
};
use rand::rngs::OsRng;
use sha2::{Digest, Sha256};

const SERVER_DEVICE_ID_MAX_LENGTH: usize = 32;
const SERVER_DEVICE_SUFFIX_LENGTH: usize = 8;
const SERVER_DEVICE_SUFFIX_ALPHABET: &[u8] = b"0123456789abcdefghjkmnpqrstvwxyz";
const SERVER_DEVICE_PREFIX_MAX_LENGTH: usize =
    SERVER_DEVICE_ID_MAX_LENGTH - 1 - SERVER_DEVICE_SUFFIX_LENGTH;

pub fn b64url_encode(data: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(data)
}

/// Strictly decode unpadded base64url, rejecting padding (`=`) or non-URL-safe chars.
pub fn b64url_decode(raw: &str) -> Result<Vec<u8>, RemoteAccessError> {
    if raw.is_empty()
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(RemoteAccessError::invalid_config(
            "Invalid base64url string",
        ));
    }
    URL_SAFE_NO_PAD
        .decode(raw)
        .map_err(|_| RemoteAccessError::invalid_config("Invalid base64url encoding"))
}

pub fn format_iso_utc(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Micros, false)
}

pub fn parse_iso_utc(raw: &str) -> Result<DateTime<Utc>, RemoteAccessError> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|_| RemoteAccessError::invalid_config("Invalid ISO-8601 timestamp"))
}

pub fn format_rfc3339_utc(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn parse_rfc3339_utc(raw: &str) -> Result<DateTime<Utc>, RemoteAccessError> {
    if raw.is_empty() || raw.len() > 64 || raw.chars().any(|c| (c as u32) < 32) {
        return Err(RemoteAccessError::invalid_config(
            "Invalid RFC3339 timestamp",
        ));
    }
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|_| RemoteAccessError::invalid_config("Invalid RFC3339 timestamp"))
}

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

pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn generate_device_token() -> String {
    let mut buf = [0u8; 32];
    let _ = getrandom::getrandom(&mut buf);
    b64url_encode(&buf)
}

pub fn generate_device_secret() -> String {
    generate_device_token()
}

pub fn random_hex_32() -> String {
    let mut buf = [0u8; 16];
    let _ = getrandom::getrandom(&mut buf);
    hex::encode(buf)
}

pub fn generate_grant_id() -> String {
    format!("grant_{}", random_hex_32())
}

#[cfg(unix)]
fn os_hostname() -> Option<String> {
    extern "C" {
        fn gethostname(name: *mut std::ffi::c_char, len: usize) -> std::ffi::c_int;
    }
    let mut buf = [0u8; 256];
    // SAFETY: `buf` is a valid writable buffer of length `buf.len()`.
    let rc = unsafe { gethostname(buf.as_mut_ptr().cast(), buf.len()) };
    if rc != 0 {
        return None;
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8(buf[..end].to_vec()).ok()
}

#[cfg(windows)]
fn os_hostname() -> Option<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetComputerNameExW(name_type: u32, buffer: *mut u16, size: *mut u32) -> i32;
    }
    const COMPUTER_NAME_DNS_HOSTNAME: u32 = 1;
    let mut len: u32 = 256;
    let mut buf = vec![0u16; len as usize];
    // SAFETY: `buf` has capacity `len` UTF-16 units and `len` is updated with characters written.
    let ok = unsafe { GetComputerNameExW(COMPUTER_NAME_DNS_HOSTNAME, buf.as_mut_ptr(), &mut len) };
    if ok != 0 {
        return Some(String::from_utf16_lossy(&buf[..len as usize]));
    }
    std::env::var("COMPUTERNAME").ok()
}

#[cfg(not(any(unix, windows)))]
fn os_hostname() -> Option<String> {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .ok()
}

/// Strip non-printable control characters and surrounding whitespace from a hostname.
pub fn sanitize_hostname(raw: &str) -> String {
    raw.chars()
        .filter(|ch| !ch.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

/// Read the OS host name using the platform syscall, returning an empty string on failure.
pub fn read_local_hostname() -> String {
    os_hostname()
        .map(|s| sanitize_hostname(&s))
        .unwrap_or_default()
}

pub fn normalize_server_device_prefix(hostname: Option<&str>) -> String {
    let detected;
    let raw = match hostname {
        Some(h) => h,
        None => {
            detected = read_local_hostname();
            &detected
        }
    };
    let short_host = raw
        .trim()
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut cleaned = String::with_capacity(short_host.len());
    let mut prev_hyphen = false;
    for ch in short_host.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' {
            cleaned.push(ch);
            prev_hyphen = false;
        } else if !prev_hyphen {
            cleaned.push('-');
            prev_hyphen = true;
        }
    }
    let trimmed = cleaned.trim_matches(|c| c == '-' || c == '_');
    let capped: String = trimmed
        .chars()
        .take(SERVER_DEVICE_PREFIX_MAX_LENGTH)
        .collect();
    let final_prefix = capped.trim_end_matches(['-', '_']);
    if final_prefix.is_empty() {
        "pc".to_string()
    } else {
        final_prefix.to_string()
    }
}

pub fn generate_server_device_id(hostname: Option<&str>) -> String {
    let prefix = normalize_server_device_prefix(hostname);
    let mut rnd = [0u8; SERVER_DEVICE_SUFFIX_LENGTH];
    let _ = getrandom::getrandom(&mut rnd);
    let suffix: String = rnd
        .iter()
        .map(|b| {
            SERVER_DEVICE_SUFFIX_ALPHABET[(*b as usize) % SERVER_DEVICE_SUFFIX_ALPHABET.len()]
                as char
        })
        .collect();
    let candidate = format!("{prefix}-{suffix}");
    validate_server_device_id(&candidate).unwrap_or_else(|_| format!("pc-{suffix}"))
}

/// Generate an ECDSA P-256 keypair encoded as unpadded base64url SPKI and PKCS#8 DER.
pub fn generate_ecdsa_p256_keypair() -> Result<(String, String), RemoteAccessError> {
    let signing_key = SigningKey::random(&mut OsRng);
    let verifying_key = signing_key.verifying_key();
    let pub_der = verifying_key
        .to_public_key_der()
        .map_err(|e| RemoteAccessError::invalid_config(format!("SPKI encode failed: {e}")))?;
    let priv_der = signing_key
        .to_pkcs8_der()
        .map_err(|e| RemoteAccessError::invalid_config(format!("PKCS#8 encode failed: {e}")))?;
    Ok((
        b64url_encode(pub_der.as_bytes()),
        b64url_encode(priv_der.as_bytes()),
    ))
}

/// Export an unpadded base64url PKCS#8 DER private key as PKCS#8 PEM.
pub fn private_key_to_pkcs8_pem(private_key_b64: &str) -> Result<String, RemoteAccessError> {
    let key = load_private_key(private_key_b64)?;
    let pem = key
        .to_pkcs8_pem(LineEnding::LF)
        .map_err(|e| RemoteAccessError::invalid_config(format!("PKCS#8 PEM encode failed: {e}")))?;
    Ok(pem.to_string())
}

/// Load a PKCS#8 PEM ECDSA P-256 private key into unpadded base64url DER.
pub fn private_key_from_pkcs8_pem(pem: &str) -> Result<String, RemoteAccessError> {
    let key = SigningKey::from_pkcs8_pem(pem)
        .map_err(|_| RemoteAccessError::invalid_config("Invalid ECDSA P-256 PKCS#8 PEM"))?;
    let der = key
        .to_pkcs8_der()
        .map_err(|e| RemoteAccessError::invalid_config(format!("PKCS#8 encode failed: {e}")))?;
    Ok(b64url_encode(der.as_bytes()))
}

pub fn load_public_key(public_key_b64: &str) -> Result<VerifyingKey, RemoteAccessError> {
    let der = b64url_decode(public_key_b64)?;
    VerifyingKey::from_public_key_der(&der)
        .map_err(|_| RemoteAccessError::invalid_config("Public key must be ECDSA P-256 SPKI DER"))
}

pub fn load_private_key(private_key_b64: &str) -> Result<SigningKey, RemoteAccessError> {
    let der = b64url_decode(private_key_b64)?;
    SigningKey::from_pkcs8_der(&der).map_err(|_| {
        RemoteAccessError::invalid_config("Private key must be ECDSA P-256 PKCS#8 DER")
    })
}

pub fn public_key_matches_private_key(public_key_b64: &str, private_key_b64: &str) -> bool {
    let (Ok(pub_key), Ok(priv_key)) = (
        load_public_key(public_key_b64),
        load_private_key(private_key_b64),
    ) else {
        return false;
    };
    let expected = priv_key.verifying_key().to_public_key_der();
    let actual = pub_key.to_public_key_der();
    match (expected, actual) {
        (Ok(e), Ok(a)) => e.as_bytes() == a.as_bytes(),
        _ => false,
    }
}

/// Compute the 16-char lowercase SHA-256 hex fingerprint over SPKI DER bytes.
pub fn public_key_fingerprint(public_key_b64: &str) -> Result<String, RemoteAccessError> {
    let key = load_public_key(public_key_b64)?;
    let der = key
        .to_public_key_der()
        .map_err(|_| RemoteAccessError::invalid_config("Invalid public key"))?;
    let mut hasher = Sha256::new();
    hasher.update(der.as_bytes());
    Ok(hex::encode(hasher.finalize())[..16].to_string())
}

pub fn build_pairing_proof_message(
    server_device_id: &str,
    access_mode: AccessMode,
    client_device_id: &str,
    issued_at: &str,
) -> String {
    format!(
        "conflua-device-pair-v1\n{server_device_id}\n{}\n{client_device_id}\n{issued_at}",
        access_mode.as_str()
    )
}

pub fn build_device_auth_message(
    challenge_id: &str,
    nonce: &str,
    server_device_id: &str,
    access_mode: AccessMode,
    client_device_id: &str,
) -> String {
    format!(
        "conflua-device-auth-v1\n{challenge_id}\n{nonce}\n{server_device_id}\n{}\n{client_device_id}",
        access_mode.as_str()
    )
}

/// Sign `message` with ECDSA P-256 SHA-256 and return unpadded base64url ASN.1 DER.
pub fn sign_payload(private_key_b64: &str, message: &[u8]) -> Result<String, RemoteAccessError> {
    let key = load_private_key(private_key_b64)?;
    let sig: DerSignature = key.sign(message);
    Ok(b64url_encode(sig.as_bytes()))
}

/// Verify an unpadded base64url ASN.1 DER ECDSA P-256 SHA-256 signature.
pub fn verify_signature(public_key_b64: &str, message: &[u8], signature_b64: &str) -> bool {
    let (Ok(key), Ok(sig_bytes)) = (
        load_public_key(public_key_b64),
        b64url_decode(signature_b64),
    ) else {
        return false;
    };
    let Ok(sig) = DerSignature::from_bytes(&sig_bytes) else {
        return false;
    };
    key.verify(message, &sig).is_ok()
}

#[allow(clippy::too_many_arguments)]
pub fn verify_pairing_proof(
    expected_server_device_id: &str,
    access_mode: AccessMode,
    client_device_id: &str,
    client_key_algorithm: &str,
    client_public_key: &str,
    client_proof: &str,
    client_proof_issued_at: &str,
    now: DateTime<Utc>,
) -> Result<String, RemoteAccessError> {
    if !is_valid_client_device_id(client_device_id) {
        return Err(RemoteAccessError::device_auth(
            400,
            "invalid_device_auth",
            "Invalid clientDeviceId",
        ));
    }
    if client_key_algorithm != KEY_ALGORITHM {
        return Err(RemoteAccessError::device_auth(
            400,
            "invalid_device_auth",
            "Unsupported clientKeyAlgorithm",
        ));
    }
    let fingerprint = public_key_fingerprint(client_public_key).map_err(|_| {
        RemoteAccessError::device_auth(400, "invalid_device_auth", "Invalid clientPublicKey")
    })?;
    let issued_at = parse_rfc3339_utc(client_proof_issued_at).map_err(|_| {
        RemoteAccessError::device_auth(400, "invalid_device_auth", "Invalid clientProofIssuedAt")
    })?;
    if (now - issued_at).num_seconds().abs() > PAIRING_PROOF_CLOCK_SKEW_SECONDS {
        return Err(RemoteAccessError::device_auth(
            400,
            "invalid_device_auth",
            "clientProofIssuedAt outside time window",
        ));
    }
    b64url_decode(client_proof).map_err(|_| {
        RemoteAccessError::device_auth(400, "invalid_device_auth", "Invalid clientProof encoding")
    })?;

    let mut candidates = vec![expected_server_device_id];
    if access_mode == AccessMode::Lan && !expected_server_device_id.is_empty() {
        candidates.push("");
    }
    for sid in candidates {
        let msg =
            build_pairing_proof_message(sid, access_mode, client_device_id, client_proof_issued_at);
        if verify_signature(client_public_key, msg.as_bytes(), client_proof) {
            return Ok(fingerprint);
        }
    }
    Err(RemoteAccessError::device_auth(
        401,
        "invalid_device_signature",
        "Pairing proof signature is invalid",
    ))
}

pub fn verify_device_auth_signature(
    public_key: &str,
    challenge_id: &str,
    nonce: &str,
    server_device_id: &str,
    access_mode: AccessMode,
    client_device_id: &str,
    signature: &str,
) -> bool {
    if server_device_id.is_empty() {
        return false;
    }
    let msg = build_device_auth_message(
        challenge_id,
        nonce,
        server_device_id,
        access_mode,
        client_device_id,
    );
    verify_signature(public_key, msg.as_bytes(), signature)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_hostname_strips_control_chars_and_whitespace() {
        assert_eq!(sanitize_hostname("  MacBookAir\n\0 "), "MacBookAir");
        assert_eq!(sanitize_hostname(" \t\r\n "), "");
    }

    #[test]
    fn read_local_hostname_reads_os_hostname() {
        let host = read_local_hostname();
        assert!(!host.is_empty());
        assert_ne!(host, "Conflua");
    }
}
