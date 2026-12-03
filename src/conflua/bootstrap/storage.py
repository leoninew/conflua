from pathlib import Path

from sqlalchemy import create_engine
from sqlalchemy.engine import URL

from conflua.bootstrap.settings import DatabaseSettings
from conflua.infrastructure.persistence.dependencies import create_database
from conflua.infrastructure.persistence.migrations import (
    check_database_revision,
    run_migrations,
    run_postgresql_migrations,
)
from conflua.infrastructure.persistence.orm.database import Database
from conflua.infrastructure.persistence.orm.dialect import (
    create_postgresql_engine,
    create_sqlite_engine,
)


def _resolve_sqlite_target(url: URL) -> tuple[Path, URL] | None:
    if not url.database or url.database == ":memory:":
        return None
    db_path = Path(url.database).expanduser().resolve()
    return db_path, url.set(database=db_path.as_posix())


def open_database(settings: DatabaseSettings) -> Database:
    url = settings.sqlalchemy_url()
    backend = url.get_backend_name()
    if backend == "sqlite":
        target = _resolve_sqlite_target(url)
        if target is not None:
            db_path, resolved_url = target
            return create_database(
                db_path,
                url=resolved_url,
                sqlite_busy_timeout_ms=settings.sqlite_busy_timeout_ms,
                postgresql_lock_timeout_seconds=settings.postgresql_lock_timeout_seconds,
            )
        return Database(
            url=url,
            schema_check=check_database_revision,
            sqlite_busy_timeout_ms=settings.sqlite_busy_timeout_ms,
            postgresql_lock_timeout_seconds=settings.postgresql_lock_timeout_seconds,
        )

    engine = (
        create_postgresql_engine(
            url,
            connect_timeout=settings.connect_timeout,
            pool_recycle_seconds=settings.pool_recycle_seconds,
        )
        if backend == "postgresql"
        else create_engine(url, hide_parameters=True)
    )
    return Database(
        engine=engine,
        schema_check=check_database_revision,
        postgresql_lock_timeout_seconds=settings.postgresql_lock_timeout_seconds,
    )


def migrate_database(settings: DatabaseSettings) -> None:
    url = settings.sqlalchemy_url()
    backend = url.get_backend_name()
    if backend == "sqlite":
        target = _resolve_sqlite_target(url)
        if target is not None:
            db_path, resolved_url = target
            run_migrations(db_path, url=resolved_url)
            return
        engine = create_sqlite_engine(url, busy_timeout_ms=settings.sqlite_busy_timeout_ms)
        try:
            with engine.connect() as connection:
                run_migrations(Path(url.database or ":memory:"), url=url, connection=connection)
        finally:
            engine.dispose()
        return

    engine = (
        create_postgresql_engine(
            url,
            connect_timeout=settings.connect_timeout,
            pool_recycle_seconds=settings.pool_recycle_seconds,
        )
        if backend == "postgresql"
        else create_engine(url, hide_parameters=True)
    )
    try:
        with engine.connect() as connection:
            run_postgresql_migrations(connection)
    finally:
        engine.dispose()
