from collections.abc import Callable

from sqlalchemy import text
from sqlalchemy.orm import Session

_POSTGRESQL_WRITE_LOCK = int.from_bytes(b"conflua\0", byteorder="big")


def configure_transaction(session: Session, dialect: str, *, write: bool) -> None:
    if dialect == "postgresql":
        connection = session.connection(
            execution_options={
                "isolation_level": "READ COMMITTED" if write else "REPEATABLE READ",
                "postgresql_readonly": not write,
            }
        )
        if write:
            connection.exec_driver_sql("SET LOCAL lock_timeout = '30s'")
            connection.execute(
                text("SELECT pg_advisory_xact_lock(:lock_key)"),
                {"lock_key": _POSTGRESQL_WRITE_LOCK},
            )
        return

    session.connection(
        execution_options={"sqlite_transaction_mode": "IMMEDIATE" if write else "DEFERRED"}
    )


class SQLAlchemyTransaction:
    """A lazy session owned and finished by one inbound request."""

    def __init__(self, open_session: Callable[[], Session]) -> None:
        self._open_session = open_session
        self.session: Session | None = None
        self._finished = False

    def ensure_open(self) -> None:
        if self._finished:
            raise RuntimeError("Request transaction has already finished")

    def begin(self) -> Session:
        self.ensure_open()
        if self.session is None:
            self.session = self._open_session()
        return self.session

    def finish(self, *, commit: bool) -> None:
        if self._finished:
            return
        self._finished = True
        session, self.session = self.session, None
        if session is None:
            return
        try:
            if commit:
                session.commit()
            else:
                session.rollback()
        except BaseException:
            session.rollback()
            raise
        finally:
            session.close()
