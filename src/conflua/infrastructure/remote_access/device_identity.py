from __future__ import annotations

import json
import logging
import os
import tempfile
import threading
from collections.abc import Callable
from dataclasses import dataclass, field
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from conflua.application.dto.remote_access import (
    SERVER_DEVICE_ID_PATTERN,
    AccessMode,
    validate_server_device_id,
)
from conflua.application.remote_access.device_crypto import (
    KEY_ALGORITHM,
    build_device_auth_message,
    build_pairing_proof_message,
    format_rfc3339_utc,
    generate_ecdsa_p256_keypair,
    parse_rfc3339_utc,
    public_key_fingerprint,
    public_key_matches_private_key,
    sign_payload,
)
from conflua.application.remote_access.service import (
    generate_device_secret,
    generate_server_device_id,
)

logger = logging.getLogger(__name__)

DEVICE_IDENTITY_VERSION = 1


def _is_posix() -> bool:
    return os.name != "nt"


def _default_now() -> datetime:
    return datetime.now(UTC).replace(microsecond=0)


@dataclass(frozen=True)
class DeviceIdentity:
    """Persistent local PC device identity with ECDSA P-256 keypair."""

    device_id: str
    device_secret: str = field(repr=False)
    key_algorithm: str
    public_key: str
    private_key: str = field(repr=False)
    created_at: datetime
    updated_at: datetime
    version: int = DEVICE_IDENTITY_VERSION

    @property
    def fingerprint(self) -> str:
        return public_key_fingerprint(self.public_key)

    def sign_pairing_proof(
        self,
        *,
        server_device_id: str,
        access_mode: AccessMode,
        issued_at: str | None = None,
    ) -> tuple[str, str]:
        """Sign a domain-separated pairing ownership proof; returns (signature, issuedAt)."""
        effective_issued_at = issued_at or format_rfc3339_utc(datetime.now(UTC))
        message = build_pairing_proof_message(
            server_device_id=server_device_id,
            access_mode=access_mode,
            client_device_id=self.device_id,
            issued_at=effective_issued_at,
        )
        return sign_payload(self.private_key, message), effective_issued_at

    def sign_auth_challenge(
        self,
        *,
        challenge_id: str,
        nonce: str,
        server_device_id: str,
        access_mode: AccessMode,
    ) -> str:
        """Sign a domain-separated device auth challenge."""
        message = build_device_auth_message(
            challenge_id=challenge_id,
            nonce=nonce,
            server_device_id=server_device_id,
            access_mode=access_mode,
            client_device_id=self.device_id,
        )
        return sign_payload(self.private_key, message)

    def to_dict(self) -> dict[str, Any]:
        return {
            "version": self.version,
            "deviceId": self.device_id,
            "deviceSecret": self.device_secret,
            "keyAlgorithm": self.key_algorithm,
            "publicKey": self.public_key,
            "privateKey": self.private_key,
            "createdAt": format_rfc3339_utc(self.created_at),
            "updatedAt": format_rfc3339_utc(self.updated_at),
        }


class DeviceIdentityStore:
    """Atomic, POSIX-0600 store for ~/.conflua/device.json."""

    def __init__(
        self,
        path: Path,
        *,
        now_fn: Callable[[], datetime] = _default_now,
    ) -> None:
        self._path = Path(path).expanduser().resolve()
        self._now_fn = now_fn
        self._lock = threading.RLock()

    @property
    def path(self) -> Path:
        return self._path

    def load(self) -> DeviceIdentity | None:
        """Load existing device.json, or return None if not initialized."""
        with self._lock:
            return self._read_file()

    def get_or_create(self, *, hostname: str | None = None) -> DeviceIdentity:
        """Return existing device identity, or generate and persist a fresh one."""
        with self._lock:
            existing = self._read_file()
            if existing is not None:
                return existing
            now = self._now_fn().astimezone(UTC).replace(microsecond=0)
            public_key, private_key = generate_ecdsa_p256_keypair()
            identity = DeviceIdentity(
                version=DEVICE_IDENTITY_VERSION,
                device_id=generate_server_device_id(hostname),
                device_secret=generate_device_secret(),
                key_algorithm=KEY_ALGORITHM,
                public_key=public_key,
                private_key=private_key,
                created_at=now,
                updated_at=now,
            )
            self._write_file(identity)
            return identity

    def ensure_identity(self, *, device_id: str, device_secret: str) -> DeviceIdentity:
        """Persist updated deviceId / deviceSecret while preserving ECDSA P-256 keypair."""
        with self._lock:
            existing = self._read_file()
            requested_id = device_id.strip()
            if requested_id:
                next_id = validate_server_device_id(requested_id)
            elif existing is not None:
                next_id = existing.device_id
            else:
                next_id = generate_server_device_id()

            requested_secret = device_secret.strip()
            if requested_secret:
                next_secret = requested_secret
            elif existing is not None and existing.device_id == next_id and existing.device_secret:
                next_secret = existing.device_secret
            else:
                next_secret = generate_device_secret()

            if (
                existing is not None
                and existing.device_id == next_id
                and existing.device_secret == next_secret
            ):
                return existing

            now = self._now_fn().astimezone(UTC).replace(microsecond=0)
            if existing is not None:
                public_key = existing.public_key
                private_key = existing.private_key
                created_at = existing.created_at
            else:
                public_key, private_key = generate_ecdsa_p256_keypair()
                created_at = now

            identity = DeviceIdentity(
                version=DEVICE_IDENTITY_VERSION,
                device_id=next_id,
                device_secret=next_secret,
                key_algorithm=KEY_ALGORITHM,
                public_key=public_key,
                private_key=private_key,
                created_at=created_at,
                updated_at=now,
            )
            self._write_file(identity)
            return identity

    def _read_file(self) -> DeviceIdentity | None:
        try:
            raw = self._path.read_text(encoding="utf-8")
        except FileNotFoundError:
            return None
        except (OSError, UnicodeError):
            logger.warning("Unable to read device identity file at %s", self._path, exc_info=True)
            return None

        try:
            data = json.loads(raw)
        except ValueError:
            logger.warning("Invalid JSON in device identity file at %s", self._path, exc_info=True)
            return None
        if not isinstance(data, dict):
            return None

        device_id = data.get("deviceId")
        device_secret = data.get("deviceSecret")
        if (
            not isinstance(device_id, str)
            or not SERVER_DEVICE_ID_PATTERN.fullmatch(device_id.strip())
            or not isinstance(device_secret, str)
            or not device_secret.strip()
        ):
            return None

        now = self._now_fn().astimezone(UTC).replace(microsecond=0)
        created_at = self._parse_timestamp(data.get("createdAt"), fallback=now)
        updated_at = self._parse_timestamp(data.get("updatedAt"), fallback=created_at)

        key_algorithm = data.get("keyAlgorithm")
        public_key = data.get("publicKey")
        private_key = data.get("privateKey")
        if (
            key_algorithm == KEY_ALGORITHM
            and isinstance(public_key, str)
            and isinstance(private_key, str)
            and public_key_matches_private_key(public_key, private_key)
        ):
            return DeviceIdentity(
                version=int(data.get("version") or DEVICE_IDENTITY_VERSION),
                device_id=device_id.strip(),
                device_secret=device_secret.strip(),
                key_algorithm=KEY_ALGORITHM,
                public_key=public_key,
                private_key=private_key,
                created_at=created_at,
                updated_at=updated_at,
            )

        new_public, new_private = generate_ecdsa_p256_keypair()
        repaired = DeviceIdentity(
            version=DEVICE_IDENTITY_VERSION,
            device_id=device_id.strip(),
            device_secret=device_secret.strip(),
            key_algorithm=KEY_ALGORITHM,
            public_key=new_public,
            private_key=new_private,
            created_at=created_at,
            updated_at=now,
        )
        self._write_file(repaired)
        return repaired

    @staticmethod
    def _parse_timestamp(raw: object, *, fallback: datetime) -> datetime:
        if isinstance(raw, str) and raw:
            try:
                return parse_rfc3339_utc(raw)
            except ValueError:
                pass
        return fallback

    def _write_file(self, identity: DeviceIdentity) -> None:
        temporary: Path | None = None
        self._path.parent.mkdir(parents=True, exist_ok=True)
        try:
            with tempfile.NamedTemporaryFile(
                mode="w",
                encoding="utf-8",
                dir=self._path.parent,
                prefix=".device-",
                suffix=".tmp",
                delete=False,
            ) as handle:
                temporary = Path(handle.name)
                json.dump(identity.to_dict(), handle, ensure_ascii=False, indent=2)
                handle.write("\n")
                handle.flush()
                os.fsync(handle.fileno())
            if _is_posix():
                os.chmod(temporary, 0o600)
            os.replace(temporary, self._path)
            temporary = None
            if _is_posix():
                os.chmod(self._path, 0o600)
        finally:
            if temporary is not None:
                temporary.unlink(missing_ok=True)
