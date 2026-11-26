from __future__ import annotations

from pathlib import Path

from alembic import command
from alembic.config import Config
from sqlalchemy import Text, column, select, table
from sqlalchemy.engine import Connection

from conflua.resources import resource_root

MIGRATION_HEAD = "channel_message_seq_20261127"
UPGRADEABLE_REVISIONS = {
    "schema_governance_20261119",
    "topic_templates_20261122",
    "topic_activation_20261123",
    "role_activation_20261123",
    "remove_topics_roles_20261125",
    "member_groups_20261125",
}


def check_database_revision(connection: Connection, *, for_migration: bool = False) -> None:
    objects = set(
        connection.exec_driver_sql(
            "SELECT name FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'"
        ).scalars()
    )
    if not objects:
        if for_migration:
            return
        raise RuntimeError("Room database is not migrated; run `python -m conflua.migrate`")
    if "alembic_version" in objects:
        version = table("alembic_version", column("version_num", Text))
        revisions = list(connection.scalars(select(version.c.version_num)))
    else:
        revisions = []
    if revisions == [MIGRATION_HEAD]:
        return
    if for_migration and len(revisions) == 1 and revisions[0] in UPGRADEABLE_REVISIONS:
        return
    raise RuntimeError(
        f"Room database revisions are {revisions!r}; expected {MIGRATION_HEAD!r}. "
        "Use `python -m conflua.migrate` for supported upgrades; "
        "see migrations/README.md for older databases. Do not stamp this database."
    )


def _configuration(path: Path, *, resources: Path | None = None) -> Config:
    active_resources = (resources or resource_root()).resolve()
    config = Config(str(active_resources / "alembic.ini"))
    config.attributes["skip_logging_config"] = True
    config.set_main_option("sqlalchemy.url", f"sqlite:///{path.as_posix()}".replace("%", "%%"))
    config.set_main_option(
        "script_location",
        str(active_resources / "migrations" / "sqlite").replace("%", "%%"),
    )
    config.set_main_option(
        "prepend_sys_path", str(Path(__file__).resolve().parents[3]).replace("%", "%%")
    )
    return config


def run_migrations(
    path: Path,
    *,
    connection: Connection | None = None,
    resources: Path | None = None,
    revision: str = "head",
) -> None:
    database_path = path.expanduser().resolve()
    config = _configuration(database_path, resources=resources)
    if connection is None:
        database_path.parent.mkdir(parents=True, exist_ok=True)
    else:
        config.attributes["connection"] = connection
    command.upgrade(config, revision)
