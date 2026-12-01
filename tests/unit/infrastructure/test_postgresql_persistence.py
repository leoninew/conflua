from datetime import UTC, datetime, timedelta, timezone
from pathlib import Path
from unittest.mock import MagicMock, Mock

import pytest
from sqlalchemy import DateTime, Text, column, table
from sqlalchemy.dialects.sqlite import dialect as sqlite_dialect
from sqlalchemy.engine import make_url
from sqlalchemy.exc import OperationalError

from conflua.infrastructure.persistence import migrations
from conflua.infrastructure.persistence.orm import dialect as orm_dialect
from conflua.infrastructure.persistence.orm.expressions import (
    AuditTimestamp,
    insertion_order_column,
    literal_contains,
    time_at_or_before,
)
from conflua.infrastructure.persistence.orm.transaction import (
    _POSTGRESQL_WRITE_LOCK,
    configure_transaction,
)
from conflua.infrastructure.persistence.orm.types import ISODateTime


def test_create_postgresql_engine_rejects_invalid_driver_and_duplicate_private_options() -> None:
    with pytest.raises(ValueError, match="postgresql\\+psycopg"):
        orm_dialect.create_postgresql_engine(make_url("postgresql://role:secret@host/db"))

    for key in ("options", "password", "sslkey"):
        url = make_url(f"postgresql+psycopg://role@host/db?{key}=secret_one&{key}=secret_two")
        with pytest.raises(ValueError, match=key) as failure:
            orm_dialect.create_postgresql_engine(url)
        assert "secret" not in str(failure.value)


def test_create_postgresql_engine_redacts_driver_and_connection_errors(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    url = make_url("postgresql+psycopg://role:secret@host/db")
    monkeypatch.setattr(
        orm_dialect,
        "create_engine",
        Mock(side_effect=ImportError("No module named 'psycopg'")),
    )
    with pytest.raises(RuntimeError, match="postgres") as missing_driver:
        orm_dialect.create_postgresql_engine(url)
    assert "secret" not in str(missing_driver.value)

    engine = MagicMock()
    engine.connect.side_effect = OperationalError(
        "SELECT 1", {}, Exception("auth failed for secret")
    )
    monkeypatch.setattr(orm_dialect, "create_engine", Mock(return_value=engine))
    with pytest.raises(RuntimeError, match="PostgreSQL connection failed") as connect_failure:
        orm_dialect.create_postgresql_engine(url)
    assert "secret" not in str(connect_failure.value)
    engine.dispose.assert_called_once_with()


def test_create_postgresql_engine_sets_search_path_and_checks_server_version(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    url = make_url(
        "postgresql+psycopg://role:secret@host:5432/db"
        "?sslmode=require&options=-c%20statement_timeout=5000"
    )
    connection = MagicMock()
    connection.exec_driver_sql.return_value.scalar_one.return_value = 1
    connection.dialect.server_version_info = (15, 9)
    engine = MagicMock()
    engine.connect.return_value.__enter__.return_value = connection
    create_engine_mock = Mock(return_value=engine)
    monkeypatch.setattr(orm_dialect, "create_engine", create_engine_mock)

    with pytest.raises(RuntimeError, match="15\\.9.*16"):
        orm_dialect.create_postgresql_engine(url)
    engine.dispose.assert_called_once_with()

    passed_url = create_engine_mock.call_args.args[0]
    passed_kwargs = create_engine_mock.call_args.kwargs
    assert dict(passed_url.query) == {"sslmode": "require"}
    assert passed_kwargs["pool_pre_ping"] is True
    assert passed_kwargs["hide_parameters"] is True
    assert passed_kwargs["connect_args"] == {
        "connect_timeout": 5,
        "options": "-c statement_timeout=5000 -c search_path=public",
    }

    connection.dialect.server_version_info = (16, 14)
    engine.dispose.reset_mock()
    assert orm_dialect.create_postgresql_engine(url) is engine
    engine.dispose.assert_not_called()


def test_configure_transaction_applies_postgresql_lock_and_isolation() -> None:
    write_session = MagicMock()
    write_conn = write_session.connection.return_value
    configure_transaction(write_session, "postgresql", write=True)

    write_session.connection.assert_called_once_with(
        execution_options={"isolation_level": "READ COMMITTED", "postgresql_readonly": False}
    )
    write_conn.exec_driver_sql.assert_called_once_with("SET LOCAL lock_timeout = '30s'")
    lock_call = write_conn.execute.call_args
    assert "pg_advisory_xact_lock" in str(lock_call.args[0])
    assert lock_call.args[1] == {"lock_key": _POSTGRESQL_WRITE_LOCK}

    read_session = MagicMock()
    read_conn = read_session.connection.return_value
    configure_transaction(read_session, "postgresql", write=False)

    read_session.connection.assert_called_once_with(
        execution_options={"isolation_level": "REPEATABLE READ", "postgresql_readonly": True}
    )
    read_conn.exec_driver_sql.assert_not_called()
    read_conn.execute.assert_not_called()


def test_dialect_expressions_and_iso_datetime_compile_for_sqlite_and_postgresql() -> None:
    pg = make_url("postgresql+psycopg://localhost/db").get_dialect()()
    sq = sqlite_dialect()
    messages = table("messages", column("content", Text), column("observed_at", ISODateTime))
    cutoff = datetime(2026, 12, 1, 10, 0, tzinfo=timezone(timedelta(hours=8)))

    assert str(AuditTimestamp().compile(dialect=pg)) == "statement_timestamp()"
    assert "strftime(" in str(AuditTimestamp().compile(dialect=sq))
    assert str(insertion_order_column("rooms").compile(dialect=pg)) == "rooms.insertion_order"
    assert str(insertion_order_column("rooms").compile(dialect=sq)) == "rooms.rowid"
    assert "strpos(" in str(literal_contains(messages.c.content, "100%_").compile(dialect=pg))
    assert "instr(" in str(literal_contains(messages.c.content, "100%_").compile(dialect=sq))
    assert "julianday(" not in str(
        time_at_or_before(messages.c.observed_at, cutoff).compile(dialect=pg)
    )
    assert "julianday(" in str(
        time_at_or_before(messages.c.observed_at, cutoff).compile(dialect=sq)
    )

    iso = ISODateTime()
    pg_type = iso.load_dialect_impl(pg)
    assert isinstance(pg_type, DateTime)
    assert pg_type.timezone is True
    assert isinstance(iso.load_dialect_impl(sq), Text)
    bound_pg = iso.process_bind_param(cutoff, pg)
    assert bound_pg == cutoff.astimezone(UTC)
    assert isinstance(bound_pg, datetime) and bound_pg.tzinfo == UTC
    assert iso.process_result_value(bound_pg, pg) == cutoff


def test_check_database_revision_postgresql_states_and_packaged_resources(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    inspector = MagicMock()
    inspector.get_table_names.return_value = []
    inspector.get_view_names.return_value = []
    inspector.get_materialized_view_names.return_value = []
    inspector.get_sequence_names.return_value = []
    monkeypatch.setattr(migrations, "inspect", Mock(return_value=inspector))

    connection = MagicMock()
    connection.dialect.name = "postgresql"

    migrations.check_database_revision(connection, for_migration=True)
    with pytest.raises(RuntimeError, match="not migrated"):
        migrations.check_database_revision(connection, for_migration=False)

    inspector.get_table_names.return_value = ["stray_table"]
    with pytest.raises(RuntimeError, match=migrations.POSTGRESQL_MIGRATION_HEAD):
        migrations.check_database_revision(connection, for_migration=True)

    inspector.get_table_names.return_value = ["alembic_version", "rooms"]
    connection.scalars.return_value = ["unexpected_revision"]
    with pytest.raises(RuntimeError, match=migrations.POSTGRESQL_MIGRATION_HEAD):
        migrations.check_database_revision(connection, for_migration=False)

    connection.scalars.return_value = [migrations.POSTGRESQL_MIGRATION_HEAD]
    migrations.check_database_revision(connection, for_migration=False)

    packaged = tmp_path / "pkg" / "migration_resources"
    packaged.mkdir(parents=True)
    (packaged / "alembic.ini").write_text("[alembic]\n", encoding="utf-8")
    fake_file = tmp_path / "pkg" / "infrastructure" / "persistence" / "migrations.py"
    fake_file.parent.mkdir(parents=True)
    fake_file.touch()
    monkeypatch.setattr(migrations, "__file__", str(fake_file))

    config = migrations._configuration("postgresql")
    assert config.get_main_option("script_location") == str(packaged / "migrations" / "postgresql")
