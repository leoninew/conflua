from alembic import context

from conflua.infrastructure.persistence.migrations import POSTGRESQL_SCHEMA, check_database_revision
from conflua.infrastructure.persistence.orm.transaction import (
    POSTGRESQL_LOCK_TIMEOUT_SQL,
    POSTGRESQL_WRITE_LOCK_SQL,
    acquire_postgresql_write_lock,
)


def run_migrations_offline() -> None:
    # Rendering SQL only needs the dialect; never read or embed the configured DSN.
    context.configure(
        dialect_name="postgresql",
        literal_binds=True,
        version_table_schema=POSTGRESQL_SCHEMA,
        transactional_ddl=True,
    )
    with context.begin_transaction():
        context.execute(POSTGRESQL_LOCK_TIMEOUT_SQL)
        context.execute(POSTGRESQL_WRITE_LOCK_SQL)
        context.run_migrations()


def run_migrations_online() -> None:
    connection = context.config.attributes.get("connection")
    if connection is None:
        raise RuntimeError(
            "Run `conflua migrate` or `python -m conflua.migrate` with PostgreSQL settings"
        )
    raw_lock_timeout = context.config.attributes.get("postgresql_lock_timeout_seconds")
    context.configure(
        connection=connection,
        version_table_schema=POSTGRESQL_SCHEMA,
        transactional_ddl=True,
    )
    with context.begin_transaction():
        if isinstance(raw_lock_timeout, int) and not isinstance(raw_lock_timeout, bool):
            acquire_postgresql_write_lock(connection, lock_timeout_seconds=raw_lock_timeout)
        else:
            acquire_postgresql_write_lock(connection)
        check_database_revision(connection, for_migration=True)
        context.run_migrations()


if context.is_offline_mode():
    run_migrations_offline()
else:
    run_migrations_online()
