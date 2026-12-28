import logging
import re
from pathlib import Path
from typing import Protocol

from sqlalchemy import create_engine, event
from sqlalchemy.engine import URL, Connection, Engine
from sqlalchemy.exc import SQLAlchemyError
from sqlalchemy.pool import ConnectionPoolEntry

logger = logging.getLogger(__name__)

_DEFAULT_CONNECT_TIMEOUT = 5
_POOL_RECYCLE_SECONDS = 1800
_DEFAULT_KEEPALIVES = 1
_DEFAULT_KEEPALIVES_IDLE = 30
_DEFAULT_KEEPALIVES_INTERVAL = 10
_DEFAULT_KEEPALIVES_COUNT = 3
_DEFAULT_KEEPALIVE_OPTIONS: tuple[tuple[str, int], ...] = (
    ("keepalives_idle", _DEFAULT_KEEPALIVES_IDLE),
    ("keepalives_interval", _DEFAULT_KEEPALIVES_INTERVAL),
    ("keepalives_count", _DEFAULT_KEEPALIVES_COUNT),
)
_DEFAULT_SERVER_KEEPALIVE_OPTIONS: tuple[tuple[str, int], ...] = (
    ("tcp_keepalives_idle", _DEFAULT_KEEPALIVES_IDLE),
    ("tcp_keepalives_interval", _DEFAULT_KEEPALIVES_INTERVAL),
    ("tcp_keepalives_count", _DEFAULT_KEEPALIVES_COUNT),
)
_DEFAULT_TCP_USER_TIMEOUT_MS = 30000
_DEFAULT_IDLE_IN_TRANSACTION_TIMEOUT_SECONDS = 60
_DEFAULT_SQLITE_BUSY_TIMEOUT_MS = 30000
POSTGRESQL_SCHEMA = "public"
_POSTGRESQL_SCHEMA_PATTERN = re.compile(r"[a-z_][a-z0-9_]{0,62}")
_PG_OPTION_PATTERNS: dict[str, re.Pattern[str]] = {
    name: re.compile(rf"(?:^|\s)(?:-c\s*|--){re.escape(name)}\s*=", re.IGNORECASE)
    for name in (
        "idle_in_transaction_session_timeout",
        "tcp_keepalives_idle",
        "tcp_keepalives_interval",
        "tcp_keepalives_count",
    )
}


def _has_pg_option(options: str, name: str) -> bool:
    return bool(_PG_OPTION_PATTERNS[name].search(options))


def validate_postgresql_schema(schema: str) -> str:
    if not isinstance(schema, str):
        raise ValueError("postgresql_schema must be a string")
    normalized = schema.strip()
    if not _POSTGRESQL_SCHEMA_PATTERN.fullmatch(normalized):
        raise ValueError("postgresql_schema must match ^[a-z_][a-z0-9_]{0,62}$")
    if normalized.startswith("pg_"):
        raise ValueError("postgresql_schema cannot use reserved 'pg_' prefix")
    return normalized


class _Cursor(Protocol):
    def execute(self, statement: str) -> "_Cursor": ...
    def fetchone(self) -> tuple[object, ...] | None: ...
    def close(self) -> None: ...


class _Connection(Protocol):
    isolation_level: str | None

    def cursor(self) -> _Cursor: ...


def _configure_connection(
    connection: _Connection,
    record: ConnectionPoolEntry,
    *,
    busy_timeout_ms: int = _DEFAULT_SQLITE_BUSY_TIMEOUT_MS,
) -> None:
    connection.isolation_level = None
    cursor = connection.cursor()
    try:
        cursor.execute("PRAGMA foreign_keys = ON")
        cursor.execute(f"PRAGMA busy_timeout = {int(busy_timeout_ms)}")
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


def create_sqlite_engine(
    path: Path | URL, *, busy_timeout_ms: int = _DEFAULT_SQLITE_BUSY_TIMEOUT_MS
) -> Engine:
    engine = create_engine(
        path if isinstance(path, URL) else URL.create("sqlite", database=str(path)),
        connect_args={"timeout": 30.0, "check_same_thread": False},
    )
    if busy_timeout_ms == _DEFAULT_SQLITE_BUSY_TIMEOUT_MS:
        event.listen(engine, "connect", _configure_connection)
    else:
        event.listen(
            engine,
            "connect",
            lambda conn, record: _configure_connection(
                conn, record, busy_timeout_ms=busy_timeout_ms
            ),
        )
    event.listen(engine, "begin", _begin)
    return engine


def create_postgresql_engine(
    url: URL,
    *,
    connect_timeout: int = _DEFAULT_CONNECT_TIMEOUT,
    pool_recycle_seconds: int = _POOL_RECYCLE_SECONDS,
    idle_in_transaction_timeout_seconds: int = _DEFAULT_IDLE_IN_TRANSACTION_TIMEOUT_SECONDS,
    schema: str = POSTGRESQL_SCHEMA,
) -> Engine:
    validated_schema = validate_postgresql_schema(schema)
    private_options = {"password", "sslpassword", "sslkey", "oauth_client_secret", "options"}
    connect_args: dict[str, str | int] = {}
    for key in sorted(private_options):
        if key not in url.query:
            continue
        value = url.query[key]
        if not isinstance(value, str):
            raise ValueError(f"database.url must specify {key} at most once")
        connect_args[key] = value
    options = str(connect_args.get("options", "")).strip()
    option_parts = [options] if options else []
    if not _has_pg_option(options, "idle_in_transaction_session_timeout"):
        option_parts.append(
            f"-c idle_in_transaction_session_timeout={int(idle_in_transaction_timeout_seconds)}s"
        )
    if url.query.get("keepalives") != "0":
        for name, default in _DEFAULT_SERVER_KEEPALIVE_OPTIONS:
            if not _has_pg_option(options, name):
                option_parts.append(f"-c {name}={default}")
    option_parts.append(f"-c search_path={validated_schema}")
    connect_args["options"] = " ".join(option_parts)
    if "connect_timeout" not in url.query:
        connect_args["connect_timeout"] = connect_timeout
    if "keepalives" not in url.query:
        connect_args["keepalives"] = _DEFAULT_KEEPALIVES
    if url.query.get("keepalives") != "0":
        for key, default in _DEFAULT_KEEPALIVE_OPTIONS:
            if key not in url.query:
                connect_args[key] = default
    if "tcp_user_timeout" not in url.query:
        connect_args["tcp_user_timeout"] = _DEFAULT_TCP_USER_TIMEOUT_MS
    try:
        engine = create_engine(
            url.difference_update_query(private_options),
            pool_pre_ping=True,
            pool_recycle=pool_recycle_seconds,
            connect_args=connect_args,
            hide_parameters=True,
        )
    except ImportError:
        raise RuntimeError("PostgreSQL driver unavailable. Install the 'postgres' extra.") from None
    except (SQLAlchemyError, ValueError):
        raise ValueError("Invalid connection parameters in database.url") from None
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
            "Check database.url, network, TLS and credentials."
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
