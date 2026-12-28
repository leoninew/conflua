from pathlib import Path

import pytest
from sqlalchemy import UniqueConstraint, inspect
from sqlalchemy.engine import URL

from conflua.infrastructure.persistence.migrations import (
    MIGRATION_HEAD,
    check_database_revision,
    run_migrations,
)
from conflua.infrastructure.persistence.orm.base import Base
from conflua.infrastructure.persistence.orm.dialect import create_sqlite_engine
from conflua.infrastructure.persistence.schema.models import ChannelRecord, RoomRecord, TaskRecord

pytestmark = pytest.mark.integration


def test_sqlite_migration_matches_orm() -> None:
    engine = create_sqlite_engine(URL.create("sqlite", database=":memory:"))
    try:
        with engine.connect() as connection:
            migration_path = Path("memory.db")
            run_migrations(
                migration_path, connection=connection, revision="relax_session_runtime_20261129"
            )
            room_table = Base.metadata.tables[RoomRecord.__tablename__]
            connection.execute(
                room_table.insert().values(
                    id="room",
                    workspace_path="/workspace/room",
                    raw_workspace_path="/workspace/room",
                    name="Room",
                    description="",
                )
            )
            connection.commit()
            run_migrations(
                migration_path, connection=connection, revision="sqlite_channel_tasks_20261202"
            )
            channel_table = Base.metadata.tables[ChannelRecord.__tablename__]
            connection.execute(
                channel_table.insert().values(
                    room_id="room",
                    id="main",
                    name="Main",
                    is_default=True,
                    status="active",
                    workspace_kind="existing",
                )
            )
            task_table = Base.metadata.tables[TaskRecord.__tablename__]
            connection.execute(
                task_table.insert().values(
                    room_id="room",
                    channel_id="main",
                    id="task",
                    seq=1,
                    title="Existing task",
                    status="done",
                )
            )
            connection.commit()
            run_migrations(
                migration_path,
                connection=connection,
                revision="sqlite_channel_base_branch_20261215",
            )
            run_migrations(migration_path, connection=connection)
            run_migrations(migration_path, connection=connection)
            check_database_revision(connection)
            database_files = {
                row.name: row.file for row in connection.exec_driver_sql("PRAGMA database_list")
            }
            assert database_files["main"] == ""
            assert not any(database_files.values())
            revisions = connection.exec_driver_sql("SELECT version_num FROM alembic_version")
            assert revisions.scalars().all() == [MIGRATION_HEAD]
            assert connection.execute(room_table.select()).one().id == "room"
            task = connection.execute(task_table.select()).one()
            assert (task.title, task.status, task.started_at, task.finished_at) == (
                "Existing task",
                "done",
                None,
                None,
            )
            assert [tuple(row) for row in connection.exec_driver_sql("PRAGMA integrity_check")] == [
                ("ok",)
            ]
            assert connection.exec_driver_sql("PRAGMA foreign_key_check").all() == []
            inspector = inspect(connection)
            tables = set(inspector.get_table_names()) - {"alembic_version"}
            assert tables == set(Base.metadata.tables)
            for name, table in Base.metadata.tables.items():
                assert {column["name"] for column in inspector.get_columns(name)} == set(
                    table.columns.keys()
                ), name
            for name in ("tasks", "task_dependencies", "dispatch_leases"):
                table = Base.metadata.tables[name]
                assert {
                    column["name"]: column["nullable"] for column in inspector.get_columns(name)
                } == {column.name: column.nullable for column in table.columns}
                assert inspector.get_pk_constraint(name)["constrained_columns"] == list(
                    table.primary_key.columns.keys()
                )
                assert {
                    (
                        tuple(key["constrained_columns"]),
                        key["referred_table"],
                        tuple(key["referred_columns"]),
                    )
                    for key in inspector.get_foreign_keys(name)
                } == {
                    (
                        tuple(key.column_keys),
                        key.referred_table.name,
                        tuple(element.column.name for element in key.elements),
                    )
                    for key in table.foreign_key_constraints
                }
                assert {
                    tuple(key["column_names"]) for key in inspector.get_unique_constraints(name)
                } == {
                    tuple(key.columns.keys())
                    for key in table.constraints
                    if isinstance(key, UniqueConstraint)
                }
    finally:
        engine.dispose()
