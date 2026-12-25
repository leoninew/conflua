from collections.abc import Callable, Generator
from contextlib import contextmanager
from pathlib import Path

from sqlalchemy.engine import URL, Connection, Engine
from sqlalchemy.orm import Session, sessionmaker

from conflua.infrastructure.persistence.orm.dialect import (
    POSTGRESQL_SCHEMA,
    create_sqlite_engine,
    validate_postgresql_schema,
)
from conflua.infrastructure.persistence.orm.transaction import (
    SQLAlchemyTransaction,
    configure_transaction,
)


class Database:
    """Own the process engine and lend serial, explicitly bounded sessions."""

    def __init__(
        self,
        path: Path | None = None,
        *,
        url: URL | None = None,
        engine: Engine | None = None,
        schema_check: Callable[[Connection], None] | None = None,
        sqlite_busy_timeout_ms: int = 30000,
        postgresql_lock_timeout_seconds: int = 30,
        postgresql_statement_timeout_seconds: int = 60,
        postgresql_schema: str = POSTGRESQL_SCHEMA,
    ) -> None:
        self.path = path.expanduser().resolve() if path is not None else None
        self._postgresql_lock_timeout_seconds = postgresql_lock_timeout_seconds
        self._postgresql_statement_timeout_seconds = postgresql_statement_timeout_seconds
        self.postgresql_schema = validate_postgresql_schema(postgresql_schema)
        if engine is None:
            if self.path is not None:
                if not self.path.is_file():
                    raise RuntimeError(f"Database file is missing: {self.path}")
                target: Path | URL = (
                    url.set(database=self.path.as_posix()) if url is not None else self.path
                )
                engine = create_sqlite_engine(target, busy_timeout_ms=sqlite_busy_timeout_ms)
            elif url is not None:
                engine = create_sqlite_engine(url, busy_timeout_ms=sqlite_busy_timeout_ms)
            else:
                raise ValueError("Supply a SQLite database path or an engine")
        self.engine = engine
        self._sessions = sessionmaker(
            self.engine, autoflush=False, expire_on_commit=False, autobegin=False
        )
        if schema_check is not None:
            try:
                with self.read() as session:
                    schema_check(session.connection())
            except BaseException:
                self.close()
                raise

    def _open_session(self, *, write: bool) -> Session:
        session = self._sessions()
        try:
            session.begin()
            configure_transaction(
                session,
                self.engine.dialect.name,
                write=write,
                postgresql_lock_timeout_seconds=self._postgresql_lock_timeout_seconds,
                postgresql_statement_timeout_seconds=self._postgresql_statement_timeout_seconds,
                postgresql_schema=self.postgresql_schema,
            )
        except BaseException:
            session.close()
            raise
        return session

    def request_transaction(self) -> SQLAlchemyTransaction:
        return SQLAlchemyTransaction(lambda: self._open_session(write=True))

    @contextmanager
    def read(
        self, transaction: SQLAlchemyTransaction | None = None
    ) -> Generator[Session, None, None]:
        if transaction is not None:
            transaction.ensure_open()
            if transaction.session is not None:
                yield transaction.session
                return
        session = self._open_session(write=False)
        try:
            yield session
        finally:
            session.close()

    @contextmanager
    def write(
        self, transaction: SQLAlchemyTransaction | None = None
    ) -> Generator[Session, None, None]:
        if transaction is not None:
            yield transaction.begin()
            return
        session = self._open_session(write=True)
        try:
            yield session
            session.commit()
        except BaseException:
            session.rollback()
            raise
        finally:
            session.close()

    def close(self) -> None:
        self.engine.dispose()
