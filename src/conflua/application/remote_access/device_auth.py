from __future__ import annotations

import secrets
import threading
from collections import OrderedDict
from collections.abc import Callable
from datetime import datetime, timedelta

from conflua.application.dto.remote_access import (
    AccessMode,
    DeviceAuthChallenge,
    DeviceGrant,
    RemoteInstanceConfig,
    TrustedDevice,
)
from conflua.application.errors.remote_access import DeviceAuthError
from conflua.application.remote_access.device_crypto import (
    b64url_encode,
    is_valid_client_device_id,
    verify_device_auth_signature,
)
from conflua.application.remote_access.identity import (
    generate_device_token,
    generate_grant_id,
    hash_token,
)
from conflua.application.remote_access.pairing import purge_expired_entries
from conflua.application.remote_access.ports import RemoteAccessStorePort

_MAX_AUTH_CHALLENGES = 512
_MAX_SESSION_REVOKED_GRANTS = 512
DEVICE_AUTH_CHALLENGE_TTL = timedelta(seconds=30)


class _PendingAuthChallenge:
    __slots__ = (
        "challenge_id",
        "nonce",
        "server_device_id",
        "access_mode",
        "client_device_id",
        "expires_at",
    )

    def __init__(
        self,
        *,
        challenge_id: str,
        nonce: str,
        server_device_id: str,
        access_mode: AccessMode,
        client_device_id: str,
        expires_at: datetime,
    ) -> None:
        self.challenge_id = challenge_id
        self.nonce = nonce
        self.server_device_id = server_device_id
        self.access_mode: AccessMode = access_mode
        self.client_device_id = client_device_id
        self.expires_at = expires_at


class DeviceAuthCoordinator:
    def __init__(
        self,
        store: RemoteAccessStorePort,
        *,
        last_seen_throttle_seconds: float,
        now_fn: Callable[[], datetime],
    ) -> None:
        self._store = store
        self._last_seen_throttle_seconds = max(0.0, last_seen_throttle_seconds)
        self._now_fn = now_fn
        self._lock = threading.Lock()
        self._auth_challenges: OrderedDict[str, _PendingAuthChallenge] = OrderedDict()
        self._session_revoked_grants: OrderedDict[str, DeviceGrant] = OrderedDict()

    def verify_grant_token(
        self, server_device_id: str, grant_token: str, *, access_mode: AccessMode = "gate"
    ) -> DeviceGrant | None:
        if not server_device_id or not grant_token:
            return None
        config = self._store.get_config()
        if not config.mode_enabled(access_mode) or config.server_device_id != server_device_id:
            return None
        return self._store.verify_grant_token(
            server_device_id=server_device_id,
            token_hash=hash_token(grant_token),
            now=self._now_fn(),
            last_seen_throttle_seconds=self._last_seen_throttle_seconds,
            access_mode=access_mode,
        )

    def _require_trusted_device(
        self,
        *,
        client_device_id: str,
        access_mode: AccessMode,
        expected_server_device_id: str | None = None,
    ) -> tuple[RemoteInstanceConfig, TrustedDevice]:
        config = self._store.get_config()
        target_device_id = (
            expected_server_device_id
            if expected_server_device_id is not None
            else config.server_device_id
        )
        if (
            not config.mode_enabled(access_mode)
            or not config.server_device_id
            or config.server_device_id != target_device_id
        ):
            raise DeviceAuthError(503, "device_offline", "Target access mode is disabled")
        trusted = self._store.get_trusted_device(client_device_id)
        if (
            trusted is None
            or trusted.server_device_id != target_device_id
            or trusted.revoked_at is not None
        ):
            raise DeviceAuthError(401, "device_not_trusted", "Device is not trusted")
        return config, trusted

    def issue_device_auth_challenge(
        self, *, client_device_id: str, access_mode: AccessMode
    ) -> DeviceAuthChallenge:
        if access_mode not in ("lan", "gate") or not is_valid_client_device_id(client_device_id):
            raise DeviceAuthError(400, "invalid_device_auth", "Invalid device auth parameters")
        config, _trusted = self._require_trusted_device(
            client_device_id=client_device_id,
            access_mode=access_mode,
        )

        now = self._now_fn()
        challenge_id = f"chl_{secrets.token_urlsafe(18)}"
        nonce = b64url_encode(secrets.token_bytes(32))
        expires_at = now + DEVICE_AUTH_CHALLENGE_TTL
        record = _PendingAuthChallenge(
            challenge_id=challenge_id,
            nonce=nonce,
            server_device_id=config.server_device_id,
            access_mode=access_mode,
            client_device_id=client_device_id,
            expires_at=expires_at,
        )
        with self._lock:
            purge_expired_entries(self._auth_challenges, now)
            while len(self._auth_challenges) >= _MAX_AUTH_CHALLENGES:
                self._auth_challenges.popitem(last=False)
            self._auth_challenges[challenge_id] = record
        return DeviceAuthChallenge(
            challenge_id=challenge_id,
            nonce=nonce,
            server_device_id=config.server_device_id,
            expires_at=expires_at,
        )

    def exchange_device_auth(
        self,
        *,
        challenge_id: str,
        client_device_id: str,
        signature: str,
        access_mode: AccessMode,
    ) -> tuple[DeviceGrant, str]:
        if (
            access_mode not in ("lan", "gate")
            or not isinstance(challenge_id, str)
            or not challenge_id
            or len(challenge_id) > 128
            or not is_valid_client_device_id(client_device_id)
            or not isinstance(signature, str)
            or not signature
            or len(signature) > 512
        ):
            raise DeviceAuthError(
                400, "invalid_device_auth", "Invalid device auth exchange payload"
            )

        now = self._now_fn()
        with self._lock:
            purge_expired_entries(self._auth_challenges, now)
            challenge = self._auth_challenges.pop(challenge_id, None)

        if challenge is None or challenge.expires_at <= now:
            raise DeviceAuthError(
                410, "auth_challenge_expired", "Auth challenge expired or missing"
            )
        if challenge.access_mode != access_mode or challenge.client_device_id != client_device_id:
            raise DeviceAuthError(
                401, "invalid_device_signature", "Challenge does not match device or mode"
            )

        _config, trusted = self._require_trusted_device(
            client_device_id=client_device_id,
            access_mode=access_mode,
            expected_server_device_id=challenge.server_device_id,
        )

        if not verify_device_auth_signature(
            public_key=trusted.public_key,
            challenge_id=challenge_id,
            nonce=challenge.nonce,
            server_device_id=challenge.server_device_id,
            access_mode=access_mode,
            client_device_id=client_device_id,
            signature=signature,
        ):
            raise DeviceAuthError(401, "invalid_device_signature", "Invalid device signature")

        self._store.touch_trusted_device(client_device_id, now=now)
        raw_token = generate_device_token()
        grant = self._store.create_grant(
            grant_id=generate_grant_id(),
            server_device_id=challenge.server_device_id,
            device_label=trusted.device_label,
            fingerprint=trusted.fingerprint,
            token_hash=hash_token(raw_token),
            created_at=now,
            access_mode=access_mode,
            client_device_id=client_device_id,
        )
        return grant, raw_token

    def record_revoked_grants(self, revoked_grants: list[DeviceGrant]) -> None:
        with self._lock:
            for grant in revoked_grants:
                self._session_revoked_grants[grant.grant_id] = grant
                self._session_revoked_grants.move_to_end(grant.grant_id)
            while len(self._session_revoked_grants) > _MAX_SESSION_REVOKED_GRANTS:
                self._session_revoked_grants.popitem(last=False)

    def snapshot_session_revoked_grants(self) -> dict[str, DeviceGrant]:
        with self._lock:
            return dict(self._session_revoked_grants)

    def clear_all_challenges(self) -> None:
        with self._lock:
            self._auth_challenges.clear()

    def clear_mode_challenges(self, access_mode: AccessMode) -> None:
        with self._lock:
            stale_challenges = [
                challenge_id
                for challenge_id, challenge in self._auth_challenges.items()
                if challenge.access_mode == access_mode
            ]
            for challenge_id in stale_challenges:
                self._auth_challenges.pop(challenge_id, None)
