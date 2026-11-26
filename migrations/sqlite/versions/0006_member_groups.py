from pathlib import Path

from conflua.infrastructure.persistence.migration_sql import execute_sql_file

revision = "member_groups_20261125"
down_revision = "remove_topics_roles_20261125"
branch_labels = None
depends_on = None


def upgrade() -> None:
    sql_directory = Path(__file__).resolve().parents[1] / "sql/0006_member_groups"
    execute_sql_file(sql_directory / "01_groups.up.sql")


def downgrade() -> None:
    raise NotImplementedError("Database migration downgrades are not supported")
