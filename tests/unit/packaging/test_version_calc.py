import json
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from types import ModuleType
from unittest.mock import Mock

import pytest


@pytest.fixture
def version_calc() -> ModuleType:
    script = Path(__file__).resolve().parents[3] / "scripts" / "version-calc.py"
    spec = spec_from_file_location("conflua_version_calc", script)
    assert spec is not None and spec.loader is not None
    module = module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


@pytest.fixture
def version_files(tmp_path: Path) -> dict[Path, bytes]:
    files = {
        tmp_path / "pyproject.toml": b'[project]\nname = "conflua"\ndynamic = ["version"]\n',
        tmp_path / "src/conflua/__init__.py": b'__version__ = "0.48.2"\n',
        tmp_path / "plugins/conflua/plugin.json": b'{"name":"conflua","version":"0.48.2"}\n',
        tmp_path / "plugins/conflua/.codex-plugin/plugin.json": (
            b'{"name":"conflua","version":"0.48.2","skills":"./skills/"}\n'
        ),
        tmp_path / "plugins/conflua/.claude-plugin/plugin.json": (
            b'{"name":"conflua","version":"0.48.2"}\n'
        ),
        tmp_path / "uv.lock": b'"original lock"\n',
    }
    for path, content in files.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
    return files


@pytest.mark.parametrize("flags", [[], ["--dry-run"]])
def test_dry_run_does_not_apply_version(
    version_calc: ModuleType, monkeypatch: pytest.MonkeyPatch, flags: list[str], tmp_path: Path
) -> None:
    apply = Mock()
    monkeypatch.setattr(version_calc, "resolve_target_dir", lambda path: path)
    monkeypatch.setattr(version_calc, "calculate_version", lambda _: "0.48.3")
    monkeypatch.setattr(version_calc, "apply_version", apply)

    assert version_calc.main([str(tmp_path), *flags]) == 0
    apply.assert_not_called()


def test_explicit_version_option_skips_git_calculation(
    version_calc: ModuleType, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    calculate = Mock()
    apply = Mock()
    monkeypatch.setattr(version_calc, "resolve_target_dir", lambda path: path)
    monkeypatch.setattr(version_calc, "calculate_version", calculate)
    monkeypatch.setattr(version_calc, "apply_version", apply)

    assert version_calc.main([str(tmp_path), "--version", "0.49.0", "--no-dry-run"]) == 0
    calculate.assert_not_called()
    apply.assert_called_once_with(tmp_path, "0.49.0")


def test_apply_updates_package_and_plugin_manifests_without_touching_pyproject_or_lock(
    version_calc: ModuleType,
    tmp_path: Path,
    version_files: dict[Path, bytes],
) -> None:
    version_calc.apply_version(tmp_path, "0.48.3")

    for path, original in version_files.items():
        if path.suffix == ".json":
            assert json.loads(path.read_bytes()) == json.loads(original) | {"version": "0.48.3"}
        elif path.name == "__init__.py":
            assert path.read_bytes() == original.replace(b"0.48.2", b"0.48.3")
        else:
            assert path.read_bytes() == original


def test_failed_write_restores_all_versions(
    version_calc: ModuleType,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    version_files: dict[Path, bytes],
) -> None:
    original_write = Path.write_bytes
    calls = 0

    def fail_second_write(self: Path, data: bytes) -> int:
        nonlocal calls
        calls += 1
        if calls == 2:
            raise OSError("disk full")
        return original_write(self, data)

    monkeypatch.setattr(Path, "write_bytes", fail_second_write)

    with pytest.raises(OSError, match="disk full"):
        version_calc.apply_version(tmp_path, "0.48.3")

    monkeypatch.undo()
    assert {path: path.read_bytes() for path in version_files} == version_files
