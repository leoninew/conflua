from alembic import context

from conflua.infrastructure.persistence.migrations import check_database_revision
from conflua.infrastructure.persistence.orm.dialect import (
    POSTGRESQL_SCHEMA,
    validate_postgresql_schema,
)
from conflua.infrastructure.persistence.orm.transaction import (
    POSTGRESQL_LOCK_TIMEOUT_SQL,
    POSTGRESQL_WRITE_LOCK_SQL,
    acquire_postgresql_write_lock,
    postgresql_write_lock_key,
)


def _resolve_postgresql_schema() -> str:
    raw_schema = context.config.attributes.get("postgresql_schema")
    return validate_postgresql_schema(POSTGRESQL_SCHEMA if raw_schema is None else raw_schema)


def run_migrations_offline() -> None:
    schema = _resolve_postgresql_schema()
    lock_key = postgresql_write_lock_key(schema)
    # Rendering SQL only needs the dialect; never read or embed the configured DSN.
    context.configure(
        dialect_name="postgresql",
        literal_binds=True,
        version_table_schema=schema,
        transactional_ddl=True,
    )
    with context.begin_transaction():
        context.execute(POSTGRESQL_LOCK_TIMEOUT_SQL)
        context.execute(
            POSTGRESQL_WRITE_LOCK_SQL
            if schema == POSTGRESQL_SCHEMA
            else f"SELECT pg_advisory_xact_lock({lock_key})"
        )
        if schema != POSTGRESQL_SCHEMA:
            context.execute(f'CREATE SCHEMA IF NOT EXISTS "{schema}"')
        context.execute(f'SET LOCAL search_path TO "{schema}"')
        context.run_migrations()


def run_migrations_online() -> None:
    connection = context.config.attributes.get("connection")
    if connection is None:
        raise RuntimeError(
            "Run `conflua migrate` or `python -m conflua.migrate` with PostgreSQL settings"
        )
    schema = _resolve_postgresql_schema()
    raw_lock_timeout = context.config.attributes.get("postgresql_lock_timeout_seconds")
    context.configure(
        connection=connection,
        version_table_schema=schema,
        transactional_ddl=True,
    )
    with context.begin_transaction():
        if isinstance(raw_lock_timeout, int) and not isinstance(raw_lock_timeout, bool):
            acquire_postgresql_write_lock(
                connection,
                lock_timeout_seconds=raw_lock_timeout,
                schema=schema,
            )
        else:
            acquire_postgresql_write_lock(connection, schema=schema)
        if schema != POSTGRESQL_SCHEMA:
            connection.exec_driver_sql(f'CREATE SCHEMA IF NOT EXISTS "{schema}"')
        connection.exec_driver_sql(f'SET LOCAL search_path TO "{schema}"')
        check_database_revision(connection, schema=schema, for_migration=True)
        context.run_migrations()


if context.is_offline_mode():
    run_migrations_offline()
else:
    run_migrations_online()
