import platform
import re
from pathlib import Path

from PyInstaller.compat import is_darwin, is_win
from PyInstaller.utils.hooks import copy_metadata

machine = platform.machine().lower()
if not (is_win and machine in {"amd64", "x86_64"}) and not (
    is_darwin and machine in {"x86_64", "arm64"}
):
    raise SystemExit("Build on Windows x64 or macOS with an x86_64/arm64 Python interpreter")

root = Path(SPECPATH).parent
app_icon = root / "assets" / ("conflua-macos.png" if is_darwin else "conflua.ico")
target_arch = machine if is_darwin else None
runtime_imports = [
    "uvicorn.loops.asyncio",
    "conflua.infrastructure.persistence.migration_sql",
    "psycopg",
    "psycopg_binary",
]
resources = [
    (str(app_icon), "resources/assets"),
    (str(root / "config" / "conflua.yaml"), "resources/config"),
    (str(root / "alembic.ini"), "resources"),
    (str(root / "LICENSE"), "resources"),
    (str(root / "migrations" / "sqlite"), "resources/migrations/sqlite"),
    (str(root / "migrations" / "postgresql"), "resources/migrations/postgresql"),
    (str(root / "web" / "dist"), "resources/web/dist"),
    (str(root / "plugins" / "conflua"), "resources/plugins/conflua"),
    (str(root / ".agents" / "plugins" / "marketplace.json"), "resources/.agents/plugins"),
    (str(root / ".claude-plugin" / "marketplace.json"), "resources/.claude-plugin"),
    (str(root / "src" / "conflua" / "logging.yaml"), "conflua"),
    *copy_metadata("conflua"),
]

desktop = Analysis(
    [str(root / "src" / "conflua" / "desktop.py")],
    pathex=[str(root / "src")],
    datas=resources,
    hiddenimports=[
        "webview",
        "webview.platforms.cocoa" if is_darwin else "webview.platforms.edgechromium",
        *runtime_imports,
    ],
    excludes=[
        "tkinter",
        "PyQt5",
        "PyQt6",
        "PySide2",
        "PySide6",
    ],
)
pyz = PYZ(desktop.pure)
executable = EXE(
    pyz,
    desktop.scripts,
    [],
    exclude_binaries=True,
    name="conflua",
    console=False,
    icon=str(app_icon),
    target_arch=target_arch,
)
contents = (executable, desktop.binaries, desktop.datas)
if is_darwin:
    init_text = (root / "src" / "conflua" / "__init__.py").read_text(encoding="utf-8")
    version_match = re.search(r'^__version__\s*=\s*"([^"]+)"', init_text, re.MULTILINE)
    if version_match is None:
        raise SystemExit("Could not read __version__ from src/conflua/__init__.py")
    version = version_match.group(1)
    BUNDLE(
        *contents,
        name="Conflua.app",
        icon=str(app_icon),
        bundle_identifier="io.github.leoninew.conflua",
        version=version,
        info_plist={
            "CFBundleVersion": version,
            "LSBackgroundOnly": False,
            "NSHighResolutionCapable": True,
            "NSAppTransportSecurity": {"NSAllowsLocalNetworking": True},
        },
    )
else:
    cli_executable = EXE(
        pyz,
        desktop.scripts,
        [],
        exclude_binaries=True,
        name="conflua-cli",
        console=True,
        contents_directory=".",
        icon=str(app_icon),
        target_arch=target_arch,
    )
    COLLECT(*contents, [("conflua-cli.exe", cli_executable.name, "BINARY")], name="conflua")
