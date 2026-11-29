import sqlite3
from contextlib import closing
from pathlib import Path
from unittest.mock import MagicMock, Mock

import pytest
from sqlalchemy.exc import IntegrityError

from conflua.infrastructure.persistence.migrations import (
    MIGRATION_HEAD,
    check_database_revision,
    run_migrations,
)
from conflua.infrastructure.persistence.orm.base import Base
from conflua.infrastructure.persistence.orm.database import Database
from conflua.infrastructure.persistence.orm.dialect import _begin, _configure_connection
from conflua.infrastructure.persistence.orm.repository import SQLAlchemyRepository
from conflua.infrastructure.persistence.repositories.events import SQLAlchemyEventRepository
from conflua.infrastructure.persistence.schema import models as _schema_models  # noqa: F401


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


def assert_migrated_columns(conn: sqlite3.Connection, *, has_session_model: bool) -> None:
    for table_name, table_meta in Base.metadata.tables.items():
        sql_columns = {
            row[1] for row in conn.execute(f"PRAGMA table_info({table_name})").fetchall()
        }
        expected_columns = set(table_meta.columns.keys())
        if table_name == "sessions" and not has_session_model:
            expected_columns.remove("model")
        assert sql_columns == expected_columns, table_name


@pytest.mark.parametrize("revision", ["head", "baseline_20261128"])
def test_migration_initializes_or_upgrades_database_with_member_session_links(
    tmp_path: Path,
    revision: str,
) -> None:
    db_path = tmp_path / "baseline.sqlite3"
    run_migrations(db_path, revision=revision)

    with closing(sqlite3.connect(db_path)) as conn, conn:
        conn.execute("PRAGMA foreign_keys = ON")
        rev = conn.execute("SELECT version_num FROM alembic_version").fetchone()
        assert rev == (MIGRATION_HEAD if revision == "head" else revision,)
        assert conn.execute("PRAGMA integrity_check").fetchall() == [("ok",)]
        assert conn.execute("PRAGMA foreign_key_check").fetchall() == []

        tables = {
            row[0]
            for row in conn.execute(
                "SELECT name FROM sqlite_master WHERE type = 'table' "
                "AND name NOT GLOB 'sqlite_*' AND name != 'alembic_version'"
            ).fetchall()
        }
        assert tables == set(Base.metadata.tables)

        assert_migrated_columns(conn, has_session_model=revision == "head")

        conn.execute(
            "INSERT INTO rooms "
            "(id, name, workspace_path, raw_workspace_path, description) "
            "VALUES ('room-1', 'Room', '/tmp/ws', '/tmp/ws', '')"
        )
        conn.execute(
            "INSERT INTO channels (id, room_id, name, is_default, workspace_kind) "
            "VALUES ('ch-1', 'room-1', 'Default', 1, 'existing'), "
            "('ch-2', 'room-1', 'Second', 0, 'existing')"
        )
        conn.execute(
            "INSERT INTO sessions (id, room_id, name, provider, presence) "
            "VALUES ('sess-codex', 'room-1', 'codex-session', 'openai', 'available')"
        )
        conn.execute(
            "INSERT INTO sessions (id, room_id, name, provider, runtime, presence) "
            "VALUES ('sess-agy', 'room-1', 'agy-session', 'antigravity', "
            "'antigravity', 'available')"
        )
        runtimes = dict(conn.execute("SELECT id, runtime FROM sessions").fetchall())
        assert runtimes == {"sess-codex": "codex", "sess-agy": "antigravity"}

        conn.execute(
            "INSERT INTO members "
            "(id, room_id, channel_id, session_id, kind, name, initials, presence, activity, "
            "activity_source) VALUES "
            "('m-human-1', 'room-1', 'ch-1', NULL, 'human', '用户', '用户', "
            "'available', '', 'unknown'), "
            "('m-human-2', 'room-1', 'ch-2', NULL, 'human', '用户', '用户', "
            "'available', '', 'unknown'), "
            "('m-agy', 'room-1', 'ch-1', 'sess-agy', 'agent', 'Agy', 'AG', "
            "'available', '', 'antigravity')"
        )
        conn.execute(
            "INSERT INTO messages "
            "(id, room_id, channel_id, publisher_id, seq, publication_id, content) "
            "VALUES "
            "('msg-1', 'room-1', 'ch-1', 'm-human-1', 1, 'pub-1', 'hi'), "
            "('msg-2', 'room-1', 'ch-2', 'm-human-2', 1, 'pub-2', 'channel-2 seq 1')"
        )
        conn.execute(
            "INSERT INTO deliveries "
            "(id, room_id, channel_id, message_id, target_member_id, target_session_id, "
            "client_message_id, status, submission_method, received_at, received_item_id, "
            "received_turn_id) "
            "VALUES ('del-1', 'room-1', 'ch-1', 'msg-1', 'm-agy', 'sess-agy', 'cm-1', "
            "'received', 'prompt', '2026-11-28T00:00:00+00:00', 'cm-1', 'acp-1')"
        )
        with pytest.raises(sqlite3.IntegrityError):
            conn.execute(
                "INSERT INTO deliveries "
                "(id, room_id, channel_id, message_id, target_member_id, target_session_id, "
                "client_message_id, status, submission_method) "
                "VALUES ('del-2', 'room-1', 'ch-1', 'msg-1', 'm-human-1', 'sess-codex', 'cm-2', "
                "'queued', 'unsupported')"
            )
        rows_before = {
            name: conn.execute(f"SELECT * FROM {name} ORDER BY rowid").fetchall()
            for name in ("rooms", "channels", "sessions", "members", "messages", "deliveries")
        }

    run_migrations(db_path)

    with closing(sqlite3.connect(db_path)) as conn, conn:
        conn.execute("PRAGMA foreign_keys = ON")
        assert conn.execute("SELECT version_num FROM alembic_version").fetchone() == (
            MIGRATION_HEAD,
        )
        assert conn.execute("PRAGMA foreign_key_check").fetchall() == []
        assert_migrated_columns(conn, has_session_model=True)
        for name, rows in rows_before.items():
            expected_rows = rows
            if name == "sessions" and revision == "baseline_20261128":
                expected_rows = [(*row, None) for row in rows]
            assert conn.execute(f"SELECT * FROM {name} ORDER BY rowid").fetchall() == expected_rows
        with pytest.raises(sqlite3.IntegrityError, match="FOREIGN KEY"):
            conn.execute("DELETE FROM sessions WHERE id = 'sess-agy'")

        insert_runtime = (
            "INSERT INTO sessions (id, room_id, name, provider, runtime, presence) "
            "VALUES ('sess-custom', 'room-1', 'Custom', 'other', ?, 'available')"
        )
        for blank_runtime in ("", "   "):
            with pytest.raises(sqlite3.IntegrityError, match="CHECK constraint failed"):
                conn.execute(insert_runtime, (blank_runtime,))
        conn.execute(insert_runtime, ("custom-runtime",))
        assert conn.execute("SELECT runtime FROM sessions WHERE id = 'sess-custom'").fetchone() == (
            "custom-runtime",
        )


def test_session_runtime_migration_rolls_back_on_invalid_foreign_keys(tmp_path: Path) -> None:
    db_path = tmp_path / "invalid-baseline.sqlite3"
    run_migrations(db_path, revision="baseline_20261128")
    with closing(sqlite3.connect(db_path)) as conn, conn:
        conn.execute("PRAGMA foreign_keys = OFF")
        conn.execute(
            "INSERT INTO sessions (id, room_id, name, provider, presence) "
            "VALUES ('orphan', 'missing-room', 'Orphan', 'openai', 'available')"
        )

    with pytest.raises(IntegrityError, match="session_runtime_preserves_foreign_keys"):
        run_migrations(db_path)

    with closing(sqlite3.connect(db_path)) as conn:
        assert conn.execute("SELECT version_num FROM alembic_version").fetchone() == (
            "baseline_20261128",
        )
        assert conn.execute("SELECT id, runtime FROM sessions").fetchall() == [("orphan", "codex")]
        assert (
            conn.execute("SELECT name FROM sqlite_schema WHERE name = 'sessions_new'").fetchall()
            == []
        )


def test_check_database_revision_rejects_retired_revisions() -> None:
    connection = MagicMock()
    connection.exec_driver_sql.return_value.scalars.return_value = ["alembic_version", "rooms"]
    connection.scalars.return_value = ["channel_message_seq_20261127"]

    with pytest.raises(RuntimeError, match=MIGRATION_HEAD):
        check_database_revision(connection, for_migration=True)
