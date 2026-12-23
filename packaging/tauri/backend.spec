import platform
from pathlib import Path

from PyInstaller.compat import is_darwin, is_win
from PyInstaller.utils.hooks import copy_metadata

machine = platform.machine().lower()
if not (is_win and machine in {"amd64", "x86_64"}) and not (
    is_darwin and machine in {"x86_64", "arm64"}
):
    raise SystemExit("Build on Windows x64 or macOS with an x86_64/arm64 Python interpreter")

root = Path(SPECPATH).parents[1]
app_icon = root / "assets" / ("conflua-macos.png" if is_darwin else "conflua.ico")
target_arch = machine if is_darwin else None
runtime_imports = [
    "uvicorn.loops.asyncio",
    "conflua.infrastructure.persistence.migration_sql",
    "conflua.bootstrap.desktop.host.sidecar",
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

backend = Analysis(
    [str(root / "src" / "conflua" / "cli.py")],
    pathex=[str(root / "src")],
    datas=resources,
    hiddenimports=runtime_imports,
    excludes=[
        # Tauri backend sidecar never loads PyWebView, pythonnet/WinForms, or Cocoa/PyObjC.
        "webview",
        "clr",
        "pythonnet",
        "clr_loader",
        "objc",
        "pyobjc",
        "pyobjc_core",
        "PyObjCTools",
        "Cocoa",
        "AppKit",
        "Foundation",
        "WebKit",
        "Quartz",
        "Security",
        "CoreFoundation",
        "UniformTypeIdentifiers",
        "pyobjc_framework_Cocoa",
        "pyobjc_framework_WebKit",
        "pyobjc_framework_Quartz",
        "pyobjc_framework_Security",
        "bottle",
        "proxy_tools",
        "conflua.bootstrap.desktop.pywebview",
        "tkinter",
        "PyQt5",
        "PyQt6",
        "PySide2",
        "PySide6",
        # Dev-only and build-tool packages present in the locked dev venv.
        "mypy",
        "mypyc",
        "mypy_extensions",
        "ast_serialize",
        "librt",
        "pytest",
        "_pytest",
        "pluggy",
        "iniconfig",
        "pygments",
        "setuptools",
        "pkg_resources",
        "_distutils_hack",
        "packaging",
        "PyInstaller",
        "altgraph",
        "pefile",
        "ruff",
        "build",
        "pyproject_hooks",
    ],
)
pyz = PYZ(backend.pure)
cli_executable = EXE(
    pyz,
    backend.scripts,
    [],
    exclude_binaries=True,
    name="conflua-cli",
    console=True,
    icon=str(app_icon) if is_win else None,
    target_arch=target_arch,
)
COLLECT(
    cli_executable,
    backend.binaries,
    backend.datas,
    name="conflua",
)
