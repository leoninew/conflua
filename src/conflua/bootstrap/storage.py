from conflua.bootstrap.settings import DatabaseSettings
from conflua.infrastructure.persistence.dependencies import (
    Database,
    migrate_database_from_url,
    open_database_from_url,
)


def open_database(settings: DatabaseSettings) -> Database:
    return open_database_from_url(
        settings.sqlalchemy_url(),
        sqlite_busy_timeout_ms=settings.sqlite_busy_timeout_ms,
        postgresql_lock_timeout_seconds=settings.postgresql_lock_timeout_seconds,
        connect_timeout=settings.connect_timeout,
        pool_recycle_seconds=settings.pool_recycle_seconds,
    )


def migrate_database(settings: DatabaseSettings) -> None:
    migrate_database_from_url(
        settings.sqlalchemy_url(),
        sqlite_busy_timeout_ms=settings.sqlite_busy_timeout_ms,
        connect_timeout=settings.connect_timeout,
        pool_recycle_seconds=settings.pool_recycle_seconds,
    )
