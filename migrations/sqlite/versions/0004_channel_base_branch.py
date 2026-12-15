"""Add base_branch column to channels in SQLite."""

from pathlib import Path

from conflua.infrastructure.persistence.migration_sql import execute_sql_file

revision = "sqlite_channel_base_branch_20261215"
down_revision = "sqlite_task_timing_20261203"
branch_labels = None
depends_on = None


def upgrade() -> None:
    sql_directory = Path(__file__).resolve().parents[1] / "sql/0004_channel_base_branch"
    execute_sql_file(sql_directory / "01_channel_base_branch.up.sql")


def downgrade() -> None:
    raise NotImplementedError("Database migration downgrades are not supported")
