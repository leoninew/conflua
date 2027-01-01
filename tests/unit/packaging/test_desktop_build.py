import asyncio
import json
import plistlib
import shutil
import struct
import subprocess
import sys
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from types import ModuleType
from unittest.mock import AsyncMock, Mock
from zipfile import ZipFile

import pytest
from pytest import MonkeyPatch


@pytest.fixture(scope="module")
def binary() -> ModuleType:
    script = Path(__file__).resolve().parents[3] / "scripts" / "desktop_build.py"
    spec = spec_from_file_location("conflua_desktop_build", script)
    assert spec is not None and spec.loader is not None
    module = module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


@pytest.mark.parametrize(
    ("system", "machine", "expected"),
    [
        ("win32", "AMD64", ("windows", "x64")),
        ("win32", "x86_64", ("windows", "x64")),
        ("darwin", "x86_64", ("macos", "amd64")),
        ("darwin", "arm64", ("macos", "arm64")),
    ],
)
def test_package_target(
    binary: ModuleType,
    monkeypatch: MonkeyPatch,
    system: str,
    machine: str,
    expected: tuple[str, str],
) -> None:
    monkeypatch.setattr(binary.sys, "platform", system)
    monkeypatch.setattr(binary.platform, "machine", lambda: machine)

    assert binary.package_target() == expected


@pytest.mark.parametrize(("system", "machine"), [("linux", "x86_64"), ("win32", "ARM64")])
def test_package_target_rejects_unsupported_platforms(
    binary: ModuleType, monkeypatch: MonkeyPatch, system: str, machine: str
) -> None:
    monkeypatch.setattr(binary.sys, "platform", system)
    monkeypatch.setattr(binary.platform, "machine", lambda: machine)

    with pytest.raises(ValueError, match="Unsupported desktop build platform"):
        binary.package_target()


def create_plugin_manifests(plugin: Path, version: str) -> None:
    for relative in (
        ".antigravity-plugin/plugin.json",
        ".codex-plugin/plugin.json",
        ".claude-plugin/plugin.json",
    ):
        manifest = plugin / relative
        manifest.parent.mkdir(parents=True, exist_ok=True)
        manifest.write_text(json.dumps({"name": "conflua", "version": version}), encoding="utf-8")


def create_marketplace(resources: Path, source: dict[str, str]) -> None:
    marketplace = resources / ".agents" / "plugins" / "marketplace.json"
    marketplace.parent.mkdir(parents=True, exist_ok=True)
    marketplace.write_text(
        json.dumps({"name": "conflua-local", "plugins": [{"name": "conflua", "source": source}]}),
        encoding="utf-8",
    )


def create_package(root: Path, system: str, version: str = "0.48.2") -> Path:
    is_macos = system == "macos"
    package = root / ("Conflua.app" if is_macos else "conflua")
    runtime = (
        package / "Contents" / "Resources" / "backend" / "_internal"
        if is_macos
        else package / "_internal"
    )
    icon = "conflua-macos.png" if is_macos else "conflua.ico"
    for relative in (
        f"resources/assets/{icon}",
        "resources/config/conflua.yaml",
        "resources/web/dist/index.html",
        "resources/web/dist/conflua.png",
        "resources/plugins/conflua/.claude-plugin/mcp.json",
        "resources/plugins/conflua/.codex-plugin/mcp.json",
    ):
        target = runtime / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.touch()
    source_skills = Path(__file__).resolve().parents[3] / "plugins" / "conflua" / "skills"
    shutil.copytree(source_skills, runtime / "resources/plugins/conflua/skills")
    create_plugin_manifests(runtime / "resources/plugins/conflua", version)
    create_marketplace(runtime / "resources", {"source": "local", "path": "./plugins/conflua"})
    marketplace = runtime / "resources/.claude-plugin/marketplace.json"
    marketplace.parent.mkdir()
    marketplace.write_text(
        json.dumps(
            {
                "name": "conflua-local",
                "owner": {"name": "Conflua contributors"},
                "plugins": [{"name": "conflua", "source": "./plugins/conflua"}],
            }
        ),
        encoding="utf-8",
    )
    executables = package / "Contents" / "MacOS" if is_macos else package
    executables.mkdir(parents=True, exist_ok=True)
    executable = executables / ("conflua" if is_macos else "conflua.exe")
    executable.touch()
    executable.chmod(0o755)
    if not is_macos:
        write_pe(executable, 2)
        write_pe(executables / "conflua-cli.exe", 3)
    if is_macos:
        backend_cli = package / "Contents" / "Resources" / "backend" / "conflua-cli"
        backend_cli.parent.mkdir(parents=True, exist_ok=True)
        backend_cli.write_bytes(b"macho-sidecar")
        backend_cli.chmod(0o755)
        resources = package / "Contents" / "Resources"
        resources.mkdir(exist_ok=True)
        (resources / "conflua-macos.icns").touch()
        with (package / "Contents" / "Info.plist").open("wb") as output:
            plistlib.dump(
                {
                    "CFBundleExecutable": "conflua",
                    "CFBundleIdentifier": "io.github.leoninew.conflua",
                    "CFBundleShortVersionString": version,
                    "CFBundleVersion": version,
                    "CFBundleIconFile": "conflua-macos.icns",
                    "LSBackgroundOnly": False,
                },
                output,
            )
    return package


def write_pe(path: Path, subsystem: int, magic: int = 0x20B) -> None:
    data = bytearray(128 + 24 + 240)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 60, 128)
    data[128:132] = b"PE\0\0"
    struct.pack_into("<H", data, 128 + 20, 240)
    struct.pack_into("<H", data, 128 + 24, magic)
    struct.pack_into("<H", data, 128 + 24 + 68, subsystem)
    path.write_bytes(data)


@pytest.mark.parametrize(
    ("system", "architecture", "machine"),
    [("macos", "amd64", "x86_64"), ("macos", "arm64", "arm64"), ("windows", "x64", "")],
)
def test_validate_package(
    binary: ModuleType,
    tmp_path: Path,
    monkeypatch: MonkeyPatch,
    system: str,
    architecture: str,
    machine: str,
) -> None:
    package = create_package(tmp_path, system)
    inspect_arch = Mock(return_value=f"{machine}\n")
    monkeypatch.setattr(binary.subprocess, "check_output", inspect_arch)
    verify_sig = Mock()
    monkeypatch.setattr(binary, "verify_macos_code_signature", verify_sig)
    verify_openssl = Mock()
    monkeypatch.setattr(binary, "verify_macos_no_openssl_linkage", verify_openssl)

    executable = binary.validate_package(package, system, architecture, "0.48.2")

    assert executable.name == ("conflua" if system == "macos" else "conflua.exe")
    assert inspect_arch.call_count == (2 if system == "macos" else 0)
    assert verify_sig.call_count == (1 if system == "macos" else 0)
    assert verify_openssl.call_count == (2 if system == "macos" else 0)


@pytest.mark.parametrize("extra", ["conflua.com", "conflua-gui.exe", "extra.com"])
def test_validate_package_rejects_unexpected_windows_binaries(
    binary: ModuleType, tmp_path: Path, extra: str
) -> None:
    package = create_package(tmp_path, "windows")
    (package / extra).touch()

    with pytest.raises(ValueError, match="Unexpected desktop executables"):
        binary.validate_package(package, "windows", "x64", "0.48.2")


def test_validate_package_requires_windows_cli_entry(binary: ModuleType, tmp_path: Path) -> None:
    package = create_package(tmp_path, "windows")
    (package / "conflua-cli.exe").unlink()

    with pytest.raises(FileNotFoundError, match="conflua-cli.exe"):
        binary.validate_package(package, "windows", "x64", "0.48.2")


@pytest.mark.parametrize(("relative", "wrong"), [("conflua.exe", 3), ("conflua-cli.exe", 2)])
def test_validate_package_rejects_wrong_subsystem(
    binary: ModuleType, tmp_path: Path, relative: str, wrong: int
) -> None:
    package = create_package(tmp_path, "windows")
    write_pe(package / relative, wrong, magic=0x10B)
    with pytest.raises(ValueError, match="Expected PE subsystem"):
        binary.validate_package(package, "windows", "x64", "0.48.2")


@pytest.mark.parametrize("legacy_name", ["mcp_config.json", ".mcp.json", "plugin.json"])
def test_validate_package_rejects_legacy_mcp(
    binary: ModuleType, tmp_path: Path, legacy_name: str
) -> None:
    package = create_package(tmp_path, "windows")
    (package / "_internal/resources/plugins/conflua" / legacy_name).touch()
    with pytest.raises(ValueError, match=legacy_name.replace(".", r"\.")):
        binary.validate_package(package, "windows", "x64", "0.48.2")


@pytest.mark.parametrize(
    ("system", "artifact"),
    [
        ("windows", "mypy"),
        ("windows", "ast_serialize"),
        ("windows", "setuptools"),
        ("windows", "Pygments-2.21.0.dist-info"),
        ("macos", "mypy"),
        ("macos", "ast-serialize-0.13.1.dist-info"),
    ],
)
def test_validate_package_rejects_leaked_dev_artifacts(
    binary: ModuleType,
    tmp_path: Path,
    monkeypatch: MonkeyPatch,
    system: str,
    artifact: str,
) -> None:
    package = create_package(tmp_path, system)
    runtime = (
        package / "Contents/Resources/backend/_internal"
        if system == "macos"
        else package / "_internal"
    )
    (runtime / artifact).mkdir()
    monkeypatch.setattr(binary.subprocess, "check_output", Mock(return_value="arm64\n"))

    with pytest.raises(ValueError, match="Unexpected dev-only artifacts"):
        binary.validate_package(package, system, "arm64" if system == "macos" else "x64", "0.48.2")


def test_validate_package_rejects_second_macos_executable(
    binary: ModuleType, tmp_path: Path
) -> None:
    package = create_package(tmp_path, "macos")
    (package / "Contents/MacOS/conflua-gui").touch()

    with pytest.raises(ValueError, match="Unexpected desktop executables"):
        binary.validate_package(package, "macos", "amd64", "0.48.2")


def test_validate_package_rejects_wrong_macos_architecture(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    package = create_package(tmp_path, "macos")
    monkeypatch.setattr(binary.subprocess, "check_output", Mock(return_value="arm64\n"))

    with pytest.raises(ValueError, match="Expected x86_64, got arm64"):
        binary.validate_package(package, "macos", "amd64", "0.48.2")


def test_validate_package_rejects_missing_resources(binary: ModuleType, tmp_path: Path) -> None:
    package = create_package(tmp_path, "windows")
    (package / "_internal" / "resources" / "web" / "dist" / "index.html").unlink()

    with pytest.raises(FileNotFoundError, match="resources/web/dist/index.html"):
        binary.validate_package(package, "windows", "x64", "0.48.2")


@pytest.mark.parametrize(
    "relative",
    [
        "plugins/conflua/.claude-plugin/mcp.json",
        "plugins/conflua/.codex-plugin/mcp.json",
        "plugins/conflua/skills/conflua/SKILL.md",
        "plugins/conflua/skills/check/SKILL.md",
        "plugins/conflua/skills/check/references/stack-dotnet.md",
        "plugins/conflua/skills/check/references/stack-go.md",
        "plugins/conflua/skills/check/references/stack-python.md",
        "plugins/conflua/skills/check/references/stack-frontend.md",
        "plugins/conflua/skills/check/assets/frontend/eslint9-import.config.template.js",
        "plugins/conflua/skills/check/assets/frontend/eslint9-import-alias-fallback.config.template.js",
        "plugins/conflua/skills/check/assets/frontend/eslint10-import-x.config.template.js",
        "plugins/conflua/skills/check/assets/frontend/import-positive.probe.ts",
        "plugins/conflua/skills/check/assets/frontend/import-negative.probe.ts",
        "plugins/conflua/skills/commit/SKILL.md",
        "plugins/conflua/skills/lead/SKILL.md",
        "plugins/conflua/skills/lead/references/role-staffing.md",
        "plugins/conflua/skills/lead/references/dispatch-and-acceptance.md",
        "plugins/conflua/skills/flow/SKILL.md",
        "plugins/conflua/skills/flow/scripts/create_document.py",
        "plugins/conflua/skills/flow/template/intent.md",
        "plugins/conflua/skills/flow/template/plan.md",
        "plugins/conflua/skills/flow/template/task.md",
        "plugins/conflua/skills/flow/template/verification.md",
        "plugins/conflua/.antigravity-plugin/plugin.json",
        "plugins/conflua/.codex-plugin/plugin.json",
        "plugins/conflua/.claude-plugin/plugin.json",
        ".agents/plugins/marketplace.json",
        ".claude-plugin/marketplace.json",
    ],
)
def test_validate_package_requires_plugin_resources(
    binary: ModuleType, tmp_path: Path, relative: str
) -> None:
    package = create_package(tmp_path, "windows")
    (package / "_internal/resources" / relative).unlink()

    with pytest.raises(FileNotFoundError):
        binary.validate_package(package, "windows", "x64", "0.48.2")


@pytest.mark.parametrize(
    "source",
    [
        {"source": "local", "path": "/plugins/conflua"},
        {"source": "local", "path": "./plugins/other"},
        {"source": "git", "path": "./plugins/conflua"},
    ],
)
def test_validate_package_rejects_invalid_marketplace_source(
    binary: ModuleType, tmp_path: Path, source: dict[str, str]
) -> None:
    package = create_package(tmp_path, "windows")
    create_marketplace(package / "_internal/resources", source)

    with pytest.raises(ValueError, match="Marketplace Conflua source must be"):
        binary.validate_package(package, "windows", "x64", "0.48.2")


def test_validate_package_rejects_stale_plugin_version(binary: ModuleType, tmp_path: Path) -> None:
    package = create_package(tmp_path, "windows")
    create_plugin_manifests(package / "_internal/resources/plugins/conflua", "0.1.0")

    with pytest.raises(ValueError, match="Plugin version '0.1.0' does not match"):
        binary.validate_package(package, "windows", "x64", "0.48.2")


@pytest.mark.parametrize(
    "relative",
    [".antigravity-plugin/plugin.json", ".codex-plugin/plugin.json", ".claude-plugin/plugin.json"],
)
def test_project_version_requires_each_plugin_manifest_to_match(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch, relative: str
) -> None:
    plugin = tmp_path / "plugins/conflua"
    create_plugin_manifests(plugin, "0.48.2")
    _write_tauri_version_files(tmp_path, "0.48.2")
    (plugin / relative).write_text('{"name": "conflua", "version": "0.1.0"}', encoding="utf-8")
    monkeypatch.setattr(binary, "ROOT", tmp_path)

    with pytest.raises(ValueError, match="Plugin version '0.1.0' does not match"):
        binary.project_version()


def test_validate_package_rejects_wrong_bundle_version(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    package = create_package(tmp_path, "macos", version="0.48.3")
    monkeypatch.setattr(binary.subprocess, "check_output", Mock(return_value="arm64\n"))
    info_path = package / "Contents/Info.plist"
    info = plistlib.loads(info_path.read_bytes())
    info["CFBundleVersion"] = "0.48.2"
    info_path.write_bytes(plistlib.dumps(info))

    with pytest.raises(ValueError, match="Invalid desktop bundle metadata"):
        binary.validate_package(package, "macos", "arm64", "0.48.3")


def test_macos_archive_uses_ditto(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    package = tmp_path / "Conflua.app"
    archive = tmp_path / "conflua-macos-arm64.zip"
    run = Mock()
    monkeypatch.setattr(binary.subprocess, "run", run)

    binary.archive_package(package, archive, "macos")

    run.assert_called_once_with(
        [
            "/usr/bin/ditto",
            "-c",
            "-k",
            "--sequesterRsrc",
            "--keepParent",
            str(package),
            str(archive),
        ],
        check=True,
    )


def test_windows_archive_keeps_directory_layout(binary: ModuleType, tmp_path: Path) -> None:
    package = create_package(tmp_path, "windows")
    archive = tmp_path / "conflua-windows-x64.zip"

    binary.archive_package(package, archive, "windows")

    with ZipFile(archive) as output:
        assert "conflua/conflua.exe" in output.namelist()
        assert "conflua/conflua-cli.exe" in output.namelist()
        assert "conflua/_internal/resources/web/dist/index.html" in output.namelist()
        assert "conflua/_internal/resources/.agents/plugins/marketplace.json" in output.namelist()
        assert "conflua/_internal/resources/.claude-plugin/marketplace.json" in output.namelist()
        assert "conflua/_internal/resources/plugins/conflua/.codex-plugin/plugin.json" in (
            output.namelist()
        )


def test_smoke_mcp_surfaces_exit_code_and_stderr_on_early_eof(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    stdin = Mock()
    stdin.drain = AsyncMock()
    stdout = Mock()
    stdout.readline = AsyncMock(return_value=b"")
    stderr = Mock()
    stderr.read = AsyncMock(return_value=b"ImportError: Symbol not found: _SSL_get0_group_name\n")
    process = Mock(stdin=stdin, stdout=stdout, stderr=stderr, returncode=1)
    process.wait = AsyncMock(return_value=1)
    monkeypatch.setattr(
        binary.asyncio,
        "create_subprocess_exec",
        AsyncMock(return_value=process),
    )

    with pytest.raises(
        RuntimeError,
        match=(
            r"(?s)closed stdout before responding to request 1 "
            r"\(exit code 1\).*_SSL_get0_group_name"
        ),
    ):
        asyncio.run(binary.smoke_mcp(tmp_path / "conflua", tmp_path))


def test_isolated_package_smokes_windows_tauri_cli_mcp_and_embedded_desktop(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    package = create_package(tmp_path / "isolated package", "windows")
    executable = package / "conflua.exe"
    cli = package / "conflua-cli.exe"
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr(
        binary.sys,
        "argv",
        [
            "desktop_build.py",
            "--smoke",
            "--package",
            str(package.relative_to(tmp_path)),
        ],
    )
    monkeypatch.setattr(binary, "package_target", lambda: ("windows", "x64"))
    monkeypatch.setattr(binary, "project_version", lambda: "0.48.2")
    smoke = AsyncMock()
    monkeypatch.setattr(binary, "smoke_mcp", smoke)
    smoke_embedded = Mock(return_value={"status": "ok", "readyMs": 12.3, "rssMib": 45.6})
    monkeypatch.setattr(binary, "smoke_embedded_desktop", smoke_embedded)
    run = Mock(side_effect=[Mock(stdout=b"Usage: conflua"), Mock(returncode=2, stderr=b"invalid")])
    monkeypatch.setattr(binary.subprocess, "run", run)

    binary.main()

    assert [entry.args[0] for entry in run.call_args_list] == [
        [str(cli), "--help"],
        [str(cli), "--invalid-smoke-option"],
    ]
    smoke.assert_awaited_once_with(cli, package.parent)
    smoke_embedded.assert_called_once_with(executable, package.parent)


def test_smoke_embedded_desktop_validates_json_cli_path_and_log(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    package = create_package(tmp_path, "macos")
    executable = package / "Contents" / "MacOS" / "conflua"
    cli = package / "Contents" / "Resources" / "backend" / "conflua-cli"

    def fake_ok_run(cmd: list[str], **kwargs: object) -> subprocess.CompletedProcess[str]:
        assert cmd == [str(executable), "--smoke-embedded"]
        env = kwargs["env"]
        assert isinstance(env, dict)
        assert env["CONFLUA_PROFILE"] == ""
        user_root = Path(env["HOME"]) / ".conflua"
        log_file = user_root / "logs" / "conflua.log"
        log_file.parent.mkdir(parents=True, exist_ok=True)
        log_file.write_text("INFO embedded desktop runtime ready\n", encoding="utf-8")
        payload = json.dumps(
            {
                "status": "ok",
                "version": "0.48.2",
                "url": "http://127.0.0.1:54321",
                "cliExecutable": str(cli),
                "readyMs": 18.5,
                "rssMib": 42.0,
            }
        )
        return subprocess.CompletedProcess(cmd, 0, stdout=f"{payload}\n", stderr="")

    monkeypatch.setattr(binary.subprocess, "run", fake_ok_run)
    report = binary.smoke_embedded_desktop(executable, package.parent)
    assert report["status"] == "ok"
    assert report["readyMs"] == 18.5

    # Non-zero exit fails immediately
    monkeypatch.setattr(
        binary.subprocess,
        "run",
        lambda cmd, **_kw: subprocess.CompletedProcess(cmd, 1, stdout="", stderr="boom"),
    )
    with pytest.raises(RuntimeError, match="embedded desktop smoke failed.*boom"):
        binary.smoke_embedded_desktop(executable, package.parent)

    # Mismatched cliExecutable is rejected
    wrong_cli = tmp_path / "other-cli"
    wrong_cli.write_bytes(b"other")

    def fake_wrong_cli(cmd: list[str], **kwargs: object) -> subprocess.CompletedProcess[str]:
        env = kwargs["env"]
        assert isinstance(env, dict)
        log_file = Path(env["HOME"]) / ".conflua" / "logs" / "conflua.log"
        log_file.parent.mkdir(parents=True, exist_ok=True)
        log_file.write_text("ok\n", encoding="utf-8")
        payload = json.dumps(
            {
                "status": "ok",
                "url": "http://127.0.0.1:54321",
                "cliExecutable": str(wrong_cli),
            }
        )
        return subprocess.CompletedProcess(cmd, 0, stdout=f"{payload}\n", stderr="")

    monkeypatch.setattr(binary.subprocess, "run", fake_wrong_cli)
    with pytest.raises(ValueError, match="Expected embedded desktop cliExecutable"):
        binary.smoke_embedded_desktop(executable, package.parent)


def test_main_windows_build_archives_tauri_zip_and_sha256(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    package = create_package(tmp_path / "dist", "windows", version="0.239.0")
    output_file = tmp_path / "github_output.txt"
    monkeypatch.setenv("GITHUB_OUTPUT", str(output_file))
    monkeypatch.setattr(binary, "ROOT", tmp_path)
    monkeypatch.setattr(binary, "package_target", lambda: ("windows", "x64"))
    monkeypatch.setattr(binary, "project_version", lambda: "0.239.0")
    monkeypatch.setattr(binary, "build_tauri_package", Mock(return_value=package))
    monkeypatch.setattr(binary, "smoke_cli", Mock())
    monkeypatch.setattr(binary.sys, "argv", ["desktop_build.py", "--build"])

    binary.main()

    expected_archive = tmp_path / "dist" / "conflua-0.239.0-windows-x64.zip"
    expected_sha = tmp_path / "dist" / "conflua-0.239.0-windows-x64.zip.sha256"
    assert expected_archive.is_file()
    assert expected_sha.is_file()
    with ZipFile(expected_archive, "r") as zf:
        names = set(zf.namelist())
    assert "conflua/conflua.exe" in names
    assert "conflua/conflua-cli.exe" in names
    assert any(name.startswith("conflua/_internal/") for name in names)
    assert output_file.read_text(encoding="utf-8") == (
        f"package={package.as_posix()}\n"
        f"artifact_name=conflua-0.239.0-windows-x64\n"
        f"archive={expected_archive.as_posix()}\n"
        f"sha256={expected_sha.as_posix()}\n"
    )


def test_main_macos_build_archives_tauri_zip_and_sha256(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    package = create_package(tmp_path / "dist", "macos", version="0.238.0")
    output_file = tmp_path / "github_output.txt"
    monkeypatch.setenv("GITHUB_OUTPUT", str(output_file))
    monkeypatch.setattr(binary, "ROOT", tmp_path)
    monkeypatch.setattr(binary, "package_target", lambda: ("macos", "arm64"))
    monkeypatch.setattr(binary, "project_version", lambda: "0.238.0")
    monkeypatch.setattr(
        binary,
        "resolve_macos_signing_config",
        lambda *_a, **_kw: binary.MacosSigningConfig(mode="adhoc"),
    )
    monkeypatch.setattr(binary, "build_tauri_package", Mock(return_value=package))
    monkeypatch.setattr(binary.subprocess, "check_output", Mock(return_value="arm64\n"))
    monkeypatch.setattr(binary, "verify_macos_code_signature", Mock())
    monkeypatch.setattr(binary, "verify_macos_no_openssl_linkage", Mock())
    monkeypatch.setattr(binary, "smoke_cli", Mock())

    def fake_archive(pkg: Path, arch: Path, system: str) -> None:
        assert pkg == package
        assert system == "macos"
        arch.write_bytes(b"fake-macos-zip")

    monkeypatch.setattr(binary, "archive_package", fake_archive)
    monkeypatch.setattr(binary.sys, "argv", ["desktop_build.py", "--build"])

    binary.main()

    expected_archive = tmp_path / "dist" / "conflua-0.238.0-macos-arm64.zip"
    expected_sha = tmp_path / "dist" / "conflua-0.238.0-macos-arm64.zip.sha256"
    assert expected_archive.is_file()
    assert expected_sha.is_file()
    assert output_file.read_text(encoding="utf-8") == (
        f"package={package.as_posix()}\n"
        f"artifact_name=conflua-0.238.0-macos-arm64\n"
        f"archive={expected_archive.as_posix()}\n"
        f"sha256={expected_sha.as_posix()}\n"
    )


def _decode_rgba_png(png_bytes: bytes) -> tuple[int, int, bytearray]:
    """Minimal stdlib decoder for 8-bit non-interlaced RGBA PNG images."""
    import zlib

    assert png_bytes[:8] == b"\x89PNG\r\n\x1a\n"
    offset = 8
    width = height = 0
    idat_parts: list[bytes] = []
    while offset < len(png_bytes):
        length = struct.unpack(">I", png_bytes[offset : offset + 4])[0]
        chunk_type = png_bytes[offset + 4 : offset + 8]
        data = png_bytes[offset + 8 : offset + 8 + length]
        offset += 12 + length
        if chunk_type == b"IHDR":
            width, height, bit_depth, color_type, _comp, _filt, interlace = struct.unpack(
                ">IIBBBBB", data
            )
            assert bit_depth == 8 and color_type == 6 and interlace == 0
        elif chunk_type == b"IDAT":
            idat_parts.append(data)
        elif chunk_type == b"IEND":
            break
    raw = zlib.decompress(b"".join(idat_parts))
    bpp = 4
    stride = width * bpp
    out = bytearray(height * stride)
    pos = 0
    for y in range(height):
        flt = raw[pos]
        pos += 1
        row_start = y * stride
        prev_start = (y - 1) * stride
        for x in range(stride):
            val = raw[pos + x]
            left = out[row_start + x - bpp] if x >= bpp else 0
            up = out[prev_start + x] if y > 0 else 0
            up_left = out[prev_start + x - bpp] if (y > 0 and x >= bpp) else 0
            if flt == 1:
                val = (val + left) & 0xFF
            elif flt == 2:
                val = (val + up) & 0xFF
            elif flt == 3:
                val = (val + ((left + up) >> 1)) & 0xFF
            elif flt == 4:
                p = left + up - up_left
                pa, pb, pc = abs(p - left), abs(p - up), abs(p - up_left)
                pred = left if (pa <= pb and pa <= pc) else (up if pb <= pc else up_left)
                val = (val + pred) & 0xFF
            out[row_start + x] = val
        pos += stride
    return width, height, out


def _extract_icns_png(icns_bytes: bytes) -> bytes:
    assert icns_bytes[:4] == b"icns"
    offset = 8
    while offset + 8 <= len(icns_bytes):
        ostype = icns_bytes[offset : offset + 4]
        length = struct.unpack(">I", icns_bytes[offset + 4 : offset + 8])[0]
        payload = icns_bytes[offset + 8 : offset + length]
        offset += length
        if ostype in {b"ic10", b"ic09", b"ic08"} and payload[:8] == b"\x89PNG\r\n\x1a\n":
            return payload
    raise AssertionError("No embedded PNG chunk found in macOS .icns icon")


def test_macos_app_icon_has_hig_margins_and_encodes_as_icns() -> None:
    root = Path(__file__).resolve().parents[3]
    icon_path = root / "assets" / "conflua-macos.png"
    assert icon_path.is_file()

    width, height, pixels = _decode_rgba_png(icon_path.read_bytes())
    assert (width, height) == (1024, 1024)

    def alpha_at(x: int, y: int) -> int:
        return pixels[(y * width + x) * 4 + 3]

    # Outer border must stay transparent (Apple HIG 100px inset around 824x824 icon)
    assert alpha_at(0, 512) == 0
    assert alpha_at(1023, 512) == 0
    assert alpha_at(512, 0) == 0
    assert alpha_at(512, 1023) == 0
    min_x, min_y, max_x, max_y = width, height, -1, -1
    for y in range(height):
        for x in range(width):
            if alpha_at(x, y) >= 200:
                min_x = min(min_x, x)
                min_y = min(min_y, y)
                max_x = max(max_x, x)
                max_y = max(max_y, y)
    assert (min_x, min_y, max_x + 1, max_y + 1) == (100, 100, 924, 924)

    # Tauri config must reference the HIG-padded macOS .icns and declare custom-protocol
    # so release builds disable cfg(dev) and dev builds do not fall back to unpadded conflua.png
    tauri_conf = json.loads((root / "desktop" / "tauri.conf.json").read_text(encoding="utf-8"))
    assert "icons/conflua-macos.icns" in tauri_conf["bundle"]["icon"]
    desktop_icns = root / "desktop" / "icons" / "conflua-macos.icns"
    assert desktop_icns.is_file() and desktop_icns.read_bytes()[:4] == b"icns"
    icns_w, icns_h, icns_px = _decode_rgba_png(_extract_icns_png(desktop_icns.read_bytes()))
    assert icns_px[((icns_h // 2) * icns_w + 0) * 4 + 3] == 0
    assert icns_px[((icns_h // 2) * icns_w + (icns_w // 2)) * 4 + 3] == 255
    cargo_toml = (root / "desktop" / "Cargo.toml").read_text(encoding="utf-8")
    assert 'custom-protocol = ["tauri/custom-protocol"]' in cargo_toml


def test_resolve_web_build_command_prefers_pnpm_then_corepack(binary: ModuleType) -> None:
    env = {"PATH": "/fake"}
    assert binary.resolve_web_build_command(
        env, which=lambda name, path=None: f"/bin/{name}" if name == "pnpm" else None
    ) == ["/bin/pnpm", "build"]

    assert binary.resolve_web_build_command(
        env, which=lambda name, path=None: f"/bin/{name}" if name == "corepack" else None
    ) == ["/bin/corepack", "pnpm", "build"]

    with pytest.raises(FileNotFoundError, match="pnpm"):
        binary.resolve_web_build_command(env, which=lambda name, path=None: None)


def _write_tauri_version_files(
    root: Path, version: str, *, workspace_inherit: bool = False
) -> None:
    (root / "Cargo.toml").write_text(
        f'[workspace]\nmembers = ["desktop"]\n\n[workspace.package]\nversion = "{version}"\n',
        encoding="utf-8",
    )
    desktop = root / "desktop"
    desktop.mkdir(parents=True, exist_ok=True)
    (desktop / "tauri.conf.json").write_text(
        json.dumps({"productName": "Conflua", "version": version}), encoding="utf-8"
    )
    cargo_version_line = (
        "version.workspace = true" if workspace_inherit else f'version = "{version}"'
    )
    (desktop / "Cargo.toml").write_text(
        f'[package]\nname = "conflua-desktop"\n{cargo_version_line}\n\n[dependencies]\nurl = "2"\n',
        encoding="utf-8",
    )


def test_project_version_checks_tauri_config_and_cargo_toml(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    create_plugin_manifests(tmp_path / "plugins/conflua", "0.48.2")
    _write_tauri_version_files(tmp_path, "0.48.2", workspace_inherit=True)
    monkeypatch.setattr(binary, "ROOT", tmp_path)
    monkeypatch.delenv("CI_COMMIT_TAG", raising=False)
    monkeypatch.delenv("GITHUB_REF_TYPE", raising=False)
    assert binary.project_version() == "0.48.2"

    (tmp_path / "desktop/tauri.conf.json").write_text(
        json.dumps({"version": "0.48.1"}), encoding="utf-8"
    )
    with pytest.raises(ValueError, match="Tauri config version '0.48.1'"):
        binary.project_version()

    (tmp_path / "desktop/tauri.conf.json").write_text(
        json.dumps({"version": "0.48.2"}), encoding="utf-8"
    )
    (tmp_path / "desktop/Cargo.toml").write_text(
        '[package]\nname = "conflua-desktop"\nversion = "0.48.1"\n', encoding="utf-8"
    )
    with pytest.raises(ValueError, match="Tauri Cargo.toml version '0.48.1'"):
        binary.project_version()


def test_build_tauri_package_runs_web_rust_sidecar_cargo_and_copies_shell(
    binary: ModuleType, tmp_path: Path
) -> None:
    events: list[object] = []

    def fake_run_step(label: str, command: list[str], cwd: Path, env: dict[str, str]) -> None:
        events.append((cwd, list(command)))
        if "-p" in command and "conflua-cli" in command:
            cli_out = tmp_path / "target" / "release" / "conflua-cli.exe"
            cli_out.parent.mkdir(parents=True, exist_ok=True)
            cli_out.write_bytes(b"rust-sidecar-exe")
        elif "--manifest-path" in command:
            shell_out = tmp_path / "target" / "release" / "conflua.exe"
            shell_out.parent.mkdir(parents=True, exist_ok=True)
            shell_out.write_bytes(b"tauri-exe")

    package_dir = binary.build_tauri_package(
        repo_root=tmp_path,
        system="windows",
        env={"PATH": "/tools"},
        run_step=fake_run_step,
        which=lambda name, path=None: f"/tools/{name}" if name in {"pnpm", "cargo"} else None,
    )
    assert package_dir == tmp_path / "dist" / "conflua"
    assert (package_dir / "conflua.exe").read_bytes() == b"tauri-exe"
    assert (package_dir / "conflua-cli.exe").read_bytes() == b"rust-sidecar-exe"
    assert events == [
        (tmp_path / "web", ["/tools/pnpm", "build"]),
        (tmp_path, ["/tools/cargo", "build", "--release", "-p", "conflua-cli", "--locked"]),
        (
            tmp_path,
            [
                "/tools/cargo",
                "build",
                "--release",
                "--features",
                "custom-protocol",
                "--manifest-path",
                "desktop/Cargo.toml",
                "--locked",
            ],
        ),
    ]


def test_validate_tauri_package_hygiene_and_sha256(binary: ModuleType, tmp_path: Path) -> None:
    pkg = create_package(tmp_path / "tauri", "windows", version="0.228.0")
    executable = binary.validate_package(pkg, "windows", "x64", "0.228.0")
    assert executable == pkg / "conflua.exe"

    # Reject leaked webview artifact in _internal/
    (pkg / "_internal" / "webview").mkdir()
    with pytest.raises(ValueError, match="Unexpected dev-only artifacts.*webview"):
        binary.validate_package(pkg, "windows", "x64", "0.228.0")
    shutil.rmtree(pkg / "_internal" / "webview")

    # Reject unexpected conflua.com in package
    (pkg / "conflua.com").write_bytes(b"shim")
    with pytest.raises(ValueError, match="Unexpected desktop executables"):
        binary.validate_package(pkg, "windows", "x64", "0.228.0")
    (pkg / "conflua.com").unlink()

    # SHA-256 sidecar file matches standard sha256sum format
    sample = tmp_path / "conflua-0.240.0-macos-arm64.zip"
    sample.write_bytes(b"zip-bytes")
    sha_path = binary.write_sha256_file(sample)
    assert sha_path == tmp_path / "conflua-0.240.0-macos-arm64.zip.sha256"
    content = sha_path.read_text(encoding="utf-8")
    assert content.endswith("  conflua-0.240.0-macos-arm64.zip\n")
    assert len(content.split()[0]) == 64


def test_generate_and_validate_updater_manifest(binary: ModuleType) -> None:
    manifest = binary.generate_updater_manifest(
        version="v0.236.0",
        notes="Bug fixes and updater support",
        pub_date="2026-12-23T09:00:00Z",
        installer_url="https://github.com/leoninew/conflua/releases/download/v0.240.0/conflua-0.240.0-windows-x64-setup.exe",
        signature="dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWdu",
    )
    assert manifest == {
        "version": "0.236.0",
        "notes": "Bug fixes and updater support",
        "pub_date": "2026-12-23T09:00:00Z",
        "platforms": {
            "windows-x86_64": {
                "signature": "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWdu",
                "url": "https://github.com/leoninew/conflua/releases/download/v0.240.0/conflua-0.240.0-windows-x64-setup.exe",
            }
        },
    }
    assert binary.validate_updater_manifest(manifest) == manifest

    for bad_payload, match in (
        ({**manifest, "version": "not-semver"}, "invalid semver"),
        ({**manifest, "pub_date": "2026-12-23T09:00:00"}, "timezone"),
        ({**manifest, "pub_date": "invalid-date"}, "RFC 3339"),
        ({**manifest, "platforms": {}}, "non-empty object"),
        (
            {
                **manifest,
                "platforms": {
                    "windows-x86_64": {
                        "signature": "",
                        "url": "https://github.com/leoninew/conflua/releases/download/v0.236.0/x.exe",
                    }
                },
            },
            "empty signature",
        ),
        (
            {
                **manifest,
                "platforms": {
                    "windows-x86_64": {
                        "signature": "sig",
                        "url": "http://insecure.example/x.exe",
                    }
                },
            },
            "https://",
        ),
    ):
        with pytest.raises(ValueError, match=match):
            binary.validate_updater_manifest(bad_payload)


def test_resolve_windows_signing_config_resolution_and_precedence(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    import errno

    # No key and not strict -> local unsigned fallback (even if a key sits in data/ unconfigured).
    unconfigured_key = tmp_path / "data" / "conflua-tauri-updater.key"
    unconfigured_key.parent.mkdir(parents=True)
    unconfigured_key.write_text("untrusted comment: minisign\nKEYDATA\n", encoding="utf-8")

    fallback_cfg, fallback_env = binary.resolve_windows_signing_config(tmp_path, env={})
    assert fallback_cfg.mode == "unsigned"
    assert fallback_cfg.key_source is None
    assert "TAURI_SIGNING_PRIVATE_KEY" not in fallback_env
    assert "TAURI_SIGNING_PRIVATE_KEY_PATH" not in fallback_env
    assert "TAURI_SIGNING_PRIVATE_KEY_PASSWORD" not in fallback_env
    assert "unsigned fallback" in binary.describe_windows_signing_config(fallback_cfg)
    assert ".env.release" in binary.describe_windows_signing_config(fallback_cfg)

    # Strict mode with no key -> fail fast.
    with pytest.raises(RuntimeError, match="CONFLUA_WINDOWS_REQUIRE_SIGNED"):
        binary.resolve_windows_signing_config(
            tmp_path,
            env={"CONFLUA_WINDOWS_REQUIRE_SIGNED": "1"},
        )

    # Strict mode conflicts with --unsigned-bundle.
    with pytest.raises(ValueError, match="--unsigned-bundle.*CONFLUA_WINDOWS_REQUIRE_SIGNED"):
        binary.resolve_windows_signing_config(
            tmp_path,
            env={"CONFLUA_WINDOWS_REQUIRE_SIGNED": "1"},
            unsigned_bundle=True,
        )

    # Password configured without key/key_path -> fail fast.
    with pytest.raises(ValueError, match="TAURI_SIGNING_PRIVATE_KEY_PASSWORD"):
        binary.resolve_windows_signing_config(
            tmp_path,
            env={"TAURI_SIGNING_PRIVATE_KEY_PASSWORD": "pw-only"},
        )

    # Explicit relative TAURI_SIGNING_PRIVATE_KEY_PATH in .env.release resolves to absolute path
    # and populates TAURI_SIGNING_PRIVATE_KEY for Tauri v2 `tauri build`.
    (tmp_path / ".env.release").write_text(
        "\n".join(
            [
                "TAURI_SIGNING_PRIVATE_KEY_PATH=data/conflua-tauri-updater.key",
                "TAURI_SIGNING_PRIVATE_KEY_PASSWORD=dotenv-pw",
                "CONFLUA_WIN_SIGN_COMMAND=signtool sign /fd SHA256 {file}",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    # Explicit --unsigned-bundle strips .env.release signing secrets from child env.
    forced_unsigned_cfg, forced_unsigned_env = binary.resolve_windows_signing_config(
        tmp_path,
        env={},
        unsigned_bundle=True,
    )
    assert forced_unsigned_cfg.mode == "unsigned"
    assert "TAURI_SIGNING_PRIVATE_KEY" not in forced_unsigned_env
    assert "TAURI_SIGNING_PRIVATE_KEY_PATH" not in forced_unsigned_env
    assert "TAURI_SIGNING_PRIVATE_KEY_PASSWORD" not in forced_unsigned_env

    file_cfg, file_env = binary.resolve_windows_signing_config(tmp_path, env={})
    assert file_cfg.mode == "signed"
    assert file_cfg.key_source == "file"
    assert file_cfg.key_path == unconfigured_key.resolve()
    assert file_cfg.has_authenticode is True
    assert "TAURI_SIGNING_PRIVATE_KEY_PATH" not in file_env
    assert file_env["TAURI_SIGNING_PRIVATE_KEY"] == "untrusted comment: minisign\nKEYDATA"
    assert file_env["TAURI_SIGNING_PRIVATE_KEY_PASSWORD"] == "dotenv-pw"
    assert "dotenv-pw" not in repr(file_cfg)
    assert "dotenv-pw" not in binary.describe_windows_signing_config(file_cfg)
    assert "KEYDATA" not in repr(file_cfg)
    assert "KEYDATA" not in binary.describe_windows_signing_config(file_cfg)

    # Single-line 348+ char Base64 private key must not crash on ENAMETOOLONG during path probe.
    single_line_b64_key = "A" * 348
    original_is_file = Path.is_file

    def guarded_is_file(self: Path) -> bool:
        if len(self.name) > 255:
            raise OSError(errno.ENAMETOOLONG, "File name too long")
        return original_is_file(self)

    monkeypatch.setattr(Path, "is_file", guarded_is_file)
    b64_cfg, b64_env = binary.resolve_windows_signing_config(
        tmp_path,
        env={"TAURI_SIGNING_PRIVATE_KEY": single_line_b64_key},
    )
    monkeypatch.undo()
    assert b64_cfg.mode == "signed"
    assert b64_cfg.key_source == "env"
    assert b64_env["TAURI_SIGNING_PRIVATE_KEY"] == single_line_b64_key
    assert "TAURI_SIGNING_PRIVATE_KEY_PATH" not in b64_env

    # Terminal TAURI_SIGNING_PRIVATE_KEY overrides .env.release TAURI_SIGNING_PRIVATE_KEY_PATH.
    env_cfg, override_env = binary.resolve_windows_signing_config(
        tmp_path,
        env={
            "TAURI_SIGNING_PRIVATE_KEY": "untrusted comment: inline\nINLINEKEY",
            "TAURI_SIGNING_PRIVATE_KEY_PASSWORD": "env-pw",
        },
    )
    assert env_cfg.mode == "signed"
    assert env_cfg.key_source == "env"
    assert override_env["TAURI_SIGNING_PRIVATE_KEY"] == "untrusted comment: inline\nINLINEKEY"
    assert "TAURI_SIGNING_PRIVATE_KEY_PATH" not in override_env
    assert override_env["TAURI_SIGNING_PRIVATE_KEY_PASSWORD"] == "env-pw"
    assert "INLINEKEY" not in repr(env_cfg)
    assert "INLINEKEY" not in binary.describe_windows_signing_config(env_cfg)

    # Explicit missing TAURI_SIGNING_PRIVATE_KEY_PATH fails fast.
    with pytest.raises(FileNotFoundError, match="missing.key"):
        binary.resolve_windows_signing_config(
            tmp_path,
            env={"TAURI_SIGNING_PRIVATE_KEY_PATH": "data/missing.key"},
        )


def test_build_tauri_bundle_signing_fallback_strict_and_signed_artifacts(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    # Strict mode with missing signing key fails clearly (including CLI exit code 1).
    with pytest.raises(RuntimeError, match="CONFLUA_WINDOWS_REQUIRE_SIGNED"):
        binary.build_tauri_bundle(
            repo_root=tmp_path,
            version="0.236.0",
            env={"PATH": "/tools", "CONFLUA_WINDOWS_REQUIRE_SIGNED": "1"},
            which=lambda name, path=None: (
                f"/tools/{name}" if name in {"uv", "pnpm", "cargo", "cargo-tauri"} else None
            ),
        )

    monkeypatch.setattr(binary, "ROOT", tmp_path)
    monkeypatch.setattr(binary, "project_version", lambda: "0.236.0")
    monkeypatch.setattr(binary, "package_target", lambda: ("windows", "x64"))
    monkeypatch.delenv("TAURI_SIGNING_PRIVATE_KEY", raising=False)
    monkeypatch.delenv("TAURI_SIGNING_PRIVATE_KEY_PATH", raising=False)
    monkeypatch.delenv("TAURI_SIGNING_PRIVATE_KEY_PASSWORD", raising=False)
    monkeypatch.setenv("CONFLUA_WINDOWS_REQUIRE_SIGNED", "1")
    monkeypatch.setattr(binary.sys, "argv", ["desktop_build.py", "--bundle"])
    with pytest.raises(SystemExit) as exc_info:
        binary.main()
    assert exc_info.value.code == 1
    assert "CONFLUA_WINDOWS_REQUIRE_SIGNED" in capsys.readouterr().err

    # format_tauri_windows_sign_command converts {file} or appends %1 for Tauri v2 signCommand
    assert (
        binary.format_tauri_windows_sign_command("signtool sign /fd SHA256 {file}")
        == "signtool sign /fd SHA256 %1"
    )
    assert (
        binary.format_tauri_windows_sign_command("signtool sign /fd SHA256")
        == "signtool sign /fd SHA256 %1"
    )
    assert (
        binary.format_tauri_windows_sign_command("signtool sign /fd SHA256 %1")
        == "signtool sign /fd SHA256 %1"
    )

    # Signed bundle build injects bundle.resources, bundle.windows.signCommand, and optional pubkey
    # via --config BEFORE Tauri generates .sig (and never re-signs installer_dest after .sig)
    events: list[tuple[Path, list[str]]] = []
    captured_configs: list[dict[str, object]] = []
    captured_tauri_envs: list[dict[str, str]] = []

    def fake_run_step(label: str, command: list[str], cwd: Path, env: dict[str, str]) -> None:
        events.append((cwd, list(command)))
        if "-p" in command and "conflua-cli" in command:
            cli_out = tmp_path / "target" / "release" / "conflua-cli.exe"
            cli_out.parent.mkdir(parents=True, exist_ok=True)
            cli_out.write_bytes(b"sidecar-exe")
        elif "tauri" in command:
            captured_tauri_envs.append(dict(env))
            cfg_path = Path(command[command.index("--config") + 1])
            captured_configs.append(json.loads(cfg_path.read_text(encoding="utf-8")))
            nsis_dir = tmp_path / "target" / "release" / "bundle" / "nsis"
            nsis_dir.mkdir(parents=True, exist_ok=True)
            installer = nsis_dir / "Conflua_0.236.0_x64-setup.exe"
            installer.write_bytes(b"MZ-signed-nsis-installer")
            installer.with_name(f"{installer.name}.sig").write_text(
                "MINISIGN-SIGNATURE-BODY\n", encoding="utf-8"
            )

    key_file = tmp_path / "data" / "conflua-tauri-updater.key"
    key_file.parent.mkdir(parents=True, exist_ok=True)
    key_file.write_text("untrusted comment: minisign\nKEYDATA\n", encoding="utf-8")
    (tmp_path / ".env.release").write_text(
        "\n".join(
            [
                "TAURI_SIGNING_PRIVATE_KEY_PATH=data/conflua-tauri-updater.key",
                "TAURI_SIGNING_PRIVATE_KEY_PASSWORD=dotenv-pw",
                "TAURI_UPDATER_PUBKEY=dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmtleQ==",
                "CONFLUA_WIN_SIGN_COMMAND=signtool sign /fd SHA256 {file}",
            ]
        )
        + "\n",
        encoding="utf-8",
    )

    signed_outputs = binary.build_tauri_bundle(
        repo_root=tmp_path,
        version="0.236.0",
        notes="Release notes 0.236.0",
        pub_date="2026-12-23T09:15:00Z",
        env={"PATH": "/tools"},
        run_step=fake_run_step,
        which=lambda name, path=None: (
            f"/tools/{name}" if name in {"pnpm", "cargo", "cargo-tauri"} else None
        ),
    )
    assert (
        signed_outputs["installer"] == tmp_path / "dist" / "conflua-0.236.0-windows-x64-setup.exe"
    )
    assert signed_outputs["installer_sha256"].is_file()
    assert (
        signed_outputs["installer_sig"].read_text(encoding="utf-8").strip()
        == "MINISIGN-SIGNATURE-BODY"
    )
    assert captured_tauri_envs[0]["TAURI_SIGNING_PRIVATE_KEY"] == (
        "untrusted comment: minisign\nKEYDATA"
    )
    assert "TAURI_SIGNING_PRIVATE_KEY_PATH" not in captured_tauri_envs[0]
    assert captured_tauri_envs[0]["TAURI_SIGNING_PRIVATE_KEY_PASSWORD"] == "dotenv-pw"
    # Verify --config override injected flat bundle.resources, signCommand, and optional pubkey
    assert captured_configs == [
        {
            "version": "0.236.0",
            "bundle": {
                "resources": {
                    "../dist/conflua/conflua-cli.exe": "conflua-cli.exe",
                    "../dist/conflua/_internal": "_internal",
                },
                "windows": {
                    "signCommand": "signtool sign /fd SHA256 %1",
                },
            },
            "plugins": {
                "updater": {
                    "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmtleQ==",
                }
            },
        }
    ]
    latest = json.loads(signed_outputs["latest_json"].read_text(encoding="utf-8"))
    assert latest["version"] == "0.236.0"
    assert latest["notes"] == "Release notes 0.236.0"
    assert latest["pub_date"] == "2026-12-23T09:15:00Z"
    assert latest["platforms"]["windows-x86_64"] == {
        "signature": "MINISIGN-SIGNATURE-BODY",
        "url": "https://github.com/leoninew/conflua/releases/download/v0.236.0/conflua-0.236.0-windows-x64-setup.exe",
    }
    assert signed_outputs["latest_json_sha256"].is_file()
    # Direct Authenticode hook ran ONLY for sidecar before tauri build (not after .sig!)
    sign_commands = [cmd for _cwd, cmd in events if cmd[0] == "signtool"]
    assert len(sign_commands) == 1
    assert sign_commands[0][-1].endswith("conflua-cli.exe")

    # Local fallback without signing key (no --unsigned-bundle needed) disables updater artifacts
    # and omits .sig / latest.json so contributors can build locally out of the box.
    unsigned_root = tmp_path / "unsigned"
    unsigned_root.mkdir()
    unsigned_configs: list[dict[str, object]] = []

    def fake_unsigned_step(label: str, command: list[str], cwd: Path, env: dict[str, str]) -> None:
        if "-p" in command and "conflua-cli" in command:
            cli_out = unsigned_root / "target" / "release" / "conflua-cli.exe"
            cli_out.parent.mkdir(parents=True, exist_ok=True)
            cli_out.write_bytes(b"sidecar-exe")
        elif "--bundles" in command:
            cfg_path = Path(command[command.index("--config") + 1])
            unsigned_configs.append(json.loads(cfg_path.read_text(encoding="utf-8")))
            nsis_dir = unsigned_root / "target" / "release" / "bundle" / "nsis"
            nsis_dir.mkdir(parents=True, exist_ok=True)
            (nsis_dir / "Conflua_0.236.0_x64-setup.exe").write_bytes(b"MZ-unsigned")

    unsigned_outputs = binary.build_tauri_bundle(
        repo_root=unsigned_root,
        version="0.236.0",
        skip_web_build=True,
        env={"PATH": "/tools"},
        run_step=fake_unsigned_step,
        which=lambda name, path=None: f"/tools/{name}" if name in {"cargo", "pnpm"} else None,
    )
    assert set(unsigned_outputs.keys()) == {"installer", "installer_sha256"}
    assert unsigned_outputs["installer"].is_file()
    assert unsigned_outputs["installer_sha256"].is_file()
    assert unsigned_configs == [
        {
            "version": "0.236.0",
            "bundle": {
                "createUpdaterArtifacts": False,
                "resources": {
                    "../dist/conflua/conflua-cli.exe": "conflua-cli.exe",
                    "../dist/conflua/_internal": "_internal",
                },
            },
        }
    ]


def _seed_macos_repo_resources(repo_root: Path, version: str = "0.238.0") -> None:
    """Populate minimal repo resources for macOS Rust-sidecar Tauri assembly tests."""
    source_root = Path(__file__).resolve().parents[3]
    (repo_root / "assets").mkdir(parents=True, exist_ok=True)
    shutil.copy2(
        source_root / "assets" / "conflua-macos.png", repo_root / "assets" / "conflua-macos.png"
    )
    (repo_root / "config").mkdir(parents=True, exist_ok=True)
    (repo_root / "config" / "conflua.yaml").write_text("server: {}\n", encoding="utf-8")
    (repo_root / "web" / "dist").mkdir(parents=True, exist_ok=True)
    (repo_root / "web" / "dist" / "index.html").write_text("<html></html>", encoding="utf-8")
    (repo_root / "web" / "dist" / "conflua.png").write_bytes(b"png")
    shutil.copytree(source_root / "plugins" / "conflua", repo_root / "plugins" / "conflua")
    shutil.copytree(source_root / ".claude-plugin", repo_root / ".claude-plugin")
    shutil.copytree(source_root / ".agents", repo_root / ".agents")
    create_plugin_manifests(repo_root / "plugins" / "conflua", version)


def test_build_validate_and_smoke_macos_tauri_app_bundle(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    version = "0.238.0"
    _seed_macos_repo_resources(tmp_path, version)

    def fake_run_step(label: str, command: list[str], cwd: Path, env: dict[str, str]) -> None:
        if "-p" in command and "conflua-cli" in command:
            cli_out = tmp_path / "target" / "release" / "conflua-cli"
            cli_out.parent.mkdir(parents=True, exist_ok=True)
            cli_out.write_bytes(b"macho-sidecar")
            cli_out.chmod(0o755)
        elif "--manifest-path" in command:
            shell_out = tmp_path / "target" / "release" / "conflua"
            shell_out.parent.mkdir(parents=True, exist_ok=True)
            shell_out.write_bytes(b"macho-rust-shell")
            shell_out.chmod(0o755)

    sign_calls: list[Path] = []

    def fake_sign(app: Path, **_kw: object) -> object:
        sign_calls.append(app)
        return _kw["signing_config"]

    def fake_icon(_source: Path, target: Path) -> None:
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(b"icns-stub")

    monkeypatch.setattr(binary, "sign_macos_app_bundle", fake_sign)
    app_bundle = binary.build_tauri_package(
        repo_root=tmp_path,
        env={"PATH": "/tools"},
        run_step=fake_run_step,
        which=lambda name, path=None: f"/tools/{name}" if name in {"pnpm", "cargo"} else None,
        system="macos",
        version=version,
        icon_generator=fake_icon,
        macos_signing=binary.MacosSigningConfig(mode="adhoc"),
    )
    assert app_bundle == tmp_path / "dist" / "Conflua.app"
    assert sign_calls == [app_bundle]
    shell_exe = app_bundle / "Contents" / "MacOS" / "conflua"
    cli_exe = app_bundle / "Contents" / "Resources" / "backend" / "conflua-cli"
    icns_file = app_bundle / "Contents" / "Resources" / "conflua-macos.icns"
    assert shell_exe.read_bytes() == b"macho-rust-shell"
    assert cli_exe.read_bytes() == b"macho-sidecar"
    assert icns_file.is_file() and icns_file.read_bytes()[:4] == b"icns"

    with (app_bundle / "Contents" / "Info.plist").open("rb") as plist_in:
        info = plistlib.load(plist_in)
    assert info["CFBundleExecutable"] == "conflua"
    assert info["CFBundleName"] == "Conflua"
    assert info["CFBundleDisplayName"] == "Conflua"
    assert info["CFBundleIdentifier"] == "io.github.leoninew.conflua"
    assert info["CFBundleShortVersionString"] == version
    assert info["CFBundleVersion"] == version
    assert info["CFBundlePackageType"] == "APPL"
    assert info["CFBundleIconFile"] == "conflua-macos.icns"
    assert info["LSMinimumSystemVersion"] == "11.0"
    assert info["NSHighResolutionCapable"] is True
    assert info["LSBackgroundOnly"] is False

    # Validate checks lipo on BOTH Contents/MacOS/conflua AND Contents/Resources/backend/conflua-cli
    lipo_calls: list[list[str]] = []

    def fake_check_output(cmd: list[str], text: bool = True) -> str:
        lipo_calls.append(cmd)
        return "arm64\n"

    monkeypatch.setattr(binary.subprocess, "check_output", fake_check_output)
    openssl_checked: list[Path] = []
    monkeypatch.setattr(
        binary,
        "verify_macos_no_openssl_linkage",
        lambda target, **_kw: openssl_checked.append(target),
    )
    verify_sig = Mock()
    monkeypatch.setattr(binary, "verify_macos_code_signature", verify_sig)
    executable = binary.validate_package(app_bundle, "macos", "arm64", version)
    assert executable == shell_exe
    assert verify_sig.call_count == 1
    assert openssl_checked == [shell_exe, cli_exe]
    assert lipo_calls == [
        ["/usr/bin/lipo", "-archs", str(shell_exe)],
        ["/usr/bin/lipo", "-archs", str(cli_exe)],
    ]

    # Reject architecture mismatch on sidecar binary
    def mismatched_cli_lipo(cmd: list[str], text: bool = True) -> str:
        return "x86_64\n" if cmd[-1].endswith("conflua-cli") else "arm64\n"

    monkeypatch.setattr(binary.subprocess, "check_output", mismatched_cli_lipo)
    with pytest.raises(ValueError, match="Expected arm64, got x86_64.*conflua-cli"):
        binary.validate_package(app_bundle, "macos", "arm64", version)

    # Reject leaked macOS PyObjC artifact in _internal
    monkeypatch.setattr(binary.subprocess, "check_output", lambda _cmd, text=True: "arm64\n")
    leaked_objc = app_bundle / "Contents" / "Resources" / "backend" / "_internal" / "objc"
    leaked_objc.mkdir()
    with pytest.raises(ValueError, match="Unexpected dev-only artifacts.*objc"):
        binary.validate_package(app_bundle, "macos", "arm64", version)
    shutil.rmtree(leaked_objc)

    # CLI smoke & main --smoke target Contents/Resources/backend/conflua-cli
    run_mock = Mock(
        side_effect=[Mock(stdout=b"Usage: conflua"), Mock(returncode=2, stderr=b"invalid")]
    )
    monkeypatch.setattr(binary.subprocess, "run", run_mock)
    monkeypatch.setattr(binary, "ROOT", tmp_path)
    monkeypatch.setattr(binary, "package_target", lambda: ("macos", "arm64"))
    monkeypatch.setattr(binary, "project_version", lambda: version)
    monkeypatch.setattr(
        binary,
        "resolve_macos_signing_config",
        lambda *_a, **_kw: binary.MacosSigningConfig(mode="adhoc"),
    )
    smoke_mcp_mock = AsyncMock()
    smoke_embedded_mock = Mock(return_value={"status": "ok", "readyMs": 15.0, "rssMib": 40.0})
    monkeypatch.setattr(binary, "smoke_mcp", smoke_mcp_mock)
    monkeypatch.setattr(binary, "smoke_embedded_desktop", smoke_embedded_mock)
    monkeypatch.setattr(binary.sys, "argv", ["desktop_build.py", "--smoke"])

    binary.main()

    assert [call.args[0] for call in run_mock.call_args_list] == [
        [str(cli_exe), "--help"],
        [str(cli_exe), "--invalid-smoke-option"],
    ]
    smoke_mcp_mock.assert_awaited_once_with(cli_exe, app_bundle.parent)
    smoke_embedded_mock.assert_called_once_with(shell_exe, app_bundle.parent)


def test_default_rust_sidecar_builds_flat_internal_resources_and_checks_openssl(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    version = "0.239.2"
    repo_root = tmp_path / "repo"
    _seed_macos_repo_resources(repo_root, version)

    events: list[list[str]] = []

    def fake_run_step(label: str, command: list[str], cwd: Path, env: dict[str, str]) -> None:
        events.append(list(command))
        if "-p" in command and "conflua-cli" in command:
            cli_out = repo_root / "target" / "release" / "conflua-cli"
            cli_out.parent.mkdir(parents=True, exist_ok=True)
            cli_out.write_bytes(b"rust-cli")
            cli_out.chmod(0o755)
        elif "--manifest-path" in command:
            shell_out = repo_root / "target" / "release" / "conflua"
            shell_out.parent.mkdir(parents=True, exist_ok=True)
            shell_out.write_bytes(b"rust-shell")
            shell_out.chmod(0o755)

    def fake_icon(_source: Path, target: Path) -> None:
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(b"icns-stub")

    monkeypatch.setattr(
        binary,
        "sign_macos_app_bundle",
        lambda app, **_kw: _kw["signing_config"],
    )
    app_bundle = binary.build_tauri_package(
        repo_root=repo_root,
        skip_web_build=True,
        env={"PATH": "/tools"},
        run_step=fake_run_step,
        which=lambda name, path=None: f"/tools/{name}" if name == "cargo" else None,
        system="macos",
        version=version,
        icon_generator=fake_icon,
        macos_signing=binary.MacosSigningConfig(mode="adhoc"),
    )
    assert events == [
        ["/tools/cargo", "build", "--release", "-p", "conflua-cli", "--locked"],
        [
            "/tools/cargo",
            "build",
            "--release",
            "--features",
            "custom-protocol",
            "--manifest-path",
            "desktop/Cargo.toml",
            "--locked",
        ],
    ]
    backend_internal = app_bundle / "Contents" / "Resources" / "backend" / "_internal"
    assert (backend_internal / "resources" / "web" / "dist" / "index.html").is_file()

    # verify_macos_no_openssl_linkage rejects dynamic libssl/libcrypto
    bad_otool = subprocess.CompletedProcess(
        args=[], returncode=0, stdout="\t/usr/lib/libssl.3.dylib\n", stderr=""
    )
    with pytest.raises(ValueError, match="Unexpected dynamic OpenSSL linkage"):
        binary.verify_macos_no_openssl_linkage(
            app_bundle / "Contents" / "Resources" / "backend" / "conflua-cli",
            runner=lambda *_a, **_kw: bad_otool,
        )


def _ok_completed(stdout: str = "", stderr: str = "") -> subprocess.CompletedProcess[str]:
    return subprocess.CompletedProcess(args=[], returncode=0, stdout=stdout, stderr=stderr)


def test_resolve_macos_signing_config_resolution_and_precedence(
    binary: ModuleType, tmp_path: Path
) -> None:
    entitlements = tmp_path / "packaging" / "macos" / "entitlements.plist"
    entitlements.parent.mkdir(parents=True)
    entitlements.write_text("<plist/>", encoding="utf-8")

    # Even if a .p12 file exists in data/, it is NOT picked up implicitly without explicit config.
    repo_p12 = tmp_path / "data" / "conflua-macos-codesign.p12"
    repo_p12.parent.mkdir(parents=True)
    repo_p12.write_bytes(b"repo-p12")

    # No config and not strict -> canonical ad-hoc
    adhoc = binary.resolve_macos_signing_config(tmp_path, env={})
    assert adhoc.mode == "adhoc"
    assert adhoc.identifier == "io.github.leoninew.conflua"
    assert adhoc.hardened_runtime is False

    # Strict mode with no cert or identity -> fail fast
    with pytest.raises(RuntimeError, match="CONFLUA_MACOS_REQUIRE_SIGNED"):
        binary.resolve_macos_signing_config(tmp_path, env={"CONFLUA_MACOS_REQUIRE_SIGNED": "1"})

    # Password configured without path fails fast even when CODESIGN_IDENTITY is also set.
    with pytest.raises(ValueError, match="CONFLUA_MACOS_SIGNING_P12_PATH"):
        binary.resolve_macos_signing_config(
            tmp_path,
            env={"CONFLUA_MACOS_SIGNING_P12_PASSWORD": "pw-without-path"},
        )
    with pytest.raises(ValueError, match="CONFLUA_MACOS_SIGNING_P12_PATH"):
        binary.resolve_macos_signing_config(
            tmp_path,
            env={
                "CONFLUA_MACOS_SIGNING_P12_PASSWORD": "pw-without-path",
                "CONFLUA_MACOS_CODESIGN_IDENTITY": "0123456789ABCDEF0123456789ABCDEF01234567",
            },
        )

    # Explicit relative path in .env.release resolves against repo root; env overrides .env.release.
    (tmp_path / ".env.release").write_text(
        "\n".join(
            [
                "CONFLUA_MACOS_SIGNING_P12_PATH=data/conflua-macos-codesign.p12",
                "CONFLUA_MACOS_SIGNING_P12_PASSWORD=dotenv-pw",
                "CONFLUA_MACOS_CODESIGN_IDENTITY=dotenv-id",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    dotenv_cfg = binary.resolve_macos_signing_config(tmp_path, env={})
    assert dotenv_cfg.mode == "p12"
    assert dotenv_cfg.p12_path == repo_p12.resolve()
    assert dotenv_cfg.p12_password == "dotenv-pw"
    assert dotenv_cfg.identity == "dotenv-id"
    assert dotenv_cfg.hardened_runtime is False
    assert "dotenv-pw" not in repr(dotenv_cfg)
    assert "dotenv-pw" not in binary.describe_macos_signing_config(dotenv_cfg)

    override_cfg = binary.resolve_macos_signing_config(
        tmp_path,
        env={"CONFLUA_MACOS_SIGNING_P12_PASSWORD": "env-pw"},
    )
    assert override_cfg.p12_path == repo_p12.resolve()
    assert override_cfg.p12_password == "env-pw"

    # Explicit missing path fails fast even when data/conflua-macos-codesign.p12 exists
    with pytest.raises(FileNotFoundError, match="missing.p12"):
        binary.resolve_macos_signing_config(
            tmp_path,
            env={
                "CONFLUA_MACOS_SIGNING_P12_PATH": "data/missing.p12",
                "CONFLUA_MACOS_SIGNING_P12_PASSWORD": "pw",
            },
        )

    # Missing password for configured .p12 fails fast
    (tmp_path / ".env.release").write_text(
        "CONFLUA_MACOS_SIGNING_P12_PATH=data/conflua-macos-codesign.p12\n",
        encoding="utf-8",
    )
    with pytest.raises(ValueError, match="CONFLUA_MACOS_SIGNING_P12_PASSWORD"):
        binary.resolve_macos_signing_config(tmp_path, env={})

    # Keychain mode with Developer ID auto-enables hardened runtime and default entitlements
    (tmp_path / ".env.release").unlink()
    dev_id = binary.resolve_macos_signing_config(
        tmp_path,
        env={"CONFLUA_MACOS_CODESIGN_IDENTITY": "Developer ID Application: Example (TEAM123)"},
    )
    assert dev_id.mode == "keychain"
    assert dev_id.hardened_runtime is True
    assert dev_id.entitlements_file == entitlements


def test_parse_and_select_codesigning_identities_without_dash_v(binary: ModuleType) -> None:
    sample = "\n".join(
        [
            "Policy: Code Signing",
            "  Matching identities",
            '  1) 0123456789abcdef0123456789abcdef01234567 "Conflua Self-Signed" '
            "(CSSMERR_TP_NOT_TRUSTED)",
            '  2) FEDCBA9876543210FEDCBA9876543210FEDCBA98 "Developer ID Application: Example (T)"',
            "     2 identities found",
            "",
            "  Valid identities only",
            '  1) FEDCBA9876543210FEDCBA9876543210FEDCBA98 "Developer ID Application: Example (T)"',
            "     1 valid identities found",
        ]
    )
    parsed = binary.parse_codesigning_identities(sample)
    assert parsed == [
        ("0123456789ABCDEF0123456789ABCDEF01234567", "Conflua Self-Signed"),
        ("FEDCBA9876543210FEDCBA9876543210FEDCBA98", "Developer ID Application: Example (T)"),
    ]
    assert binary.select_codesigning_identity(
        parsed, "0123456789abcdef0123456789abcdef01234567"
    ) == ("0123456789ABCDEF0123456789ABCDEF01234567", "Conflua Self-Signed")
    assert binary.select_codesigning_identity(parsed, "Developer ID Application:") == (
        "FEDCBA9876543210FEDCBA9876543210FEDCBA98",
        "Developer ID Application: Example (T)",
    )
    with pytest.raises(RuntimeError, match="Expected exactly 1"):
        binary.select_codesigning_identity(parsed, None)
    with pytest.raises(RuntimeError, match="not found"):
        binary.select_codesigning_identity(parsed, "Missing Cert")


def test_temporary_keychain_cleans_up_and_redacts_secrets_on_failure(
    binary: ModuleType, tmp_path: Path
) -> None:
    p12 = tmp_path / "cert.p12"
    p12.write_bytes(b"p12")
    commands: list[list[str]] = []

    def fail_import(cmd: list[str], **_kw: object) -> subprocess.CompletedProcess[str]:
        commands.append(list(cmd))
        if cmd[1] == "import":
            return subprocess.CompletedProcess(
                args=cmd, returncode=1, stdout="", stderr="bad pass super-secret-p12-pw"
            )
        return _ok_completed()

    with (
        pytest.raises(RuntimeError, match="import-p12") as exc_info,
        binary.temporary_macos_keychain(p12, "super-secret-p12-pw", runner=fail_import),
    ):
        pass

    assert "super-secret-p12-pw" not in str(exc_info.value)
    assert commands[-1][0:2] == ["/usr/bin/security", "delete-keychain"]
    assert not Path(commands[-1][2]).exists()


def test_temporary_keychain_registers_and_restores_user_search_list(
    binary: ModuleType, tmp_path: Path
) -> None:
    parsed = binary.parse_macos_keychain_list(
        '    "/Users/example/Library/Keychains/login.keychain-db"\n'
        '    "/Users/example/Library/Keychains/My Extra.keychain-db"\n'
        '    "/Users/example/Library/Keychains/login.keychain-db"\n'
        "    \n"
    )
    assert parsed == [
        "/Users/example/Library/Keychains/login.keychain-db",
        "/Users/example/Library/Keychains/My Extra.keychain-db",
    ]

    p12 = tmp_path / "cert.p12"
    p12.write_bytes(b"p12")
    sha1 = "0123456789ABCDEF0123456789ABCDEF01234567"
    commands: list[list[str]] = []

    def fake_security(cmd: list[str], **_kw: object) -> subprocess.CompletedProcess[str]:
        commands.append(list(cmd))
        if cmd == ["/usr/bin/security", "list-keychains", "-d", "user"]:
            return _ok_completed(
                '    "/Users/example/Library/Keychains/login.keychain-db"\n'
                '    "/Users/example/Library/Keychains/custom.keychain-db"\n'
            )
        if cmd[:2] == ["/usr/bin/security", "find-identity"]:
            return _ok_completed(f'  1) {sha1} "Conflua Code Signing" (CSSMERR_TP_NOT_TRUSTED)\n')
        return _ok_completed()

    with (
        pytest.raises(RuntimeError, match="boom"),
        binary.temporary_macos_keychain(p12, "secret", runner=fake_security) as (
            kc_path,
            resolved_sha1,
            resolved_label,
        ),
    ):
        assert kc_path == kc_path.resolve()
        assert resolved_sha1 == sha1
        assert resolved_label == "Conflua Code Signing"
        raise RuntimeError("boom")

    set_cmds = [
        c for c in commands if c[:5] == ["/usr/bin/security", "list-keychains", "-d", "user", "-s"]
    ]
    assert len(set_cmds) == 2
    assert set_cmds[0][5:] == [
        str(kc_path),
        "/Users/example/Library/Keychains/login.keychain-db",
        "/Users/example/Library/Keychains/custom.keychain-db",
    ]
    assert set_cmds[1][5:] == [
        "/Users/example/Library/Keychains/login.keychain-db",
        "/Users/example/Library/Keychains/custom.keychain-db",
    ]
    # Search list must be restored before deleting the ephemeral keychain
    assert commands[-2] == set_cmds[1]
    assert commands[-1] == ["/usr/bin/security", "delete-keychain", str(kc_path)]


def test_sign_macos_app_bundle_inside_out_p12_dev_id_and_adhoc(
    binary: ModuleType, tmp_path: Path
) -> None:
    entitlements = tmp_path / "packaging" / "macos" / "entitlements.plist"
    entitlements.parent.mkdir(parents=True)
    entitlements.write_text("<plist/>", encoding="utf-8")

    app = tmp_path / "dist" / "Conflua.app"
    main_exe = app / "Contents" / "MacOS" / "conflua"
    sidecar = app / "Contents" / "Resources" / "backend" / "conflua-cli"
    nested_fw = app / "Contents" / "Resources" / "backend" / "_internal" / "Foo.framework"
    nested_bin = nested_fw / "Versions" / "A" / "Foo"
    dylib = app / "Contents" / "Resources" / "backend" / "_internal" / "libfoo.dylib"
    data_txt = app / "Contents" / "Resources" / "backend" / "_internal" / "note.txt"
    for path, content in (
        (main_exe, b"\xcf\xfa\xed\xfe" + b"\x00" * 16),
        (sidecar, b"\xcf\xfa\xed\xfe" + b"\x00" * 16),
        (nested_bin, b"\xcf\xfa\xed\xfe" + b"\x00" * 16),
        (dylib, b"\xce\xfa\xed\xfe" + b"\x00" * 16),
        (data_txt, b"plain text"),
    ):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)

    p12 = tmp_path / "data" / "conflua-macos-codesign.p12"
    p12.parent.mkdir(parents=True)
    p12.write_bytes(b"p12")
    sha1 = "0123456789ABCDEF0123456789ABCDEF01234567"

    # Self-signed .p12: find-identity omits -v, uses --timestamp=none, no hardened runtime
    recorded: list[list[str]] = []

    def fake_self_signed(cmd: list[str], **_kw: object) -> subprocess.CompletedProcess[str]:
        recorded.append(list(cmd))
        if cmd[:2] == ["/usr/bin/security", "find-identity"]:
            return _ok_completed(f'  1) {sha1} "Conflua Local Codesign" (CSSMERR_TP_NOT_TRUSTED)\n')
        return _ok_completed()

    self_cfg = binary.MacosSigningConfig(mode="p12", p12_path=p12, p12_password="pw")
    effective_self = binary.sign_macos_app_bundle(
        app, signing_config=self_cfg, repo_root=tmp_path, runner=fake_self_signed
    )
    assert effective_self.hardened_runtime is False
    assert effective_self.identity == sha1
    find_cmd = next(c for c in recorded if c[:2] == ["/usr/bin/security", "find-identity"])
    assert "-v" not in find_cmd
    codesign_cmds = [c for c in recorded if c[0] == "/usr/bin/codesign"]
    signed_targets = [Path(c[-1]) for c in codesign_cmds]
    assert signed_targets == [nested_bin, dylib, nested_fw, sidecar, main_exe, app]
    assert all("--timestamp=none" in c and "--options" not in c for c in codesign_cmds)
    assert all("--keychain" in c for c in codesign_cmds)
    assert "--identifier" in codesign_cmds[-1]
    assert "io.github.leoninew.conflua" in codesign_cmds[-1]
    assert recorded[-1][:2] == ["/usr/bin/security", "delete-keychain"]

    # Developer ID inside .p12 auto-enables hardened runtime, timestamp, and entitlements
    recorded.clear()

    def fake_dev_id(cmd: list[str], **_kw: object) -> subprocess.CompletedProcess[str]:
        recorded.append(list(cmd))
        if cmd[:2] == ["/usr/bin/security", "find-identity"]:
            return _ok_completed(f'  1) {sha1} "Developer ID Application: Acme (TEAM)"\n')
        return _ok_completed()

    effective_dev = binary.sign_macos_app_bundle(
        app, signing_config=self_cfg, repo_root=tmp_path, runner=fake_dev_id
    )
    assert effective_dev.hardened_runtime is True
    assert effective_dev.entitlements_file == entitlements
    dev_codesign = [c for c in recorded if c[0] == "/usr/bin/codesign"]
    assert all("--options" in c and "runtime" in c and "--timestamp" in c for c in dev_codesign)
    assert "--entitlements" not in dev_codesign[0]  # nested_bin
    assert "--entitlements" in dev_codesign[-3]  # sidecar
    assert "--entitlements" in dev_codesign[-2]  # main_exe
    assert "--entitlements" in dev_codesign[-1]  # app bundle

    # Canonical ad-hoc signs inside-out with --identifier on outer bundle
    recorded.clear()
    adhoc_cfg = binary.MacosSigningConfig(mode="adhoc")

    def fake_adhoc(cmd: list[str], **_kw: object) -> subprocess.CompletedProcess[str]:
        recorded.append(list(cmd))
        return _ok_completed()

    binary.sign_macos_app_bundle(
        app,
        signing_config=adhoc_cfg,
        repo_root=tmp_path,
        runner=fake_adhoc,
    )
    assert [Path(c[-1]) for c in recorded] == [nested_bin, dylib, nested_fw, sidecar, main_exe, app]
    assert recorded[-1] == [
        "/usr/bin/codesign",
        "--force",
        "--sign",
        "-",
        "--identifier",
        "io.github.leoninew.conflua",
        str(app),
    ]


def test_discover_macos_signing_targets_skips_symlink_entries(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    app = tmp_path / "dist" / "Conflua.app"
    main_exe = app / "Contents" / "MacOS" / "conflua"
    sidecar = app / "Contents" / "Resources" / "backend" / "conflua-cli"
    internal = app / "Contents" / "Resources" / "backend" / "_internal"
    real_fw = internal / "Foo.framework"
    symlink_fw = internal / "FooLink.framework"
    dylib = internal / "libfoo.dylib"
    symlink_lib = internal / "libfoo-link.dylib"
    real_fw.mkdir(parents=True)
    symlink_fw.mkdir(parents=True)
    for path, content in (
        (main_exe, b"\xcf\xfa\xed\xfe" + b"\x00" * 16),
        (sidecar, b"\xcf\xfa\xed\xfe" + b"\x00" * 16),
        (dylib, b"\xce\xfa\xed\xfe" + b"\x00" * 16),
        (symlink_lib, b"\xce\xfa\xed\xfe" + b"\x00" * 16),
    ):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)

    # Simulate symlink entries without requiring OS symlink privileges (e.g. unprivileged Windows).
    real_is_symlink = Path.is_symlink

    def fake_is_symlink(self: Path) -> bool:
        return self in {symlink_lib, symlink_fw} or real_is_symlink(self)

    monkeypatch.setattr(Path, "is_symlink", fake_is_symlink)

    macho_files, nested_bundles, found_sidecar, found_main = binary.discover_macos_signing_targets(
        app
    )
    assert macho_files == [dylib]
    assert nested_bundles == [real_fw]
    assert found_sidecar == sidecar
    assert found_main == main_exe


@pytest.mark.skipif(sys.platform == "win32", reason="POSIX symlink discovery test")
def test_discover_macos_signing_targets_skips_real_posix_symlinks(
    binary: ModuleType, tmp_path: Path
) -> None:
    app = tmp_path / "dist" / "Conflua.app"
    main_exe = app / "Contents" / "MacOS" / "conflua"
    sidecar = app / "Contents" / "Resources" / "backend" / "conflua-cli"
    internal = app / "Contents" / "Resources" / "backend" / "_internal"
    real_fw = internal / "Foo.framework"
    dylib = internal / "libfoo.dylib"
    real_fw.mkdir(parents=True)
    for path, content in (
        (main_exe, b"\xcf\xfa\xed\xfe" + b"\x00" * 16),
        (sidecar, b"\xcf\xfa\xed\xfe" + b"\x00" * 16),
        (dylib, b"\xce\xfa\xed\xfe" + b"\x00" * 16),
    ):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
    (internal / "libfoo-link.dylib").symlink_to(dylib.name)
    (internal / "FooLink.framework").symlink_to(real_fw.name)

    macho_files, nested_bundles, found_sidecar, found_main = binary.discover_macos_signing_targets(
        app
    )
    assert macho_files == [dylib]
    assert nested_bundles == [real_fw]
    assert found_sidecar == sidecar
    assert found_main == main_exe


def test_verify_macos_code_signature_enforces_strict_and_certificate_dr(
    binary: ModuleType, tmp_path: Path
) -> None:
    app = tmp_path / "Conflua.app"
    signed_cfg = binary.MacosSigningConfig(
        mode="p12", p12_path=tmp_path / "c.p12", p12_password="p"
    )

    # Passes for certificate-anchored DR
    def ok_signed(cmd: list[str], **_kw: object) -> subprocess.CompletedProcess[str]:
        if "--verify" in cmd:
            return _ok_completed()
        return _ok_completed(
            stdout=(
                'designated => identifier "io.github.leoninew.conflua" '
                'and certificate leaf = H"0123456789abcdef"\n'
            ),
            stderr="Identifier=io.github.leoninew.conflua\nSignature size=2048\n",
        )

    binary.verify_macos_code_signature(app, signing_config=signed_cfg, runner=ok_signed)

    # Ad-hoc allowed when signing_config mode is adhoc
    called: list[list[str]] = []

    def record_verify(cmd: list[str], **_kw: object) -> subprocess.CompletedProcess[str]:
        called.append(list(cmd))
        return _ok_completed()

    binary.verify_macos_code_signature(
        app,
        signing_config=binary.MacosSigningConfig(mode="adhoc"),
        runner=record_verify,
    )
    assert called == [
        ["/usr/bin/codesign", "--verify", "--deep", "--strict", "--verbose=2", str(app)]
    ]

    # Rejects broken signature
    with pytest.raises(ValueError, match="verification failed"):
        binary.verify_macos_code_signature(
            app,
            signing_config=binary.MacosSigningConfig(mode="adhoc"),
            runner=lambda cmd, **_kw: subprocess.CompletedProcess(
                args=cmd, returncode=1, stdout="", stderr="invalid signature"
            ),
        )

    # Rejects Signature=adhoc or cdhash-only DR in fixed-certificate mode
    for bad_stdout, bad_stderr, match in (
        (
            'designated => identifier "io.github.leoninew.conflua" and cdhash H"deadbeef"\n',
            "Signature=adhoc\n",
            "Signature=adhoc",
        ),
        (
            'designated => identifier "other.bundle.id" and certificate leaf = H"01"\n',
            "Signature size=2048\n",
            'identifier "io.github.leoninew.conflua"',
        ),
        (
            'designated => identifier "io.github.leoninew.conflua" and cdhash H"deadbeef"\n',
            "Signature size=2048\n",
            "certificate",
        ),
    ):

        def bad_runner(
            cmd: list[str],
            *_a: object,
            _out: str = bad_stdout,
            _err: str = bad_stderr,
            **_kw: object,
        ) -> subprocess.CompletedProcess[str]:
            if "--verify" in cmd:
                return _ok_completed()
            return _ok_completed(stdout=_out, stderr=_err)

        with pytest.raises(ValueError, match=match):
            binary.verify_macos_code_signature(app, signing_config=signed_cfg, runner=bad_runner)


def test_main_restart_delegates_to_desktop_restart_and_validates_flags(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    captured: list[list[str]] = []

    def fake_run_restart(argv: list[str]) -> int:
        captured.append(list(argv))
        return 0

    monkeypatch.setattr(binary, "_run_desktop_restart", fake_run_restart)
    install_dir = tmp_path / "Applications"
    log_file = tmp_path / "restart.log"
    monkeypatch.setattr(
        binary.sys,
        "argv",
        [
            "desktop_build.py",
            "--build",
            "--restart",
            "--fast",
            "--skip-web-build",
            "--detach",
            "--delay",
            "5",
            "--install-dir",
            str(install_dir),
            "--no-restart",
            "--log-file",
            str(log_file),
        ],
    )

    binary.main()

    assert captured == [
        [
            "--detach",
            "--delay",
            "5",
            "--fast",
            "--skip-web-build",
            "--install-dir",
            str(install_dir),
            "--no-restart",
            "--log-file",
            str(log_file),
        ]
    ]

    monkeypatch.setattr(binary, "_run_desktop_restart", lambda _argv: 7)
    monkeypatch.setattr(binary.sys, "argv", ["desktop_build.py", "--build", "--restart"])
    with pytest.raises(SystemExit) as exc_info:
        binary.main()
    assert exc_info.value.code == 7

    for invalid_argv in (
        ["desktop_build.py", "--build", "--fast"],
        ["desktop_build.py", "--build", "--install-dir", str(install_dir)],
        ["desktop_build.py", "--restart", "--bundle"],
        ["desktop_build.py", "--restart", "--smoke"],
        ["desktop_build.py", "--restart", "--check-version"],
        ["desktop_build.py", "--restart", "--package", str(tmp_path)],
        ["desktop_build.py", "--restart", "--target-arch", "amd64"],
        ["desktop_build.py", "--check-version", "--target-arch", "amd64"],
        ["desktop_build.py", "--bundle", "--target-arch", "x64"],
        ["desktop_build.py", "--restart", "--delay", "-1"],
    ):
        monkeypatch.setattr(binary.sys, "argv", invalid_argv)
        with pytest.raises(SystemExit) as exc_info:
            binary.main()
        assert exc_info.value.code == 2


def test_resolve_rust_target_triple_and_commands(binary: ModuleType, tmp_path: Path) -> None:
    assert binary.resolve_rust_target_triple("windows", "x64", host_architecture="x64") is None
    assert binary.resolve_rust_target_triple("macos", "arm64", host_architecture="arm64") is None
    assert binary.resolve_rust_target_triple("macos", "amd64", host_architecture="amd64") is None
    assert (
        binary.resolve_rust_target_triple("macos", "amd64", host_architecture="arm64")
        == "x86_64-apple-darwin"
    )
    assert (
        binary.resolve_rust_target_triple("macos", "arm64", host_architecture="amd64")
        == "aarch64-apple-darwin"
    )

    with pytest.raises(ValueError, match="Unsupported desktop target architecture for windows"):
        binary.resolve_rust_target_triple("windows", "amd64", host_architecture="x64")
    with pytest.raises(ValueError, match="Unsupported desktop target architecture for macos"):
        binary.resolve_rust_target_triple("macos", "x64", host_architecture="arm64")
    with pytest.raises(ValueError, match="Unsupported desktop build platform"):
        binary.resolve_rust_target_triple("linux", "amd64", host_architecture="amd64")

    assert binary.rust_sidecar_build_command("/tools/cargo", target="x86_64-apple-darwin") == [
        "/tools/cargo",
        "build",
        "--release",
        "-p",
        "conflua-cli",
        "--locked",
        "--target",
        "x86_64-apple-darwin",
    ]
    assert binary.cargo_build_command("/tools/cargo", target="x86_64-apple-darwin") == [
        "/tools/cargo",
        "build",
        "--release",
        "--features",
        "custom-protocol",
        "--manifest-path",
        "desktop/Cargo.toml",
        "--locked",
        "--target",
        "x86_64-apple-darwin",
    ]

    (tmp_path / "Cargo.toml").write_text("[workspace]\n", encoding="utf-8")
    assert (
        binary.resolve_cargo_target_release_dir(tmp_path, target="x86_64-apple-darwin")
        == tmp_path / "target" / "x86_64-apple-darwin" / "release"
    )
    assert binary.resolve_cargo_target_release_dir(tmp_path) == tmp_path / "target" / "release"


def test_cross_compile_macos_amd64_on_arm64_builds_from_target_triple(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    version = "0.251.0"
    repo_root = tmp_path / "repo"
    (repo_root / "Cargo.toml").parent.mkdir(parents=True, exist_ok=True)
    (repo_root / "Cargo.toml").write_text("[workspace]\n", encoding="utf-8")
    (repo_root / "assets").mkdir(parents=True)
    (repo_root / "config").mkdir(parents=True)
    (repo_root / "config" / "conflua.yaml").write_text("server: {}\n", encoding="utf-8")
    (repo_root / "web" / "dist").mkdir(parents=True)
    (repo_root / "web" / "dist" / "index.html").write_text("<html></html>", encoding="utf-8")
    (repo_root / "web" / "dist" / "conflua.png").write_bytes(b"png")
    source_root = Path(__file__).resolve().parents[3]
    shutil.copytree(source_root / "plugins" / "conflua", repo_root / "plugins" / "conflua")
    shutil.copytree(source_root / ".claude-plugin", repo_root / ".claude-plugin")
    shutil.copytree(source_root / ".agents", repo_root / ".agents")
    create_plugin_manifests(repo_root / "plugins" / "conflua", version)
    shutil.copy2(
        source_root / "assets" / "conflua-macos.png", repo_root / "assets" / "conflua-macos.png"
    )

    events: list[list[str]] = []

    def fake_run_step(label: str, command: list[str], cwd: Path, env: dict[str, str]) -> None:
        events.append(list(command))
        target_dir = repo_root / "target" / "x86_64-apple-darwin" / "release"
        target_dir.mkdir(parents=True, exist_ok=True)
        if "-p" in command and "conflua-cli" in command:
            cli_out = target_dir / "conflua-cli"
            cli_out.write_bytes(b"x86-64-cli")
            cli_out.chmod(0o755)
        elif "--manifest-path" in command:
            shell_out = target_dir / "conflua"
            shell_out.write_bytes(b"x86-64-shell")
            shell_out.chmod(0o755)

    def fake_icon(_source: Path, target: Path) -> None:
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(b"icns-stub")

    monkeypatch.setattr(
        binary,
        "sign_macos_app_bundle",
        lambda app, **_kw: _kw["signing_config"],
    )
    app_bundle = binary.build_tauri_package(
        repo_root=repo_root,
        skip_web_build=True,
        env={"PATH": "/tools"},
        run_step=fake_run_step,
        which=lambda name, path=None: f"/tools/{name}" if name == "cargo" else None,
        system="macos",
        version=version,
        icon_generator=fake_icon,
        macos_signing=binary.MacosSigningConfig(mode="adhoc"),
        cargo_target="x86_64-apple-darwin",
    )
    assert events == [
        [
            "/tools/cargo",
            "build",
            "--release",
            "-p",
            "conflua-cli",
            "--locked",
            "--target",
            "x86_64-apple-darwin",
        ],
        [
            "/tools/cargo",
            "build",
            "--release",
            "--features",
            "custom-protocol",
            "--manifest-path",
            "desktop/Cargo.toml",
            "--locked",
            "--target",
            "x86_64-apple-darwin",
        ],
    ]
    assert (app_bundle / "Contents" / "MacOS" / "conflua").read_bytes() == b"x86-64-shell"
    assert (
        app_bundle / "Contents" / "Resources" / "backend" / "conflua-cli"
    ).read_bytes() == b"x86-64-cli"


def test_main_macos_cross_target_arch_archives_amd64_and_rejects_invalid(
    binary: ModuleType,
    tmp_path: Path,
    monkeypatch: MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    package = create_package(tmp_path / "dist", "macos", version="0.251.0")
    output_file = tmp_path / "github_output.txt"
    monkeypatch.setenv("GITHUB_OUTPUT", str(output_file))
    monkeypatch.setattr(binary, "ROOT", tmp_path)
    monkeypatch.setattr(binary, "package_target", lambda: ("macos", "arm64"))
    monkeypatch.setattr(binary, "project_version", lambda: "0.251.0")
    monkeypatch.setattr(
        binary,
        "resolve_macos_signing_config",
        lambda *_a, **_kw: binary.MacosSigningConfig(mode="adhoc"),
    )
    build_mock = Mock(return_value=package)
    monkeypatch.setattr(binary, "build_tauri_package", build_mock)
    monkeypatch.setattr(binary.subprocess, "check_output", Mock(return_value="x86_64\n"))
    monkeypatch.setattr(binary, "verify_macos_code_signature", Mock())
    monkeypatch.setattr(binary, "verify_macos_no_openssl_linkage", Mock())
    monkeypatch.setattr(binary, "smoke_cli", Mock())

    def fake_archive(pkg: Path, arch: Path, system: str) -> None:
        assert pkg == package
        assert system == "macos"
        arch.write_bytes(b"fake-macos-amd64-zip")

    monkeypatch.setattr(binary, "archive_package", fake_archive)
    monkeypatch.setattr(
        binary.sys,
        "argv",
        ["desktop_build.py", "--build", "--skip-web-build", "--target-arch", "amd64"],
    )

    binary.main()

    assert build_mock.call_args.kwargs["cargo_target"] == "x86_64-apple-darwin"
    expected_archive = tmp_path / "dist" / "conflua-0.251.0-macos-amd64.zip"
    expected_sha = tmp_path / "dist" / "conflua-0.251.0-macos-amd64.zip.sha256"
    assert expected_archive.is_file()
    assert expected_sha.is_file()
    assert output_file.read_text(encoding="utf-8") == (
        f"package={package.as_posix()}\n"
        f"artifact_name=conflua-0.251.0-macos-amd64\n"
        f"archive={expected_archive.as_posix()}\n"
        f"sha256={expected_sha.as_posix()}\n"
    )

    # Smoke-testing an existing amd64 bundle on arm64 host validates x86_64 and skips build
    smoke_mcp_mock = AsyncMock()
    smoke_embedded_mock = Mock(return_value={"readyMs": 42.0, "rssMib": 64.0})
    monkeypatch.setattr(binary, "smoke_mcp", smoke_mcp_mock)
    monkeypatch.setattr(binary, "smoke_embedded_desktop", smoke_embedded_mock)
    monkeypatch.setattr(
        binary.sys,
        "argv",
        ["desktop_build.py", "--smoke", "--target-arch", "amd64"],
    )
    binary.main()
    cli_exe = package / "Contents" / "Resources" / "backend" / "conflua-cli"
    app_exe = package / "Contents" / "MacOS" / "conflua"
    smoke_mcp_mock.assert_awaited_once_with(cli_exe, package.parent)
    smoke_embedded_mock.assert_called_once_with(app_exe, package.parent)

    # Unsupported target arch for windows fails clearly
    monkeypatch.setattr(binary, "package_target", lambda: ("windows", "x64"))
    monkeypatch.setattr(
        binary.sys,
        "argv",
        ["desktop_build.py", "--build", "--target-arch", "amd64"],
    )
    with pytest.raises(SystemExit) as exc_info:
        binary.main()
    assert exc_info.value.code == 1
    assert "Unsupported desktop target architecture for windows" in capsys.readouterr().err
