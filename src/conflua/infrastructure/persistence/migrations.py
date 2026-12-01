from __future__ import annotations

from pathlib import Path

from alembic import command
from alembic.config import Config
from sqlalchemy import Text, column, inspect, select, table
from sqlalchemy.engine import Connection

from conflua.resources import resource_root

MIGRATION_HEAD = "relax_session_runtime_20261129"
UPGRADEABLE_REVISIONS = {"baseline_20261128"}
POSTGRESQL_MIGRATION_HEAD = "postgresql_baseline_20261201"
POSTGRESQL_SCHEMA = "public"


def check_database_revision(connection: Connection, *, for_migration: bool = False) -> None:
    schema = None
    if connection.dialect.name == "postgresql":
        schema = POSTGRESQL_SCHEMA
        inspector = inspect(connection)
        objects = set(inspector.get_table_names(schema))
        objects.update(inspector.get_view_names(schema))
        objects.update(inspector.get_materialized_view_names(schema))
        objects.update(inspector.get_sequence_names(schema))
        head = POSTGRESQL_MIGRATION_HEAD
        upgradeable_revisions: set[str] = set()
    else:
        objects = set(
            connection.exec_driver_sql(
                "SELECT name FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'"
            ).scalars()
        )
        head = MIGRATION_HEAD
        upgradeable_revisions = UPGRADEABLE_REVISIONS
    if not objects:
        if for_migration:
            return
        raise RuntimeError("Room database is not migrated; run `python -m conflua.migrate`")
    if "alembic_version" in objects:
        version = table("alembic_version", column("version_num", Text), schema=schema)
        revisions = list(connection.scalars(select(version.c.version_num)))
    else:
        revisions = []
    if revisions == [head]:
        return
    if for_migration and len(revisions) == 1 and revisions[0] in upgradeable_revisions:
        return
    raise RuntimeError(
        f"Room database revisions are {revisions!r}; expected {head!r}. "
        "Use `python -m conflua.migrate` for supported upgrades; "
        "see migrations/README.md for older databases. Do not stamp this database."
    )


def _configuration(backend: str, *, resources: Path | None = None) -> Config:
    packaged = Path(__file__).resolve().parents[2] / "migration_resources"
    active_resources = (resources or (packaged if packaged.is_dir() else resource_root())).resolve()
    if not (active_resources / "alembic.ini").is_file():
        raise RuntimeError(f"Missing database migration configuration in {active_resources}")
    config = Config(str(active_resources / "alembic.ini"))
    config.attributes["skip_logging_config"] = True
    config.set_main_option(
        "script_location",
        str(active_resources / "migrations" / backend).replace("%", "%%"),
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
    config = _configuration("sqlite", resources=resources)
    config.set_main_option(
        "sqlalchemy.url", f"sqlite:///{database_path.as_posix()}".replace("%", "%%")
    )
    if connection is None:
        database_path.parent.mkdir(parents=True, exist_ok=True)
    else:
        config.attributes["connection"] = connection
    command.upgrade(config, revision)


def run_postgresql_migrations(connection: Connection, *, resources: Path | None = None) -> None:
    config = _configuration("postgresql", resources=resources)
    config.attributes["connection"] = connection
    command.upgrade(config, "head")
