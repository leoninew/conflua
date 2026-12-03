"""Add task timing columns to SQLite."""

from pathlib import Path

from conflua.infrastructure.persistence.migration_sql import execute_sql_file

revision = "sqlite_task_timing_20261203"
down_revision = "sqlite_channel_tasks_20261202"
branch_labels = None
depends_on = None


def upgrade() -> None:
    sql_directory = Path(__file__).resolve().parents[1] / "sql/0003_task_timing"
    execute_sql_file(sql_directory / "01_task_timing.up.sql")


def downgrade() -> None:
    raise NotImplementedError("Database migration downgrades are not supported")
