"""Add dispatch_leases table in PostgreSQL."""

from pathlib import Path

from conflua.infrastructure.persistence.migration_sql import execute_sql_file

revision = "postgresql_dispatch_leases_20261228"
down_revision = "postgresql_channel_base_branch_20261215"
branch_labels = None
depends_on = None


def upgrade() -> None:
    sql_directory = Path(__file__).resolve().parents[1] / "sql/0005_dispatch_leases"
    execute_sql_file(sql_directory / "01_dispatch_leases.up.sql")


def downgrade() -> None:
    raise NotImplementedError("Database migration downgrades are not supported")
