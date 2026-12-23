"""Build, validate, smoke-test, and archive native desktop Conflua packages."""

from __future__ import annotations

import argparse
import asyncio
import os
import platform
import plistlib
import shutil
import subprocess
import sys
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

from conflua import __version__
from conflua.resources import (
    CONFLUA_PLUGIN_DIR,
    CONFLUA_PLUGIN_MANIFESTS,
    validate_conflua_marketplace,
    validate_conflua_plugin_versions,
)

ROOT = Path(__file__).resolve().parents[1]
SHIM_SOURCE = ROOT / "packaging" / "pywebview" / "conflua_com.cs"
PYINSTALLER_SPEC = Path("packaging") / "pywebview" / "conflua.spec"
SHARED_PYZ_NAME = "conflua.pyz"
FORBIDDEN_DEV_PACKAGES = frozenset(
    {
        "_distutils_hack",
        "_pytest",
        "ast_serialize",
        "librt",
        "mypy",
        "mypy_extensions",
        "mypyc",
        "packaging",
        "pkg_resources",
        "pygments",
        "pyinstaller",
        "pytest",
        "setuptools",
    }
)
PLUGIN_PATH = CONFLUA_PLUGIN_DIR
PLUGIN_MANIFESTS = CONFLUA_PLUGIN_MANIFESTS

StepRunner = Callable[[str, Sequence[str], Path, dict[str, str]], None]


def project_version() -> str:
    version = __version__
    if not version:
        raise ValueError("Runtime version in src/conflua/__init__.py must be non-empty")
    validate_plugin_versions(ROOT / PLUGIN_PATH, version)
    tag = os.environ.get("CI_COMMIT_TAG")
    if tag is None and os.environ.get("GITHUB_REF_TYPE") == "tag":
        tag = os.environ.get("GITHUB_REF_NAME")
    if tag is not None and tag != f"v{version}":
        raise ValueError(f"Tag {tag!r} does not match project version v{version}")
    return version


def validate_plugin_versions(plugin_dir: Path, version: str) -> None:
    validate_conflua_plugin_versions(plugin_dir, version)


def validate_plugin_marketplace(resources: Path) -> None:
    validate_conflua_marketplace(resources)
    validate_conflua_marketplace(resources, claude=True)


def package_target() -> tuple[str, str]:
    machine = platform.machine().lower()
    if sys.platform == "win32" and machine in {"amd64", "x86_64"}:
        return "windows", "x64"
    if sys.platform == "darwin" and machine in {"x86_64", "arm64"}:
        return "macos", "amd64" if machine == "x86_64" else "arm64"
    raise ValueError(f"Unsupported desktop build platform: {sys.platform}/{machine}")


def resolve_web_build_command(
    env: Mapping[str, str] | None = None,
    *,
    which: Callable[..., str | None] = shutil.which,
) -> list[str]:
    search_path = (os.environ if env is None else env).get("PATH")
    pnpm = which("pnpm", path=search_path)
    if pnpm:
        return [pnpm, "build"]
    corepack = which("corepack", path=search_path)
    if corepack:
        return [corepack, "pnpm", "build"]
    raise FileNotFoundError("Could not locate `pnpm` or `corepack` on PATH for web build")


def resolve_uv_executable(
    env: Mapping[str, str] | None = None,
    *,
    which: Callable[..., str | None] = shutil.which,
) -> str:
    search_path = (os.environ if env is None else env).get("PATH")
    uv = which("uv", path=search_path)
    if not uv:
        raise FileNotFoundError("Could not locate `uv` on PATH")
    return uv


def pyinstaller_build_command(
    uv_executable: str,
    *,
    distpath: Path | str = "dist",
    workpath: Path | str = "build/pyinstaller",
) -> list[str]:
    return [
        uv_executable,
        "run",
        "--locked",
        "--no-sync",
        "pyinstaller",
        "--noconfirm",
        "--clean",
        "--distpath",
        str(distpath),
        "--workpath",
        str(workpath),
        PYINSTALLER_SPEC.as_posix(),
    ]


def _default_run_step(
    label: str,
    command: Sequence[str],
    cwd: Path,
    env: dict[str, str],
) -> None:
    print(label, flush=True)
    subprocess.run(list(command), cwd=cwd, env=env, check=True)


def build_desktop_package(
    repo_root: Path = ROOT,
    *,
    skip_web_build: bool = False,
    env: Mapping[str, str] | None = None,
    run_step: StepRunner = _default_run_step,
    before_pyinstaller: Callable[[], None] | None = None,
    distpath: Path | str = "dist",
    workpath: Path | str = "build/pyinstaller",
    which: Callable[..., str | None] = shutil.which,
) -> None:
    """Build the frontend (unless skipped) and package the desktop app via PyInstaller."""
    process_env = dict(os.environ if env is None else env)
    uv = resolve_uv_executable(process_env, which=which)
    if not skip_web_build:
        web_cmd = resolve_web_build_command(process_env, which=which)
        run_step("Building web frontend...", web_cmd, repo_root / "web", process_env)
    if before_pyinstaller is not None:
        before_pyinstaller()
    pyi_cmd = pyinstaller_build_command(uv, distpath=distpath, workpath=workpath)
    run_step("Packaging desktop binary with PyInstaller...", pyi_cmd, repo_root, process_env)


def read_pe_subsystem(path: Path) -> int:
    with path.open("rb") as source:
        dos = source.read(64)
        if len(dos) != 64 or dos[:2] != b"MZ":
            raise ValueError(f"Invalid PE DOS header: {path}")
        source.seek(int.from_bytes(dos[60:64], "little"))
        header = source.read(24)
        if len(header) != 24 or header[:4] != b"PE\0\0":
            raise ValueError(f"Invalid PE signature: {path}")
        optional_size = int.from_bytes(header[20:22], "little")
        optional = source.read(optional_size)
        if (
            len(optional) != optional_size
            or optional_size < 70
            or int.from_bytes(optional[:2], "little") not in {0x10B, 0x20B}
        ):
            raise ValueError(f"Invalid PE optional header: {path}")
        return int.from_bytes(optional[68:70], "little")


def validate_package(package: Path, system: str, architecture: str, version: str) -> Path:
    is_macos = system == "macos"
    runtime = package / "Contents" / "Frameworks" if is_macos else package / "_internal"
    executables = package / "Contents" / "MacOS" if is_macos else package
    suffix = "" if is_macos else ".exe"
    icon = "conflua-macos.png" if is_macos else "conflua.ico"
    check = f"resources/{PLUGIN_PATH.as_posix()}/skills/check"
    commit = f"resources/{PLUGIN_PATH.as_posix()}/skills/commit"
    flow = f"resources/{PLUGIN_PATH.as_posix()}/skills/flow"
    lead = f"resources/{PLUGIN_PATH.as_posix()}/skills/lead"
    for relative in (
        f"resources/assets/{icon}",
        "resources/config/conflua.yaml",
        "resources/web/dist/index.html",
        "resources/web/dist/conflua.png",
        "resources/alembic.ini",
        "resources/migrations/sqlite/env.py",
        f"resources/{PLUGIN_PATH.as_posix()}/skills/conflua/SKILL.md",
        f"{check}/SKILL.md",
        f"{check}/references/stack-dotnet.md",
        f"{check}/references/stack-go.md",
        f"{check}/references/stack-python.md",
        f"{check}/references/stack-frontend.md",
        f"{check}/assets/frontend/eslint9-import.config.template.js",
        f"{check}/assets/frontend/eslint9-import-alias-fallback.config.template.js",
        f"{check}/assets/frontend/eslint10-import-x.config.template.js",
        f"{check}/assets/frontend/import-positive.probe.ts",
        f"{check}/assets/frontend/import-negative.probe.ts",
        f"{commit}/SKILL.md",
        f"{lead}/SKILL.md",
        f"{lead}/references/role-staffing.md",
        f"{lead}/references/dispatch-and-acceptance.md",
        f"{flow}/SKILL.md",
        f"{flow}/scripts/create_document.py",
        f"{flow}/template/intent.md",
        f"{flow}/template/plan.md",
        f"{flow}/template/task.md",
        f"{flow}/template/verification.md",
        f"resources/{PLUGIN_PATH.as_posix()}/.claude-plugin/mcp.json",
        f"resources/{PLUGIN_PATH.as_posix()}/.codex-plugin/mcp.json",
        "conflua/logging.yaml",
        "webview/js/api.js",
    ):
        if not (runtime / relative).is_file():
            raise FileNotFoundError(f"Incomplete desktop package: {relative}")

    resources = runtime / "resources"
    for legacy_name in ("mcp_config.json", ".mcp.json", "plugin.json"):
        legacy = resources / PLUGIN_PATH / legacy_name
        if legacy.exists() or legacy.is_symlink():
            raise ValueError(f"Unexpected legacy plugin configuration: {legacy}")
    validate_plugin_versions(resources / PLUGIN_PATH, version)
    validate_plugin_marketplace(resources)

    forbidden_entries = sorted(
        entry.name
        for entry in runtime.iterdir()
        if entry.name.lower() in FORBIDDEN_DEV_PACKAGES
        or (
            entry.name.lower().endswith(".dist-info")
            and entry.name.lower().removesuffix(".dist-info").rpartition("-")[0].replace("-", "_")
            in FORBIDDEN_DEV_PACKAGES
        )
    )
    if forbidden_entries:
        raise ValueError(
            f"Unexpected dev-only artifacts in desktop package: {', '.join(forbidden_entries)}"
        )

    executable = executables / f"conflua{suffix}"
    if not executable.is_file():
        raise FileNotFoundError(f"Incomplete desktop package: {executable}")
    if is_macos:
        unexpected = [path for path in executables.iterdir() if path != executable]
    else:
        shim = executables / "conflua.com"
        if not shim.is_file():
            raise FileNotFoundError(f"Incomplete desktop package: {shim}")
        cli = runtime / "conflua-cli.exe"
        if not cli.is_file():
            raise FileNotFoundError(f"Incomplete desktop package: {cli}")
        shared_pyz = runtime / SHARED_PYZ_NAME
        if not shared_pyz.is_file():
            raise FileNotFoundError(f"Incomplete desktop package: {shared_pyz}")
        for target, expected in ((executable, 2), (cli, 3)):
            actual = read_pe_subsystem(target)
            if actual != expected:
                raise ValueError(f"Expected PE subsystem {expected}, got {actual}: {target}")
        unexpected = [
            path
            for path in executables.iterdir()
            if path not in {executable, shim} and path.suffix.lower() in {".exe", ".com"}
        ]
    if unexpected:
        raise ValueError(f"Unexpected desktop executables: {unexpected}")

    if is_macos:
        if not os.access(executable, os.X_OK):
            raise ValueError(f"Not executable: {executable}")
        actual_arch = subprocess.check_output(
            ["/usr/bin/lipo", "-archs", str(executable)], text=True
        ).strip()
        expected_arch = "x86_64" if architecture == "amd64" else "arm64"
        if actual_arch != expected_arch:
            raise ValueError(f"Expected {expected_arch}, got {actual_arch}: {executable}")
        with (package / "Contents" / "Info.plist").open("rb") as source:
            info = plistlib.load(source)
        if (
            info.get("CFBundleExecutable") != "conflua"
            or info.get("CFBundleShortVersionString") != version
            or info.get("CFBundleVersion") != version
            or info.get("LSBackgroundOnly", False)
        ):
            raise ValueError("Invalid desktop bundle metadata")
        icon_file = package / "Contents" / "Resources" / info["CFBundleIconFile"]
        if not icon_file.is_file():
            raise FileNotFoundError(f"Missing bundle icon: {icon_file}")

    return executable


def _forbidden_pyz_packages(module_names: set[str]) -> list[str]:
    return sorted({name.split(".", 1)[0] for name in module_names} & FORBIDDEN_DEV_PACKAGES)


def validate_pyz_hygiene(package: Path, system: str) -> None:
    from PyInstaller.archive.readers import (  # type: ignore[import-untyped]
        CArchiveReader,
        ZlibArchiveReader,
    )

    if system == "windows":
        runtime = package / "_internal"
        for binary_path in (package / "conflua.exe", runtime / "conflua-cli.exe"):
            embedded_pyz = CArchiveReader(str(binary_path)).open_embedded_archive("PYZ.pyz")
            if embedded_pyz.toc:
                raise ValueError(
                    f"Expected empty embedded PYZ in {binary_path.name}, "
                    f"found {len(embedded_pyz.toc)} modules"
                )
        shared_pyz = ZlibArchiveReader(str(runtime / SHARED_PYZ_NAME))
        module_names = set(shared_pyz.toc)
    else:
        binary_path = package / "Contents" / "MacOS" / "conflua"
        embedded_pyz = CArchiveReader(str(binary_path)).open_embedded_archive("PYZ.pyz")
        module_names = set(embedded_pyz.toc)

    if "conflua" not in module_names:
        raise ValueError("Packaged PYZ archive does not contain the conflua package")
    leaked = _forbidden_pyz_packages({name.lower() for name in module_names})
    if leaked:
        raise ValueError(f"Unexpected dev-only modules in packaged PYZ: {', '.join(leaked)}")


def _windows_csc() -> Path:
    system_root = Path(os.environ.get("SYSTEMROOT", r"C:\Windows"))
    for framework in ("Framework64", "Framework"):
        candidate = system_root / "Microsoft.NET" / framework / "v4.0.30319" / "csc.exe"
        if candidate.is_file():
            return candidate
    if found := shutil.which("csc.exe"):
        return Path(found)
    raise FileNotFoundError("Could not locate .NET Framework csc.exe to build conflua.com")


def build_windows_cli_shim(package: Path) -> Path:
    shim = package / "conflua.com"
    subprocess.run(
        [
            str(_windows_csc()),
            "/nologo",
            "/target:exe",
            "/platform:x64",
            "/optimize+",
            f"/out:{shim}",
            str(SHIM_SOURCE),
        ],
        check=True,
        capture_output=True,
        text=True,
        timeout=30,
    )
    return shim


def smoke_cli(executable: Path, cwd: Path) -> None:
    targets = (
        (
            executable,
            executable.with_suffix(".com"),
            executable.parent / "_internal/conflua-cli.exe",
        )
        if executable.suffix.lower() == ".exe"
        else (executable,)
    )
    for target in targets:
        help_result = subprocess.run(
            [str(target), "--help"], cwd=cwd, capture_output=True, check=True, timeout=30
        )
        if b"Usage: conflua" not in help_result.stdout:
            raise ValueError(f"Packaged CLI did not print help to stdout: {target}")
        failure = subprocess.run(
            [str(target), "--invalid-smoke-option"], cwd=cwd, capture_output=True, timeout=30
        )
        if failure.returncode != 2 or not failure.stderr.strip():
            raise ValueError(f"Packaged CLI failed invalid-option stderr/exit check: {target}")


async def smoke_mcp(executable: Path, cwd: Path) -> None:
    from mcp import types

    process = await asyncio.create_subprocess_exec(
        str(executable),
        "--base-url",
        "http://127.0.0.1:9081",
        "mcp",
        cwd=cwd,
        stdin=asyncio.subprocess.PIPE,
        stdout=asyncio.subprocess.PIPE,
        stderr=asyncio.subprocess.PIPE,
    )
    stdin, stdout, stderr = process.stdin, process.stdout, process.stderr
    assert stdin is not None and stdout is not None and stderr is not None
    stderr_task = asyncio.create_task(stderr.read())

    async def read_stderr() -> str:
        return (await stderr_task).decode("utf-8", errors="replace").strip()

    async def send(message: types.JSONRPCRequest | types.JSONRPCNotification) -> None:
        stdin.write(message.model_dump_json(exclude_none=True).encode("utf-8") + b"\n")
        await stdin.drain()

    async def receive(request_id: int) -> dict[str, object]:
        line = await stdout.readline()
        if not line:
            returncode = await process.wait()
            detail = await read_stderr()
            message = (
                f"Packaged MCP server closed stdout before responding to request {request_id} "
                f"(exit code {returncode})"
            )
            if detail:
                message = f"{message}:\n{detail}"
            raise RuntimeError(message)
        response = types.JSONRPCResponse.model_validate_json(line)
        if response.id != request_id:
            raise ValueError(f"Unexpected MCP response ID: {response.id!r}")
        return response.result

    try:
        async with asyncio.timeout(30):
            await send(
                types.JSONRPCRequest(
                    jsonrpc="2.0",
                    id=1,
                    method="initialize",
                    params={
                        "protocolVersion": types.LATEST_PROTOCOL_VERSION,
                        "capabilities": {},
                        "clientInfo": {"name": "conflua-package-smoke", "version": "1"},
                    },
                )
            )
            types.InitializeResult.model_validate(await receive(1))
            await send(types.JSONRPCNotification(jsonrpc="2.0", method="notifications/initialized"))
            await send(types.JSONRPCRequest(jsonrpc="2.0", id=2, method="tools/list"))
            tools = types.ListToolsResult.model_validate(await receive(2)).tools
            if "member_catalog" not in {tool.name for tool in tools}:
                raise ValueError("Packaged MCP server did not return the Conflua tool catalog")
            stdin.close()
            if trailing := await stdout.read():
                raise ValueError(f"Unexpected MCP stdout after tools/list: {trailing[:200]!r}")
            returncode = await process.wait()
            if returncode != 0:
                detail = await read_stderr()
                message = (
                    f"Packaged MCP server did not exit cleanly after stdin closed "
                    f"(exit code {returncode})"
                )
                if detail:
                    message = f"{message}:\n{detail}"
                raise ValueError(message)
    finally:
        if process.returncode is None:
            process.kill()
            await process.wait()
        if not stderr_task.done():
            stderr_task.cancel()
        await asyncio.gather(stderr_task, return_exceptions=True)


def archive_package(package: Path, archive: Path, system: str) -> None:
    if system == "macos":
        subprocess.run(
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
        return
    with ZipFile(archive, "w", compression=ZIP_DEFLATED) as output:
        for source in sorted(package.rglob("*")):
            if source.is_file():
                output.write(source, source.relative_to(package.parent))


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Build, validate, smoke-test, and archive native desktop binaries"
    )
    parser.add_argument("--package", type=Path, help="Path to the desktop package to validate")
    parser.add_argument(
        "--check-version",
        action="store_true",
        help="Validate version consistency and print the project version",
    )
    parser.add_argument(
        "--build",
        action="store_true",
        help="Build the frontend and run PyInstaller before validating/archiving",
    )
    parser.add_argument(
        "--skip-web-build",
        action="store_true",
        help="Skip frontend build when used together with --build",
    )
    parser.add_argument(
        "--smoke",
        action="store_true",
        help="Smoke-test the built CLI and stdio MCP server without creating a ZIP",
    )
    arguments = parser.parse_args()
    if arguments.check_version and (arguments.build or arguments.smoke or arguments.skip_web_build):
        parser.error("--check-version cannot be combined with --build, --skip-web-build or --smoke")
    if arguments.skip_web_build and not arguments.build:
        parser.error("--skip-web-build requires --build")

    version = project_version()
    if arguments.check_version:
        print(version)
        return

    system, architecture = package_target()
    if arguments.build:
        build_desktop_package(repo_root=ROOT, skip_web_build=arguments.skip_web_build)

    package = (
        arguments.package.resolve()
        if arguments.package is not None
        else ROOT / "dist" / ("Conflua.app" if system == "macos" else "conflua")
    )
    if system == "windows":
        shim = package / "conflua.com"
        if (
            not arguments.smoke
            or not shim.is_file()
            or shim.stat().st_mtime < SHIM_SOURCE.stat().st_mtime
        ):
            build_windows_cli_shim(package)
    executable = validate_package(package, system, architecture, version)
    validate_pyz_hygiene(package, system)
    smoke_cli(executable, package.parent)
    if arguments.smoke:
        mcp_executable = (
            package / "_internal/conflua-cli.exe" if system == "windows" else executable
        )
        asyncio.run(smoke_mcp(mcp_executable, package.parent))
        print("Packaged CLI and stdio MCP smoke checks passed")
        return
    artifact_name = f"conflua-{version}-{system}-{architecture}"
    archive = package.parent / f"{artifact_name}.zip"
    archive_package(package, archive, system)
    if output_path := os.environ.get("GITHUB_OUTPUT"):
        with Path(output_path).open("a", encoding="utf-8") as outputs:
            outputs.write(f"artifact_name={artifact_name}\narchive={archive.as_posix()}\n")
    print(archive)


if __name__ == "__main__":
    main()
