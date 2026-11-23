from pathlib import Path

from conflua.infrastructure.persistence.migration_sql import execute_sql_file

revision = "topic_templates_20261122"
down_revision = "schema_governance_20261119"
branch_labels = None
depends_on = None


def upgrade() -> None:
    sql_directory = Path(__file__).resolve().parents[1] / "sql/0002_topic_templates"
    execute_sql_file(sql_directory / "01_schema.up.sql")
    execute_sql_file(sql_directory / "02_seed.up.sql")


def downgrade() -> None:
    raise NotImplementedError("Database migration downgrades are not supported")
