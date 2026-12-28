import logging
import math
import os
import sys
from pathlib import Path
from time import monotonic
from typing import BinaryIO, Protocol
from uuid import uuid4

from sqlalchemy import text
from sqlalchemy.engine import Connection, Engine
from sqlalchemy.exc import SQLAlchemyError

from conflua.infrastructure.persistence.orm.dialect import (
    POSTGRESQL_SCHEMA,
    validate_postgresql_schema,
)

_SET_LEASE_TIMEOUTS_SQL = (
    text("SET LOCAL lock_timeout = '5s'"),
    text("SET LOCAL statement_timeout = '10s'"),
)

_ACQUIRE_LEASE_SQL = text(
    """
    INSERT INTO dispatch_leases (scope, owner_id, acquired_at, renewed_at, expires_at)
    VALUES (
        :scope,
        :owner_id,
        statement_timestamp(),
        statement_timestamp(),
        statement_timestamp() + make_interval(secs => :ttl_seconds)
    )
    ON CONFLICT (scope) DO UPDATE
    SET owner_id = EXCLUDED.owner_id,
        acquired_at = EXCLUDED.acquired_at,
        renewed_at = EXCLUDED.renewed_at,
        expires_at = EXCLUDED.expires_at,
        updated_at = statement_timestamp()
    WHERE dispatch_leases.owner_id = EXCLUDED.owner_id
       OR dispatch_leases.expires_at <= statement_timestamp()
    RETURNING owner_id
    """
)

_RENEW_LEASE_SQL = text(
    """
    UPDATE dispatch_leases
    SET renewed_at = statement_timestamp(),
        expires_at = statement_timestamp() + make_interval(secs => :ttl_seconds),
        updated_at = statement_timestamp()
    WHERE scope = :scope
      AND owner_id = :owner_id
      AND expires_at > statement_timestamp()
    RETURNING owner_id
    """
)

_RELEASE_LEASE_SQL = text(
    """
    DELETE FROM dispatch_leases
    WHERE scope = :scope
      AND owner_id = :owner_id
    """
)


class DispatchLock(Protocol):
    def acquire(self) -> bool: ...
    def verify(self) -> bool: ...
    def release(self) -> None: ...


class SubmitterLock:
    def __init__(self, path: Path) -> None:
        self.path = path.with_suffix(path.suffix + ".dispatch.lock")
        self.file: BinaryIO | None = None

    def acquire(self) -> bool:
        stream = self.path.open("a+b")
        try:
            if sys.platform == "win32":
                import msvcrt

                if self.path.stat().st_size == 0:
                    stream.write(b"\0")
                    stream.flush()
                stream.seek(0)
                msvcrt.locking(stream.fileno(), msvcrt.LK_NBLCK, 1)
            else:
                import fcntl

                fcntl.flock(stream.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            stream.close()
            return False
        self.file = stream
        return True

    def verify(self) -> bool:
        return self.file is not None

    def release(self) -> None:
        if self.file is not None:
            self.file.close()
            self.file = None


def _set_local_timeouts(connection: Connection) -> None:
    for statement in _SET_LEASE_TIMEOUTS_SQL:
        connection.execute(statement)


class PostgresDispatchLease:
    def __init__(
        self,
        engine: Engine,
        schema: str = POSTGRESQL_SCHEMA,
        *,
        scope: str = "dispatch",
        owner_id: str | None = None,
        lease_ttl_seconds: float = 30.0,
        logger: logging.Logger | None = None,
        busy_log_interval: float = 30.0,
    ) -> None:
        self.engine = engine
        self.schema = validate_postgresql_schema(schema)
        normalized_scope = scope.strip()
        if not normalized_scope:
            raise ValueError("Dispatch lease scope must not be empty")
        if not math.isfinite(lease_ttl_seconds) or lease_ttl_seconds <= 0:
            raise ValueError("lease_ttl_seconds must be positive")
        self.scope = normalized_scope
        self.owner_id = (
            owner_id if owner_id is not None else f"pid-{os.getpid()}-{uuid4().hex[:12]}"
        )
        self.lease_ttl_seconds = float(lease_ttl_seconds)
        self._logger = logger or logging.getLogger(__name__)
        self._busy_log_interval = busy_log_interval
        self._last_busy_log_at: float | None = None
        self._held = False

    def _log_error(self, action: str, exc: BaseException) -> None:
        reason = type(exc).__name__
        sqlstate = getattr(getattr(exc, "orig", None), "sqlstate", None)
        self._logger.warning(
            "PostgreSQL dispatch lease %s failed schema=%s scope=%s error=%s sqlstate=%s",
            action,
            self.schema,
            self.scope,
            reason,
            sqlstate,
        )

    def acquire(self) -> bool:
        try:
            with self.engine.begin() as connection:
                _set_local_timeouts(connection)
                acquired_owner = connection.execute(
                    _ACQUIRE_LEASE_SQL,
                    {
                        "scope": self.scope,
                        "owner_id": self.owner_id,
                        "ttl_seconds": self.lease_ttl_seconds,
                    },
                ).scalar()
        except (SQLAlchemyError, OSError) as exc:
            self._held = False
            self._log_error("acquire", exc)
            return False
        if acquired_owner is None:
            self._held = False
            now = monotonic()
            if (
                self._last_busy_log_at is None
                or now - self._last_busy_log_at >= self._busy_log_interval
            ):
                self._last_busy_log_at = now
                self._logger.warning(
                    "PostgreSQL dispatch lease is currently held by another instance; "
                    "retrying schema=%s scope=%s",
                    self.schema,
                    self.scope,
                )
            return False
        self._held = True
        self._last_busy_log_at = None
        return True

    def verify(self) -> bool:
        if not self._held:
            return False
        try:
            with self.engine.begin() as connection:
                _set_local_timeouts(connection)
                renewed_owner = connection.execute(
                    _RENEW_LEASE_SQL,
                    {
                        "scope": self.scope,
                        "owner_id": self.owner_id,
                        "ttl_seconds": self.lease_ttl_seconds,
                    },
                ).scalar()
        except (SQLAlchemyError, OSError) as exc:
            self._held = False
            self._log_error("verify", exc)
            return False
        if renewed_owner is None:
            self._held = False
            self._logger.warning(
                "PostgreSQL dispatch lease verification lost ownership schema=%s scope=%s",
                self.schema,
                self.scope,
            )
            return False
        return True

    def release(self) -> None:
        was_held, self._held = self._held, False
        self._last_busy_log_at = None
        if not was_held:
            return
        try:
            with self.engine.begin() as connection:
                _set_local_timeouts(connection)
                connection.execute(
                    _RELEASE_LEASE_SQL,
                    {
                        "scope": self.scope,
                        "owner_id": self.owner_id,
                    },
                )
        except (SQLAlchemyError, OSError) as exc:
            self._log_error("release", exc)
