from datetime import UTC, datetime

from sqlalchemy import Boolean, false
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column

from conflua.infrastructure.persistence.orm.expressions import AuditTimestamp
from conflua.infrastructure.persistence.orm.types import ISODateTime


def audit_now() -> datetime:
    return datetime.now(UTC)


class Base(DeclarativeBase):
    created_at: Mapped[datetime] = mapped_column(ISODateTime, server_default=AuditTimestamp())
    updated_at: Mapped[datetime | None] = mapped_column(ISODateTime, onupdate=audit_now)


class SoftDelete:
    is_deleted: Mapped[bool] = mapped_column(
        Boolean(create_constraint=True), server_default=false()
    )
    deleted_at: Mapped[datetime | None] = mapped_column(ISODateTime)
