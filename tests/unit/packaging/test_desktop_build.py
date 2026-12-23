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
    runtime = package / "Contents" / "Frameworks" if is_macos else package / "_internal"
    icon = "conflua-macos.png" if is_macos else "conflua.ico"
    for relative in (
        f"resources/assets/{icon}",
        "resources/config/conflua.yaml",
        "resources/web/dist/index.html",
        "resources/web/dist/conflua.png",
        "resources/alembic.ini",
        "resources/migrations/sqlite/env.py",
        "resources/plugins/conflua/.claude-plugin/mcp.json",
        "resources/plugins/conflua/.codex-plugin/mcp.json",
        "conflua/logging.yaml",
        "webview/js/api.js",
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
        (executables / "conflua.com").touch()
        write_pe(executable, 2)
        write_pe(runtime / "conflua-cli.exe", 3)
        (runtime / "conflua.pyz").touch()
    if is_macos:
        resources = package / "Contents" / "Resources"
        resources.mkdir()
        (resources / "conflua.icns").touch()
        with (package / "Contents" / "Info.plist").open("wb") as output:
            plistlib.dump(
                {
                    "CFBundleExecutable": "conflua",
                    "CFBundleShortVersionString": version,
                    "CFBundleVersion": version,
                    "CFBundleIconFile": "conflua.icns",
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

    executable = binary.validate_package(package, system, architecture, "0.48.2")

    assert executable.name == ("conflua" if system == "macos" else "conflua.exe")
    assert inspect_arch.call_count == (1 if system == "macos" else 0)
    assert verify_sig.call_count == (1 if system == "macos" else 0)


@pytest.mark.parametrize("extra", ["conflua-gui.exe", "extra.com"])
def test_validate_package_rejects_unexpected_windows_binaries(
    binary: ModuleType, tmp_path: Path, extra: str
) -> None:
    package = create_package(tmp_path, "windows")
    (package / extra).touch()

    with pytest.raises(ValueError, match="Unexpected desktop executables"):
        binary.validate_package(package, "windows", "x64", "0.48.2")


@pytest.mark.parametrize(
    "relative", ["conflua.com", "_internal/conflua-cli.exe", "_internal/conflua.pyz"]
)
def test_validate_package_requires_windows_cli_entries(
    binary: ModuleType, tmp_path: Path, relative: str
) -> None:
    package = create_package(tmp_path, "windows")
    (package / relative).unlink()

    with pytest.raises(FileNotFoundError, match=Path(relative).name):
        binary.validate_package(package, "windows", "x64", "0.48.2")


@pytest.mark.parametrize(
    ("relative", "wrong"), [("conflua.exe", 3), ("_internal/conflua-cli.exe", 2)]
)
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
    runtime = package / ("Contents/Frameworks" if system == "macos" else "_internal")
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
    (plugin / relative).write_text('{"name": "conflua", "version": "0.1.0"}', encoding="utf-8")
    monkeypatch.setattr(binary, "ROOT", tmp_path)
    monkeypatch.setattr(binary, "__version__", "0.48.2")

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
        assert "conflua/conflua.com" in output.namelist()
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


def test_isolated_package_smokes_each_windows_entry(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    package = create_package(tmp_path / "isolated package", "windows")
    cli = package / "_internal/conflua-cli.exe"
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr(
        binary.sys,
        "argv",
        ["desktop_build.py", "--smoke", "--package", str(package.relative_to(tmp_path))],
    )
    monkeypatch.setattr(binary, "package_target", lambda: ("windows", "x64"))
    monkeypatch.setattr(binary, "project_version", lambda: "0.48.2")
    monkeypatch.setattr(binary, "build_windows_cli_shim", Mock())
    validate_pyz = Mock()
    monkeypatch.setattr(binary, "validate_pyz_hygiene", validate_pyz)
    smoke = AsyncMock()
    monkeypatch.setattr(binary, "smoke_mcp", smoke)
    run = Mock(
        side_effect=[Mock(stdout=b"Usage: conflua"), Mock(returncode=2, stderr=b"invalid")] * 3
    )
    monkeypatch.setattr(binary.subprocess, "run", run)

    binary.main()

    validate_pyz.assert_called_once_with(package, "windows")

    assert [entry.args[0] for entry in run.call_args_list] == [
        [str(target), argument]
        for target in (package / "conflua.exe", package / "conflua.com", cli)
        for argument in ("--help", "--invalid-smoke-option")
    ]
    smoke.assert_awaited_once_with(cli, package.parent)


def test_macos_app_icon_has_hig_margins_and_encodes_as_icns() -> None:
    import io

    from PIL import Image

    root = Path(__file__).resolve().parents[3]
    icon_path = root / "assets" / "conflua-macos.png"
    assert icon_path.is_file()

    with Image.open(icon_path) as image:
        assert image.size == (1024, 1024)
        assert image.mode == "RGBA"
        alpha = image.getchannel("A")
        # Outer border must stay transparent (Apple HIG 100px inset around 824x824 icon)
        assert alpha.getpixel((0, 512)) == 0
        assert alpha.getpixel((1023, 512)) == 0
        assert alpha.getpixel((512, 0)) == 0
        assert alpha.getpixel((512, 1023)) == 0
        opaque_bbox = alpha.point(lambda a: 255 if a >= 200 else 0).getbbox()
        assert opaque_bbox == (100, 100, 924, 924)

        icns_buffer = io.BytesIO()
        image.save(icns_buffer, format="ICNS")
        assert icns_buffer.getvalue()[:4] == b"icns"

    # Tauri config must reference the HIG-padded macOS .icns and declare custom-protocol
    # so release builds disable cfg(dev) and dev builds do not fall back to unpadded conflua.png
    tauri_conf = json.loads((root / "desktop" / "tauri.conf.json").read_text(encoding="utf-8"))
    assert "icons/conflua-macos.icns" in tauri_conf["bundle"]["icon"]
    desktop_icns = root / "desktop" / "icons" / "conflua-macos.icns"
    assert desktop_icns.is_file() and desktop_icns.read_bytes()[:4] == b"icns"
    with Image.open(desktop_icns) as icns_image:
        icns_alpha = icns_image.convert("RGBA").getchannel("A")
        w, h = icns_image.size
        assert icns_alpha.getpixel((0, h // 2)) == 0
        assert icns_alpha.getpixel((w // 2, h // 2)) == 255
    cargo_toml = (root / "desktop" / "Cargo.toml").read_text(encoding="utf-8")
    assert 'custom-protocol = ["tauri/custom-protocol"]' in cargo_toml


def test_start_webview_uses_padded_macos_icon_on_darwin(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    import sys

    from conflua.bootstrap.desktop.pywebview import launch as desktop_launch

    webview_api = Mock()
    monkeypatch.setattr(sys, "platform", "darwin")
    desktop_launch._start_webview(webview_api, storage_path=tmp_path / "web", resources=tmp_path)
    assert webview_api.start.call_args.kwargs["gui"] == "cocoa"
    assert webview_api.start.call_args.kwargs["icon"] == str(
        tmp_path / "assets" / "conflua-macos.png"
    )

    webview_api.reset_mock()
    monkeypatch.setattr(sys, "platform", "win32")
    desktop_launch._start_webview(webview_api, storage_path=tmp_path / "web", resources=tmp_path)
    assert webview_api.start.call_args.kwargs["gui"] == "edgechromium"
    assert webview_api.start.call_args.kwargs["icon"] == str(tmp_path / "assets" / "conflua.ico")


def test_validate_pyz_hygiene_windows_and_macos(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    import PyInstaller.archive.readers as readers  # type: ignore[import-untyped]

    win_pkg = create_package(tmp_path / "win", "windows")
    mac_pkg = create_package(tmp_path / "mac", "macos")

    embedded_by_name = {
        "conflua.exe": Mock(toc={}),
        "conflua-cli.exe": Mock(toc={}),
        "conflua": Mock(toc={"conflua": (1, 0, 10), "uvicorn": (1, 10, 20)}),
    }

    def fake_carchive(path: str) -> Mock:
        archive = Mock()
        archive.open_embedded_archive.return_value = embedded_by_name[Path(path).name]
        return archive

    shared_toc: dict[str, tuple[int, int, int]] = {"conflua": (1, 0, 10), "fastapi": (1, 10, 20)}
    monkeypatch.setattr(readers, "CArchiveReader", fake_carchive)
    monkeypatch.setattr(readers, "ZlibArchiveReader", lambda path: Mock(toc=shared_toc))

    binary.validate_pyz_hygiene(win_pkg, "windows")
    binary.validate_pyz_hygiene(mac_pkg, "macos")

    # Reject duplicated bytecode embedded in Windows CLI executable
    embedded_by_name["conflua-cli.exe"] = Mock(toc={"conflua": (1, 0, 10)})
    with pytest.raises(ValueError, match="Expected empty embedded PYZ in conflua-cli.exe"):
        binary.validate_pyz_hygiene(win_pkg, "windows")
    embedded_by_name["conflua-cli.exe"] = Mock(toc={})

    # Reject dev-only modules in shared Windows PYZ or macOS embedded PYZ
    shared_toc["pygments.lexers"] = (0, 30, 40)
    with pytest.raises(ValueError, match="Unexpected dev-only modules in packaged PYZ: pygments"):
        binary.validate_pyz_hygiene(win_pkg, "windows")

    embedded_by_name["conflua"] = Mock(toc={"conflua": (1, 0, 10), "mypy.nodes": (0, 20, 30)})
    with pytest.raises(ValueError, match="Unexpected dev-only modules in packaged PYZ: mypy"):
        binary.validate_pyz_hygiene(mac_pkg, "macos")


def test_shared_pyz_runtime_hook_mounts_archive_and_reinstalls_ctypes(
    tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    import sys
    import threading

    hook_path = (
        Path(__file__).resolve().parents[3] / "packaging" / "pywebview" / "pyi_rth_shared_pyz.py"
    )
    spec = spec_from_file_location("conflua_shared_pyz_hook", hook_path)
    assert spec is not None and spec.loader is not None
    hook = module_from_spec(spec)
    spec.loader.exec_module(hook)

    mounted_archive = object()
    reader_calls: list[tuple[str, int, bool]] = []

    class FakeZlibArchiveReader:
        def __init__(self, path: str, start_offset: int = 0, check_pymagic: bool = False) -> None:
            reader_calls.append((path, start_offset, check_pymagic))
            self.marker = mounted_archive

    class FakeFinder:
        def __init__(self) -> None:
            self._pyz_archive: object = None

    fake_archive_mod = ModuleType("pyimod01_archive")
    fake_archive_mod.ZlibArchiveReader = FakeZlibArchiveReader  # type: ignore[attr-defined]

    fake_importers_mod = ModuleType("pyimod02_importers")
    fake_importers_mod.pyz_archive = None  # type: ignore[attr-defined]
    fake_importers_mod._pyz_tree_lock = threading.RLock()  # type: ignore[attr-defined]
    fake_importers_mod._pyz_tree = {"stale": {}}  # type: ignore[attr-defined]
    fake_importers_mod.PyiFrozenFinder = FakeFinder  # type: ignore[attr-defined]

    ctypes_install = Mock()
    fake_ctypes_mod = ModuleType("pyimod03_ctypes")
    fake_ctypes_mod.install = ctypes_install  # type: ignore[attr-defined]

    meipass = str(tmp_path / "_internal")
    cached_finder = FakeFinder()
    other_finder = object()
    monkeypatch.setitem(sys.modules, "pyimod01_archive", fake_archive_mod)
    monkeypatch.setitem(sys.modules, "pyimod02_importers", fake_importers_mod)
    monkeypatch.setitem(sys.modules, "pyimod03_ctypes", fake_ctypes_mod)
    monkeypatch.setattr(sys, "_MEIPASS", meipass, raising=False)
    monkeypatch.setitem(sys.path_importer_cache, meipass, cached_finder)
    monkeypatch.setitem(sys.path_importer_cache, meipass + "/sub", cached_finder)
    monkeypatch.setitem(sys.path_importer_cache, "/unrelated", other_finder)

    hook.install_shared_pyz()

    assert reader_calls == [(str(Path(meipass) / "conflua.pyz"), 0, True)]
    assert getattr(fake_importers_mod.pyz_archive, "marker", None) is mounted_archive
    assert fake_importers_mod._pyz_tree is None
    assert cached_finder._pyz_archive is fake_importers_mod.pyz_archive
    assert meipass not in sys.path_importer_cache
    assert sys.path_importer_cache["/unrelated"] is other_finder
    ctypes_install.assert_called_once_with()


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


def _write_tauri_version_files(root: Path, version: str) -> None:
    desktop = root / "desktop"
    desktop.mkdir(parents=True, exist_ok=True)
    (desktop / "tauri.conf.json").write_text(
        json.dumps({"productName": "Conflua", "version": version}), encoding="utf-8"
    )
    (desktop / "Cargo.toml").write_text(
        f'[package]\nname = "conflua-desktop"\nversion = "{version}"\n\n'
        '[dependencies]\nurl = "2"\n',
        encoding="utf-8",
    )


def test_project_version_checks_tauri_config_and_cargo_toml(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    create_plugin_manifests(tmp_path / "plugins/conflua", "0.48.2")
    _write_tauri_version_files(tmp_path, "0.48.2")
    monkeypatch.setattr(binary, "ROOT", tmp_path)
    monkeypatch.setattr(binary, "__version__", "0.48.2")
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


def test_build_desktop_package_runs_web_before_hook_and_pyinstaller(
    binary: ModuleType, tmp_path: Path
) -> None:
    events: list[object] = []

    def fake_run_step(label: str, command: list[str], cwd: Path, env: dict[str, str]) -> None:
        events.append((cwd, list(command)))

    binary.build_desktop_package(
        repo_root=tmp_path,
        env={"PATH": "/tools"},
        run_step=fake_run_step,
        before_pyinstaller=lambda: events.append("before_pyinstaller"),
        which=lambda name, path=None: f"/tools/{name}" if name in {"uv", "pnpm"} else None,
        system="windows",
    )

    assert events == [
        (tmp_path / "web", ["/tools/pnpm", "build"]),
        "before_pyinstaller",
        (
            tmp_path,
            [
                "/tools/uv",
                "run",
                "--locked",
                "--no-sync",
                "pyinstaller",
                "--noconfirm",
                "--clean",
                "--distpath",
                "dist",
                "--workpath",
                "build/pyinstaller",
                "packaging/pywebview/conflua.spec",
            ],
        ),
    ]

    events.clear()
    binary.build_desktop_package(
        repo_root=tmp_path,
        skip_web_build=True,
        env={"PATH": "/tools"},
        run_step=fake_run_step,
        which=lambda name, path=None: f"/tools/{name}" if name == "uv" else None,
        system="windows",
    )
    assert len(events) == 1
    assert events[0] == (
        tmp_path,
        binary.pyinstaller_build_command("/tools/uv"),
    )


def _create_tauri_package(root: Path, version: str = "0.228.0") -> Path:
    package = create_package(root, "windows", version=version)
    # Remove PyWebView-only files and move conflua-cli.exe to top-level flat layout.
    (package / "conflua.com").unlink()
    cli_src = package / "_internal" / "conflua-cli.exe"
    cli_dst = package / "conflua-cli.exe"
    cli_src.replace(cli_dst)
    (package / "_internal" / "conflua.pyz").unlink()
    shutil.rmtree(package / "_internal" / "webview")
    return package


def test_build_tauri_package_runs_web_pyinstaller_cargo_and_copies_shell(
    binary: ModuleType, tmp_path: Path
) -> None:
    events: list[object] = []

    def fake_run_step(label: str, command: list[str], cwd: Path, env: dict[str, str]) -> None:
        events.append((cwd, list(command)))
        if "cargo" in command[0]:
            shell_out = tmp_path / "desktop" / "target" / "release" / "conflua.exe"
            shell_out.parent.mkdir(parents=True, exist_ok=True)
            shell_out.write_bytes(b"tauri-exe")

    package_dir = binary.build_tauri_package(
        repo_root=tmp_path,
        system="windows",
        env={"PATH": "/tools"},
        run_step=fake_run_step,
        which=lambda name, path=None: f"/tools/{name}" if name in {"uv", "pnpm", "cargo"} else None,
    )
    assert package_dir == tmp_path / "dist" / "tauri" / "conflua"
    assert (package_dir / "conflua.exe").read_bytes() == b"tauri-exe"
    assert events == [
        (tmp_path / "web", ["/tools/pnpm", "build"]),
        (
            tmp_path,
            [
                "/tools/uv",
                "run",
                "--locked",
                "--no-sync",
                "pyinstaller",
                "--noconfirm",
                "--clean",
                "--distpath",
                "dist/tauri",
                "--workpath",
                "build/pyinstaller-tauri",
                "packaging/tauri/backend.spec",
            ],
        ),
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


def test_validate_tauri_package_hygiene_and_sha256(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    import PyInstaller.archive.readers as readers

    pkg = _create_tauri_package(tmp_path / "tauri", version="0.228.0")
    executable = binary.validate_package(pkg, "windows", "x64", "0.228.0", edition="tauri")
    assert executable == pkg / "conflua.exe"

    # Reject leaked webview artifact in _internal/
    (pkg / "_internal" / "webview").mkdir()
    with pytest.raises(ValueError, match="Unexpected dev-only artifacts.*webview"):
        binary.validate_package(pkg, "windows", "x64", "0.228.0", edition="tauri")
    shutil.rmtree(pkg / "_internal" / "webview")

    # Reject unexpected conflua.com in Tauri package
    (pkg / "conflua.com").write_bytes(b"shim")
    with pytest.raises(ValueError, match="Unexpected desktop executables"):
        binary.validate_package(pkg, "windows", "x64", "0.228.0", edition="tauri")
    (pkg / "conflua.com").unlink()

    # PYZ hygiene verifies embedded PYZ inside conflua-cli.exe excludes webview/clr/dev
    toc: dict[str, tuple[int, int, int]] = {"conflua": (1, 0, 10), "uvicorn": (1, 10, 20)}
    monkeypatch.setattr(
        readers,
        "CArchiveReader",
        lambda _path: Mock(open_embedded_archive=lambda _name: Mock(toc=toc)),
    )
    binary.validate_pyz_hygiene(pkg, "windows", edition="tauri")

    toc["webview.window"] = (1, 20, 30)
    with pytest.raises(ValueError, match="Unexpected dev-only modules.*webview"):
        binary.validate_pyz_hygiene(pkg, "windows", edition="tauri")

    # SHA-256 sidecar file matches standard sha256sum format
    sample = tmp_path / "conflua-0.228.0-windows-x64-tauri.zip"
    sample.write_bytes(b"zip-bytes")
    sha_path = binary.write_sha256_file(sample)
    assert sha_path == tmp_path / "conflua-0.228.0-windows-x64-tauri.zip.sha256"
    content = sha_path.read_text(encoding="utf-8")
    assert content.endswith("  conflua-0.228.0-windows-x64-tauri.zip\n")
    assert len(content.split()[0]) == 64


def test_generate_and_validate_updater_manifest(binary: ModuleType) -> None:
    manifest = binary.generate_updater_manifest(
        version="v0.236.0",
        notes="Bug fixes and updater support",
        pub_date="2026-12-23T09:00:00Z",
        installer_url="https://github.com/leoninew/conflua/releases/download/v0.236.0/conflua-0.236.0-windows-x64-tauri-setup.exe",
        signature="dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWdu",
    )
    assert manifest == {
        "version": "0.236.0",
        "notes": "Bug fixes and updater support",
        "pub_date": "2026-12-23T09:00:00Z",
        "platforms": {
            "windows-x86_64": {
                "signature": "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWdu",
                "url": "https://github.com/leoninew/conflua/releases/download/v0.236.0/conflua-0.236.0-windows-x64-tauri-setup.exe",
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


def test_build_tauri_bundle_requires_signing_key_and_produces_signed_artifacts(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    # Missing signing key fails clearly unless --unsigned-bundle is passed
    with pytest.raises(RuntimeError, match="TAURI_SIGNING_PRIVATE_KEY.*--unsigned-bundle"):
        binary.build_tauri_bundle(
            repo_root=tmp_path,
            version="0.236.0",
            env={"PATH": "/tools"},
            which=lambda name, path=None: (
                f"/tools/{name}" if name in {"uv", "pnpm", "cargo", "cargo-tauri"} else None
            ),
        )

    # CLI exits cleanly with code 1 and readable stderr error when key is missing
    monkeypatch.setattr(binary, "project_version", lambda: "0.236.0")
    monkeypatch.setattr(binary, "package_target", lambda: ("windows", "x64"))
    monkeypatch.delenv("TAURI_SIGNING_PRIVATE_KEY", raising=False)
    monkeypatch.delenv("TAURI_SIGNING_PRIVATE_KEY_PATH", raising=False)
    monkeypatch.setattr(binary.sys, "argv", ["desktop_build.py", "--edition", "tauri", "--bundle"])
    with pytest.raises(SystemExit) as exc_info:
        binary.main()
    assert exc_info.value.code == 1
    assert "TAURI_SIGNING_PRIVATE_KEY" in capsys.readouterr().err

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

    def fake_run_step(label: str, command: list[str], cwd: Path, env: dict[str, str]) -> None:
        events.append((cwd, list(command)))
        if "pyinstaller" in command:
            cli_out = tmp_path / "dist" / "tauri" / "conflua" / "conflua-cli.exe"
            cli_out.parent.mkdir(parents=True, exist_ok=True)
            cli_out.write_bytes(b"sidecar-exe")
        elif "tauri" in command:
            cfg_path = Path(command[command.index("--config") + 1])
            captured_configs.append(json.loads(cfg_path.read_text(encoding="utf-8")))
            nsis_dir = tmp_path / "desktop" / "target" / "release" / "bundle" / "nsis"
            nsis_dir.mkdir(parents=True, exist_ok=True)
            installer = nsis_dir / "Conflua_0.236.0_x64-setup.exe"
            installer.write_bytes(b"MZ-signed-nsis-installer")
            installer.with_name(f"{installer.name}.sig").write_text(
                "MINISIGN-SIGNATURE-BODY\n", encoding="utf-8"
            )

    signed_outputs = binary.build_tauri_bundle(
        repo_root=tmp_path,
        version="0.236.0",
        notes="Release notes 0.236.0",
        pub_date="2026-12-23T09:15:00Z",
        env={
            "PATH": "/tools",
            "TAURI_SIGNING_PRIVATE_KEY": "secret-minisign-key",
            "TAURI_UPDATER_PUBKEY": "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmtleQ==",
            "CONFLUA_WIN_SIGN_COMMAND": "signtool sign /fd SHA256 {file}",
        },
        run_step=fake_run_step,
        which=lambda name, path=None: (
            f"/tools/{name}" if name in {"uv", "pnpm", "cargo", "cargo-tauri"} else None
        ),
    )
    assert (
        signed_outputs["installer"]
        == tmp_path / "dist" / "conflua-0.236.0-windows-x64-tauri-setup.exe"
    )
    assert signed_outputs["installer_sha256"].is_file()
    assert (
        signed_outputs["installer_sig"].read_text(encoding="utf-8").strip()
        == "MINISIGN-SIGNATURE-BODY"
    )
    # Verify --config override injected flat bundle.resources, signCommand, and optional pubkey
    assert captured_configs == [
        {
            "version": "0.236.0",
            "bundle": {
                "resources": {
                    "../dist/tauri/conflua/conflua-cli.exe": "conflua-cli.exe",
                    "../dist/tauri/conflua/_internal": "_internal",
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
        "url": "https://github.com/leoninew/conflua/releases/download/v0.236.0/conflua-0.236.0-windows-x64-tauri-setup.exe",
    }
    assert signed_outputs["latest_json_sha256"].is_file()
    # Direct Authenticode hook ran ONLY for sidecar before tauri build (not after .sig!)
    sign_commands = [cmd for _cwd, cmd in events if cmd[0] == "signtool"]
    assert len(sign_commands) == 1
    assert sign_commands[0][-1].endswith("conflua-cli.exe")

    # Unsigned local verification skips signing key, disables createUpdaterArtifacts, omits .sig
    unsigned_root = tmp_path / "unsigned"
    unsigned_root.mkdir()
    unsigned_configs: list[dict[str, object]] = []

    def fake_unsigned_step(label: str, command: list[str], cwd: Path, env: dict[str, str]) -> None:
        if "--bundles" in command:
            cfg_path = Path(command[command.index("--config") + 1])
            unsigned_configs.append(json.loads(cfg_path.read_text(encoding="utf-8")))
            nsis_dir = unsigned_root / "desktop" / "target" / "release" / "bundle" / "nsis"
            nsis_dir.mkdir(parents=True, exist_ok=True)
            (nsis_dir / "Conflua_0.236.0_x64-setup.exe").write_bytes(b"MZ-unsigned")

    unsigned_outputs = binary.build_tauri_bundle(
        repo_root=unsigned_root,
        version="0.236.0",
        skip_web_build=True,
        unsigned_bundle=True,
        env={"PATH": "/tools"},
        run_step=fake_unsigned_step,
        which=lambda name, path=None: f"/tools/{name}" if name in {"uv", "pnpm"} else None,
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
                    "../dist/tauri/conflua/conflua-cli.exe": "conflua-cli.exe",
                    "../dist/tauri/conflua/_internal": "_internal",
                },
            },
        }
    ]


def _create_macos_tauri_sidecar_output(dist_conflua: Path, version: str = "0.238.0") -> None:
    """Populate a fake PyInstaller onedir output for macOS Tauri sidecar."""
    runtime = dist_conflua / "_internal"
    for relative in (
        "resources/assets/conflua-macos.png",
        "resources/config/conflua.yaml",
        "resources/web/dist/index.html",
        "resources/web/dist/conflua.png",
        "resources/alembic.ini",
        "resources/migrations/sqlite/env.py",
        "resources/plugins/conflua/.claude-plugin/mcp.json",
        "resources/plugins/conflua/.codex-plugin/mcp.json",
        "conflua/logging.yaml",
    ):
        target = runtime / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.touch()
    source_skills = Path(__file__).resolve().parents[3] / "plugins" / "conflua" / "skills"
    shutil.copytree(source_skills, runtime / "resources/plugins/conflua/skills")
    create_plugin_manifests(runtime / "resources/plugins/conflua", version)
    create_marketplace(runtime / "resources", {"source": "local", "path": "./plugins/conflua"})
    claude_mp = runtime / "resources/.claude-plugin/marketplace.json"
    claude_mp.parent.mkdir(parents=True, exist_ok=True)
    claude_mp.write_text(
        json.dumps(
            {
                "name": "conflua-local",
                "owner": {"name": "Conflua contributors"},
                "plugins": [{"name": "conflua", "source": "./plugins/conflua"}],
            }
        ),
        encoding="utf-8",
    )
    cli_bin = dist_conflua / "conflua-cli"
    cli_bin.write_bytes(b"macho-sidecar")
    cli_bin.chmod(0o755)


def test_build_validate_and_smoke_macos_tauri_app_bundle(
    binary: ModuleType, tmp_path: Path, monkeypatch: MonkeyPatch
) -> None:
    import PyInstaller.archive.readers as readers

    version = "0.238.0"
    real_icon = Path(__file__).resolve().parents[3] / "assets" / "conflua-macos.png"
    repo_assets = tmp_path / "assets"
    repo_assets.mkdir(parents=True, exist_ok=True)
    shutil.copy2(real_icon, repo_assets / "conflua-macos.png")

    def fake_run_step(label: str, command: list[str], cwd: Path, env: dict[str, str]) -> None:
        if "pyinstaller" in command:
            _create_macos_tauri_sidecar_output(tmp_path / "dist" / "tauri" / "conflua", version)
        elif "cargo" in command[0]:
            shell_out = tmp_path / "desktop" / "target" / "release" / "conflua"
            shell_out.parent.mkdir(parents=True, exist_ok=True)
            shell_out.write_bytes(b"macho-rust-shell")
            shell_out.chmod(0o755)

    sign_calls: list[Path] = []

    def fake_sign(app: Path, **_kw: object) -> object:
        sign_calls.append(app)
        return _kw["signing_config"]

    monkeypatch.setattr(binary, "sign_macos_app_bundle", fake_sign)
    app_bundle = binary.build_tauri_package(
        repo_root=tmp_path,
        env={"PATH": "/tools"},
        run_step=fake_run_step,
        which=lambda name, path=None: f"/tools/{name}" if name in {"uv", "pnpm", "cargo"} else None,
        system="macos",
        version=version,
    )
    assert app_bundle == tmp_path / "dist" / "tauri" / "Conflua.app"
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
    verify_sig = Mock()
    monkeypatch.setattr(binary, "verify_macos_code_signature", verify_sig)
    executable = binary.validate_package(app_bundle, "macos", "arm64", version, edition="tauri")
    assert executable == shell_exe
    assert verify_sig.call_count == 1
    assert lipo_calls == [
        ["/usr/bin/lipo", "-archs", str(shell_exe)],
        ["/usr/bin/lipo", "-archs", str(cli_exe)],
    ]

    # Reject architecture mismatch on sidecar binary
    def mismatched_cli_lipo(cmd: list[str], text: bool = True) -> str:
        return "x86_64\n" if cmd[-1].endswith("conflua-cli") else "arm64\n"

    monkeypatch.setattr(binary.subprocess, "check_output", mismatched_cli_lipo)
    with pytest.raises(ValueError, match="Expected arm64, got x86_64.*conflua-cli"):
        binary.validate_package(app_bundle, "macos", "arm64", version, edition="tauri")

    # Reject leaked macOS PyObjC artifact in _internal
    monkeypatch.setattr(binary.subprocess, "check_output", lambda _cmd, text=True: "arm64\n")
    leaked_objc = app_bundle / "Contents" / "Resources" / "backend" / "_internal" / "objc"
    leaked_objc.mkdir()
    with pytest.raises(ValueError, match="Unexpected dev-only artifacts.*objc"):
        binary.validate_package(app_bundle, "macos", "arm64", version, edition="tauri")
    shutil.rmtree(leaked_objc)

    # PYZ hygiene inspects Contents/Resources/backend/conflua-cli and blocks objc/webview
    toc: dict[str, tuple[int, int, int]] = {"conflua": (1, 0, 10), "uvicorn": (1, 10, 20)}
    inspected: list[str] = []

    def fake_carchive(path: str) -> Mock:
        inspected.append(path)
        return Mock(open_embedded_archive=lambda _name: Mock(toc=toc))

    monkeypatch.setattr(readers, "CArchiveReader", fake_carchive)
    binary.validate_pyz_hygiene(app_bundle, "macos", edition="tauri")
    assert inspected == [str(cli_exe)]

    toc["objc._objc"] = (1, 20, 30)
    with pytest.raises(ValueError, match="Unexpected dev-only modules.*objc"):
        binary.validate_pyz_hygiene(app_bundle, "macos", edition="tauri")
    toc.pop("objc._objc")

    # CLI smoke & main --edition tauri --smoke target Contents/Resources/backend/conflua-cli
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
    smoke_sidecar_mock = Mock()
    monkeypatch.setattr(binary, "smoke_mcp", smoke_mcp_mock)
    monkeypatch.setattr(binary, "smoke_tauri_sidecar", smoke_sidecar_mock)
    monkeypatch.setattr(binary.sys, "argv", ["desktop_build.py", "--edition", "tauri", "--smoke"])

    binary.main()

    assert [call.args[0] for call in run_mock.call_args_list] == [
        [str(cli_exe), "--help"],
        [str(cli_exe), "--invalid-smoke-option"],
    ]
    smoke_mcp_mock.assert_awaited_once_with(cli_exe, app_bundle.parent)
    smoke_sidecar_mock.assert_called_once_with(cli_exe, app_bundle.parent)


def _ok_completed(stdout: str = "", stderr: str = "") -> subprocess.CompletedProcess[str]:
    return subprocess.CompletedProcess(args=[], returncode=0, stdout=stdout, stderr=stderr)


def test_resolve_macos_signing_config_resolution_and_precedence(
    binary: ModuleType, tmp_path: Path
) -> None:
    home_dir = tmp_path / "home"
    entitlements = tmp_path / "packaging" / "macos" / "entitlements.plist"
    entitlements.parent.mkdir(parents=True)
    entitlements.write_text("<plist/>", encoding="utf-8")

    # No certificate and not strict -> canonical ad-hoc
    adhoc = binary.resolve_macos_signing_config(tmp_path, env={}, home_dir=home_dir)
    assert adhoc.mode == "adhoc"
    assert adhoc.identifier == "io.github.leoninew.conflua"
    assert adhoc.hardened_runtime is False

    # Strict mode with no cert or identity -> fail fast
    with pytest.raises(RuntimeError, match="CONFLUA_MACOS_REQUIRE_SIGNED"):
        binary.resolve_macos_signing_config(
            tmp_path, env={"CONFLUA_MACOS_REQUIRE_SIGNED": "1"}, home_dir=home_dir
        )

    # Fallback to ~/.conflua/data/conflua-macos-codesign.p12
    user_p12 = home_dir / ".conflua" / "data" / "conflua-macos-codesign.p12"
    user_p12.parent.mkdir(parents=True)
    user_p12.write_bytes(b"user-p12")
    (tmp_path / ".env.prod").write_text(
        "\n".join(
            [
                "CONFLUA_MACOS_SIGNING_P12_PASSWORD=dotenv-pw",
                "CONFLUA_MACOS_CODESIGN_IDENTITY=dotenv-id",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    user_cfg = binary.resolve_macos_signing_config(tmp_path, env={}, home_dir=home_dir)
    assert user_cfg.mode == "p12"
    assert user_cfg.p12_path == user_p12.resolve()
    assert user_cfg.p12_password == "dotenv-pw"
    assert user_cfg.identity == "dotenv-id"
    assert user_cfg.hardened_runtime is False
    assert "dotenv-pw" not in repr(user_cfg)
    assert "dotenv-pw" not in binary.describe_macos_signing_config(user_cfg)

    # Repo data/ takes precedence over ~/.conflua/data/ and terminal env overrides .env.prod
    repo_p12 = tmp_path / "data" / "conflua-macos-codesign.p12"
    repo_p12.parent.mkdir(parents=True)
    repo_p12.write_bytes(b"repo-p12")
    repo_cfg = binary.resolve_macos_signing_config(
        tmp_path,
        env={"CONFLUA_MACOS_SIGNING_P12_PASSWORD": "env-pw"},
        home_dir=home_dir,
    )
    assert repo_cfg.p12_path == repo_p12.resolve()
    assert repo_cfg.p12_password == "env-pw"

    # Explicit missing path fails fast even when default cert exists
    with pytest.raises(FileNotFoundError, match="missing.p12"):
        binary.resolve_macos_signing_config(
            tmp_path,
            env={
                "CONFLUA_MACOS_SIGNING_P12_PATH": "data/missing.p12",
                "CONFLUA_MACOS_SIGNING_P12_PASSWORD": "pw",
            },
            home_dir=home_dir,
        )

    # Missing password for resolved .p12 fails fast
    (tmp_path / ".env.prod").unlink()
    with pytest.raises(ValueError, match="CONFLUA_MACOS_SIGNING_P12_PASSWORD"):
        binary.resolve_macos_signing_config(tmp_path, env={}, home_dir=home_dir)

    # Keychain mode with Developer ID auto-enables hardened runtime and default entitlements
    repo_p12.unlink()
    user_p12.unlink()
    dev_id = binary.resolve_macos_signing_config(
        tmp_path,
        env={"CONFLUA_MACOS_CODESIGN_IDENTITY": "Developer ID Application: Example (TEAM123)"},
        home_dir=home_dir,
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

    app = tmp_path / "dist" / "tauri" / "Conflua.app"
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
    symlink_lib = dylib.parent / "libfoo-link.dylib"
    symlink_lib.symlink_to(dylib.name)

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
        app, signing_config=self_cfg, edition="tauri", repo_root=tmp_path, runner=fake_self_signed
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
        app, signing_config=self_cfg, edition="tauri", repo_root=tmp_path, runner=fake_dev_id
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
        edition="tauri",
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
