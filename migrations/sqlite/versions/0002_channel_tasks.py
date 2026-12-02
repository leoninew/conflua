"""Add channel tasks to SQLite."""

from pathlib import Path

from conflua.infrastructure.persistence.migration_sql import execute_sql_file

revision = "sqlite_channel_tasks_20261202"
down_revision = "relax_session_runtime_20261129"
branch_labels = None
depends_on = None


def upgrade() -> None:
    sql_directory = Path(__file__).resolve().parents[1] / "sql/0002_channel_tasks"
    execute_sql_file(sql_directory / "01_tasks.up.sql")


def downgrade() -> None:
    raise NotImplementedError("Database migration downgrades are not supported")
