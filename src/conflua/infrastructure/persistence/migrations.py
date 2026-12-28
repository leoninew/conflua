from __future__ import annotations

import sys
from pathlib import Path

from alembic import command
from alembic.config import Config
from sqlalchemy import Text, column, select, table, text
from sqlalchemy.engine import URL, Connection

from conflua.infrastructure.persistence.orm.dialect import (
    POSTGRESQL_SCHEMA as POSTGRESQL_SCHEMA,
)
from conflua.infrastructure.persistence.orm.dialect import (
    validate_postgresql_schema,
)
from conflua.resources import resource_root

MIGRATION_HEAD = "sqlite_dispatch_leases_20261228"
POSTGRESQL_MIGRATION_HEAD = "postgresql_dispatch_leases_20261228"
_SQLITE_UPGRADE_REVISIONS = {
    "relax_session_runtime_20261129",
    "sqlite_channel_tasks_20261202",
    "sqlite_task_timing_20261203",
    "sqlite_channel_base_branch_20261215",
}
_POSTGRESQL_UPGRADE_REVISIONS = {
    "postgresql_baseline_20261201",
    "postgresql_tasks_20261202",
    "postgresql_task_timing_20261203",
    "postgresql_channel_base_branch_20261215",
}

# Relations owned by extensions (for example pg_stat_statements on managed services)
# are not application objects and must not make an empty database look populated.
_POSTGRESQL_SCHEMA_OBJECTS = text(
    """
    SELECT c.relname
    FROM pg_catalog.pg_class AS c
    JOIN pg_catalog.pg_namespace AS n ON n.oid = c.relnamespace
    WHERE n.nspname = :schema
      AND c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f')
      AND NOT EXISTS (
          SELECT 1
          FROM pg_catalog.pg_depend AS d
          WHERE d.classid = 'pg_catalog.pg_class'::regclass
            AND d.objid = c.oid
            AND d.deptype = 'e'
      )
    """
)


def check_database_revision(
    connection: Connection,
    *,
    schema: str = POSTGRESQL_SCHEMA,
    for_migration: bool = False,
) -> None:
    target_schema: str | None = None
    if connection.dialect.name == "postgresql":
        target_schema = validate_postgresql_schema(schema)
        objects = set(connection.scalars(_POSTGRESQL_SCHEMA_OBJECTS, {"schema": target_schema}))
        head = POSTGRESQL_MIGRATION_HEAD
        upgrade_revisions = _POSTGRESQL_UPGRADE_REVISIONS
    else:
        objects = set(
            connection.exec_driver_sql(
                "SELECT name FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'"
            ).scalars()
        )
        head = MIGRATION_HEAD
        upgrade_revisions = _SQLITE_UPGRADE_REVISIONS
    if not objects:
        if for_migration:
            return
        raise RuntimeError(
            "Room database is not migrated; run `conflua migrate` or `python -m conflua.migrate`"
        )
    if "alembic_version" in objects:
        version = table("alembic_version", column("version_num", Text), schema=target_schema)
        revisions = list(connection.scalars(select(version.c.version_num)))
    else:
        revisions = []
    if revisions == [head] or (
        for_migration and len(revisions) == 1 and revisions[0] in upgrade_revisions
    ):
        return
    raise RuntimeError(
        f"Room database revisions are {revisions!r}; expected {head!r}. "
        "Run migrations for the previous supported revision before starting the service. "
        "Do not stamp this database."
    )


def _configuration(backend: str, *, resources: Path | None = None) -> Config:
    if resources is None:
        packaged = Path(__file__).resolve().parents[2] / "migration_resources"
        if getattr(sys, "frozen", False) or not packaged.is_dir():
            resources = resource_root()
        else:
            resources = packaged
    active_resources = resources.resolve()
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
    url: URL | None = None,
    connection: Connection | None = None,
    resources: Path | None = None,
    revision: str = "head",
) -> None:
    config = _configuration("sqlite", resources=resources)
    if connection is None:
        database_path = path.expanduser().resolve()
        active_url = (
            url.set(database=database_path.as_posix())
            if url is not None
            else URL.create("sqlite", database=database_path.as_posix())
        )
        config.set_main_option(
            "sqlalchemy.url",
            active_url.render_as_string(hide_password=False).replace("%", "%%"),
        )
        database_path.parent.mkdir(parents=True, exist_ok=True)
    else:
        if url is not None:
            config.set_main_option(
                "sqlalchemy.url", url.render_as_string(hide_password=False).replace("%", "%%")
            )
        config.attributes["connection"] = connection
    command.upgrade(config, revision)


def run_postgresql_migrations(
    connection: Connection,
    *,
    resources: Path | None = None,
    revision: str = "head",
    lock_timeout_seconds: int = 30,
    schema: str = POSTGRESQL_SCHEMA,
) -> None:
    validated_schema = validate_postgresql_schema(schema)
    config = _configuration("postgresql", resources=resources)
    config.attributes["connection"] = connection
    config.attributes["postgresql_lock_timeout_seconds"] = lock_timeout_seconds
    config.attributes["postgresql_schema"] = validated_schema
    command.upgrade(config, revision)
