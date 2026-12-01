import logging
from pathlib import Path
from typing import Protocol

from sqlalchemy import create_engine, event
from sqlalchemy.engine import URL, Connection, Engine
from sqlalchemy.exc import SQLAlchemyError
from sqlalchemy.pool import ConnectionPoolEntry

logger = logging.getLogger(__name__)

_DEFAULT_CONNECT_TIMEOUT = 5
_POOL_RECYCLE_SECONDS = 1800


class _Cursor(Protocol):
    def execute(self, statement: str) -> "_Cursor": ...
    def fetchone(self) -> tuple[object, ...] | None: ...
    def close(self) -> None: ...


class _Connection(Protocol):
    isolation_level: str | None

    def cursor(self) -> _Cursor: ...


def _configure_connection(connection: _Connection, record: ConnectionPoolEntry) -> None:
    connection.isolation_level = None
    cursor = connection.cursor()
    try:
        cursor.execute("PRAGMA foreign_keys = ON")
        cursor.execute("PRAGMA busy_timeout = 30000")
        mode_row = cursor.execute("PRAGMA journal_mode").fetchone()
        current_mode = str(mode_row[0]).lower() if mode_row is not None else ""
        if current_mode not in {"wal", "memory"}:
            mode_row = cursor.execute("PRAGMA journal_mode = WAL").fetchone()
            current_mode = str(mode_row[0]).lower() if mode_row is not None else current_mode
        if current_mode == "wal":
            cursor.execute("PRAGMA synchronous = NORMAL")
    finally:
        cursor.close()


def _begin(connection: Connection) -> None:
    mode = connection.get_execution_options().get("sqlite_transaction_mode", "DEFERRED")
    if mode not in {"DEFERRED", "IMMEDIATE"}:
        raise ValueError(f"Unsupported SQLite transaction mode: {mode!r}")
    connection.exec_driver_sql("BEGIN IMMEDIATE" if mode == "IMMEDIATE" else "BEGIN")


def create_sqlite_engine(path: Path | URL) -> Engine:
    engine = create_engine(
        path if isinstance(path, URL) else URL.create("sqlite", database=str(path)),
        connect_args={"timeout": 30.0, "check_same_thread": False},
    )
    event.listen(engine, "connect", _configure_connection)
    event.listen(engine, "begin", _begin)
    return engine


def create_postgresql_engine(url: URL) -> Engine:
    if url.drivername != "postgresql+psycopg":
        raise ValueError("Expected a postgresql+psycopg URL")
    private_options = {"password", "sslpassword", "sslkey", "oauth_client_secret", "options"}
    connect_args: dict[str, str | int] = {}
    for key in sorted(private_options):
        if key not in url.query:
            continue
        value = url.query[key]
        if not isinstance(value, str):
            raise ValueError(f"database.dsn must specify {key} at most once")
        connect_args[key] = value
    options = str(connect_args.get("options", ""))
    connect_args["options"] = f"{options} -c search_path=public".strip()
    if "connect_timeout" not in url.query:
        connect_args["connect_timeout"] = _DEFAULT_CONNECT_TIMEOUT
    try:
        engine = create_engine(
            url.difference_update_query(private_options),
            pool_pre_ping=True,
            pool_recycle=_POOL_RECYCLE_SECONDS,
            connect_args=connect_args,
            hide_parameters=True,
        )
    except ImportError:
        raise RuntimeError("PostgreSQL driver unavailable. Install the 'postgres' extra.") from None
    except (SQLAlchemyError, ValueError):
        raise ValueError("Invalid connection parameters in database.dsn") from None
    try:
        with engine.connect() as connection:
            connection.exec_driver_sql("SELECT 1").scalar_one()
            version_info = connection.dialect.server_version_info
    except (SQLAlchemyError, ValueError, OSError) as exc:
        engine.dispose()
        # Only the exception type and SQLSTATE are safe to report; messages may echo the DSN.
        reason = type(exc).__name__
        sqlstate = getattr(getattr(exc, "orig", None), "sqlstate", None)
        logger.error("PostgreSQL connection failed error=%s sqlstate=%s", reason, sqlstate)
        detail = f"{reason}, SQLSTATE {sqlstate}" if sqlstate else reason
        raise RuntimeError(
            f"PostgreSQL connection failed ({detail}). "
            "Check database.dsn, network, TLS and credentials."
        ) from None
    if not isinstance(version_info, tuple) or version_info < (16, 0):
        engine.dispose()
        version = (
            ".".join(str(part) for part in version_info)
            if isinstance(version_info, tuple)
            else "unknown"
        )
        raise RuntimeError(
            f"Unsupported PostgreSQL version {version}; PostgreSQL 16 or newer is required."
        )
    return engine
