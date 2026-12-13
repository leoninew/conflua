from __future__ import annotations

import hashlib
import re
import secrets
import socket
from uuid import uuid4

from conflua.application.dto.remote_access import validate_server_device_id

_SERVER_DEVICE_ID_MAX_LENGTH = 32
_SERVER_DEVICE_SUFFIX_LENGTH = 8
_SERVER_DEVICE_SUFFIX_ALPHABET = "0123456789abcdefghjkmnpqrstvwxyz"
_SERVER_DEVICE_PREFIX_MAX_LENGTH = _SERVER_DEVICE_ID_MAX_LENGTH - 1 - _SERVER_DEVICE_SUFFIX_LENGTH
_SERVER_DEVICE_PREFIX_FALLBACK = "pc"
_INVALID_PREFIX_CHARS = re.compile(r"[^a-z0-9_-]+")
_COLLAPSE_HYPHENS = re.compile(r"-{2,}")


def hash_token(token: str) -> str:
    return hashlib.sha256(token.encode("utf-8")).hexdigest()


def generate_device_token() -> str:
    return secrets.token_urlsafe(32)


def _normalize_server_device_prefix(hostname: str | None) -> str:
    raw = hostname
    if raw is None:
        try:
            raw = socket.gethostname()
        except OSError:
            raw = ""
    short_host = raw.strip().split(".", 1)[0].lower()
    cleaned = _INVALID_PREFIX_CHARS.sub("-", short_host)
    cleaned = _COLLAPSE_HYPHENS.sub("-", cleaned).strip("-_")
    if len(cleaned) > _SERVER_DEVICE_PREFIX_MAX_LENGTH:
        cleaned = cleaned[:_SERVER_DEVICE_PREFIX_MAX_LENGTH].rstrip("-_")
    return cleaned or _SERVER_DEVICE_PREFIX_FALLBACK


def generate_server_device_id(hostname: str | None = None) -> str:
    prefix = _normalize_server_device_prefix(hostname)
    suffix = "".join(
        secrets.choice(_SERVER_DEVICE_SUFFIX_ALPHABET) for _ in range(_SERVER_DEVICE_SUFFIX_LENGTH)
    )
    return validate_server_device_id(f"{prefix}-{suffix}")


def generate_device_secret() -> str:
    return secrets.token_urlsafe(32)


def generate_grant_id() -> str:
    return f"grant_{uuid4().hex}"
