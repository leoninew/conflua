from __future__ import annotations

from contract.conftest import EXPECTED_VERSION, ContractTarget, IsolatedEnv


def test_cli_version_exits_zero_and_reports_current_version(
    contract_target: ContractTarget,
    isolated_env: IsolatedEnv,
) -> None:
    result = contract_target.run(["--version"], env=isolated_env.env, cwd=isolated_env.root)
    assert result.returncode == 0, f"stderr={result.stderr!r}"
    assert "conflua" in result.stdout.lower()
    assert EXPECTED_VERSION in result.stdout
    assert result.stderr == ""
