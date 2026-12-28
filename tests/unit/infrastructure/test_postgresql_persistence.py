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
from conflua.infrastructure.persistence.orm import database as orm_database
from conflua.infrastructure.persistence.orm import dialect as orm_dialect
from conflua.infrastructure.persistence.orm import transaction as orm_transaction
from conflua.infrastructure.persistence.orm.expressions import (
    AuditTimestamp,
    insertion_order_column,
    literal_contains,
    time_at_or_after,
    time_at_or_before,
    time_before,
)
from conflua.infrastructure.persistence.orm.transaction import (
    POSTGRESQL_LOCK_TIMEOUT_SQL,
    POSTGRESQL_STATEMENT_TIMEOUT_SQL,
    POSTGRESQL_WRITE_LOCK,
    POSTGRESQL_WRITE_LOCK_SQL,
    configure_transaction,
    postgresql_write_lock_key,
)
from conflua.infrastructure.persistence.orm.types import ISODateTime
from conflua.infrastructure.persistence.repositories import SQLAlchemyRepositories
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
POSTGRESQL_0005_MIGRATION = (
    Path(__file__).parents[3] / "migrations" / "postgresql" / "versions" / "0005_dispatch_leases.py"
)
POSTGRESQL_0005_SQL = (
    Path(__file__).parents[3]
    / "migrations"
    / "postgresql"
    / "sql"
    / "0005_dispatch_leases"
    / "01_dispatch_leases.up.sql"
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
        "keepalives": 1,
        "keepalives_idle": 30,
        "keepalives_interval": 10,
        "keepalives_count": 3,
        "tcp_user_timeout": 30000,
        "options": (
            "-c statement_timeout=5000 -c idle_in_transaction_session_timeout=60s "
            "-c search_path=public"
        ),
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


def test_create_postgresql_engine_keepalive_url_overrides_and_disable(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    create_engine_mock = Mock(side_effect=lambda *args, **kwargs: _probe_engine((16, 0)))
    monkeypatch.setattr(orm_dialect, "create_engine", create_engine_mock)

    orm_dialect.create_postgresql_engine(make_url("postgresql+psycopg://role@host/db?keepalives=0"))
    passed_url = create_engine_mock.call_args.args[0]
    connect_args = create_engine_mock.call_args.kwargs["connect_args"]
    assert dict(passed_url.query) == {"keepalives": "0"}
    assert not any(key.startswith("keepalives") for key in connect_args)
    assert connect_args["tcp_user_timeout"] == 30000
    assert connect_args["options"] == (
        "-c idle_in_transaction_session_timeout=60s -c search_path=public"
    )

    orm_dialect.create_postgresql_engine(
        make_url("postgresql+psycopg://role@host/db?keepalives_idle=15&tcp_user_timeout=10000")
    )
    passed_url = create_engine_mock.call_args.args[0]
    connect_args = create_engine_mock.call_args.kwargs["connect_args"]
    assert dict(passed_url.query) == {
        "keepalives_idle": "15",
        "tcp_user_timeout": "10000",
    }
    assert connect_args["keepalives"] == 1
    assert "keepalives_idle" not in connect_args
    assert connect_args["keepalives_interval"] == 10
    assert connect_args["keepalives_count"] == 3
    assert "tcp_user_timeout" not in connect_args
    assert connect_args["options"] == (
        "-c idle_in_transaction_session_timeout=60s -c search_path=public"
    )

    orm_dialect.create_postgresql_engine(
        make_url(
            "postgresql+psycopg://role@host/db"
            "?keepalives=1&keepalives_idle=15&keepalives_interval=5"
            "&keepalives_count=4&tcp_user_timeout=12000"
        )
    )
    connect_args = create_engine_mock.call_args.kwargs["connect_args"]
    assert not any(
        key in connect_args
        for key in (
            "keepalives",
            "keepalives_idle",
            "keepalives_interval",
            "keepalives_count",
            "tcp_user_timeout",
        )
    )
    assert "tcp_keepalives_" not in connect_args["options"]


def test_create_postgresql_engine_idle_in_transaction_timeout_options(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    create_engine_mock = Mock(side_effect=lambda *args, **kwargs: _probe_engine((16, 0)))
    monkeypatch.setattr(orm_dialect, "create_engine", create_engine_mock)

    orm_dialect.create_postgresql_engine(
        make_url("postgresql+psycopg://role@host/db"),
        idle_in_transaction_timeout_seconds=120,
    )
    assert create_engine_mock.call_args.kwargs["connect_args"]["options"] == (
        "-c idle_in_transaction_session_timeout=120s -c search_path=public"
    )

    for explicit_option in (
        "-c idle_in_transaction_session_timeout=0",
        "-cidle_in_transaction_session_timeout=30s",
        "--idle_in_transaction_session_timeout=45000",
        "-c IDLE_IN_TRANSACTION_SESSION_TIMEOUT=90s",
    ):
        orm_dialect.create_postgresql_engine(
            make_url(f"postgresql+psycopg://role@host/db?options={explicit_option}"),
            idle_in_transaction_timeout_seconds=120,
        )
        assert create_engine_mock.call_args.kwargs["connect_args"]["options"] == (
            f"{explicit_option} -c search_path=public"
        )

    for unrelated_option in (
        "-c app.idle_in_transaction_session_timeout=1",
        "-c my_idle_in_transaction_session_timeout=1",
    ):
        orm_dialect.create_postgresql_engine(
            make_url(f"postgresql+psycopg://role@host/db?options={unrelated_option}"),
            idle_in_transaction_timeout_seconds=45,
        )
        assert create_engine_mock.call_args.kwargs["connect_args"]["options"] == (
            f"{unrelated_option} -c idle_in_transaction_session_timeout=45s -c search_path=public"
        )


def test_configure_transaction_applies_postgresql_timeouts_without_global_write_lock() -> None:
    write_session = MagicMock()
    write_conn = write_session.connection.return_value
    configure_transaction(write_session, "postgresql", write=True)

    write_session.connection.assert_called_once_with(
        execution_options={"isolation_level": "READ COMMITTED", "postgresql_readonly": False}
    )
    assert write_conn.exec_driver_sql.call_args_list == [
        call(POSTGRESQL_STATEMENT_TIMEOUT_SQL),
        call(POSTGRESQL_LOCK_TIMEOUT_SQL),
    ]
    assert [name for name, *_ in write_conn.mock_calls] == [
        "exec_driver_sql",
        "exec_driver_sql",
    ]
    write_conn.execute.assert_not_called()

    read_session = MagicMock()
    read_conn = read_session.connection.return_value
    configure_transaction(read_session, "postgresql", write=False)

    read_session.connection.assert_called_once_with(
        execution_options={"isolation_level": "REPEATABLE READ", "postgresql_readonly": True}
    )
    read_conn.exec_driver_sql.assert_called_once_with(POSTGRESQL_STATEMENT_TIMEOUT_SQL)
    read_conn.execute.assert_not_called()

    custom_session = MagicMock()
    custom_conn = custom_session.connection.return_value
    configure_transaction(
        custom_session,
        "postgresql",
        write=True,
        postgresql_lock_timeout_seconds=15,
        postgresql_statement_timeout_seconds=90,
    )
    assert custom_conn.exec_driver_sql.call_args_list == [
        call("SET LOCAL statement_timeout = '90s'"),
        call("SET LOCAL lock_timeout = '15s'"),
    ]
    custom_conn.execute.assert_not_called()


def test_database_forwards_postgresql_statement_timeout_to_configure_transaction(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    engine = MagicMock()
    engine.dialect.name = "postgresql"
    configure_mock = Mock()
    monkeypatch.setattr(orm_database, "configure_transaction", configure_mock)
    db = orm_database.Database(
        engine=engine,
        postgresql_lock_timeout_seconds=12,
        postgresql_statement_timeout_seconds=75,
        postgresql_schema="tenant_a",
    )

    with db.read():
        pass
    with db.write():
        pass

    assert configure_mock.call_args_list == [
        call(
            configure_mock.call_args_list[0].args[0],
            "postgresql",
            write=False,
            postgresql_lock_timeout_seconds=12,
            postgresql_statement_timeout_seconds=75,
        ),
        call(
            configure_mock.call_args_list[1].args[0],
            "postgresql",
            write=True,
            postgresql_lock_timeout_seconds=12,
            postgresql_statement_timeout_seconds=75,
        ),
    ]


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
    assert ">=" in str(time_at_or_after(messages.c.observed_at, cutoff).compile(dialect=pg))
    assert "julianday(" not in str(
        time_at_or_after(messages.c.observed_at, cutoff).compile(dialect=pg)
    )
    assert "julianday(" in str(time_at_or_after(messages.c.observed_at, cutoff).compile(dialect=sq))
    assert "<" in str(time_before(messages.c.observed_at, cutoff).compile(dialect=pg))
    assert "julianday(" not in str(time_before(messages.c.observed_at, cutoff).compile(dialect=pg))
    assert "julianday(" in str(time_before(messages.c.observed_at, cutoff).compile(dialect=sq))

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

    revisions[:] = ["postgresql_channel_base_branch_20261215"]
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
        "-c idle_in_transaction_session_timeout=60s -c search_path=tenant_alpha"
    )

    with pytest.raises(ValueError, match="postgresql_schema"):
        orm_dialect.create_postgresql_engine(
            make_url("postgresql+psycopg://role@host/db"),
            schema="pg_catalog",
        )

    assert not hasattr(orm_transaction, "postgresql_dispatch_lock_key")
    assert postgresql_write_lock_key("public") == POSTGRESQL_WRITE_LOCK
    key_a = postgresql_write_lock_key("tenant_a")
    key_b = postgresql_write_lock_key("tenant_b")
    for key in (key_a, key_b):
        assert -(2**63) <= key <= 2**63 - 1
    assert key_a != key_b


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


def test_postgresql_0005_dispatch_leases_avoids_hardcoded_public_schema(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    sql_text = POSTGRESQL_0005_SQL.read_text(encoding="utf-8")
    assert "public." not in sql_text.lower()
    assert "search_path" not in sql_text.lower()
    assert "CREATE TABLE dispatch_leases" in sql_text

    namespace = runpy.run_path(str(POSTGRESQL_0005_MIGRATION))
    assert namespace["revision"] == migrations.POSTGRESQL_MIGRATION_HEAD
    assert namespace["down_revision"] == "postgresql_channel_base_branch_20261215"
    execute_sql = Mock()
    upgrade = namespace["upgrade"]
    monkeypatch.setitem(upgrade.__globals__, "execute_sql_file", execute_sql)
    upgrade()
    execute_sql.assert_called_once_with(POSTGRESQL_0005_SQL)


def test_repository_lock_primitives_compile_for_postgresql_and_noop_for_sqlite() -> None:
    pg = make_url("postgresql+psycopg://localhost/db").get_dialect()()

    pg_session = MagicMock()
    pg_session.get_bind.return_value.dialect.name = "postgresql"
    pg_session.execute.return_value.tuples.return_value.all.return_value = []
    pg_session.scalars.return_value = []
    pg_session.scalar.return_value = None
    repos = SQLAlchemyRepositories(pg_session)

    repos.rooms.lock("room-1")
    room_lock_sql = str(pg_session.scalar.call_args.args[0].compile(dialect=pg))
    assert room_lock_sql.endswith("FOR NO KEY UPDATE")
    assert "FROM rooms" in room_lock_sql

    repos.rooms.lock_workspace("/workspace/demo")
    workspace_stmt = pg_session.execute.call_args.args[0]
    workspace_sql = str(workspace_stmt.compile(dialect=pg))
    assert "pg_advisory_xact_lock(" in workspace_sql
    assert "hashtextextended('conflua:workspace:' || current_schema() || ':'" in workspace_sql
    assert workspace_stmt.compile(dialect=pg).params == {"workspace_identity": "/workspace/demo"}

    pg_session.reset_mock()
    repos.channels.lock("room-1", "chan-a")
    channel_lock_sql = str(pg_session.scalar.call_args.args[0].compile(dialect=pg))
    assert channel_lock_sql.endswith("FOR NO KEY UPDATE")
    assert "FROM channels" in channel_lock_sql

    pg_session.reset_mock()
    repos.channels.lock_many(
        [("room-b", "chan-2"), ("room-a", "chan-2"), ("room-a", "chan-1"), ("room-a", "chan-1")]
    )
    many_stmt = pg_session.execute.call_args.args[0]
    many_compiled = many_stmt.compile(dialect=pg)
    many_sql = str(many_compiled)
    assert "ORDER BY channels.room_id, channels.id FOR NO KEY UPDATE" in many_sql
    assert list(many_compiled.params.values())[0] == [
        ("room-a", "chan-1"),
        ("room-a", "chan-2"),
        ("room-b", "chan-2"),
    ]

    pg_session.reset_mock()
    repos.channels.lock_many([])
    pg_session.execute.assert_not_called()

    pg_session.reset_mock()
    repos.channels.lock_room_channels("room-1")
    room_channels_sql = str(pg_session.scalars.call_args.args[0].compile(dialect=pg))
    assert "channels.is_deleted = false" in room_channels_sql
    assert "ORDER BY channels.room_id, channels.id FOR NO KEY UPDATE" in room_channels_sql

    pg_session.reset_mock()
    now = datetime(2026, 12, 28, 9, 0, tzinfo=UTC)
    repos.members.save_observation(
        "room-1",
        "chan-1",
        "member-1",
        "session-1",
        "available",
        "",
        now,
        None,
        refresh_cutoff=now - timedelta(seconds=30),
    )
    obs_sqls = [
        str(call_args.args[0].compile(dialect=pg))
        for call_args in pg_session.execute.call_args_list
    ]
    assert len(obs_sqls) == 2
    assert all(sql.endswith("FOR NO KEY UPDATE") for sql in obs_sqls)

    sq_session = MagicMock()
    sq_session.get_bind.return_value.dialect.name = "sqlite"
    sq_repos = SQLAlchemyRepositories(sq_session)
    sq_repos.rooms.lock("room-1")
    sq_repos.rooms.lock_workspace("/workspace/demo")
    sq_repos.channels.lock("room-1", "chan-a")
    sq_repos.channels.lock_many([("room-1", "chan-a")])
    sq_repos.channels.lock_room_channels("room-1")
    sq_session.scalar.assert_not_called()
    sq_session.scalars.assert_not_called()
    sq_session.execute.assert_not_called()
