"""Relax the SQLite session runtime constraint."""

from pathlib import Path

from conflua.infrastructure.persistence.migration_sql import execute_sql_file

revision = "relax_session_runtime_20261129"
down_revision = "baseline_20261128"
branch_labels = None
depends_on = None


def upgrade() -> None:
    sql_directory = Path(__file__).resolve().parents[1] / "sql/0002_relax_session_runtime"
    execute_sql_file(sql_directory / "01_relax_runtime_check.up.sql")


def downgrade() -> None:
    raise NotImplementedError("Database migration downgrades are not supported")
