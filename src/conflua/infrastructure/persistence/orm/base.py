from datetime import UTC, datetime

from sqlalchemy import Boolean, text
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column

from conflua.infrastructure.persistence.orm.types import ISODateTime

CREATED_AT_DEFAULT = "(strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00')"


def audit_now() -> datetime:
    return datetime.now(UTC)


class Base(DeclarativeBase):
    created_at: Mapped[datetime] = mapped_column(
        ISODateTime, server_default=text(CREATED_AT_DEFAULT)
    )
    updated_at: Mapped[datetime | None] = mapped_column(ISODateTime, onupdate=audit_now)


class SoftDelete:
    is_deleted: Mapped[bool] = mapped_column(
        Boolean(create_constraint=True), server_default=text("0")
    )
    deleted_at: Mapped[datetime | None] = mapped_column(ISODateTime)
