from pathlib import Path

from conflua.infrastructure.persistence.migration_sql import execute_sql_file

revision = "role_activation_20261123"
down_revision = "topic_activation_20261123"
branch_labels = None
depends_on = None


def upgrade() -> None:
    sql_directory = Path(__file__).resolve().parents[1] / "sql/0004_role_activation"
    execute_sql_file(sql_directory / "01_activation.up.sql")


def downgrade() -> None:
    raise NotImplementedError("Database migration downgrades are not supported")
