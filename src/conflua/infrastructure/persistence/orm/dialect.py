from datetime import datetime
from pathlib import Path
from typing import Protocol

from sqlalchemy import Integer, SQLColumnExpression, create_engine, event, func, literal_column
from sqlalchemy.engine import URL, Connection, Engine
from sqlalchemy.pool import ConnectionPoolEntry
from sqlalchemy.sql.elements import ColumnElement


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


def rowid_column(table: str) -> ColumnElement[int]:
    return literal_column(f"{table}.rowid", Integer)


def literal_contains(value: ColumnElement[str], keyword: str) -> ColumnElement[bool]:
    return func.instr(value, keyword) > 0


def time_at_or_before(
    value: SQLColumnExpression[datetime | None], cutoff: datetime
) -> ColumnElement[bool]:
    return func.julianday(value) <= func.julianday(cutoff.isoformat())
