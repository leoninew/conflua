from pathlib import Path

from conflua.application.persistence import Repositories
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.infrastructure.persistence.guards import FileOperationGuard
from conflua.infrastructure.persistence.migrations import check_database_revision, run_migrations
from conflua.infrastructure.persistence.orm.database import Database
from conflua.infrastructure.persistence.orm.scope import SQLAlchemyScope
from conflua.infrastructure.persistence.orm.transaction import SQLAlchemyTransaction
from conflua.infrastructure.persistence.repositories import SQLAlchemyRepositories


def create_database(path: Path) -> Database:
    run_migrations(path)
    return Database(path, schema_check=check_database_revision)


def create_repository_scope(
    database: Database, transaction: SQLAlchemyTransaction | None = None
) -> RepositoryScope[Repositories]:
    return SQLAlchemyScope(database, SQLAlchemyRepositories, transaction)


def create_operation_guard(database: Database) -> OperationGuard:
    if database.path is None:
        raise ValueError("A local lock directory is required for a remote database")
    return FileOperationGuard(directory=database.path.parent / "locks")
