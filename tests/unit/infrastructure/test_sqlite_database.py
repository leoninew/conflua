from pathlib import Path
from unittest.mock import MagicMock, Mock

import pytest

from conflua.infrastructure.persistence.migrations import (
    MIGRATION_HEAD,
    check_database_revision,
)
from conflua.infrastructure.persistence.orm.database import Database
from conflua.infrastructure.persistence.orm.dialect import _begin, _configure_connection
from conflua.infrastructure.persistence.orm.repository import SQLAlchemyRepository
from conflua.infrastructure.persistence.repositories.events import SQLAlchemyEventRepository


class _FakeCursor:
    def __init__(self, journal_mode: str) -> None:
        self.journal_mode = journal_mode
        self.statements: list[str] = []
        self.closed = False

    def execute(self, statement: str) -> "_FakeCursor":
        self.statements.append(statement)
        if statement == "PRAGMA journal_mode = WAL":
            self.journal_mode = "wal"
        return self

    def fetchone(self) -> tuple[object, ...] | None:
        return (self.journal_mode,)

    def close(self) -> None:
        self.closed = True


class _FakeConnection:
    def __init__(self, journal_mode: str) -> None:
        self.isolation_level: str | None = ""
        self.cursor_instance = _FakeCursor(journal_mode)

    def cursor(self) -> _FakeCursor:
        return self.cursor_instance


def test_configure_connection_enables_wal_busy_timeout_and_manual_transactions() -> None:
    connection = _FakeConnection("delete")

    _configure_connection(connection, Mock())

    assert connection.isolation_level is None
    assert connection.cursor_instance.closed
    assert connection.cursor_instance.statements == [
        "PRAGMA foreign_keys = ON",
        "PRAGMA busy_timeout = 30000",
        "PRAGMA journal_mode",
        "PRAGMA journal_mode = WAL",
        "PRAGMA synchronous = NORMAL",
    ]


def test_configure_connection_skips_redundant_wal_switch_and_memory_mode() -> None:
    wal_connection = _FakeConnection("wal")
    _configure_connection(wal_connection, Mock())
    assert wal_connection.cursor_instance.statements == [
        "PRAGMA foreign_keys = ON",
        "PRAGMA busy_timeout = 30000",
        "PRAGMA journal_mode",
        "PRAGMA synchronous = NORMAL",
    ]

    memory_connection = _FakeConnection("memory")
    _configure_connection(memory_connection, Mock())
    assert memory_connection.cursor_instance.statements == [
        "PRAGMA foreign_keys = ON",
        "PRAGMA busy_timeout = 30000",
        "PRAGMA journal_mode",
    ]


@pytest.mark.parametrize(
    ("mode", "expected_sql"),
    [
        (None, "BEGIN"),
        ("DEFERRED", "BEGIN"),
        ("IMMEDIATE", "BEGIN IMMEDIATE"),
    ],
)
def test_begin_listener_selects_deferred_or_immediate_transaction(
    mode: str | None, expected_sql: str
) -> None:
    connection = Mock()
    connection.get_execution_options.return_value = (
        {} if mode is None else {"sqlite_transaction_mode": mode}
    )

    _begin(connection)

    connection.exec_driver_sql.assert_called_once_with(expected_sql)


def test_database_separates_deferred_reads_from_immediate_writes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    schema_check = Mock()
    sessions = [MagicMock(), MagicMock(), MagicMock()]
    session_factory = MagicMock(side_effect=sessions)
    monkeypatch.setattr(
        "conflua.infrastructure.persistence.orm.database.sessionmaker",
        lambda *_args, **_kwargs: session_factory,
    )

    database = Database(tmp_path / "db.sqlite3", engine=Mock(), schema_check=schema_check)
    schema_check.assert_called_once_with(sessions[0].connection.return_value)
    assert sessions[0].connection.call_args_list[0].kwargs["execution_options"] == {
        "sqlite_transaction_mode": "DEFERRED"
    }

    transaction = database.request_transaction()
    with database.read(transaction) as read_session:
        assert read_session is sessions[1]
    assert sessions[1].connection.call_args.kwargs["execution_options"] == {
        "sqlite_transaction_mode": "DEFERRED"
    }
    sessions[1].close.assert_called_once()

    with database.write(transaction) as write_session:
        assert write_session is sessions[2]
    assert sessions[2].connection.call_args.kwargs["execution_options"] == {
        "sqlite_transaction_mode": "IMMEDIATE"
    }
    sessions[2].commit.assert_not_called()
    transaction.finish(commit=True)
    sessions[2].commit.assert_called_once()
    sessions[2].close.assert_called_once()


def test_orm_repository_governs_synchronized_dml_and_channel_events() -> None:
    session = MagicMock()
    statement = MagicMock()
    synchronized = MagicMock()
    statement.execution_options.return_value = synchronized
    session.execute.return_value.tuples.return_value.all.return_value = [("row-1",)]

    repo = SQLAlchemyRepository(session)
    assert repo.returning_tuples(statement) == [("row-1",)]
    statement.execution_options.assert_called_once_with(synchronize_session="fetch")
    session.execute.assert_called_once_with(synchronized)

    session.execute.return_value.scalar_one.return_value = "member-name"
    assert repo.scalar_one(statement) == "member-name"

    events = SQLAlchemyEventRepository(session)
    events.append("room-1", "default-channel", "room", "room-1")
    added = session.add.call_args.args[0]
    assert (added.room_id, added.channel_id, added.kind, added.entity_id) == (
        "room-1",
        "default-channel",
        "room",
        "room-1",
    )
    session.flush.assert_called_once()


@pytest.mark.parametrize("revisions", [["channel_message_seq_20261127"], ["baseline_20261128"], []])
def test_check_database_revision_accepts_only_empty_or_head(revisions: list[str]) -> None:
    connection = MagicMock()
    connection.dialect.name = "sqlite"
    connection.exec_driver_sql.return_value.scalars.return_value = ["alembic_version", "rooms"]
    connection.scalars.return_value = revisions

    with pytest.raises(RuntimeError, match=MIGRATION_HEAD):
        check_database_revision(connection, for_migration=True)

    connection.scalars.return_value = ["sqlite_task_timing_20261203"]
    check_database_revision(connection, for_migration=True)
    with pytest.raises(RuntimeError, match=MIGRATION_HEAD):
        check_database_revision(connection, for_migration=False)

    connection.scalars.return_value = [MIGRATION_HEAD]
    check_database_revision(connection, for_migration=False)

    connection.exec_driver_sql.return_value.scalars.return_value = []
    check_database_revision(connection, for_migration=True)
    with pytest.raises(RuntimeError, match="not migrated"):
        check_database_revision(connection, for_migration=False)
