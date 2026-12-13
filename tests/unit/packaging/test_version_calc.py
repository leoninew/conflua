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
        tmp_path / "agent.json": (
            b'{"schemaVersion":1,"plugins":[{"name":"conflua","version":"0.48.2"}]}\n'
        ),
        tmp_path / "plugins/conflua/.antigravity-plugin/plugin.json": (
            b'{"name":"conflua","version":"0.48.2"}\n'
        ),
        tmp_path / "plugins/conflua/.codex-plugin/plugin.json": (
            b'{"name":"conflua","version":"0.48.2","skills":"./skills/"}\n'
        ),
        tmp_path / "plugins/conflua/.claude-plugin/plugin.json": (
            b'{"name":"conflua","version":"0.48.2"}\n'
        ),
        tmp_path / "mobile/android/app/build.gradle": (
            b"def hasReleaseSigning = false\n"
            b"def androidVersionName = "
            b"System.getenv('CONFLUA_ANDROID_VERSION_NAME') ?: '0.48.2'\n"
            b"def androidVersionCode = "
            b"(System.getenv('CONFLUA_ANDROID_VERSION_CODE') ?: '48002').toInteger()\n"
            b"android {}\n"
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


def test_apply_updates_package_plugin_and_android_versions_without_touching_pyproject_or_lock(
    version_calc: ModuleType,
    tmp_path: Path,
    version_files: dict[Path, bytes],
) -> None:
    version_calc.apply_version(tmp_path, "0.48.3")

    for path, original in version_files.items():
        if path.name == "agent.json":
            expected_agent = json.loads(original)
            expected_agent["plugins"][0]["version"] = "0.48.3"
            assert json.loads(path.read_bytes()) == expected_agent
        elif path.suffix == ".json":
            assert json.loads(path.read_bytes()) == json.loads(original) | {"version": "0.48.3"}
        elif path.name == "__init__.py":
            assert path.read_bytes() == original.replace(b"0.48.2", b"0.48.3")
        elif path.name == "build.gradle":
            expected = original.replace(b"'0.48.2'", b"'0.48.3'").replace(b"'48002'", b"'48003'")
            actual = path.read_bytes()
            assert actual == expected
            assert b"System.getenv('CONFLUA_ANDROID_VERSION_NAME')" in actual
            assert b"System.getenv('CONFLUA_ANDROID_VERSION_CODE')" in actual
        else:
            assert path.read_bytes() == original


@pytest.mark.parametrize(
    ("version", "expected_code"),
    [
        ("0.0.0", 1),
        ("0.0.1", 1),
        ("0.139.0", 139000),
        ("1.2.3", 1002003),
        ("2147.483.647", 2_147_483_647),
    ],
)
def test_calculate_android_version_code_matches_workflow_formula(
    version_calc: ModuleType, version: str, expected_code: int
) -> None:
    assert version_calc.calculate_android_version_code(version) == expected_code


@pytest.mark.parametrize("invalid_version", ["0.1000.0", "0.0.1000", "2147.483.648", "1.2"])
def test_calculate_android_version_code_rejects_out_of_bounds_or_invalid_versions(
    version_calc: ModuleType, invalid_version: str
) -> None:
    with pytest.raises(ValueError, match="version"):
        version_calc.calculate_android_version_code(invalid_version)


def test_apply_version_is_idempotent_and_reports_unchanged(
    version_calc: ModuleType,
    tmp_path: Path,
    version_files: dict[Path, bytes],
    capsys: pytest.CaptureFixture[str],
) -> None:
    version_calc.apply_version(tmp_path, "0.48.3")
    first_out = capsys.readouterr().out
    assert (
        "updated mobile/android/app/build.gradle -> versionName '0.48.2' -> '0.48.3', "
        "versionCode 48002 -> 48003"
    ) in first_out
    snapshot = {path: path.read_bytes() for path in version_files}

    version_calc.apply_version(tmp_path, "0.48.3")
    second_out = capsys.readouterr().out
    assert (
        "unchanged mobile/android/app/build.gradle -> versionName = '0.48.3', versionCode = 48003"
    ) in second_out
    assert {path: path.read_bytes() for path in version_files} == snapshot


def test_prepare_android_version_update_rejects_missing_or_malformed_gradle(
    version_calc: ModuleType,
    tmp_path: Path,
    version_files: dict[Path, bytes],
) -> None:
    gradle_path = tmp_path / "mobile/android/app/build.gradle"
    gradle_path.unlink()
    with pytest.raises(RuntimeError, match="no Android Gradle file"):
        version_calc.apply_version(tmp_path, "0.48.3")

    gradle_path.write_bytes(b"android {}\n")
    with pytest.raises(RuntimeError, match="androidVersionName"):
        version_calc.apply_version(tmp_path, "0.48.3")

    gradle_path.write_bytes(
        b"def androidVersionName = System.getenv('CONFLUA_ANDROID_VERSION_NAME') ?: '0.48.2'\n"
    )
    with pytest.raises(RuntimeError, match="androidVersionCode"):
        version_calc.apply_version(tmp_path, "0.48.3")

    duplicate = version_files[gradle_path] + version_files[gradle_path]
    gradle_path.write_bytes(duplicate)
    with pytest.raises(RuntimeError, match="androidVersionName"):
        version_calc.apply_version(tmp_path, "0.48.3")


@pytest.mark.parametrize("fail_on_call", [2, 5])
def test_failed_write_restores_all_versions(
    version_calc: ModuleType,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    version_files: dict[Path, bytes],
    fail_on_call: int,
) -> None:
    original_write = Path.write_bytes
    calls = 0

    def fail_selected_write(self: Path, data: bytes) -> int:
        nonlocal calls
        calls += 1
        if calls == fail_on_call:
            raise OSError("disk full")
        return original_write(self, data)

    monkeypatch.setattr(Path, "write_bytes", fail_selected_write)

    with pytest.raises(OSError, match="disk full"):
        version_calc.apply_version(tmp_path, "0.48.3")

    monkeypatch.undo()
    assert {path: path.read_bytes() for path in version_files} == version_files
