import json
import sqlite3
from collections.abc import Iterator
from pathlib import Path
from shutil import copyfile, copytree
from types import SimpleNamespace
from unittest.mock import Mock

import pytest
from sqlalchemy.exc import OperationalError

from conflua.bootstrap import storage
from conflua.bootstrap.config import load_settings
from conflua.infrastructure.persistence.migrations import MIGRATION_HEAD
from conflua.interfaces.cli import main as cli_main

REPO_ROOT = Path(__file__).parents[3]


class _PgDriverError(Exception):
    sqlstate = "55P03"


@pytest.fixture(autouse=True)
def clear_settings_cache() -> Iterator[None]:
    load_settings.cache_clear()
    yield
    load_settings.cache_clear()


def _copy_migration_resources(target: Path) -> None:
    (target / "config").mkdir(parents=True, exist_ok=True)
    copyfile(REPO_ROOT / "config" / "conflua.yaml", target / "config" / "conflua.yaml")
    copyfile(REPO_ROOT / "alembic.ini", target / "alembic.ini")
    copytree(REPO_ROOT / "migrations" / "sqlite", target / "migrations" / "sqlite")
    copytree(REPO_ROOT / "migrations" / "postgresql", target / "migrations" / "postgresql")


def test_cli_migrate_text_and_json_output_without_leaking_credentials(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setenv("CONFLUA_URL", "not-a-valid-url")
    runner = Mock(
        side_effect=[
            storage.DatabaseMigrationResult(backend="sqlite"),
            storage.DatabaseMigrationResult(backend="postgresql"),
            storage.DatabaseMigrationResult(backend="postgresql"),
        ]
    )
    monkeypatch.setattr(storage, "run_app_database_migration", runner)

    assert cli_main(["migrate"]) == 0
    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.strip().splitlines() == [
        "backend: sqlite",
        "status: migrated",
    ]

    assert cli_main(["migrate", "-o", "json"]) == 0
    captured = capsys.readouterr()
    assert captured.err == ""
    assert json.loads(captured.out) == {
        "requestId": None,
        "data": {"backend": "postgresql", "status": "migrated"},
    }

    assert cli_main(["-o", "json", "migrate"]) == 0
    captured = capsys.readouterr()
    assert captured.err == ""
    assert json.loads(captured.out) == {
        "requestId": None,
        "data": {"backend": "postgresql", "status": "migrated"},
    }
    assert runner.call_count == 3


def test_cli_migrate_errors_redact_database_credentials(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    resources = tmp_path / "resources"
    _copy_migration_resources(resources)
    user_root = tmp_path / "user"
    user_root.mkdir()
    monkeypatch.setattr("conflua.bootstrap.paths.resource_root", Mock(return_value=resources))
    monkeypatch.setattr("conflua.bootstrap.paths.user_data_root", Mock(return_value=user_root))
    monkeypatch.delenv("CONFLUA_PROFILE", raising=False)
    monkeypatch.setenv("CONFLUA_DATABASE__URL", "postgresql+psycopg://role:secret_cfg@host:bad/db")

    assert cli_main(["migrate", "-o", "json"]) == 2
    captured = capsys.readouterr()
    assert captured.out == ""
    assert "secret_cfg" not in captured.err
    payload = json.loads(captured.err)
    assert payload["requestId"] is None
    assert payload["error"]["code"] == "migration_config_invalid"

    monkeypatch.setenv(
        "CONFLUA_DATABASE__URL",
        "postgresql+psycopg://role:secret_pg@localhost:5432/conflua?sslpassword=secret_tls",
    )
    load_settings.cache_clear()
    monkeypatch.setattr(
        storage,
        "migrate_database",
        Mock(
            side_effect=OperationalError(
                "SELECT pg_advisory_xact_lock(1)",
                {},
                _PgDriverError("lock timeout for postgresql+psycopg://role:secret_pg@localhost"),
            )
        ),
    )

    assert cli_main(["migrate", "-o", "json"]) == 5
    captured = capsys.readouterr()
    assert captured.out == ""
    assert "secret_pg" not in captured.err
    assert "secret_tls" not in captured.err
    payload = json.loads(captured.err)
    assert payload["error"]["code"] == "migration_failed"
    assert "OperationalError" in payload["error"]["message"]
    assert "SQLSTATE 55P03" in payload["error"]["message"]

    monkeypatch.setattr(
        storage,
        "migrate_database",
        Mock(side_effect=RuntimeError("boom for secret_pg and secret_tls")),
    )
    assert cli_main(["migrate"]) == 5
    captured = capsys.readouterr()
    assert captured.out == ""
    assert "secret_pg" not in captured.err
    assert "secret_tls" not in captured.err
    assert "***" in captured.err


def test_cli_migrate_resolves_frozen_and_debug_profile_paths(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    resources = tmp_path / "resources"
    _copy_migration_resources(resources)
    (resources / ".env.debug").write_text(
        "CONFLUA_DATABASE__URL=sqlite+pysqlite:///./debug-data/debug.sqlite3\n",
        encoding="utf-8",
    )
    user_root = tmp_path / "user"
    user_root.mkdir()
    (user_root / ".env").write_text(
        "CONFLUA_DATABASE__URL=sqlite+pysqlite:///./store/frozen.sqlite3\n",
        encoding="utf-8",
    )

    monkeypatch.setattr("conflua.bootstrap.paths.resource_root", Mock(return_value=resources))
    monkeypatch.setattr("conflua.bootstrap.paths.user_data_root", Mock(return_value=user_root))
    monkeypatch.setattr(
        "conflua.infrastructure.persistence.migrations.resource_root", Mock(return_value=resources)
    )
    monkeypatch.setenv("CONFLUA_PROFILE", "debug")
    monkeypatch.delenv("CONFLUA_DATABASE__URL", raising=False)
    monkeypatch.delenv("CONFLUA_DATA__DIRECTORY", raising=False)

    assert cli_main(["migrate"]) == 0
    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.strip().splitlines() == [
        "backend: sqlite",
        "status: migrated",
    ]
    debug_db = resources / "debug-data" / "debug.sqlite3"
    assert debug_db.is_file()
    with sqlite3.connect(debug_db) as conn:
        assert conn.execute("SELECT version_num FROM alembic_version").fetchall() == [
            (MIGRATION_HEAD,)
        ]

    monkeypatch.setattr("conflua.bootstrap.paths.sys", SimpleNamespace(frozen=True))
    monkeypatch.setattr(
        "conflua.infrastructure.persistence.migrations.sys", SimpleNamespace(frozen=True)
    )
    load_settings.cache_clear()

    assert cli_main(["migrate", "-o", "json"]) == 0
    captured = capsys.readouterr()
    assert captured.err == ""
    assert json.loads(captured.out) == {
        "requestId": None,
        "data": {"backend": "sqlite", "status": "migrated"},
    }
    frozen_db = user_root / "store" / "frozen.sqlite3"
    assert frozen_db.is_file()
    with sqlite3.connect(frozen_db) as conn:
        assert conn.execute("SELECT version_num FROM alembic_version").fetchall() == [
            (MIGRATION_HEAD,)
        ]


def test_cli_migrate_rejects_invalid_postgresql_schema_and_forwards_custom_schema(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    resources = tmp_path / "resources"
    _copy_migration_resources(resources)
    user_root = tmp_path / "user"
    user_root.mkdir()
    monkeypatch.setattr("conflua.bootstrap.paths.resource_root", Mock(return_value=resources))
    monkeypatch.setattr("conflua.bootstrap.paths.user_data_root", Mock(return_value=user_root))
    monkeypatch.delenv("CONFLUA_PROFILE", raising=False)
    monkeypatch.setenv(
        "CONFLUA_DATABASE__URL",
        "postgresql+psycopg://role:secret_pw@localhost:5432/conflua",
    )
    monkeypatch.setenv("CONFLUA_DATABASE__POSTGRESQL_SCHEMA", "pg_catalog")

    assert cli_main(["migrate", "-o", "json"]) == 2
    captured = capsys.readouterr()
    assert captured.out == ""
    payload = json.loads(captured.err)
    assert payload["error"]["code"] == "migration_config_invalid"
    assert "database.postgresql_schema" in payload["error"]["message"]
    assert "secret_pw" not in captured.err

    monkeypatch.setenv("CONFLUA_DATABASE__POSTGRESQL_SCHEMA", "tenant_alpha")
    load_settings.cache_clear()
    migrate_mock = Mock(return_value=storage.DatabaseMigrationResult(backend="postgresql"))
    monkeypatch.setattr(storage, "migrate_database", migrate_mock)

    assert cli_main(["migrate", "-o", "json"]) == 0
    captured = capsys.readouterr()
    assert captured.err == ""
    assert json.loads(captured.out) == {
        "requestId": None,
        "data": {"backend": "postgresql", "status": "migrated"},
    }
    migrate_mock.assert_called_once()
    assert migrate_mock.call_args.args[0].postgresql_schema == "tenant_alpha"
