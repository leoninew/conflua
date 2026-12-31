from __future__ import annotations

import hashlib
import json
import stat
import subprocess
import sys
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from types import ModuleType
from typing import Any

import pytest


@pytest.fixture
def install_cli() -> ModuleType:
    script = Path(__file__).resolve().parents[3] / "scripts" / "install_cli.py"
    spec = spec_from_file_location("conflua_install_cli", script)
    assert spec is not None and spec.loader is not None
    module = module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def _write_rust_repo(tmp_path: Path, *, version: str = "0.251.0") -> Path:
    repo = tmp_path / "repo"
    (repo / "crates" / "conflua-cli" / "src").mkdir(parents=True)
    (repo / "migrations" / "sqlite" / "sql" / "0001_baseline").mkdir(parents=True)
    (repo / "Cargo.toml").write_text(
        f'[workspace]\nmembers = ["crates/conflua-cli"]\n\n'
        f'[workspace.package]\nversion = "{version}"\nedition = "2021"\n',
        encoding="utf-8",
    )
    (repo / "Cargo.lock").write_text("version = 4\n", encoding="utf-8")
    (repo / "crates" / "conflua-cli" / "Cargo.toml").write_text(
        '[package]\nname = "conflua-cli"\nversion.workspace = true\n',
        encoding="utf-8",
    )
    (repo / "crates" / "conflua-cli" / "src" / "main.rs").write_text(
        "fn main() {}\n",
        encoding="utf-8",
    )
    (repo / "migrations" / "sqlite" / "sql" / "0001_baseline" / "01_schema.up.sql").write_text(
        "CREATE TABLE t (id TEXT PRIMARY KEY);\n",
        encoding="utf-8",
    )
    return repo


def _binary_name() -> str:
    return "conflua-cli.exe" if sys.platform == "win32" else "conflua-cli"


def _installed_name() -> str:
    return "conflua.exe" if sys.platform == "win32" else "conflua"


def _make_fake_runner(
    repo: Path,
    *,
    uv_tool_dir: Path | None = None,
    uv_bin_dir: Path | None = None,
    legacy_uv_installed: bool = False,
    cargo_returncode: int = 0,
    payload: bytes = b"rust-cli-v1",
) -> tuple[Any, list[list[str]]]:
    calls: list[list[str]] = []
    if legacy_uv_installed and uv_tool_dir is not None:
        tool_env = uv_tool_dir / "conflua"
        tool_env.mkdir(parents=True, exist_ok=True)
        (tool_env / "uv-receipt.toml").write_text("", encoding="utf-8")

    def fake_run(command: list[str], **kwargs: Any) -> subprocess.CompletedProcess[str]:
        calls.append(list(command))
        if command == ["uv", "tool", "dir", "--bin"]:
            if uv_bin_dir is None:
                return subprocess.CompletedProcess(command, 1, stdout="", stderr="no uv")
            return subprocess.CompletedProcess(command, 0, stdout=f"{uv_bin_dir}\n", stderr="")
        if command == ["uv", "tool", "dir"]:
            if uv_tool_dir is None:
                return subprocess.CompletedProcess(command, 1, stdout="", stderr="no uv")
            return subprocess.CompletedProcess(command, 0, stdout=f"{uv_tool_dir}\n", stderr="")
        if command == ["cargo", "build", "--release", "-p", "conflua-cli", "--locked"]:
            if cargo_returncode == 0:
                out = repo / "target" / "release" / _binary_name()
                out.parent.mkdir(parents=True, exist_ok=True)
                out.write_bytes(payload)
            return subprocess.CompletedProcess(command, cargo_returncode, stdout="", stderr="")
        if command == ["uv", "tool", "uninstall", "conflua"]:
            if uv_tool_dir is not None and (uv_tool_dir / "conflua").exists():
                for child in (uv_tool_dir / "conflua").iterdir():
                    child.unlink()
                (uv_tool_dir / "conflua").rmdir()
            return subprocess.CompletedProcess(command, 0, stdout="", stderr="")
        raise AssertionError(f"unexpected subprocess command: {command}")

    return fake_run, calls


def test_resolve_install_dir_priority(install_cli: ModuleType, tmp_path: Path) -> None:
    repo = _write_rust_repo(tmp_path)
    explicit = tmp_path / "explicit-bin"
    env_dir = tmp_path / "env-bin"
    uv_bin = tmp_path / "uv-bin"
    cargo_home = tmp_path / "cargo-home"
    home = tmp_path / "home"

    fake_uv, _ = _make_fake_runner(repo, uv_bin_dir=uv_bin)
    env = {
        "CONFLUA_INSTALL_DIR": str(env_dir),
        "CARGO_HOME": str(cargo_home),
        "HOME": str(home),
        "USERPROFILE": str(home),
    }

    assert (
        install_cli.resolve_install_dir(
            repo,
            explicit_dir=explicit,
            env=env,
            run_subprocess=fake_uv,
            find_command=lambda name: "/usr/bin/uv" if name == "uv" else None,
        )
        == explicit.resolve()
    )
    assert (
        install_cli.resolve_install_dir(
            repo,
            env=env,
            run_subprocess=fake_uv,
            find_command=lambda name: "/usr/bin/uv" if name == "uv" else None,
        )
        == env_dir.resolve()
    )
    env_no_override = {"CARGO_HOME": str(cargo_home), "HOME": str(home), "USERPROFILE": str(home)}
    assert (
        install_cli.resolve_install_dir(
            repo,
            env=env_no_override,
            run_subprocess=fake_uv,
            find_command=lambda name: "/usr/bin/uv" if name == "uv" else None,
        )
        == uv_bin.resolve()
    )
    assert (
        install_cli.resolve_install_dir(
            repo,
            env=env_no_override,
            run_subprocess=fake_uv,
            find_command=lambda _name: None,
        )
        == (cargo_home / "bin").resolve()
    )
    assert (
        install_cli.resolve_install_dir(
            repo,
            env={"HOME": str(home), "USERPROFILE": str(home)},
            run_subprocess=fake_uv,
            find_command=lambda _name: None,
        )
        == (home / ".cargo" / "bin").resolve()
    )


def test_install_builds_removes_legacy_uv_skips_unchanged_and_honors_force(
    install_cli: ModuleType, tmp_path: Path
) -> None:
    repo = _write_rust_repo(tmp_path)
    uv_tool_dir = tmp_path / "uv-tools"
    uv_bin_dir = tmp_path / "local-bin"
    fake_run, calls = _make_fake_runner(
        repo,
        uv_tool_dir=uv_tool_dir,
        uv_bin_dir=uv_bin_dir,
        legacy_uv_installed=True,
        payload=b"rust-cli-binary-1",
    )

    rc = install_cli.main(
        [],
        repo_root=repo,
        env={"HOME": str(tmp_path / "home")},
        run_subprocess=fake_run,
        find_command=lambda name: "/usr/bin/uv" if name == "uv" else None,
    )
    assert rc == 0
    installed = uv_bin_dir / _installed_name()
    receipt_path = uv_bin_dir / ".conflua-cli-receipt.json"
    assert installed.read_bytes() == b"rust-cli-binary-1"
    if sys.platform != "win32":
        assert stat.S_IMODE(installed.stat().st_mode) & 0o111
    receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
    assert receipt["kind"] == "conflua-rust-cli"
    assert receipt["version"] == "0.251.0"
    assert receipt["binary_sha256"] == hashlib.sha256(b"rust-cli-binary-1").hexdigest()
    assert not (uv_tool_dir / "conflua").exists()
    cargo_idx = calls.index(["cargo", "build", "--release", "-p", "conflua-cli", "--locked"])
    uv_uninstall_idx = calls.index(["uv", "tool", "uninstall", "conflua"])
    assert cargo_idx < uv_uninstall_idx

    # Repeat run skips rebuild when fingerprint and receipt match.
    calls.clear()
    rc_skip = install_cli.main(
        [],
        repo_root=repo,
        env={"HOME": str(tmp_path / "home")},
        run_subprocess=fake_run,
        find_command=lambda name: "/usr/bin/uv" if name == "uv" else None,
    )
    assert rc_skip == 0
    assert ["cargo", "build", "--release", "-p", "conflua-cli", "--locked"] not in calls

    # --force rebuilds even when fingerprint is unchanged.
    calls.clear()
    rc_force = install_cli.main(
        ["--force"],
        repo_root=repo,
        env={"HOME": str(tmp_path / "home")},
        run_subprocess=fake_run,
        find_command=lambda name: "/usr/bin/uv" if name == "uv" else None,
    )
    assert rc_force == 0
    assert ["cargo", "build", "--release", "-p", "conflua-cli", "--locked"] in calls

    # Modifying a SQL migration embedded via include_str! invalidates the fingerprint.
    calls.clear()
    sql_path = repo / "migrations" / "sqlite" / "sql" / "0001_baseline" / "01_schema.up.sql"
    sql_path.write_text("CREATE TABLE t (id TEXT PRIMARY KEY, name TEXT);\n", encoding="utf-8")
    rc_changed = install_cli.main(
        [],
        repo_root=repo,
        env={"HOME": str(tmp_path / "home")},
        run_subprocess=fake_run,
        find_command=lambda name: "/usr/bin/uv" if name == "uv" else None,
    )
    assert rc_changed == 0
    assert ["cargo", "build", "--release", "-p", "conflua-cli", "--locked"] in calls


def test_build_failure_does_not_uninstall_legacy_uv_tool(
    install_cli: ModuleType, tmp_path: Path
) -> None:
    repo = _write_rust_repo(tmp_path)
    uv_tool_dir = tmp_path / "uv-tools"
    uv_bin_dir = tmp_path / "local-bin"
    fake_run, calls = _make_fake_runner(
        repo,
        uv_tool_dir=uv_tool_dir,
        uv_bin_dir=uv_bin_dir,
        legacy_uv_installed=True,
        cargo_returncode=101,
    )

    rc = install_cli.main(
        [],
        repo_root=repo,
        env={"HOME": str(tmp_path / "home")},
        run_subprocess=fake_run,
        find_command=lambda name: "/usr/bin/uv" if name == "uv" else None,
    )
    assert rc == 101
    assert ["uv", "tool", "uninstall", "conflua"] not in calls
    assert (uv_tool_dir / "conflua" / "uv-receipt.toml").is_file()


def test_isolated_install_dir_preserves_legacy_uv_unless_requested(
    install_cli: ModuleType, tmp_path: Path
) -> None:
    repo = _write_rust_repo(tmp_path)
    uv_tool_dir = tmp_path / "uv-tools"
    uv_bin_dir = tmp_path / "local-bin"
    isolated_dir = tmp_path / "isolated-bin"
    fake_run, calls = _make_fake_runner(
        repo,
        uv_tool_dir=uv_tool_dir,
        uv_bin_dir=uv_bin_dir,
        legacy_uv_installed=True,
    )

    rc = install_cli.main(
        ["--install-dir", str(isolated_dir)],
        repo_root=repo,
        env={"HOME": str(tmp_path / "home")},
        run_subprocess=fake_run,
        find_command=lambda name: "/usr/bin/uv" if name == "uv" else None,
    )
    assert rc == 0
    assert (isolated_dir / _installed_name()).is_file()
    assert ["uv", "tool", "uninstall", "conflua"] not in calls
    assert (uv_tool_dir / "conflua" / "uv-receipt.toml").is_file()

    # Explicit --cleanup-legacy-uv cleans up the legacy tool even with --install-dir.
    calls.clear()
    rc_cleanup = install_cli.main(
        ["--install-dir", str(isolated_dir), "--cleanup-legacy-uv"],
        repo_root=repo,
        env={"HOME": str(tmp_path / "home")},
        run_subprocess=fake_run,
        find_command=lambda name: "/usr/bin/uv" if name == "uv" else None,
    )
    assert rc_cleanup == 0
    assert ["uv", "tool", "uninstall", "conflua"] in calls
    assert not (uv_tool_dir / "conflua").exists()
