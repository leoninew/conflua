from pathlib import Path
from typing import Protocol

from sqlalchemy import create_engine, event
from sqlalchemy.engine import URL, Connection, Engine
from sqlalchemy.exc import SQLAlchemyError
from sqlalchemy.pool import ConnectionPoolEntry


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
    connect_args: dict[str, str] = {}
    for key in sorted(private_options):
        if key not in url.query:
            continue
        value = url.query[key]
        if not isinstance(value, str):
            raise ValueError(f"database.dsn must specify {key} at most once")
        connect_args[key] = value
    options = connect_args.get("options", "")
    try:
        engine = create_engine(
            url.difference_update_query(private_options),
            pool_pre_ping=True,
            connect_args={
                **connect_args,
                "connect_timeout": 5,
                "options": f"{options} -c search_path=public".strip(),
            },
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
    except (SQLAlchemyError, ValueError, OSError):
        engine.dispose()
        raise RuntimeError(
            "PostgreSQL connection failed. Check database.dsn, network, TLS and credentials."
        ) from None
    if isinstance(version_info, tuple) and version_info < (16, 0):
        engine.dispose()
        version = ".".join(str(part) for part in version_info)
        raise RuntimeError(
            f"Unsupported PostgreSQL version {version}; PostgreSQL 16 or newer is required."
        )
    return engine
