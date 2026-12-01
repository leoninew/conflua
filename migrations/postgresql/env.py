from alembic import context

from conflua.infrastructure.persistence.migrations import POSTGRESQL_SCHEMA, check_database_revision

connection = context.config.attributes["connection"]
context.configure(connection=connection, version_table_schema=POSTGRESQL_SCHEMA)

with context.begin_transaction():
    check_database_revision(connection, for_migration=True)
    context.run_migrations()
