from pathlib import Path
from unittest.mock import MagicMock, Mock

import pytest
from pydantic import SecretStr
from sqlalchemy.engine import URL

from conflua.bootstrap import storage
from conflua.bootstrap.settings import DatabaseSettings
from conflua.infrastructure.persistence import dependencies as persistence_dependencies
from conflua.infrastructure.persistence.migrations import check_database_revision


def test_open_database_uses_sqlite_migration_entry(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    db_path = (tmp_path / "conflua.db").resolve()
    expected_url = URL.create("sqlite+pysqlite", database=db_path.as_posix())
    sentinel = Mock()
    create_database = Mock(return_value=sentinel)
    monkeypatch.setattr(persistence_dependencies, "create_database", create_database)

    result = storage.open_database(
        DatabaseSettings(url=SecretStr(expected_url.render_as_string(hide_password=False)))
    )

    assert result is sentinel
    create_database.assert_called_once_with(
        db_path,
        url=expected_url,
        sqlite_busy_timeout_ms=30000,
        postgresql_lock_timeout_seconds=30,
    )


def test_open_database_configures_postgresql_with_revision_check(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    engine = Mock()
    sentinel = Mock()
    create_engine_mock = Mock(return_value=engine)
    database_cls = Mock(return_value=sentinel)
    monkeypatch.setattr(persistence_dependencies, "create_postgresql_engine", create_engine_mock)
    monkeypatch.setattr(persistence_dependencies, "Database", database_cls)

    settings = DatabaseSettings(
        url=SecretStr("postgresql+psycopg://role:secret@localhost:5432/conflua"),
    )
    result = storage.open_database(settings)

    assert result is sentinel
    create_engine_mock.assert_called_once_with(
        settings.sqlalchemy_url(),
        connect_timeout=5,
        pool_recycle_seconds=1800,
    )
    database_cls.assert_called_once_with(
        engine=engine,
        schema_check=check_database_revision,
        postgresql_lock_timeout_seconds=30,
    )


def test_migrate_database_dispatches_sqlite_and_postgresql(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    db_path = (tmp_path / "conflua.db").resolve()
    expected_url = URL.create("sqlite+pysqlite", database=db_path.as_posix())
    run_sqlite = Mock()
    monkeypatch.setattr(persistence_dependencies, "run_migrations", run_sqlite)

    storage.migrate_database(
        DatabaseSettings(url=SecretStr(expected_url.render_as_string(hide_password=False)))
    )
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
        url=SecretStr("postgresql+psycopg://role:secret@localhost:5432/conflua"),
    )
    with pytest.raises(RuntimeError, match="migration failed"):
        storage.migrate_database(settings)

    run_pg.assert_called_once_with(connection)
    engine.dispose.assert_called_once_with()
