import re
from pathlib import Path

import pytest
from sqlalchemy import inspect
from sqlalchemy.engine import URL
from sqlparse import split
from sqlparse.lexer import tokenize
from sqlparse.tokens import Comment, Punctuation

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


def _column_names(body: str) -> set[str]:
    constraint_keywords = {"CHECK", "CONSTRAINT", "EXCLUDE", "FOREIGN", "PRIMARY", "UNIQUE"}
    names: set[str] = set()
    depth = 0
    at_entry_start = True
    for token_type, value in tokenize(body):  # type: ignore[no-untyped-call]
        if value.isspace() or token_type in Comment:
            continue
        if token_type is Punctuation and value == "," and depth == 0:
            at_entry_start = True
            continue
        if at_entry_start:
            if value.split(maxsplit=1)[0].upper() not in constraint_keywords:
                names.add(value.removeprefix('"').removesuffix('"'))
            at_entry_start = False
        if token_type is Punctuation:
            if value == "(":
                depth += 1
            elif value == ")":
                depth -= 1
    return names


def test_postgresql_baseline_matches_orm() -> None:
    baseline = (
        Path(__file__).resolve().parents[2]
        / "migrations/postgresql/sql/0001_baseline/01_schema.up.sql"
    )
    tables: dict[str, set[str]] = {}
    for statement in split(baseline.read_text(encoding="utf-8"), strip_semicolon=True):
        match = re.fullmatch(r"CREATE\s+TABLE\s+(\w+)\s*\((.*)\)", statement, re.I | re.S)
        if match:
            name, body = match.groups()
            tables[name] = _column_names(body)

    assert set(tables) == set(Base.metadata.tables)
    insertion_order_tables = {"rooms", "sessions", "members", "member_groups", "deliveries"}
    for name, table in Base.metadata.tables.items():
        expected_columns = set(table.columns.keys())
        if name in insertion_order_tables:
            expected_columns.add("insertion_order")
        assert tables[name] == expected_columns, name
