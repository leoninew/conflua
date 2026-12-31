import json
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from types import ModuleType
from unittest.mock import Mock

import pytest


@pytest.fixture
def version_calc() -> ModuleType:
    script = Path(__file__).resolve().parents[3] / "scripts" / "version_calc.py"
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
        tmp_path / "desktop/tauri.conf.json": (
            b'{\n  "productName": "Conflua",\n  "version": "0.48.2",\n'
            b'  "identifier": "io.github.leoninew.conflua"\n}\n'
        ),
        tmp_path / "desktop/Cargo.toml": (
            b"[package]\n"
            b'name = "conflua-desktop"\n'
            b'version = "0.48.2"\n'
            b'edition = "2021"\n\n'
            b"[dependencies]\n"
            b'serde = { version = "1", features = ["derive"] }\n'
            b'url = "2"\n'
        ),
        tmp_path / "Cargo.toml": (
            b"[workspace]\n"
            b'members = ["desktop", "crates/conflua-cli"]\n\n'
            b"[workspace.package]\n"
            b'version = "0.48.2"\n'
            b'edition = "2021"\n'
        ),
        tmp_path / "Cargo.lock": (
            b"version = 4\n\n"
            b"[[package]]\n"
            b'name = "adler2"\n'
            b'version = "2.0.1"\n\n'
            b"[[package]]\n"
            b'name = "conflua-desktop"\n'
            b'version = "0.48.2"\n'
            b'dependencies = [\n "serde",\n]\n\n'
            b"[[package]]\n"
            b'name = "conflua-cli"\n'
            b'version = "0.48.2"\n\n'
            b"[[package]]\n"
            b'name = "serde"\n'
            b'version = "1.0.219"\n'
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
        elif path.name == "Cargo.toml":
            expected = original.replace(b'version = "0.48.2"', b'version = "0.48.3"')
            assert path.read_bytes() == expected
        elif path.name == "Cargo.lock":
            expected = original.replace(
                b'name = "conflua-desktop"\nversion = "0.48.2"',
                b'name = "conflua-desktop"\nversion = "0.48.3"',
            ).replace(
                b'name = "conflua-cli"\nversion = "0.48.2"',
                b'name = "conflua-cli"\nversion = "0.48.3"',
            )
            assert path.read_bytes() == expected
            assert b'name = "adler2"\nversion = "2.0.1"' in path.read_bytes()
            assert b'name = "serde"\nversion = "1.0.219"' in path.read_bytes()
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
    assert "unchanged desktop/tauri.conf.json -> version = '0.48.3'" in second_out
    assert "unchanged desktop/Cargo.toml -> version = '0.48.3'" in second_out
    assert "unchanged Cargo.toml -> version = '0.48.3'" in second_out
    assert "unchanged Cargo.lock -> version = '0.48.3'" in second_out
    assert {path: path.read_bytes() for path in version_files} == snapshot


def test_prepare_desktop_version_updates_reject_missing_or_malformed_files(
    version_calc: ModuleType,
    tmp_path: Path,
    version_files: dict[Path, bytes],
) -> None:
    tauri_conf = tmp_path / "desktop/tauri.conf.json"
    tauri_conf.unlink()
    with pytest.raises(RuntimeError, match="no Tauri config file"):
        version_calc.apply_version(tmp_path, "0.48.3")
    tauri_conf.write_bytes(b'{"productName": "Conflua"}\n')
    with pytest.raises(ValueError, match="static version"):
        version_calc.apply_version(tmp_path, "0.48.3")
    tauri_conf.write_bytes(version_files[tauri_conf])

    cargo_toml = tmp_path / "desktop/Cargo.toml"
    cargo_toml.write_bytes(b'[dependencies]\nserde = "1"\n')
    with pytest.raises(RuntimeError, match=r"\[package\] section"):
        version_calc.apply_version(tmp_path, "0.48.3")
    cargo_toml.write_bytes(b'[package]\nname = "conflua-desktop"\n[dependencies]\n')
    with pytest.raises(RuntimeError, match=r"\[package\] version"):
        version_calc.apply_version(tmp_path, "0.48.3")
    cargo_toml.write_bytes(version_files[cargo_toml])

    cargo_lock = tmp_path / "Cargo.lock"
    cargo_lock.write_bytes(b'[[package]]\nname = "other"\nversion = "1.0.0"\n')
    with pytest.raises(RuntimeError, match="conflua-desktop"):
        version_calc.apply_version(tmp_path, "0.48.3")
    duplicate = version_files[cargo_lock] + (
        b'\n[[package]]\nname = "conflua-desktop"\nversion = "0.48.2"\n'
    )
    cargo_lock.write_bytes(duplicate)
    with pytest.raises(RuntimeError, match="expected one"):
        version_calc.apply_version(tmp_path, "0.48.3")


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


@pytest.mark.parametrize("fail_on_call", [2, 5, 9])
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


def test_apply_version_works_without_python_package_and_preserves_workspace_inheritance(
    version_calc: ModuleType,
    tmp_path: Path,
    version_files: dict[Path, bytes],
    capsys: pytest.CaptureFixture[str],
) -> None:
    (tmp_path / "src/conflua/__init__.py").unlink()
    (tmp_path / "pyproject.toml").unlink()
    desktop_cargo = tmp_path / "desktop/Cargo.toml"
    workspace_cargo_content = (
        b'[package]\nname = "conflua-desktop"\nversion.workspace = true\nedition = "2021"\n'
    )
    desktop_cargo.write_bytes(workspace_cargo_content)

    version_calc.apply_version(tmp_path, "0.49.0")
    out = capsys.readouterr().out
    assert "updated Cargo.toml -> version '0.48.2' -> '0.49.0'" in out
    assert "unchanged desktop/Cargo.toml -> version.workspace = true (inherits '0.49.0')" in out
    assert desktop_cargo.read_bytes() == workspace_cargo_content
    assert b'version = "0.49.0"' in (tmp_path / "Cargo.toml").read_bytes()
    assert b'name = "conflua-desktop"\nversion = "0.49.0"' in (tmp_path / "Cargo.lock").read_bytes()
    assert not (tmp_path / "src/conflua/__init__.py").exists()


def test_resolve_target_dir_requires_cargo_toml_not_pyproject(
    version_calc: ModuleType, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = tmp_path / "repo"
    repo.mkdir()
    monkeypatch.setattr(
        version_calc.subprocess,
        "run",
        lambda *a, **kw: type("Proc", (), {"stdout": f"{repo}\n"})(),
    )
    with pytest.raises(RuntimeError, match="no Cargo.toml"):
        version_calc.resolve_target_dir(repo)

    (repo / "Cargo.toml").write_text('[workspace.package]\nversion = "0.1.0"\n', encoding="utf-8")
    assert version_calc.resolve_target_dir(repo) == repo.resolve()
