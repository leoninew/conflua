from collections.abc import Callable, Iterable
from typing import Any, TypeVar

from sqlalchemy import Executable, Result, Select
from sqlalchemy.orm import Session
from sqlalchemy.sql.dml import ReturningUpdate, Update
from sqlalchemy.sql.selectable import TypedReturnsRows

EntityT = TypeVar("EntityT")
ScalarT = TypeVar("ScalarT")
RowT = TypeVar("RowT", bound=tuple[Any, ...])
RepoT = TypeVar("RepoT", bound="SQLAlchemyRepository")


class SQLAlchemyRepository:
    """Base ORM repository governing session access, DML synchronization, and sibling reuse."""

    def __init__(self, session: Session) -> None:
        self._session = session

    def _is_postgresql(self) -> bool:
        return self._session.get_bind().dialect.name == "postgresql"

    def get(self, entity: type[EntityT], ident: Any) -> EntityT | None:
        return self._session.get(entity, ident)

    def add(self, record: object, *, flush: bool = False) -> None:
        self._session.add(record)
        if flush:
            self._session.flush()

    def add_all(self, records: Iterable[object], *, flush: bool = False) -> None:
        self._session.add_all(records)
        if flush:
            self._session.flush()

    def merge(self, record: EntityT, *, flush: bool = False) -> EntityT:
        merged = self._session.merge(record)
        if flush:
            self._session.flush()
        return merged

    def flush(self) -> None:
        self._session.flush()

    def scalar(self, statement: TypedReturnsRows[tuple[ScalarT]]) -> ScalarT | None:
        return self._session.scalar(statement)

    def scalar_one(self, statement: TypedReturnsRows[tuple[ScalarT]]) -> ScalarT:
        return self._session.execute(statement).scalar_one()

    def scalars(self, statement: TypedReturnsRows[tuple[ScalarT]]) -> list[ScalarT]:
        return list(self._session.scalars(statement))

    def execute(self, statement: Executable) -> Result[Any]:
        return self._session.execute(statement)

    def tuples(self, statement: TypedReturnsRows[RowT]) -> list[RowT]:
        return list(self._session.execute(statement).tuples().all())

    def exists(self, statement: Select[Any]) -> bool:
        return self._session.scalar(statement.limit(1)) is not None

    def execute_synchronized(self, statement: Update) -> None:
        self._session.execute(statement.execution_options(synchronize_session="fetch"))

    def scalar_synchronized(self, statement: ReturningUpdate[tuple[ScalarT]]) -> ScalarT | None:
        return self._session.scalar(statement.execution_options(synchronize_session="fetch"))

    def scalars_synchronized(self, statement: ReturningUpdate[tuple[ScalarT]]) -> list[ScalarT]:
        return list(self._session.scalars(statement.execution_options(synchronize_session="fetch")))

    def returning_tuples(self, statement: ReturningUpdate[RowT]) -> list[RowT]:
        return list(
            self._session.execute(statement.execution_options(synchronize_session="fetch"))
            .tuples()
            .all()
        )

    def sibling(self, repository_type: Callable[..., RepoT], *args: Any, **kwargs: Any) -> RepoT:
        return repository_type(self._session, *args, **kwargs)
