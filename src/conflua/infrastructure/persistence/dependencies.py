import logging
from collections.abc import Callable
from functools import partial
from pathlib import Path
from typing import cast

from sqlalchemy import create_engine
from sqlalchemy.engine import URL, Connection

from conflua.application.persistence import Repositories
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.infrastructure.persistence.guards import FileOperationGuard
from conflua.infrastructure.persistence.migrations import (
    check_database_revision,
    run_migrations,
    run_postgresql_migrations,
)
from conflua.infrastructure.persistence.orm.database import Database as Database
from conflua.infrastructure.persistence.orm.dialect import (
    POSTGRESQL_SCHEMA,
    create_postgresql_engine,
    create_sqlite_engine,
    validate_postgresql_schema,
)
from conflua.infrastructure.persistence.orm.scope import SQLAlchemyScope
from conflua.infrastructure.persistence.orm.transaction import SQLAlchemyTransaction
from conflua.infrastructure.persistence.repositories import SQLAlchemyRepositories

__all__ = [
    "Database",
    "create_database",
    "create_operation_guard",
    "create_repository_scope",
    "create_request_repository_scope",
    "migrate_database_from_url",
    "open_database_from_url",
]


logger = logging.getLogger(__name__)


def _resolve_sqlite_target(url: URL) -> tuple[Path, URL] | None:
    if not url.database or url.database == ":memory:":
        return None
    db_path = Path(url.database).expanduser().resolve()
    return db_path, url.set(database=db_path.as_posix())


def create_database(
    path: Path,
    *,
    url: URL | None = None,
    sqlite_busy_timeout_ms: int = 30000,
    postgresql_lock_timeout_seconds: int = 30,
    postgresql_statement_timeout_seconds: int = 60,
) -> Database:
    run_migrations(path, url=url)
    return Database(
        path,
        url=url,
        schema_check=check_database_revision,
        sqlite_busy_timeout_ms=sqlite_busy_timeout_ms,
        postgresql_lock_timeout_seconds=postgresql_lock_timeout_seconds,
        postgresql_statement_timeout_seconds=postgresql_statement_timeout_seconds,
    )


def _postgresql_schema_check(schema: str) -> Callable[[Connection], None]:
    if schema == POSTGRESQL_SCHEMA:
        return check_database_revision
    return partial(check_database_revision, schema=schema)


def open_database_from_url(
    url: URL,
    *,
    auto_migrate: bool = True,
    sqlite_busy_timeout_ms: int = 30000,
    postgresql_lock_timeout_seconds: int = 30,
    postgresql_statement_timeout_seconds: int = 60,
    postgresql_idle_in_transaction_timeout_seconds: int = 60,
    postgresql_schema: str = POSTGRESQL_SCHEMA,
    connect_timeout: int = 10,
    pool_recycle_seconds: int = 1800,
) -> Database:
    backend = url.get_backend_name()
    if backend == "sqlite":
        target = _resolve_sqlite_target(url)
        if target is not None:
            db_path, resolved_url = target
            if auto_migrate:
                logger.info("Database migration started backend=%s", backend)
                database = create_database(
                    db_path,
                    url=resolved_url,
                    sqlite_busy_timeout_ms=sqlite_busy_timeout_ms,
                    postgresql_lock_timeout_seconds=postgresql_lock_timeout_seconds,
                    postgresql_statement_timeout_seconds=postgresql_statement_timeout_seconds,
                )
                logger.info("Database migration completed backend=%s", backend)
                return database
            return Database(
                db_path,
                url=resolved_url,
                schema_check=check_database_revision,
                sqlite_busy_timeout_ms=sqlite_busy_timeout_ms,
                postgresql_lock_timeout_seconds=postgresql_lock_timeout_seconds,
                postgresql_statement_timeout_seconds=postgresql_statement_timeout_seconds,
            )
        return Database(
            url=url,
            schema_check=check_database_revision,
            sqlite_busy_timeout_ms=sqlite_busy_timeout_ms,
            postgresql_lock_timeout_seconds=postgresql_lock_timeout_seconds,
            postgresql_statement_timeout_seconds=postgresql_statement_timeout_seconds,
        )

    schema = (
        validate_postgresql_schema(postgresql_schema)
        if backend == "postgresql"
        else POSTGRESQL_SCHEMA
    )
    engine = (
        create_postgresql_engine(
            url,
            connect_timeout=connect_timeout,
            pool_recycle_seconds=pool_recycle_seconds,
            idle_in_transaction_timeout_seconds=postgresql_idle_in_transaction_timeout_seconds,
            schema=schema,
        )
        if backend == "postgresql"
        else create_engine(url, hide_parameters=True)
    )
    if auto_migrate and backend == "postgresql":
        try:
            logger.info("Database migration started backend=%s", backend)
            with engine.connect() as connection:
                run_postgresql_migrations(
                    connection,
                    lock_timeout_seconds=postgresql_lock_timeout_seconds,
                    schema=schema,
                )
            logger.info("Database migration completed backend=%s", backend)
        except BaseException:
            engine.dispose()
            raise
    return Database(
        engine=engine,
        schema_check=_postgresql_schema_check(schema),
        postgresql_lock_timeout_seconds=postgresql_lock_timeout_seconds,
        postgresql_statement_timeout_seconds=postgresql_statement_timeout_seconds,
        postgresql_schema=schema,
    )


def migrate_database_from_url(
    url: URL,
    *,
    sqlite_busy_timeout_ms: int = 30000,
    postgresql_lock_timeout_seconds: int = 30,
    postgresql_idle_in_transaction_timeout_seconds: int = 60,
    postgresql_schema: str = POSTGRESQL_SCHEMA,
    connect_timeout: int = 10,
    pool_recycle_seconds: int = 1800,
) -> None:
    backend = url.get_backend_name()
    if backend == "sqlite":
        target = _resolve_sqlite_target(url)
        if target is not None:
            db_path, resolved_url = target
            run_migrations(db_path, url=resolved_url)
            return
        engine = create_sqlite_engine(url, busy_timeout_ms=sqlite_busy_timeout_ms)
        try:
            with engine.connect() as connection:
                run_migrations(Path(url.database or ":memory:"), url=url, connection=connection)
        finally:
            engine.dispose()
        return

    schema = (
        validate_postgresql_schema(postgresql_schema)
        if backend == "postgresql"
        else POSTGRESQL_SCHEMA
    )
    engine = (
        create_postgresql_engine(
            url,
            connect_timeout=connect_timeout,
            pool_recycle_seconds=pool_recycle_seconds,
            idle_in_transaction_timeout_seconds=postgresql_idle_in_transaction_timeout_seconds,
            schema=schema,
        )
        if backend == "postgresql"
        else create_engine(url, hide_parameters=True)
    )
    try:
        with engine.connect() as connection:
            run_postgresql_migrations(
                connection,
                lock_timeout_seconds=postgresql_lock_timeout_seconds,
                schema=schema,
            )
    finally:
        engine.dispose()


def create_operation_guard(directory: Path) -> OperationGuard:
    return FileOperationGuard(directory=directory)


def create_repository_scope(
    database: Database, transaction: SQLAlchemyTransaction | None = None
) -> RepositoryScope[Repositories]:
    return SQLAlchemyScope(database, SQLAlchemyRepositories, transaction)


def create_request_repository_scope(
    database: Database, transaction: object
) -> RepositoryScope[Repositories]:
    return create_repository_scope(database, cast(SQLAlchemyTransaction, transaction))
