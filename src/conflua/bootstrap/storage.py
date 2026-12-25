from __future__ import annotations

import logging
from dataclasses import dataclass
from pathlib import Path
from urllib.parse import quote

from sqlalchemy.engine import URL
from sqlalchemy.exc import SQLAlchemyError

from conflua.bootstrap.paths import load_app_settings
from conflua.bootstrap.settings import DatabaseSettings
from conflua.infrastructure.persistence.dependencies import (
    Database,
    migrate_database_from_url,
    open_database_from_url,
)

logger = logging.getLogger(__name__)
_SENSITIVE_QUERY_KEYS = frozenset({"password", "sslpassword", "sslkey", "oauth_client_secret"})


@dataclass(frozen=True)
class DatabaseMigrationResult:
    backend: str
    status: str = "migrated"


class DatabaseMigrationError(RuntimeError):
    def __init__(self, code: str, message: str) -> None:
        super().__init__(message)
        self.code = code


def _redact_database_secrets(message: str, settings: DatabaseSettings | None) -> str:
    if settings is None:
        return message
    redacted = message
    raw_url = settings.url.get_secret_value()
    secrets: list[str] = []
    if raw_url:
        secrets.append(raw_url)
    try:
        parsed: URL | None = settings.sqlalchemy_url()
    except ValueError:
        parsed = None
    if parsed is not None:
        if parsed.password:
            secrets.append(parsed.password)
            encoded = quote(parsed.password, safe="")
            if encoded != parsed.password:
                secrets.append(encoded)
        for key in _SENSITIVE_QUERY_KEYS:
            value = parsed.query.get(key)
            values = value if isinstance(value, tuple) else (value,) if value is not None else ()
            for item in values:
                if item:
                    secrets.append(item)
                    encoded = quote(item, safe="")
                    if encoded != item:
                        secrets.append(encoded)
    for secret in sorted(set(secrets), key=len, reverse=True):
        redacted = redacted.replace(secret, "***")
    return redacted


def open_database(settings: DatabaseSettings) -> Database:
    return open_database_from_url(
        settings.sqlalchemy_url(),
        auto_migrate=settings.auto_migrate,
        sqlite_busy_timeout_ms=settings.sqlite_busy_timeout_ms,
        postgresql_lock_timeout_seconds=settings.postgresql_lock_timeout_seconds,
        postgresql_statement_timeout_seconds=settings.postgresql_statement_timeout_seconds,
        postgresql_idle_in_transaction_timeout_seconds=(
            settings.postgresql_idle_in_transaction_timeout_seconds
        ),
        postgresql_schema=settings.postgresql_schema,
        connect_timeout=settings.connect_timeout,
        pool_recycle_seconds=settings.pool_recycle_seconds,
    )


def migrate_database(settings: DatabaseSettings) -> DatabaseMigrationResult:
    url = settings.sqlalchemy_url()
    backend = url.get_backend_name()
    logger.info("Database migration started backend=%s", backend)
    migrate_database_from_url(
        url,
        sqlite_busy_timeout_ms=settings.sqlite_busy_timeout_ms,
        postgresql_lock_timeout_seconds=settings.postgresql_lock_timeout_seconds,
        postgresql_idle_in_transaction_timeout_seconds=(
            settings.postgresql_idle_in_transaction_timeout_seconds
        ),
        postgresql_schema=settings.postgresql_schema,
        connect_timeout=settings.connect_timeout,
        pool_recycle_seconds=settings.pool_recycle_seconds,
    )
    logger.info("Database migration completed backend=%s", backend)
    return DatabaseMigrationResult(backend=backend)


def run_app_database_migration(
    *, user_root: Path | None = None, resources: Path | None = None
) -> DatabaseMigrationResult:
    try:
        settings = load_app_settings(user_root=user_root, resources=resources).database
    except (FileNotFoundError, ValueError) as exc:
        raise DatabaseMigrationError("migration_config_invalid", str(exc)) from None
    try:
        return migrate_database(settings)
    except SQLAlchemyError as exc:
        reason = type(exc).__name__
        sqlstate = getattr(getattr(exc, "orig", None), "sqlstate", None)
        detail = f"{reason}, SQLSTATE {sqlstate}" if sqlstate else reason
        raise DatabaseMigrationError(
            "migration_failed",
            f"Database migration failed ({detail}).",
        ) from None
    except Exception as exc:
        safe_message = _redact_database_secrets(str(exc), settings)
        if not safe_message:
            safe_message = f"Database migration failed ({type(exc).__name__})."
        raise DatabaseMigrationError("migration_failed", safe_message) from None
