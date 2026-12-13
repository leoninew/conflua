from __future__ import annotations

import base64
import binascii
import hashlib
import re
from datetime import UTC, datetime

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec

from conflua.application.dto.remote_access import AccessMode
from conflua.application.errors.remote_access import DeviceAuthError

KEY_ALGORITHM = "ecdsa-p256"
CLIENT_DEVICE_ID_PATTERN = re.compile(r"^[a-zA-Z0-9_-]{4,64}$")
PAIRING_PROOF_CLOCK_SKEW_SECONDS = 300.0

_B64URL_PATTERN = re.compile(r"^[A-Za-z0-9_-]+$")


def b64url_encode(data: bytes) -> str:
    """Encode bytes as unpadded base64url."""
    return base64.urlsafe_b64encode(data).decode("ascii").rstrip("=")


def b64url_decode(raw: str) -> bytes:
    """Decode unpadded base64url string, rejecting padding or non-base64url characters."""
    if not isinstance(raw, str) or not raw or not _B64URL_PATTERN.fullmatch(raw):
        raise ValueError("Invalid base64url string")
    padded = raw + ("=" * (-len(raw) % 4))
    try:
        return base64.urlsafe_b64decode(padded)
    except (binascii.Error, ValueError) as exc:
        raise ValueError("Invalid base64url encoding") from exc


def ensure_utc(value: datetime) -> datetime:
    """Normalize a naive or aware datetime into UTC."""
    return value.astimezone(UTC) if value.tzinfo is not None else value.replace(tzinfo=UTC)


def format_iso_utc(value: datetime) -> str:
    """Format a datetime as an ISO-8601 UTC timestamp."""
    return ensure_utc(value).isoformat()


def parse_iso_utc(raw: str) -> datetime:
    """Parse an ISO-8601 timestamp (including trailing Z) into UTC."""
    return ensure_utc(datetime.fromisoformat(raw))


def format_rfc3339_utc(value: datetime) -> str:
    """Format a datetime as an RFC3339 UTC timestamp ending in Z."""
    return ensure_utc(value).isoformat(timespec="seconds").replace("+00:00", "Z")


def parse_rfc3339_utc(raw: str) -> datetime:
    """Parse an RFC3339 timestamp with explicit timezone into UTC."""
    if not isinstance(raw, str) or not raw or len(raw) > 64 or any(ord(c) < 32 for c in raw):
        raise ValueError("Invalid RFC3339 timestamp")
    parsed = datetime.fromisoformat(raw)
    if parsed.tzinfo is None:
        raise ValueError("Timestamp must include timezone offset")
    return parsed.astimezone(UTC)


def is_valid_client_device_id(raw: str) -> bool:
    return isinstance(raw, str) and CLIENT_DEVICE_ID_PATTERN.fullmatch(raw) is not None


def generate_ecdsa_p256_keypair() -> tuple[str, str]:
    """Generate an ECDSA P-256 keypair encoded as unpadded base64url SPKI and PKCS#8 DER."""
    private_key = ec.generate_private_key(ec.SECP256R1())
    public_der = private_key.public_key().public_bytes(
        encoding=serialization.Encoding.DER,
        format=serialization.PublicFormat.SubjectPublicKeyInfo,
    )
    private_der = private_key.private_bytes(
        encoding=serialization.Encoding.DER,
        format=serialization.PrivateFormat.PKCS8,
        encryption_algorithm=serialization.NoEncryption(),
    )
    return b64url_encode(public_der), b64url_encode(private_der)


def load_public_key(public_key_b64: str) -> ec.EllipticCurvePublicKey:
    """Load and validate an ECDSA P-256 SPKI DER public key from unpadded base64url."""
    der = b64url_decode(public_key_b64)
    key = serialization.load_der_public_key(der)
    if not isinstance(key, ec.EllipticCurvePublicKey) or not isinstance(key.curve, ec.SECP256R1):
        raise ValueError("Public key must be ECDSA P-256")
    return key


def load_private_key(private_key_b64: str) -> ec.EllipticCurvePrivateKey:
    """Load and validate an ECDSA P-256 PKCS#8 DER private key from unpadded base64url."""
    der = b64url_decode(private_key_b64)
    key = serialization.load_der_private_key(der, password=None)
    if not isinstance(key, ec.EllipticCurvePrivateKey) or not isinstance(key.curve, ec.SECP256R1):
        raise ValueError("Private key must be ECDSA P-256")
    return key


def public_key_matches_private_key(public_key_b64: str, private_key_b64: str) -> bool:
    """Verify that the SPKI public key matches the PKCS#8 private key."""
    try:
        pub = load_public_key(public_key_b64)
        priv = load_private_key(private_key_b64)
    except ValueError:
        return False
    expected_der = priv.public_key().public_bytes(
        encoding=serialization.Encoding.DER,
        format=serialization.PublicFormat.SubjectPublicKeyInfo,
    )
    actual_der = pub.public_bytes(
        encoding=serialization.Encoding.DER,
        format=serialization.PublicFormat.SubjectPublicKeyInfo,
    )
    return expected_der == actual_der


def public_key_fingerprint(public_key_b64: str) -> str:
    """Compute the 16-char SHA-256 hex fingerprint over SPKI DER bytes."""
    pub = load_public_key(public_key_b64)
    spki_der = pub.public_bytes(
        encoding=serialization.Encoding.DER,
        format=serialization.PublicFormat.SubjectPublicKeyInfo,
    )
    return hashlib.sha256(spki_der).hexdigest()[:16]


def build_pairing_proof_message(
    *,
    server_device_id: str,
    access_mode: AccessMode,
    client_device_id: str,
    issued_at: str,
) -> str:
    """Build domain-separated canonical string for pairing ownership proof."""
    return (
        f"conflua-device-pair-v1\n{server_device_id}\n{access_mode}\n"
        f"{client_device_id}\n{issued_at}"
    )


def build_device_auth_message(
    *,
    challenge_id: str,
    nonce: str,
    server_device_id: str,
    access_mode: AccessMode,
    client_device_id: str,
) -> str:
    """Build domain-separated canonical string for silent device challenge exchange."""
    return (
        f"conflua-device-auth-v1\n{challenge_id}\n{nonce}\n{server_device_id}\n"
        f"{access_mode}\n{client_device_id}"
    )


def sign_payload(private_key_b64: str, message: bytes | str) -> str:
    """Sign message with ECDSA P-256 SHA-256 and return unpadded base64url ASN.1 DER."""
    key = load_private_key(private_key_b64)
    data = message.encode("utf-8") if isinstance(message, str) else message
    signature = key.sign(data, ec.ECDSA(hashes.SHA256()))
    return b64url_encode(signature)


def verify_signature(public_key_b64: str, message: bytes | str, signature_b64: str) -> bool:
    """Verify an unpadded base64url ASN.1 DER ECDSA P-256 SHA-256 signature."""
    try:
        key = load_public_key(public_key_b64)
        signature = b64url_decode(signature_b64)
    except ValueError:
        return False
    data = message.encode("utf-8") if isinstance(message, str) else message
    try:
        key.verify(signature, data, ec.ECDSA(hashes.SHA256()))
    except InvalidSignature:
        return False
    return True


def verify_pairing_proof(
    *,
    expected_server_device_id: str,
    access_mode: AccessMode,
    client_device_id: str,
    client_key_algorithm: str,
    client_public_key: str,
    client_proof: str,
    client_proof_issued_at: str,
    now: datetime,
) -> str:
    """Verify pairing proof fields, timestamp skew, and ECDSA signature; return fingerprint."""
    if not is_valid_client_device_id(client_device_id):
        raise DeviceAuthError(400, "invalid_device_auth", "Invalid clientDeviceId")
    if client_key_algorithm != KEY_ALGORITHM:
        raise DeviceAuthError(400, "invalid_device_auth", "Unsupported clientKeyAlgorithm")
    try:
        fingerprint = public_key_fingerprint(client_public_key)
    except ValueError as exc:
        raise DeviceAuthError(400, "invalid_device_auth", "Invalid clientPublicKey") from exc
    try:
        issued_at = parse_rfc3339_utc(client_proof_issued_at)
    except ValueError as exc:
        raise DeviceAuthError(400, "invalid_device_auth", "Invalid clientProofIssuedAt") from exc
    normalized_now = ensure_utc(now)
    if abs((normalized_now - issued_at).total_seconds()) > PAIRING_PROOF_CLOCK_SKEW_SECONDS:
        raise DeviceAuthError(400, "invalid_device_auth", "clientProofIssuedAt outside time window")
    try:
        b64url_decode(client_proof)
    except ValueError as exc:
        raise DeviceAuthError(400, "invalid_device_auth", "Invalid clientProof encoding") from exc

    candidates = [expected_server_device_id]
    if access_mode == "lan" and expected_server_device_id:
        candidates.append("")
    for server_device_id in candidates:
        message = build_pairing_proof_message(
            server_device_id=server_device_id,
            access_mode=access_mode,
            client_device_id=client_device_id,
            issued_at=client_proof_issued_at,
        )
        if verify_signature(client_public_key, message, client_proof):
            return fingerprint
    raise DeviceAuthError(401, "invalid_device_signature", "Pairing proof signature is invalid")


def verify_device_auth_signature(
    *,
    public_key: str,
    challenge_id: str,
    nonce: str,
    server_device_id: str,
    access_mode: AccessMode,
    client_device_id: str,
    signature: str,
) -> bool:
    """Verify domain-separated ECDSA P-256 signature for a silent auth challenge."""
    if not server_device_id:
        return False
    message = build_device_auth_message(
        challenge_id=challenge_id,
        nonce=nonce,
        server_device_id=server_device_id,
        access_mode=access_mode,
        client_device_id=client_device_id,
    )
    return verify_signature(public_key, message, signature)
