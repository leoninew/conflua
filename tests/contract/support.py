"""Self-contained helpers for Rust black-box contract tests (zero ``src/conflua`` imports)."""

from __future__ import annotations

import base64
import binascii
import hashlib
import json
import os
import re
import secrets
import socket
import sqlite3
import tempfile
import urllib.parse
from dataclasses import dataclass
from datetime import UTC, datetime
from ntpath import normcase as windows_normcase
from ntpath import normpath as windows_normpath
from pathlib import Path, PurePosixPath, PureWindowsPath
from posixpath import normpath as posix_normpath
from zipfile import BadZipFile, ZipFile

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec

KEY_ALGORITHM = "ecdsa-p256"
REMOTE_ACCESS_SCHEMA_VERSION = 2
_B64URL_PATTERN = re.compile(r"^[A-Za-z0-9_-]+$")
_WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
_SUFFIX_ALPHABET = "0123456789abcdefghjkmnpqrstvwxyz"


def normalize_workspace_path(value: str) -> str:
    cleaned = value.strip()
    windows_path = PureWindowsPath(cleaned)
    if windows_path.drive:
        if not windows_path.is_absolute():
            raise ValueError(f"Workspace path must be absolute: {value!r}")
        return PureWindowsPath(windows_normpath(cleaned)).as_posix()
    posix_path = PurePosixPath(cleaned)
    if not posix_path.is_absolute():
        raise ValueError(f"Workspace path must be absolute: {value!r}")
    return posix_normpath(cleaned)


def normalize_workspace_identity(value: str) -> str:
    path = normalize_workspace_path(value)
    if PureWindowsPath(path).drive:
        return PureWindowsPath(windows_normcase(path)).as_posix()
    return path


def hash_token(token: str) -> str:
    return hashlib.sha256(token.encode("utf-8")).hexdigest()


def _b64url_encode(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).decode("ascii").rstrip("=")


def _b64url_decode(raw: str) -> bytes:
    if not isinstance(raw, str) or not raw or not _B64URL_PATTERN.fullmatch(raw):
        raise ValueError("Invalid base64url string")
    padded = raw + ("=" * (-len(raw) % 4))
    try:
        return base64.urlsafe_b64decode(padded)
    except (binascii.Error, ValueError) as exc:
        raise ValueError("Invalid base64url encoding") from exc


def generate_ecdsa_p256_keypair() -> tuple[str, str]:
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
    return _b64url_encode(public_der), _b64url_encode(private_der)


def _load_public_key(public_key_b64: str) -> ec.EllipticCurvePublicKey:
    key = serialization.load_der_public_key(_b64url_decode(public_key_b64))
    if not isinstance(key, ec.EllipticCurvePublicKey) or not isinstance(key.curve, ec.SECP256R1):
        raise ValueError("Public key must be ECDSA P-256")
    return key


def public_key_fingerprint(public_key_b64: str) -> str:
    spki_der = _load_public_key(public_key_b64).public_bytes(
        encoding=serialization.Encoding.DER,
        format=serialization.PublicFormat.SubjectPublicKeyInfo,
    )
    return hashlib.sha256(spki_der).hexdigest()[:16]


def verify_device_auth_signature(
    *,
    public_key: str,
    challenge_id: str,
    nonce: str,
    server_device_id: str,
    access_mode: str,
    client_device_id: str,
    signature: str,
) -> bool:
    if not server_device_id:
        return False
    try:
        key = _load_public_key(public_key)
        sig_bytes = _b64url_decode(signature)
    except ValueError:
        return False
    message = (
        f"conflua-device-auth-v1\n{challenge_id}\n{nonce}\n{server_device_id}\n"
        f"{access_mode}\n{client_device_id}"
    ).encode()
    try:
        key.verify(sig_bytes, message, ec.ECDSA(hashes.SHA256()))
    except InvalidSignature:
        return False
    return True


def _format_rfc3339_utc(value: datetime) -> str:
    utc = value.astimezone(UTC) if value.tzinfo is not None else value.replace(tzinfo=UTC)
    return utc.isoformat(timespec="seconds").replace("+00:00", "Z")


def _generate_server_device_id(hostname: str) -> str:
    short = hostname.strip().split(".", 1)[0].lower()
    cleaned = re.sub(r"[^a-z0-9_-]+", "-", short)
    cleaned = re.sub(r"-{2,}", "-", cleaned).strip("-_")[:23].rstrip("-_") or "pc"
    suffix = "".join(secrets.choice(_SUFFIX_ALPHABET) for _ in range(8))
    return f"{cleaned}-{suffix}"


def _init_remote_access_db(db_path: Path) -> None:
    db_path.parent.mkdir(parents=True, exist_ok=True)
    with sqlite3.connect(db_path) as conn:
        conn.execute("PRAGMA journal_mode = WAL")
        conn.execute(
            """CREATE TABLE IF NOT EXISTS remote_peer_targets (
                target_id TEXT PRIMARY KEY, label TEXT NOT NULL,
                mode TEXT NOT NULL CHECK(mode IN ('lan', 'gate')), base_url TEXT NOT NULL,
                server_device_id TEXT NOT NULL DEFAULT '', grant_id TEXT, grant_token TEXT,
                status TEXT NOT NULL DEFAULT 'unpaired'
                    CHECK(status IN ('unpaired', 'authorized', 'revoked')),
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL, last_used_at TEXT
            )"""
        )
        conn.execute(
            """CREATE TABLE IF NOT EXISTS remote_device_grants (
                grant_id TEXT PRIMARY KEY,
                server_device_id TEXT NOT NULL,
                access_mode TEXT NOT NULL DEFAULT 'gate'
                    CHECK(access_mode IN ('gate','lan')),
                device_label TEXT NOT NULL,
                fingerprint TEXT NOT NULL,
                token_hash TEXT NOT NULL,
                created_at TEXT NOT NULL,
                first_used_at TEXT,
                last_seen_at TEXT,
                revoked_at TEXT,
                client_device_id TEXT
            )"""
        )
        conn.execute(
            """CREATE UNIQUE INDEX IF NOT EXISTS ix_remote_device_grants_token_hash
            ON remote_device_grants (server_device_id, token_hash)"""
        )
        conn.execute(
            """CREATE INDEX IF NOT EXISTS ix_remote_device_grants_server_device_created
            ON remote_device_grants (server_device_id, created_at DESC)"""
        )
        conn.execute(
            """CREATE INDEX IF NOT EXISTS ix_remote_device_grants_client_device
            ON remote_device_grants (server_device_id, client_device_id)"""
        )
        conn.execute(
            """CREATE TABLE IF NOT EXISTS remote_trusted_devices (
                client_device_id TEXT PRIMARY KEY,
                server_device_id TEXT NOT NULL,
                device_label TEXT NOT NULL,
                key_algorithm TEXT NOT NULL DEFAULT 'ecdsa-p256',
                public_key TEXT NOT NULL,
                fingerprint TEXT NOT NULL,
                created_at TEXT NOT NULL,
                last_seen_at TEXT,
                revoked_at TEXT
            )"""
        )
        conn.execute(
            """CREATE INDEX IF NOT EXISTS ix_remote_trusted_devices_server_device
            ON remote_trusted_devices (server_device_id, revoked_at)"""
        )
        conn.execute(f"PRAGMA user_version = {REMOTE_ACCESS_SCHEMA_VERSION}")
        conn.commit()
    if os.name != "nt":
        db_path.chmod(0o600)


def seed_remote_access_identity(user_root: Path, *, hostname: str = "legacy-py") -> tuple[str, str]:
    """Create a v2 ``remote_access.db`` and ECDSA P-256 ``device.json``; return ``(id, pub)``."""
    user_root.mkdir(parents=True, exist_ok=True)
    device_id = _generate_server_device_id(hostname)
    public_key, private_key = generate_ecdsa_p256_keypair()
    now_str = _format_rfc3339_utc(datetime.now(UTC).replace(microsecond=0))
    doc = {
        "version": 1,
        "deviceId": device_id,
        "deviceSecret": secrets.token_urlsafe(32),
        "keyAlgorithm": KEY_ALGORITHM,
        "publicKey": public_key,
        "privateKey": private_key,
        "createdAt": now_str,
        "updatedAt": now_str,
    }
    device_path = user_root / "device.json"
    fd, tmp_name = tempfile.mkstemp(prefix=".device-", suffix=".tmp", dir=user_root)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            json.dump(doc, handle, ensure_ascii=False, indent=2)
            handle.write("\n")
        if os.name != "nt":
            os.chmod(tmp_name, 0o600)
        os.replace(tmp_name, device_path)
    finally:
        if os.path.exists(tmp_name):
            os.unlink(tmp_name)
    _init_remote_access_db(user_root / "remote_access.db")
    return device_id, public_key


def seed_remote_access_grant(
    db_path: Path,
    *,
    grant_id: str,
    server_device_id: str,
    device_label: str,
    raw_token: str,
    access_mode: str = "gate",
) -> None:
    now_iso = datetime.now(UTC).isoformat()
    with sqlite3.connect(db_path) as conn:
        conn.execute(
            """INSERT INTO remote_device_grants (
                grant_id, server_device_id, access_mode, device_label,
                fingerprint, token_hash, created_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?)""",
            (
                grant_id,
                server_device_id,
                access_mode,
                device_label,
                hashlib.sha256(b"seeded").hexdigest()[:16],
                hash_token(raw_token),
                now_iso,
            ),
        )
        conn.commit()


@dataclass(frozen=True)
class DesktopPlatformTarget:
    system: str
    architecture: str

    @property
    def suffix(self) -> str:
        return f"{self.system}-{self.architecture}"


class ArchiveVerificationError(ValueError):
    """Raised when a desktop update archive fails integrity or layout verification."""


def validate_desktop_archive(archive_path: Path, target: DesktopPlatformTarget) -> None:
    if not archive_path.is_file():
        raise ArchiveVerificationError("Downloaded archive does not exist")
    try:
        with ZipFile(archive_path, "r") as zf:
            names = zf.namelist()
    except BadZipFile as exc:
        raise ArchiveVerificationError("Downloaded file is not a valid ZIP archive") from exc
    if not names:
        raise ArchiveVerificationError("Downloaded ZIP archive is empty")

    normalized_names: set[str] = set()
    for raw_name in names:
        normalized = raw_name.replace("\\", "/")
        if normalized.startswith("/") or re.match(r"^[A-Za-z]:", normalized):
            raise ArchiveVerificationError(f"Unsafe absolute path in ZIP archive: {raw_name}")
        parts = [part for part in normalized.split("/") if part]
        if any(part == ".." for part in parts):
            raise ArchiveVerificationError(f"Unsafe traversal path in ZIP archive: {raw_name}")
        normalized_names.add("/".join(parts))

    if target.system == "windows":
        required = {"conflua/conflua.exe", "conflua/conflua-cli.exe"}
        missing = [item for item in sorted(required) if item not in normalized_names]
        if not any(name.startswith("conflua/_internal/") for name in normalized_names):
            missing.append("conflua/_internal/")
    else:
        required = {
            "Conflua.app/Contents/MacOS/conflua",
            "Conflua.app/Contents/Info.plist",
            "Conflua.app/Contents/Resources/backend/conflua-cli",
        }
        missing = [item for item in sorted(required) if item not in normalized_names]
        if not any(
            name.startswith("Conflua.app/Contents/Resources/backend/_internal/")
            for name in normalized_names
        ):
            missing.append("Conflua.app/Contents/Resources/backend/_internal/")
    if missing:
        raise ArchiveVerificationError(
            f"Desktop archive is missing expected entries: {', '.join(missing)}"
        )


def _recv_exact(sock: socket.socket, buf: bytearray, count: int) -> None:
    while len(buf) < count:
        chunk = sock.recv(4096)
        if not chunk:
            raise EOFError("WebSocket closed unexpectedly")
        buf.extend(chunk)


def ws_read_first_text_and_close(
    ws_url: str, *, timeout: float = 5.0
) -> tuple[str | None, int | None, str]:
    """Minimal RFC 6455 client returning ``(first_text, close_code, close_reason)``."""
    parsed = urllib.parse.urlsplit(ws_url)
    host = parsed.hostname or "127.0.0.1"
    port = parsed.port or (443 if parsed.scheme == "wss" else 80)
    target = parsed.path or "/"
    if parsed.query:
        target = f"{target}?{parsed.query}"
    key = base64.b64encode(secrets.token_bytes(16)).decode("ascii")
    expected_accept = base64.b64encode(
        hashlib.sha1(f"{key}{_WS_GUID}".encode("ascii")).digest()
    ).decode("ascii")

    with socket.create_connection((host, port), timeout=timeout) as sock:
        sock.settimeout(timeout)
        req = (
            f"GET {target} HTTP/1.1\r\n"
            f"Host: {host}:{port}\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            "Sec-WebSocket-Version: 13\r\n\r\n"
        )
        sock.sendall(req.encode("ascii"))
        buf = bytearray()
        while b"\r\n\r\n" not in buf:
            chunk = sock.recv(4096)
            if not chunk:
                raise EOFError("Socket closed before WebSocket handshake response")
            buf.extend(chunk)
        sep = buf.index(b"\r\n\r\n")
        header_text = bytes(buf[:sep]).decode("ascii", errors="replace")
        del buf[: sep + 4]
        if "101 Switching Protocols" not in header_text:
            raise AssertionError(f"Expected 101 handshake, got:\n{header_text}")
        if f"sec-websocket-accept: {expected_accept}".lower() not in header_text.lower():
            raise AssertionError(f"Invalid Sec-WebSocket-Accept header:\n{header_text}")

        first_text: str | None = None
        close_code: int | None = None
        close_reason = ""
        while True:
            try:
                _recv_exact(sock, buf, 2)
            except (TimeoutError, EOFError):
                break
            b0, b1 = buf[0], buf[1]
            opcode = b0 & 0x0F
            masked = (b1 & 0x80) != 0
            length = b1 & 0x7F
            offset = 2
            if length == 126:
                _recv_exact(sock, buf, offset + 2)
                length = int.from_bytes(buf[offset : offset + 2], "big")
                offset += 2
            elif length == 127:
                _recv_exact(sock, buf, offset + 8)
                length = int.from_bytes(buf[offset : offset + 8], "big")
                offset += 8
            mask_key = b""
            if masked:
                _recv_exact(sock, buf, offset + 4)
                mask_key = bytes(buf[offset : offset + 4])
                offset += 4
            _recv_exact(sock, buf, offset + length)
            payload = bytearray(buf[offset : offset + length])
            del buf[: offset + length]
            if masked:
                for idx in range(len(payload)):
                    payload[idx] ^= mask_key[idx % 4]
            if opcode == 0x1 and first_text is None:
                first_text = payload.decode("utf-8")
            elif opcode == 0x8:
                if len(payload) >= 2:
                    close_code = int.from_bytes(payload[:2], "big")
                    close_reason = payload[2:].decode("utf-8", errors="replace")
                break
        return first_text, close_code, close_reason
