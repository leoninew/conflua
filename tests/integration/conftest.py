from collections.abc import Iterator
from pathlib import Path
from uuid import uuid4

import pytest
from sqlalchemy.engine import URL, Engine

from conflua.infrastructure.persistence.orm.base import Base
from conflua.infrastructure.persistence.orm.database import Database
from conflua.infrastructure.persistence.orm.dialect import create_sqlite_engine


def _database(path: Path, engine: Engine) -> Iterator[Database]:
    try:
        Base.metadata.create_all(engine)
        yield Database(path, engine=engine)
    finally:
        engine.dispose()


@pytest.fixture
def database(tmp_path: Path) -> Iterator[Database]:
    path = tmp_path / "integration.sqlite3"
    url = URL.create(
        "sqlite", database=f"file:/conflua-{uuid4().hex}", query={"vfs": "memdb", "uri": "true"}
    )
    yield from _database(path, create_sqlite_engine(url))


@pytest.fixture
def file_database(tmp_path: Path) -> Iterator[Database]:
    path = tmp_path / "integration.sqlite3"
    yield from _database(path, create_sqlite_engine(path))
