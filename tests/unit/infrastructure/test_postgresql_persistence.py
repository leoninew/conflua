import logging
import runpy
from datetime import UTC, datetime, timedelta, timezone
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock, Mock, call

import alembic
import pytest
from sqlalchemy import BigInteger, DateTime, Integer, Text, column, table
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
    POSTGRESQL_LOCK_TIMEOUT_SQL,
    POSTGRESQL_WRITE_LOCK,
    POSTGRESQL_WRITE_LOCK_SQL,
    configure_transaction,
    postgresql_dispatch_lock_key,
    postgresql_write_lock_key,
)
from conflua.infrastructure.persistence.orm.types import ISODateTime
from conflua.infrastructure.persistence.schema.models import insertion_order

POSTGRESQL_ENV = Path(__file__).parents[3] / "migrations" / "postgresql" / "env.py"
POSTGRESQL_BASELINE_SQL = (
    Path(__file__).parents[3]
    / "migrations"
    / "postgresql"
    / "sql"
    / "0001_baseline"
    / "01_schema.up.sql"
)
POSTGRESQL_0004_MIGRATION = (
    Path(__file__).parents[3]
    / "migrations"
    / "postgresql"
    / "versions"
    / "0004_channel_base_branch.py"
)


class _DriverError(Exception):
    sqlstate = "28P01"


def _probe_engine(version_info: object) -> MagicMock:
    connection = MagicMock()
    connection.exec_driver_sql.return_value.scalar_one.return_value = 1
    connection.dialect.server_version_info = version_info
    engine = MagicMock()
    engine.connect.return_value.__enter__.return_value = connection
    return engine


def test_create_postgresql_engine_rejects_duplicate_private_options() -> None:
    for key in ("options", "password", "sslkey"):
        url = make_url(f"postgresql+psycopg://role@host/db?{key}=secret_one&{key}=secret_two")
        with pytest.raises(ValueError, match=key) as failure:
            orm_dialect.create_postgresql_engine(url)
        assert "secret" not in str(failure.value)


def test_create_postgresql_engine_redacts_driver_and_connection_errors(
    monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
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
        "SELECT 1", {}, _DriverError("auth failed for role:secret@host")
    )
    monkeypatch.setattr(orm_dialect, "create_engine", Mock(return_value=engine))
    with (
        caplog.at_level(logging.ERROR, logger=orm_dialect.logger.name),
        pytest.raises(RuntimeError, match="OperationalError, SQLSTATE 28P01") as failure,
    ):
        orm_dialect.create_postgresql_engine(url)
    assert "secret" not in str(failure.value)
    assert "secret" not in caplog.text
    assert "error=OperationalError sqlstate=28P01" in caplog.text
    engine.dispose.assert_called_once_with()


def test_create_postgresql_engine_configures_pool_and_checks_server_version(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    url = make_url(
        "postgresql+psycopg://role:secret@host:5432/db"
        "?sslmode=require&options=-c%20statement_timeout=5000"
    )
    engine = _probe_engine((15, 9))
    create_engine_mock = Mock(return_value=engine)
    monkeypatch.setattr(orm_dialect, "create_engine", create_engine_mock)

    with pytest.raises(RuntimeError, match="15\\.9.*16"):
        orm_dialect.create_postgresql_engine(url)
    engine.dispose.assert_called_once_with()

    passed_url = create_engine_mock.call_args.args[0]
    passed_kwargs = create_engine_mock.call_args.kwargs
    assert dict(passed_url.query) == {"sslmode": "require"}
    assert passed_kwargs["pool_pre_ping"] is True
    assert passed_kwargs["pool_recycle"] == 1800
    assert passed_kwargs["hide_parameters"] is True
    assert passed_kwargs["connect_args"] == {
        "connect_timeout": 5,
        "options": "-c statement_timeout=5000 -c search_path=public",
    }

    for unknown_version in (None, "16.1"):
        engine = _probe_engine(unknown_version)
        monkeypatch.setattr(orm_dialect, "create_engine", Mock(return_value=engine))
        with pytest.raises(RuntimeError, match="unknown"):
            orm_dialect.create_postgresql_engine(url)
        engine.dispose.assert_called_once_with()

    engine = _probe_engine((16, 14))
    monkeypatch.setattr(orm_dialect, "create_engine", Mock(return_value=engine))
    assert orm_dialect.create_postgresql_engine(url) is engine
    engine.dispose.assert_not_called()


def test_create_postgresql_engine_keeps_configured_connect_timeout(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    create_engine_mock = Mock(return_value=_probe_engine((16, 0)))
    monkeypatch.setattr(orm_dialect, "create_engine", create_engine_mock)

    orm_dialect.create_postgresql_engine(
        make_url("postgresql+psycopg://role@host/db?connect_timeout=20")
    )

    assert dict(create_engine_mock.call_args.args[0].query) == {"connect_timeout": "20"}
    assert "connect_timeout" not in create_engine_mock.call_args.kwargs["connect_args"]


def test_configure_transaction_applies_postgresql_lock_and_isolation() -> None:
    write_session = MagicMock()
    write_conn = write_session.connection.return_value
    configure_transaction(write_session, "postgresql", write=True)

    write_session.connection.assert_called_once_with(
        execution_options={"isolation_level": "READ COMMITTED", "postgresql_readonly": False}
    )
    write_conn.exec_driver_sql.assert_called_once_with(POSTGRESQL_LOCK_TIMEOUT_SQL)
    lock_call = write_conn.execute.call_args
    assert "pg_advisory_xact_lock" in str(lock_call.args[0])
    assert lock_call.args[1] == {"lock_key": POSTGRESQL_WRITE_LOCK}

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
    order_type = insertion_order_column("rooms").type
    assert isinstance(order_type.dialect_impl(pg), BigInteger)
    assert type(order_type.dialect_impl(sq)) is Integer
    with pytest.raises(ValueError, match="messages"):
        insertion_order("messages")  # type: ignore[arg-type]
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


def test_check_database_revision_postgresql_ignores_extension_objects() -> None:
    schema_objects: list[str] = []
    revisions: list[str] = []

    def scalars(statement: object, *args: object) -> list[str]:
        return schema_objects if statement is migrations._POSTGRESQL_SCHEMA_OBJECTS else revisions

    connection = MagicMock()
    connection.dialect.name = "postgresql"
    connection.scalars.side_effect = scalars

    migrations.check_database_revision(connection, for_migration=True)
    assert connection.scalars.call_args.args[1] == {"schema": "public"}
    assert "deptype = 'e'" in str(migrations._POSTGRESQL_SCHEMA_OBJECTS)
    with pytest.raises(RuntimeError, match="not migrated"):
        migrations.check_database_revision(connection, for_migration=False)

    schema_objects[:] = ["stray_table"]
    with pytest.raises(RuntimeError, match=migrations.POSTGRESQL_MIGRATION_HEAD):
        migrations.check_database_revision(connection, for_migration=True)

    schema_objects[:] = ["alembic_version", "rooms"]
    revisions[:] = ["unexpected_revision"]
    with pytest.raises(RuntimeError, match=migrations.POSTGRESQL_MIGRATION_HEAD):
        migrations.check_database_revision(connection, for_migration=False)

    revisions[:] = ["postgresql_task_timing_20261203"]
    migrations.check_database_revision(connection, for_migration=True)
    with pytest.raises(RuntimeError, match=migrations.POSTGRESQL_MIGRATION_HEAD):
        migrations.check_database_revision(connection, for_migration=False)

    revisions[:] = [migrations.POSTGRESQL_MIGRATION_HEAD]
    migrations.check_database_revision(connection, for_migration=False)


def test_migration_configuration_prefers_frozen_resources_over_packaged(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    packaged = tmp_path / "pkg" / "migration_resources"
    frozen = tmp_path / "frozen"
    for root in (packaged, frozen):
        root.mkdir(parents=True)
        (root / "alembic.ini").write_text("[alembic]\n", encoding="utf-8")
    fake_file = tmp_path / "pkg" / "infrastructure" / "persistence" / "migrations.py"
    fake_file.parent.mkdir(parents=True)
    fake_file.touch()
    monkeypatch.setattr(migrations, "__file__", str(fake_file))
    monkeypatch.setattr(migrations, "resource_root", Mock(return_value=frozen))

    config = migrations._configuration("postgresql")
    assert config.get_main_option("script_location") == str(packaged / "migrations" / "postgresql")

    monkeypatch.setattr(migrations, "sys", SimpleNamespace(frozen=True))
    config = migrations._configuration("postgresql")
    assert config.get_main_option("script_location") == str(frozen / "migrations" / "postgresql")


def _alembic_context(*, offline: bool, attributes: dict[str, object]) -> MagicMock:
    context = MagicMock()
    context.is_offline_mode.return_value = offline
    context.config.attributes = attributes
    return context


def test_postgresql_env_locks_before_checking_and_migrating(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    order = Mock()
    connection = order.connection
    check = order.check
    context = _alembic_context(offline=False, attributes={"connection": connection})
    context.run_migrations = order.run_migrations
    monkeypatch.setattr(alembic, "context", context)
    monkeypatch.setattr(migrations, "check_database_revision", check)

    runpy.run_path(str(POSTGRESQL_ENV))

    assert context.configure.call_args.kwargs["connection"] is connection
    assert context.configure.call_args.kwargs["version_table_schema"] == "public"
    assert [name for name, *_ in order.mock_calls] == [
        "connection.exec_driver_sql",
        "connection.execute",
        "connection.exec_driver_sql",
        "check",
        "run_migrations",
    ]
    assert order.mock_calls[0] == call.connection.exec_driver_sql(POSTGRESQL_LOCK_TIMEOUT_SQL)
    assert order.mock_calls[2] == call.connection.exec_driver_sql(
        'SET LOCAL search_path TO "public"'
    )
    assert order.mock_calls[3] == call.check(connection, schema="public", for_migration=True)


def test_postgresql_env_forwards_custom_lock_timeout(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    order = Mock()
    connection = order.connection
    context = _alembic_context(
        offline=False,
        attributes={"connection": connection, "postgresql_lock_timeout_seconds": 15},
    )
    context.run_migrations = order.run_migrations
    monkeypatch.setattr(alembic, "context", context)
    monkeypatch.setattr(migrations, "check_database_revision", order.check)

    runpy.run_path(str(POSTGRESQL_ENV))

    assert order.mock_calls[0] == call.connection.exec_driver_sql("SET LOCAL lock_timeout = '15s'")
    assert order.mock_calls[2] == call.connection.exec_driver_sql(
        'SET LOCAL search_path TO "public"'
    )
    assert order.mock_calls[3] == call.check(connection, schema="public", for_migration=True)


def test_run_postgresql_migrations_sets_lock_timeout_attribute(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    upgrade = Mock()
    monkeypatch.setattr(alembic.command, "upgrade", upgrade)
    connection = MagicMock()

    migrations.run_postgresql_migrations(
        connection,
        revision="postgresql_task_timing_20261203",
        lock_timeout_seconds=12,
        schema="tenant_a",
    )

    config, revision = upgrade.call_args.args
    assert revision == "postgresql_task_timing_20261203"
    assert config.attributes["connection"] is connection
    assert config.attributes["postgresql_lock_timeout_seconds"] == 12
    assert config.attributes["postgresql_schema"] == "tenant_a"


def test_postgresql_env_offline_renders_lock_without_connection(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    context = _alembic_context(offline=True, attributes={})
    monkeypatch.setattr(alembic, "context", context)

    runpy.run_path(str(POSTGRESQL_ENV))

    kwargs = context.configure.call_args.kwargs
    assert kwargs["dialect_name"] == "postgresql"
    assert kwargs["version_table_schema"] == "public"
    assert "url" not in kwargs and "connection" not in kwargs
    assert context.execute.call_args_list == [
        call(POSTGRESQL_LOCK_TIMEOUT_SQL),
        call(POSTGRESQL_WRITE_LOCK_SQL),
        call('SET LOCAL search_path TO "public"'),
    ]
    context.run_migrations.assert_called_once_with()


def test_postgresql_schema_validation_engine_options_and_lock_keys(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    assert orm_dialect.validate_postgresql_schema("  tenant_1  ") == "tenant_1"
    assert orm_dialect.validate_postgresql_schema("a" * 63) == "a" * 63
    for invalid in ("", "   ", "Public", "tenant-1", "1tenant", "pg_catalog", "pg_foo", "a" * 64):
        with pytest.raises(ValueError, match="postgresql_schema"):
            orm_dialect.validate_postgresql_schema(invalid)

    create_engine_mock = Mock(return_value=_probe_engine((16, 0)))
    monkeypatch.setattr(orm_dialect, "create_engine", create_engine_mock)
    orm_dialect.create_postgresql_engine(
        make_url("postgresql+psycopg://role@host/db"),
        schema="tenant_alpha",
    )
    assert create_engine_mock.call_args.kwargs["connect_args"]["options"] == (
        "-c search_path=tenant_alpha"
    )

    with pytest.raises(ValueError, match="postgresql_schema"):
        orm_dialect.create_postgresql_engine(
            make_url("postgresql+psycopg://role@host/db"),
            schema="pg_catalog",
        )

    assert postgresql_write_lock_key("public") == POSTGRESQL_WRITE_LOCK
    key_a = postgresql_write_lock_key("tenant_a")
    key_b = postgresql_write_lock_key("tenant_b")
    dispatch_a = postgresql_dispatch_lock_key("tenant_a")
    dispatch_b = postgresql_dispatch_lock_key("tenant_b")
    for key in (key_a, key_b, dispatch_a, dispatch_b):
        assert -(2**63) <= key <= 2**63 - 1
    assert key_a != key_b
    assert dispatch_a != dispatch_b
    assert key_a != dispatch_a
    assert postgresql_dispatch_lock_key("public") != POSTGRESQL_WRITE_LOCK

    write_session = MagicMock()
    write_conn = write_session.connection.return_value
    configure_transaction(write_session, "postgresql", write=True, postgresql_schema="tenant_a")
    assert write_conn.execute.call_args.args[1] == {"lock_key": key_a}


def test_postgresql_env_supports_custom_schema_online_and_offline(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    expected_key = postgresql_write_lock_key("tenant_a")
    order = Mock()
    connection = order.connection
    context = _alembic_context(
        offline=False,
        attributes={"connection": connection, "postgresql_schema": "tenant_a"},
    )
    context.run_migrations = order.run_migrations
    monkeypatch.setattr(alembic, "context", context)
    monkeypatch.setattr(migrations, "check_database_revision", order.check)

    runpy.run_path(str(POSTGRESQL_ENV))

    assert context.configure.call_args.kwargs["version_table_schema"] == "tenant_a"
    assert [name for name, *_ in order.mock_calls] == [
        "connection.exec_driver_sql",
        "connection.execute",
        "connection.exec_driver_sql",
        "connection.exec_driver_sql",
        "check",
        "run_migrations",
    ]
    assert order.mock_calls[0] == call.connection.exec_driver_sql(POSTGRESQL_LOCK_TIMEOUT_SQL)
    assert order.mock_calls[1].args[1] == {"lock_key": expected_key}
    assert order.mock_calls[2] == call.connection.exec_driver_sql(
        'CREATE SCHEMA IF NOT EXISTS "tenant_a"'
    )
    assert order.mock_calls[3] == call.connection.exec_driver_sql(
        'SET LOCAL search_path TO "tenant_a"'
    )
    assert order.mock_calls[4] == call.check(connection, schema="tenant_a", for_migration=True)

    offline_context = _alembic_context(
        offline=True,
        attributes={"postgresql_schema": "tenant_a"},
    )
    monkeypatch.setattr(alembic, "context", offline_context)

    runpy.run_path(str(POSTGRESQL_ENV))

    assert offline_context.configure.call_args.kwargs["version_table_schema"] == "tenant_a"
    assert offline_context.execute.call_args_list == [
        call(POSTGRESQL_LOCK_TIMEOUT_SQL),
        call(f"SELECT pg_advisory_xact_lock({expected_key})"),
        call('CREATE SCHEMA IF NOT EXISTS "tenant_a"'),
        call('SET LOCAL search_path TO "tenant_a"'),
    ]
    offline_context.run_migrations.assert_called_once_with()

    invalid_context = _alembic_context(offline=True, attributes={"postgresql_schema": ""})
    monkeypatch.setattr(alembic, "context", invalid_context)
    with pytest.raises(ValueError, match="postgresql_schema"):
        runpy.run_path(str(POSTGRESQL_ENV))


def test_postgresql_baseline_and_0004_migration_avoid_hardcoded_public_schema(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    baseline_sql = POSTGRESQL_BASELINE_SQL.read_text(encoding="utf-8")
    assert "SET LOCAL search_path TO public;" not in baseline_sql

    namespace = runpy.run_path(str(POSTGRESQL_0004_MIGRATION))
    upgrade = namespace["upgrade"]
    op_mock = Mock()
    execute_sql = Mock()
    monkeypatch.setitem(upgrade.__globals__, "op", op_mock)
    monkeypatch.setitem(upgrade.__globals__, "execute_sql_file", execute_sql)

    op_mock.get_context.return_value.opts = {"version_table_schema": "tenant_b"}
    upgrade()
    op_mock.execute.assert_called_once_with(
        'ALTER TABLE "tenant_b".alembic_version ALTER COLUMN version_num TYPE varchar(255)'
    )
    execute_sql.assert_called_once()

    op_mock.reset_mock()
    op_mock.get_context.return_value.opts = {}
    upgrade()
    op_mock.execute.assert_called_once_with(
        'ALTER TABLE "public".alembic_version ALTER COLUMN version_num TYPE varchar(255)'
    )
