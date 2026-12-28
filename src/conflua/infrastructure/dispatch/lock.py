import logging
import sys
from pathlib import Path
from time import monotonic
from typing import BinaryIO, Protocol

from sqlalchemy import text
from sqlalchemy.engine import Connection, Engine
from sqlalchemy.exc import SQLAlchemyError

from conflua.infrastructure.persistence.orm.dialect import (
    POSTGRESQL_SCHEMA,
    validate_postgresql_schema,
)
from conflua.infrastructure.persistence.orm.transaction import postgresql_dispatch_lock_key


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


def _safe_close(connection: Connection, logger: logging.Logger, schema: str) -> None:
    try:
        connection.close()
    except (SQLAlchemyError, OSError) as exc:
        reason = type(exc).__name__
        sqlstate = getattr(getattr(exc, "orig", None), "sqlstate", None)
        logger.warning(
            "PostgreSQL dispatch lock connection close failed schema=%s error=%s sqlstate=%s",
            schema,
            reason,
            sqlstate,
        )


class PostgresDispatchLock:
    def __init__(
        self,
        engine: Engine,
        schema: str = POSTGRESQL_SCHEMA,
        *,
        logger: logging.Logger | None = None,
        busy_log_interval: float = 30.0,
    ) -> None:
        self.engine = engine
        self.schema = validate_postgresql_schema(schema)
        self.lock_key = postgresql_dispatch_lock_key(self.schema)
        self._logger = logger or logging.getLogger(__name__)
        self._busy_log_interval = busy_log_interval
        self._last_busy_log_at: float | None = None
        self._connection: Connection | None = None

    def acquire(self) -> bool:
        if self._connection is not None:
            return True
        raw_connection: Connection | None = None
        connection: Connection | None = None
        try:
            raw_connection = self.engine.connect()
            connection = raw_connection.execution_options(isolation_level="AUTOCOMMIT")
            acquired = bool(
                connection.execute(
                    text("SELECT pg_try_advisory_lock(:lock_key)"),
                    {"lock_key": self.lock_key},
                ).scalar()
            )
        except (SQLAlchemyError, OSError) as exc:
            target = connection if connection is not None else raw_connection
            if target is not None:
                _safe_close(target, self._logger, self.schema)
            reason = type(exc).__name__
            sqlstate = getattr(getattr(exc, "orig", None), "sqlstate", None)
            self._logger.warning(
                "PostgreSQL dispatch lock acquire failed schema=%s error=%s sqlstate=%s",
                self.schema,
                reason,
                sqlstate,
            )
            return False
        if not acquired:
            _safe_close(connection, self._logger, self.schema)
            now = monotonic()
            if (
                self._last_busy_log_at is None
                or now - self._last_busy_log_at >= self._busy_log_interval
            ):
                self._last_busy_log_at = now
                self._logger.warning(
                    "PostgreSQL dispatch lock is currently held by another connection; "
                    "retrying schema=%s",
                    self.schema,
                )
            return False
        self._last_busy_log_at = None
        self._connection = connection
        return True

    def verify(self) -> bool:
        connection = self._connection
        if connection is None:
            return False
        try:
            connection.execute(text("SELECT 1"))
        except (SQLAlchemyError, OSError) as exc:
            self._connection = None
            reason = type(exc).__name__
            sqlstate = getattr(getattr(exc, "orig", None), "sqlstate", None)
            self._logger.warning(
                "PostgreSQL dispatch lock verify failed schema=%s error=%s sqlstate=%s",
                self.schema,
                reason,
                sqlstate,
            )
            _safe_close(connection, self._logger, self.schema)
            return False
        return True

    def release(self) -> None:
        connection, self._connection = self._connection, None
        self._last_busy_log_at = None
        if connection is None:
            return
        try:
            connection.execute(
                text("SELECT pg_advisory_unlock(:lock_key)"),
                {"lock_key": self.lock_key},
            )
        except (SQLAlchemyError, OSError) as exc:
            reason = type(exc).__name__
            sqlstate = getattr(getattr(exc, "orig", None), "sqlstate", None)
            self._logger.warning(
                "PostgreSQL dispatch lock release failed schema=%s error=%s sqlstate=%s",
                self.schema,
                reason,
                sqlstate,
            )
        finally:
            _safe_close(connection, self._logger, self.schema)
