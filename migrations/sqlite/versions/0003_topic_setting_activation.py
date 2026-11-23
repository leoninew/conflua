from pathlib import Path

from conflua.infrastructure.persistence.migration_sql import execute_sql_file

revision = "topic_activation_20261123"
down_revision = "topic_templates_20261122"
branch_labels = None
depends_on = None


def upgrade() -> None:
    sql_directory = Path(__file__).resolve().parents[1] / "sql/0003_topic_setting_activation"
    execute_sql_file(sql_directory / "01_activation.up.sql")


def downgrade() -> None:
    raise NotImplementedError("Database migration downgrades are not supported")
