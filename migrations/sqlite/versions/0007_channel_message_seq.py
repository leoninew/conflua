from pathlib import Path

from conflua.infrastructure.persistence.migration_sql import execute_sql_file

revision = "channel_message_seq_20261127"
down_revision = "member_groups_20261125"
branch_labels = None
depends_on = None


def upgrade() -> None:
    sql_directory = Path(__file__).resolve().parents[1] / "sql/0007_channel_message_seq"
    execute_sql_file(sql_directory / "01_channel_seq.up.sql")


def downgrade() -> None:
    raise NotImplementedError("Database migration downgrades are not supported")
