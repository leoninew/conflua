from pathlib import Path

import pytest
from sqlalchemy import inspect
from sqlalchemy.engine import URL

from conflua.infrastructure.persistence.migrations import (
    MIGRATION_HEAD,
    check_database_revision,
    run_migrations,
)
from conflua.infrastructure.persistence.orm.base import Base
from conflua.infrastructure.persistence.orm.dialect import create_sqlite_engine
from conflua.infrastructure.persistence.schema.models import RoomRecord

pytestmark = pytest.mark.integration


def test_sqlite_migration_matches_orm() -> None:
    engine = create_sqlite_engine(URL.create("sqlite", database=":memory:"))
    try:
        with engine.connect() as connection:
            migration_path = Path("memory.db")
            run_migrations(migration_path, connection=connection)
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
    finally:
        engine.dispose()
