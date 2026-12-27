from datetime import datetime

from sqlalchemy import (
    BigInteger,
    Boolean,
    DateTime,
    Integer,
    SQLColumnExpression,
    literal,
    literal_column,
)
from sqlalchemy.ext.compiler import compiles
from sqlalchemy.sql.compiler import SQLCompiler
from sqlalchemy.sql.elements import ColumnElement
from sqlalchemy.sql.functions import FunctionElement

from conflua.infrastructure.persistence.orm.types import ISODateTime


class AuditTimestamp(FunctionElement[datetime]):
    type = DateTime(timezone=True)
    inherit_cache = True


@compiles(AuditTimestamp, "sqlite")
def _sqlite_audit_timestamp(
    element: AuditTimestamp, compiler: SQLCompiler, **kwargs: object
) -> str:
    return "(strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00')"


@compiles(AuditTimestamp, "postgresql")
def _postgresql_audit_timestamp(
    element: AuditTimestamp, compiler: SQLCompiler, **kwargs: object
) -> str:
    return "statement_timestamp()"


_INSERTION_ORDER_TYPE = BigInteger().with_variant(Integer(), "sqlite")


class _InsertionOrder(FunctionElement[int]):
    type = _INSERTION_ORDER_TYPE
    inherit_cache = True


@compiles(_InsertionOrder, "sqlite")
def _sqlite_insertion_order(
    element: _InsertionOrder, compiler: SQLCompiler, **kwargs: object
) -> str:
    sqlite_order, _ = element.clauses
    return compiler.process(sqlite_order, **kwargs)


@compiles(_InsertionOrder, "postgresql")
def _postgresql_insertion_order(
    element: _InsertionOrder, compiler: SQLCompiler, **kwargs: object
) -> str:
    _, explicit_order = element.clauses
    return compiler.process(explicit_order, **kwargs)


def insertion_order_column(table: str) -> ColumnElement[int]:
    return _InsertionOrder(
        literal_column(f"{table}.rowid", _INSERTION_ORDER_TYPE),
        literal_column(f"{table}.insertion_order", _INSERTION_ORDER_TYPE),
    )


class _SubstringPosition(FunctionElement[int]):
    type = Integer()
    inherit_cache = True


@compiles(_SubstringPosition, "sqlite")
def _sqlite_substring_position(
    element: _SubstringPosition, compiler: SQLCompiler, **kwargs: object
) -> str:
    return f"instr({compiler.process(element.clauses, **kwargs)})"


@compiles(_SubstringPosition, "postgresql")
def _postgresql_substring_position(
    element: _SubstringPosition, compiler: SQLCompiler, **kwargs: object
) -> str:
    return f"strpos({compiler.process(element.clauses, **kwargs)})"


def literal_contains(
    value: ColumnElement[str], keyword: str | ColumnElement[str]
) -> ColumnElement[bool]:
    return _SubstringPosition(value, keyword) > 0


class _TimeAtOrBefore(FunctionElement[bool]):
    type = Boolean()
    inherit_cache = True


@compiles(_TimeAtOrBefore, "sqlite")
def _sqlite_time_at_or_before(
    element: _TimeAtOrBefore, compiler: SQLCompiler, **kwargs: object
) -> str:
    value, cutoff = (compiler.process(argument, **kwargs) for argument in element.clauses)
    return f"(julianday({value}) <= julianday({cutoff}))"


@compiles(_TimeAtOrBefore, "postgresql")
def _postgresql_time_at_or_before(
    element: _TimeAtOrBefore, compiler: SQLCompiler, **kwargs: object
) -> str:
    value, cutoff = (compiler.process(argument, **kwargs) for argument in element.clauses)
    return f"({value} <= {cutoff})"


def time_at_or_before(
    value: SQLColumnExpression[datetime] | SQLColumnExpression[datetime | None], cutoff: datetime
) -> ColumnElement[bool]:
    return _TimeAtOrBefore(value, literal(cutoff, ISODateTime()))


class _TimeAtOrAfter(FunctionElement[bool]):
    type = Boolean()
    inherit_cache = True


@compiles(_TimeAtOrAfter, "sqlite")
def _sqlite_time_at_or_after(
    element: _TimeAtOrAfter, compiler: SQLCompiler, **kwargs: object
) -> str:
    value, cutoff = (compiler.process(argument, **kwargs) for argument in element.clauses)
    return f"(julianday({value}) >= julianday({cutoff}))"


@compiles(_TimeAtOrAfter, "postgresql")
def _postgresql_time_at_or_after(
    element: _TimeAtOrAfter, compiler: SQLCompiler, **kwargs: object
) -> str:
    value, cutoff = (compiler.process(argument, **kwargs) for argument in element.clauses)
    return f"({value} >= {cutoff})"


def time_at_or_after(
    value: SQLColumnExpression[datetime] | SQLColumnExpression[datetime | None], cutoff: datetime
) -> ColumnElement[bool]:
    return _TimeAtOrAfter(value, literal(cutoff, ISODateTime()))


class _TimeBefore(FunctionElement[bool]):
    type = Boolean()
    inherit_cache = True


@compiles(_TimeBefore, "sqlite")
def _sqlite_time_before(element: _TimeBefore, compiler: SQLCompiler, **kwargs: object) -> str:
    value, cutoff = (compiler.process(argument, **kwargs) for argument in element.clauses)
    return f"(julianday({value}) < julianday({cutoff}))"


@compiles(_TimeBefore, "postgresql")
def _postgresql_time_before(element: _TimeBefore, compiler: SQLCompiler, **kwargs: object) -> str:
    value, cutoff = (compiler.process(argument, **kwargs) for argument in element.clauses)
    return f"({value} < {cutoff})"


def time_before(
    value: SQLColumnExpression[datetime] | SQLColumnExpression[datetime | None], cutoff: datetime
) -> ColumnElement[bool]:
    return _TimeBefore(value, literal(cutoff, ISODateTime()))
