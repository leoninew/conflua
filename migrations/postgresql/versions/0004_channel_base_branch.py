"""Add base_branch column to channels in PostgreSQL."""

from pathlib import Path

from alembic import op

from conflua.infrastructure.persistence.migration_sql import execute_sql_file
from conflua.infrastructure.persistence.orm.dialect import (
    POSTGRESQL_SCHEMA,
    validate_postgresql_schema,
)

revision = "postgresql_channel_base_branch_20261215"
down_revision = "postgresql_task_timing_20261203"
branch_labels = None
depends_on = None


def upgrade() -> None:
    raw_schema = op.get_context().opts.get("version_table_schema") or POSTGRESQL_SCHEMA
    schema = validate_postgresql_schema(raw_schema)
    # Alembic creates version_num as varchar(32); this revision id is longer.
    op.execute(f'ALTER TABLE "{schema}".alembic_version ALTER COLUMN version_num TYPE varchar(255)')
    sql_directory = Path(__file__).resolve().parents[1] / "sql/0004_channel_base_branch"
    execute_sql_file(sql_directory / "01_channel_base_branch.up.sql")


def downgrade() -> None:
    raise NotImplementedError("Database migration downgrades are not supported")
