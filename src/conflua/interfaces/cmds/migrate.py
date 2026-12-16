from __future__ import annotations

import click

from conflua.interfaces.dto import ApiResult
from conflua.interfaces.errors import ConfluaClientError


@click.command("migrate", help="执行数据库 schema 迁移（不连接 Conflua 服务）")
def migrate_command() -> ApiResult:
    from conflua.bootstrap.storage import (
        DatabaseMigrationError,
        run_app_database_migration,
    )

    try:
        result = run_app_database_migration()
    except DatabaseMigrationError as exc:
        exit_code = 2 if exc.code == "migration_config_invalid" else 5
        raise ConfluaClientError(exit_code, exc.code, str(exc)) from None
    return ApiResult(
        {"backend": result.backend, "status": result.status},
        request_id=None,
    )
