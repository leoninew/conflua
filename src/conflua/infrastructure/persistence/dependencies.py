from pathlib import Path

from sqlalchemy.engine import URL

from conflua.application.persistence import Repositories
from conflua.application.transactions import RepositoryScope
from conflua.infrastructure.persistence.migrations import check_database_revision, run_migrations
from conflua.infrastructure.persistence.orm.database import Database
from conflua.infrastructure.persistence.orm.scope import SQLAlchemyScope
from conflua.infrastructure.persistence.orm.transaction import SQLAlchemyTransaction
from conflua.infrastructure.persistence.repositories import SQLAlchemyRepositories


def create_database(
    path: Path,
    *,
    url: URL | None = None,
    sqlite_busy_timeout_ms: int = 30000,
    postgresql_lock_timeout_seconds: int = 30,
) -> Database:
    run_migrations(path, url=url)
    return Database(
        path,
        url=url,
        schema_check=check_database_revision,
        sqlite_busy_timeout_ms=sqlite_busy_timeout_ms,
        postgresql_lock_timeout_seconds=postgresql_lock_timeout_seconds,
    )


def create_repository_scope(
    database: Database, transaction: SQLAlchemyTransaction | None = None
) -> RepositoryScope[Repositories]:
    return SQLAlchemyScope(database, SQLAlchemyRepositories, transaction)
