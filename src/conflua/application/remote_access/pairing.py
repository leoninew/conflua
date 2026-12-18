from __future__ import annotations

import threading
from collections import OrderedDict
from collections.abc import Callable, MutableMapping
from dataclasses import replace
from datetime import datetime, timedelta
from typing import Protocol

from conflua.application.dto.remote_access import (
    AccessMode,
    PairingApprovalResult,
    PendingPairing,
    RemoteInstanceConfig,
)
from conflua.application.errors.remote_access import (
    DeviceAuthError,
    PairingAlreadyDecidedError,
    PairingExpiredError,
    PairingNotFoundError,
)
from conflua.application.remote_access.device_crypto import verify_pairing_proof
from conflua.application.remote_access.identity import (
    generate_device_token,
    generate_grant_id,
    hash_token,
)
from conflua.application.remote_access.ports import RemoteAccessStorePort

_MAX_DECIDED_HISTORY = 512
MAX_PAIRING_TTL = timedelta(minutes=3)


class _HasExpiresAt(Protocol):
    @property
    def expires_at(self) -> datetime: ...


def purge_expired_entries[ExpiringT: _HasExpiresAt](
    entries: MutableMapping[str, ExpiringT], now: datetime
) -> None:
    expired_ids = [key for key, item in entries.items() if item.expires_at <= now]
    for key in expired_ids:
        entries.pop(key, None)


class PairingCoordinator:
    def __init__(
        self,
        store: RemoteAccessStorePort,
        *,
        now_fn: Callable[[], datetime],
    ) -> None:
        self._store = store
        self._now_fn = now_fn
        self._lock = threading.Lock()
        self._pending: dict[str, PendingPairing] = {}
        self._in_flight: set[str] = set()
        self._pending_generation = 0
        self._decided: OrderedDict[str, bool] = OrderedDict()

    def validate_pairing_proof(
        self,
        *,
        server_device_id: str,
        access_mode: AccessMode,
        client_device_id: object,
        client_key_algorithm: object,
        client_public_key: object,
        client_proof: object,
        client_proof_issued_at: object,
    ) -> str | None:
        raw_fields = (
            client_device_id,
            client_key_algorithm,
            client_public_key,
            client_proof,
            client_proof_issued_at,
        )
        if all(field is None or field == "" for field in raw_fields):
            return None
        if not all(isinstance(field, str) and bool(field) for field in raw_fields):
            raise DeviceAuthError(400, "invalid_device_auth", "Incomplete device pairing identity")
        assert isinstance(client_device_id, str)
        assert isinstance(client_key_algorithm, str)
        assert isinstance(client_public_key, str)
        assert isinstance(client_proof, str)
        assert isinstance(client_proof_issued_at, str)
        return verify_pairing_proof(
            expected_server_device_id=server_device_id,
            access_mode=access_mode,
            client_device_id=client_device_id,
            client_key_algorithm=client_key_algorithm,
            client_public_key=client_public_key,
            client_proof=client_proof,
            client_proof_issued_at=client_proof_issued_at,
            now=self._now_fn(),
        )

    def register_pair_request(
        self,
        pending: PendingPairing,
        *,
        config: RemoteInstanceConfig,
        verified_proof: bool = False,
        validate_proof: Callable[..., str | None] | None = None,
    ) -> bool:
        now = self._now_fn()
        if pending.expires_at <= now:
            return False
        max_expires_at = now + MAX_PAIRING_TTL
        if pending.expires_at > max_expires_at:
            pending = replace(pending, expires_at=max_expires_at)
        if (
            not config.mode_enabled(pending.access_mode)
            or config.server_device_id != pending.server_device_id
        ):
            return False
        if (
            pending.access_mode == "gate"
            and pending.gateway_id is not None
            and not config.gateway_enabled(pending.gateway_id)
        ):
            return False
        if not verified_proof:
            validator = validate_proof or self.validate_pairing_proof
            try:
                verified_fingerprint = validator(
                    server_device_id=pending.server_device_id,
                    access_mode=pending.access_mode,
                    client_device_id=pending.client_device_id,
                    client_key_algorithm=pending.client_key_algorithm,
                    client_public_key=pending.client_public_key,
                    client_proof=pending.client_proof,
                    client_proof_issued_at=pending.client_proof_issued_at,
                )
            except DeviceAuthError:
                return False
            if verified_fingerprint is not None:
                pending = replace(pending, fingerprint=verified_fingerprint)
        with self._lock:
            purge_expired_entries(self._pending, now)
            if (
                pending.request_id in self._decided
                or pending.request_id in self._pending
                or pending.request_id in self._in_flight
            ):
                return False
            self._pending[pending.request_id] = pending
        return True

    def _take_pending_locked(self, request_id: str, now: datetime) -> tuple[PendingPairing, bool]:
        if request_id in self._decided or request_id in self._in_flight:
            raise PairingAlreadyDecidedError(request_id)
        pending = self._pending.pop(request_id, None)
        purge_expired_entries(self._pending, now)
        if pending is None:
            raise PairingNotFoundError(request_id)
        return pending, pending.expires_at <= now

    def _record_decided_locked(self, request_id: str, *, approved: bool) -> None:
        self._decided[request_id] = approved
        self._decided.move_to_end(request_id)
        while len(self._decided) > _MAX_DECIDED_HISTORY:
            self._decided.popitem(last=False)

    def approve_pairing(
        self,
        request_id: str,
        *,
        on_expired: Callable[[], None] | None = None,
    ) -> tuple[PendingPairing, PairingApprovalResult]:
        now = self._now_fn()
        with self._lock:
            pending, expired = self._take_pending_locked(request_id, now)
            if expired:
                self._record_decided_locked(request_id, approved=False)
            else:
                self._in_flight.add(request_id)
            pending_generation = self._pending_generation

        if expired:
            if on_expired is not None:
                on_expired()
            raise PairingExpiredError(request_id)

        raw_token = generate_device_token()
        try:
            grant = self._store.approve_device_grant(
                grant_id=generate_grant_id(),
                server_device_id=pending.server_device_id,
                device_label=pending.device_label,
                fingerprint=pending.fingerprint,
                token_hash=hash_token(raw_token),
                created_at=now,
                access_mode=pending.access_mode,
                client_device_id=pending.client_device_id,
                client_key_algorithm=pending.client_key_algorithm,
                client_public_key=pending.client_public_key,
            )
        except BaseException:
            with self._lock:
                self._in_flight.discard(request_id)
                if (
                    self._pending_generation == pending_generation
                    and request_id not in self._decided
                    and request_id not in self._pending
                    and pending.expires_at > self._now_fn()
                ):
                    self._pending[request_id] = pending
            raise

        with self._lock:
            self._in_flight.discard(request_id)
            self._record_decided_locked(request_id, approved=True)

        result = PairingApprovalResult(
            request_id=request_id,
            approved=True,
            grant=grant,
            device_token=raw_token,
        )
        return pending, result

    def reject_pairing(self, request_id: str) -> tuple[PendingPairing, PairingApprovalResult, bool]:
        now = self._now_fn()
        with self._lock:
            pending, expired = self._take_pending_locked(request_id, now)
            self._record_decided_locked(request_id, approved=False)
        result = PairingApprovalResult(request_id=request_id, approved=False)
        return pending, result, expired

    def list_pending(self, now: datetime) -> tuple[PendingPairing, ...]:
        with self._lock:
            purge_expired_entries(self._pending, now)
            return tuple(
                sorted(
                    self._pending.values(),
                    key=lambda item: (item.received_at, item.request_id),
                )
            )

    def clear_all(self) -> None:
        with self._lock:
            self._pending.clear()
            self._pending_generation += 1

    def clear_mode(self, access_mode: AccessMode) -> None:
        with self._lock:
            self._pending_generation += 1
            self._pending = {
                key: item for key, item in self._pending.items() if item.access_mode != access_mode
            }

    def clear_gateway(self, gateway_id: str) -> None:
        with self._lock:
            self._pending_generation += 1
            self._pending = {
                key: item
                for key, item in self._pending.items()
                if not (item.access_mode == "gate" and item.gateway_id == gateway_id)
            }
