from __future__ import annotations

import json
import sqlite3

from contract.conftest import (
    EXPECTED_SQLITE_REVISION,
    EXPECTED_SQLITE_TABLES,
    RUST_SQLITE_REVISION,
    ContractTarget,
    IsolatedEnv,
)


def _assert_migrated_envelope(stdout: str) -> None:
    payload = json.loads(stdout)
    assert payload == {
        "requestId": None,
        "data": {"backend": "sqlite", "status": "migrated"},
    }


def _read_sqlite_schema_state(db_path: str) -> tuple[set[str], list[str]]:
    with sqlite3.connect(db_path) as connection:
        tables = {
            row[0]
            for row in connection.execute(
                "SELECT name FROM sqlite_master WHERE type = 'table'"
            ).fetchall()
        }
        revisions = [
            row[0]
            for row in connection.execute("SELECT version_num FROM alembic_version").fetchall()
        ]
    return tables, revisions


def test_migrate_creates_schema_and_is_idempotent(
    contract_target: ContractTarget,
    isolated_env: IsolatedEnv,
) -> None:
    first = contract_target.run(
        ["migrate", "-o", "json"], env=isolated_env.env, cwd=isolated_env.root
    )
    assert first.returncode == 0, f"stderr={first.stderr!r}"
    assert first.stderr == ""
    _assert_migrated_envelope(first.stdout)

    expected_revision = (
        RUST_SQLITE_REVISION if contract_target.is_rust else EXPECTED_SQLITE_REVISION
    )
    assert isolated_env.db_path.is_file()
    tables, revisions = _read_sqlite_schema_state(str(isolated_env.db_path))
    assert tables >= EXPECTED_SQLITE_TABLES
    assert revisions == [expected_revision]

    second = contract_target.run(
        ["-o", "json", "migrate"], env=isolated_env.env, cwd=isolated_env.root
    )
    assert second.returncode == 0, f"stderr={second.stderr!r}"
    assert second.stderr == ""
    _assert_migrated_envelope(second.stdout)

    tables_after, revisions_after = _read_sqlite_schema_state(str(isolated_env.db_path))
    assert tables_after >= EXPECTED_SQLITE_TABLES
    assert revisions_after == [expected_revision]


def test_migrate_invalid_dsn_exits_with_error_code(
    contract_target: ContractTarget,
    isolated_env: IsolatedEnv,
) -> None:
    bad_env = isolated_env.with_overrides(CONFLUA_DATABASE__URL="not-a-valid-url")
    result = contract_target.run(["migrate", "-o", "json"], env=bad_env, cwd=isolated_env.root)
    assert result.returncode in {2, 5}, (
        f"rc={result.returncode}, stdout={result.stdout!r}, stderr={result.stderr!r}"
    )
    assert result.stdout == ""
    payload = json.loads(result.stderr)
    assert payload.get("requestId") is None
    error = payload.get("error")
    assert isinstance(error, dict)
    assert isinstance(error.get("code"), str) and error["code"]
    assert isinstance(error.get("message"), str) and error["message"]
