import logging
import sqlite3
from pathlib import Path
from unittest.mock import MagicMock, Mock, call

import pytest
from pydantic import SecretStr
from sqlalchemy import inspect
from sqlalchemy.engine import URL

from conflua import migrate as migrate_module
from conflua.bootstrap import storage
from conflua.bootstrap.settings import DatabaseSettings
from conflua.infrastructure.persistence import dependencies as persistence_dependencies
from conflua.infrastructure.persistence.migrations import (
    MIGRATION_HEAD,
    check_database_revision,
    run_migrations,
)


def test_open_database_uses_sqlite_migration_entry(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    db_path = (tmp_path / "conflua.db").resolve()
    expected_url = URL.create("sqlite+pysqlite", database=db_path.as_posix())
    sentinel = Mock()
    create_database = Mock(return_value=sentinel)
    monkeypatch.setattr(persistence_dependencies, "create_database", create_database)

    with caplog.at_level(logging.INFO, logger=persistence_dependencies.logger.name):
        result = storage.open_database(
            DatabaseSettings(url=SecretStr(expected_url.render_as_string(hide_password=False)))
        )

    assert result is sentinel
    create_database.assert_called_once_with(
        db_path,
        url=expected_url,
        sqlite_busy_timeout_ms=30000,
        postgresql_lock_timeout_seconds=30,
        postgresql_statement_timeout_seconds=60,
    )
    assert "Database migration started backend=sqlite" in caplog.text
    assert "Database migration completed backend=sqlite" in caplog.text


def test_open_database_sqlite_auto_migrate_false_skips_migration(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    db_path = (tmp_path / "conflua.db").resolve()
    expected_url = URL.create("sqlite+pysqlite", database=db_path.as_posix())
    sentinel = Mock()
    create_database = Mock()
    database_cls = Mock(return_value=sentinel)
    monkeypatch.setattr(persistence_dependencies, "create_database", create_database)
    monkeypatch.setattr(persistence_dependencies, "Database", database_cls)

    result = storage.open_database(
        DatabaseSettings(
            url=SecretStr(expected_url.render_as_string(hide_password=False)),
            auto_migrate=False,
        )
    )

    assert result is sentinel
    create_database.assert_not_called()
    database_cls.assert_called_once_with(
        db_path,
        url=expected_url,
        schema_check=check_database_revision,
        sqlite_busy_timeout_ms=30000,
        postgresql_lock_timeout_seconds=30,
        postgresql_statement_timeout_seconds=60,
    )


@pytest.mark.parametrize("auto_migrate", [True, False])
def test_open_database_sqlite_memory_preserves_existing_behavior(
    monkeypatch: pytest.MonkeyPatch, auto_migrate: bool
) -> None:
    sentinel = Mock()
    create_database = Mock()
    database_cls = Mock(return_value=sentinel)
    monkeypatch.setattr(persistence_dependencies, "create_database", create_database)
    monkeypatch.setattr(persistence_dependencies, "Database", database_cls)

    url = URL.create("sqlite+pysqlite", database=":memory:")
    result = persistence_dependencies.open_database_from_url(url, auto_migrate=auto_migrate)

    assert result is sentinel
    create_database.assert_not_called()
    database_cls.assert_called_once_with(
        url=url,
        schema_check=check_database_revision,
        sqlite_busy_timeout_ms=30000,
        postgresql_lock_timeout_seconds=30,
        postgresql_statement_timeout_seconds=60,
    )


def test_open_database_sqlite_auto_migrate_handles_empty_missing_and_legacy_files(
    tmp_path: Path,
) -> None:
    missing_path = (tmp_path / "missing.db").resolve()
    missing_url = URL.create("sqlite+pysqlite", database=missing_path.as_posix())
    with pytest.raises(RuntimeError, match="Database file is missing"):
        persistence_dependencies.open_database_from_url(missing_url, auto_migrate=False)
    assert not missing_path.exists()

    created_db = persistence_dependencies.open_database_from_url(missing_url, auto_migrate=True)
    try:
        with created_db.read() as session:
            revisions = (
                session.connection()
                .exec_driver_sql("SELECT version_num FROM alembic_version")
                .scalars()
                .all()
            )
            assert revisions == [MIGRATION_HEAD]
    finally:
        created_db.close()

    empty_path = (tmp_path / "empty.db").resolve()
    sqlite3.connect(empty_path).close()
    empty_url = URL.create("sqlite+pysqlite", database=empty_path.as_posix())
    with pytest.raises(RuntimeError, match="not migrated"):
        persistence_dependencies.open_database_from_url(empty_url, auto_migrate=False)
    with sqlite3.connect(empty_path) as conn:
        tables = conn.execute(
            "SELECT name FROM sqlite_master WHERE type='table' AND name NOT GLOB 'sqlite_*'"
        ).fetchall()
        assert tables == []

    migrated_empty = persistence_dependencies.open_database_from_url(empty_url, auto_migrate=True)
    try:
        with migrated_empty.read() as session:
            revisions = (
                session.connection()
                .exec_driver_sql("SELECT version_num FROM alembic_version")
                .scalars()
                .all()
            )
            assert revisions == [MIGRATION_HEAD]
    finally:
        migrated_empty.close()

    legacy_path = (tmp_path / "legacy.db").resolve()
    legacy_url = URL.create("sqlite+pysqlite", database=legacy_path.as_posix())
    run_migrations(legacy_path, url=legacy_url, revision="sqlite_task_timing_20261203")
    with sqlite3.connect(legacy_path) as conn:
        conn.execute(
            "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description) "
            "VALUES ('room-1', '/workspace', '/workspace', 'Room', '')"
        )
        conn.execute(
            "INSERT INTO channels (room_id, id, name, is_default, status, workspace_kind) "
            "VALUES ('room-1', 'chan-1', 'Main', 1, 'active', 'existing')"
        )
        conn.commit()

    with pytest.raises(RuntimeError, match=MIGRATION_HEAD):
        persistence_dependencies.open_database_from_url(legacy_url, auto_migrate=False)
    with sqlite3.connect(legacy_path) as conn:
        assert conn.execute("SELECT version_num FROM alembic_version").fetchall() == [
            ("sqlite_task_timing_20261203",)
        ]
        columns = [row[1] for row in conn.execute("PRAGMA table_info(channels)").fetchall()]
        assert "base_branch" not in columns

    upgraded_db = persistence_dependencies.open_database_from_url(legacy_url, auto_migrate=True)
    try:
        with upgraded_db.read() as session:
            connection = session.connection()
            revisions = (
                connection.exec_driver_sql("SELECT version_num FROM alembic_version")
                .scalars()
                .all()
            )
            assert revisions == [MIGRATION_HEAD]
            channel_columns = {
                column["name"] for column in inspect(connection).get_columns("channels")
            }
            assert "base_branch" in channel_columns
            row = connection.exec_driver_sql(
                "SELECT id, base_branch FROM channels WHERE id = 'chan-1'"
            ).one()
            assert tuple(row) == ("chan-1", None)
    finally:
        upgraded_db.close()


def test_open_database_postgresql_auto_migrate_runs_migrations_before_revision_check(
    monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    order = Mock()
    connection = MagicMock()
    engine = MagicMock()
    engine.connect.return_value.__enter__.return_value = connection
    sentinel = Mock()

    def create_pg(*args: object, **kwargs: object) -> MagicMock:
        order.create_engine(*args, **kwargs)
        return engine

    def run_pg(*args: object, **kwargs: object) -> None:
        order.run_migrations(*args, **kwargs)

    def build_db(*args: object, **kwargs: object) -> Mock:
        order.database(*args, **kwargs)
        return sentinel

    monkeypatch.setattr(persistence_dependencies, "create_postgresql_engine", create_pg)
    monkeypatch.setattr(persistence_dependencies, "run_postgresql_migrations", run_pg)
    monkeypatch.setattr(persistence_dependencies, "Database", build_db)

    settings = DatabaseSettings(
        url=SecretStr("postgresql+psycopg://role:secret_pass@localhost:5432/conflua"),
        postgresql_lock_timeout_seconds=12,
        postgresql_statement_timeout_seconds=90,
        postgresql_idle_in_transaction_timeout_seconds=120,
    )
    with caplog.at_level(logging.INFO, logger=persistence_dependencies.logger.name):
        result = storage.open_database(settings)

    assert result is sentinel
    assert order.mock_calls == [
        call.create_engine(
            settings.sqlalchemy_url(),
            connect_timeout=5,
            pool_recycle_seconds=1800,
            idle_in_transaction_timeout_seconds=120,
            schema="public",
        ),
        call.run_migrations(connection, lock_timeout_seconds=12, schema="public"),
        call.database(
            engine=engine,
            schema_check=check_database_revision,
            postgresql_lock_timeout_seconds=12,
            postgresql_statement_timeout_seconds=90,
            postgresql_schema="public",
        ),
    ]
    engine.dispose.assert_not_called()
    assert "Database migration started backend=postgresql" in caplog.text
    assert "Database migration completed backend=postgresql" in caplog.text
    assert "secret_pass" not in caplog.text


def test_open_database_postgresql_auto_migrate_disposes_engine_on_failure(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    connection = MagicMock()
    engine = MagicMock()
    engine.connect.return_value.__enter__.return_value = connection
    run_pg = Mock(side_effect=RuntimeError("pg migration boom"))
    database_cls = Mock()
    monkeypatch.setattr(
        persistence_dependencies, "create_postgresql_engine", Mock(return_value=engine)
    )
    monkeypatch.setattr(persistence_dependencies, "run_postgresql_migrations", run_pg)
    monkeypatch.setattr(persistence_dependencies, "Database", database_cls)

    settings = DatabaseSettings(
        url=SecretStr("postgresql+psycopg://role:secret@localhost:5432/conflua"),
    )
    with pytest.raises(RuntimeError, match="pg migration boom"):
        storage.open_database(settings)

    run_pg.assert_called_once_with(connection, lock_timeout_seconds=30, schema="public")
    engine.dispose.assert_called_once_with()
    database_cls.assert_not_called()


def test_open_database_postgresql_auto_migrate_false_checks_revision_only(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    engine = Mock()
    sentinel = Mock()
    create_engine_mock = Mock(return_value=engine)
    run_pg = Mock()
    database_cls = Mock(return_value=sentinel)
    monkeypatch.setattr(persistence_dependencies, "create_postgresql_engine", create_engine_mock)
    monkeypatch.setattr(persistence_dependencies, "run_postgresql_migrations", run_pg)
    monkeypatch.setattr(persistence_dependencies, "Database", database_cls)

    settings = DatabaseSettings(
        url=SecretStr("postgresql+psycopg://role:secret@localhost:5432/conflua"),
        auto_migrate=False,
    )
    result = storage.open_database(settings)

    assert result is sentinel
    run_pg.assert_not_called()
    create_engine_mock.assert_called_once_with(
        settings.sqlalchemy_url(),
        connect_timeout=5,
        pool_recycle_seconds=1800,
        idle_in_transaction_timeout_seconds=60,
        schema="public",
    )
    database_cls.assert_called_once_with(
        engine=engine,
        schema_check=check_database_revision,
        postgresql_lock_timeout_seconds=30,
        postgresql_statement_timeout_seconds=60,
        postgresql_schema="public",
    )


def test_migrate_database_dispatches_sqlite_and_postgresql(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    db_path = (tmp_path / "conflua.db").resolve()
    expected_url = URL.create("sqlite+pysqlite", database=db_path.as_posix())
    run_sqlite = Mock()
    monkeypatch.setattr(persistence_dependencies, "run_migrations", run_sqlite)

    with caplog.at_level(logging.INFO, logger=storage.logger.name):
        sqlite_result = storage.migrate_database(
            DatabaseSettings(url=SecretStr(expected_url.render_as_string(hide_password=False)))
        )
    assert sqlite_result == storage.DatabaseMigrationResult(backend="sqlite", status="migrated")
    run_sqlite.assert_called_once_with(db_path, url=expected_url)

    connection = MagicMock()
    engine = MagicMock()
    engine.connect.return_value.__enter__.return_value = connection
    run_pg = Mock(side_effect=RuntimeError("migration failed"))
    monkeypatch.setattr(
        persistence_dependencies, "create_postgresql_engine", Mock(return_value=engine)
    )
    monkeypatch.setattr(persistence_dependencies, "run_postgresql_migrations", run_pg)

    settings = DatabaseSettings(
        url=SecretStr("postgresql+psycopg://role:secret_pw@localhost:5432/conflua"),
        postgresql_lock_timeout_seconds=18,
    )
    with (
        caplog.at_level(logging.INFO, logger=storage.logger.name),
        pytest.raises(RuntimeError, match="migration failed"),
    ):
        storage.migrate_database(settings)

    run_pg.assert_called_once_with(connection, lock_timeout_seconds=18, schema="public")
    engine.dispose.assert_called_once_with()
    assert "secret_pw" not in caplog.text


def test_open_and_migrate_database_postgresql_forwards_custom_schema(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    connection = MagicMock()
    engine = MagicMock()
    engine.connect.return_value.__enter__.return_value = connection
    create_engine_mock = Mock(return_value=engine)
    run_pg = Mock()
    database_cls = Mock()
    check_mock = Mock()
    monkeypatch.setattr(persistence_dependencies, "create_postgresql_engine", create_engine_mock)
    monkeypatch.setattr(persistence_dependencies, "run_postgresql_migrations", run_pg)
    monkeypatch.setattr(persistence_dependencies, "Database", database_cls)
    monkeypatch.setattr(persistence_dependencies, "check_database_revision", check_mock)

    settings = DatabaseSettings(
        url=SecretStr("postgresql+psycopg://role:secret@localhost:5432/conflua"),
        postgresql_schema="tenant_c",
    )
    storage.open_database(settings)

    create_engine_mock.assert_called_once_with(
        settings.sqlalchemy_url(),
        connect_timeout=5,
        pool_recycle_seconds=1800,
        idle_in_transaction_timeout_seconds=60,
        schema="tenant_c",
    )
    run_pg.assert_called_once_with(connection, lock_timeout_seconds=30, schema="tenant_c")
    db_kwargs = database_cls.call_args.kwargs
    assert db_kwargs["postgresql_schema"] == "tenant_c"
    assert db_kwargs["postgresql_statement_timeout_seconds"] == 60
    db_kwargs["schema_check"](connection)
    check_mock.assert_called_once_with(connection, schema="tenant_c")

    create_engine_mock.reset_mock()
    run_pg.reset_mock()
    storage.migrate_database(settings)
    create_engine_mock.assert_called_once_with(
        settings.sqlalchemy_url(),
        connect_timeout=5,
        pool_recycle_seconds=1800,
        idle_in_transaction_timeout_seconds=60,
        schema="tenant_c",
    )
    run_pg.assert_called_once_with(connection, lock_timeout_seconds=30, schema="tenant_c")


def test_migrate_module_main_reuses_shared_kernel(monkeypatch: pytest.MonkeyPatch) -> None:
    db_settings = DatabaseSettings(url=SecretStr("sqlite+pysqlite:///./data/conflua.db"))
    monkeypatch.setattr("sys.argv", ["conflua.migrate"])
    monkeypatch.setattr(
        migrate_module, "load_settings", Mock(return_value=Mock(database=db_settings))
    )
    migrate_mock = Mock(return_value=storage.DatabaseMigrationResult(backend="sqlite"))
    monkeypatch.setattr(migrate_module, "migrate_database", migrate_mock)

    migrate_module.main()

    migrate_mock.assert_called_once_with(db_settings)
