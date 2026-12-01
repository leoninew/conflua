from conflua.bootstrap.settings import DatabaseSettings
from conflua.infrastructure.persistence.dependencies import create_database
from conflua.infrastructure.persistence.migrations import (
    check_database_revision,
    run_migrations,
    run_postgresql_migrations,
)
from conflua.infrastructure.persistence.orm.database import Database
from conflua.infrastructure.persistence.orm.dialect import create_postgresql_engine


def open_database(settings: DatabaseSettings) -> Database:
    if settings.backend == "sqlite":
        return create_database(settings.path)

    engine = create_postgresql_engine(settings.postgresql_url())
    return Database(engine=engine, schema_check=check_database_revision)


def migrate_database(settings: DatabaseSettings) -> None:
    if settings.backend == "sqlite":
        run_migrations(settings.path)
        return

    engine = create_postgresql_engine(settings.postgresql_url())
    try:
        with engine.connect() as connection:
            run_postgresql_migrations(connection)
    finally:
        engine.dispose()
