"""Build, validate, smoke-test, and archive native desktop Conflua packages."""

from __future__ import annotations

import argparse
import asyncio
import hashlib
import json
import os
import platform
import plistlib
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import threading
import urllib.error
import urllib.request
from collections.abc import Callable, Mapping, Sequence
from datetime import UTC, datetime
from pathlib import Path
from typing import Any, Literal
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
TAURI_PYINSTALLER_SPEC = Path("packaging") / "tauri" / "backend.spec"
TAURI_CARGO_MANIFEST = Path("desktop") / "Cargo.toml"
TAURI_GITHUB_REPO = "leoninew/conflua"
TAURI_SIGNING_KEY_ENV = "TAURI_SIGNING_PRIVATE_KEY"
TAURI_SIGNING_KEY_PATH_ENV = "TAURI_SIGNING_PRIVATE_KEY_PATH"
TAURI_SIGNING_PASSWORD_ENV = "TAURI_SIGNING_PRIVATE_KEY_PASSWORD"
TAURI_UPDATER_PUBKEY_ENV = "TAURI_UPDATER_PUBKEY"
WINDOWS_CODE_SIGN_COMMAND_ENV = "CONFLUA_WIN_SIGN_COMMAND"
_SEMVER_RE = re.compile(r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
SHARED_PYZ_NAME = "conflua.pyz"
DesktopEdition = Literal["pywebview", "tauri"]
FORBIDDEN_TAURI_PACKAGES = frozenset(
    {
        "webview",
        "clr",
        "pythonnet",
        "clr_loader",
        "objc",
        "pyobjc",
        "pyobjc_core",
        "pyobjctools",
        "appkit",
        "foundation",
        "webkit",
    }
)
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


def resolve_cargo_executable(
    env: Mapping[str, str] | None = None,
    *,
    which: Callable[..., str | None] = shutil.which,
) -> str:
    search_path = (os.environ if env is None else env).get("PATH")
    cargo = which("cargo", path=search_path)
    if not cargo:
        raise FileNotFoundError("Could not locate `cargo` on PATH")
    return cargo


def pyinstaller_build_command(
    uv_executable: str,
    *,
    distpath: Path | str = "dist",
    workpath: Path | str = "build/pyinstaller",
    spec_path: Path | str = PYINSTALLER_SPEC,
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
        Path(spec_path).as_posix(),
    ]


def cargo_build_command(
    cargo_executable: str,
    *,
    manifest_path: Path | str = TAURI_CARGO_MANIFEST,
) -> list[str]:
    return [
        cargo_executable,
        "build",
        "--release",
        "--features",
        "custom-protocol",
        "--manifest-path",
        Path(manifest_path).as_posix(),
        "--locked",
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


_MACOS_ICONSET_SIZES: tuple[tuple[int, str], ...] = (
    (16, "icon_16x16.png"),
    (32, "icon_16x16@2x.png"),
    (32, "icon_32x32.png"),
    (64, "icon_32x32@2x.png"),
    (128, "icon_128x128.png"),
    (256, "icon_128x128@2x.png"),
    (256, "icon_256x256.png"),
    (512, "icon_256x256@2x.png"),
    (512, "icon_512x512.png"),
    (1024, "icon_512x512@2x.png"),
)


def generate_macos_icns(source_png: Path, target_icns: Path) -> None:
    """Generate a macOS ``.icns`` icon from a PNG via sips+iconutil, falling back to Pillow."""
    if not source_png.is_file():
        raise FileNotFoundError(f"Source macOS icon PNG not found: {source_png}")
    target_icns.parent.mkdir(parents=True, exist_ok=True)
    sips = Path("/usr/bin/sips")
    iconutil = Path("/usr/bin/iconutil")
    if sys.platform == "darwin" and sips.is_file() and iconutil.is_file():
        with tempfile.TemporaryDirectory(prefix="conflua-iconset-") as tmp_dir:
            iconset = Path(tmp_dir) / "conflua.iconset"
            iconset.mkdir()
            for size, filename in _MACOS_ICONSET_SIZES:
                subprocess.run(
                    [
                        str(sips),
                        "-z",
                        str(size),
                        str(size),
                        str(source_png),
                        "--out",
                        str(iconset / filename),
                    ],
                    check=True,
                    capture_output=True,
                    text=True,
                )
            subprocess.run(
                [str(iconutil), "-c", "icns", str(iconset), "-o", str(target_icns)],
                check=True,
                capture_output=True,
                text=True,
            )
            return

    from PIL import Image

    with Image.open(source_png) as image:
        image.save(target_icns, format="ICNS")


def assemble_macos_tauri_app(
    repo_root: Path,
    *,
    sidecar_dir: Path,
    shell_binary: Path,
    app_bundle: Path,
    version: str,
    icon_generator: Callable[[Path, Path], None] = generate_macos_icns,
) -> Path:
    """Assemble ``Conflua.app`` with Rust shell in Contents/MacOS and Python sidecar in backend/."""
    if not shell_binary.is_file():
        raise FileNotFoundError(f"Built Tauri macOS shell binary not found: {shell_binary}")
    cli_source = sidecar_dir / "conflua-cli"
    internal_source = sidecar_dir / "_internal"
    if not cli_source.is_file():
        raise FileNotFoundError(f"Built Tauri macOS sidecar binary not found: {cli_source}")
    if not internal_source.is_dir():
        raise FileNotFoundError(f"Built Tauri macOS sidecar runtime not found: {internal_source}")

    if app_bundle.exists():
        shutil.rmtree(app_bundle)

    macos_dir = app_bundle / "Contents" / "MacOS"
    resources_dir = app_bundle / "Contents" / "Resources"
    backend_dir = resources_dir / "backend"
    macos_dir.mkdir(parents=True, exist_ok=True)
    backend_dir.mkdir(parents=True, exist_ok=True)

    shell_dest = macos_dir / "conflua"
    shutil.copy2(shell_binary, shell_dest)
    shell_dest.chmod(0o755)

    cli_dest = backend_dir / "conflua-cli"
    shutil.copy2(cli_source, cli_dest)
    cli_dest.chmod(0o755)
    shutil.copytree(internal_source, backend_dir / "_internal", symlinks=True)

    icon_name = "conflua-macos.icns"
    icon_generator(repo_root / "assets" / "conflua-macos.png", resources_dir / icon_name)

    info_plist = {
        "CFBundleExecutable": "conflua",
        "CFBundleName": "Conflua",
        "CFBundleDisplayName": "Conflua",
        "CFBundleIdentifier": "io.github.leoninew.conflua",
        "CFBundleShortVersionString": version,
        "CFBundleVersion": version,
        "CFBundlePackageType": "APPL",
        "CFBundleIconFile": icon_name,
        "LSMinimumSystemVersion": "11.0",
        "NSHighResolutionCapable": True,
        "LSBackgroundOnly": False,
        "NSAppTransportSecurity": {"NSAllowsLocalNetworking": True},
    }
    with (app_bundle / "Contents" / "Info.plist").open("wb") as plist_out:
        plistlib.dump(info_plist, plist_out)
    return app_bundle


def build_tauri_package(
    repo_root: Path = ROOT,
    *,
    skip_web_build: bool = False,
    env: Mapping[str, str] | None = None,
    run_step: StepRunner = _default_run_step,
    distpath: Path | str = "dist/tauri",
    workpath: Path | str = "build/pyinstaller-tauri",
    which: Callable[..., str | None] = shutil.which,
    copy_shell_binary: bool = True,
    system: str | None = None,
    version: str | None = None,
    icon_generator: Callable[[Path, Path], None] = generate_macos_icns,
) -> Path:
    """Build web frontend, PyInstaller backend sidecar, and Rust Tauri shell."""
    target_system = system or ("macos" if sys.platform == "darwin" else "windows")
    process_env = dict(os.environ if env is None else env)
    uv = resolve_uv_executable(process_env, which=which)
    cargo = resolve_cargo_executable(process_env, which=which)
    if not skip_web_build:
        web_cmd = resolve_web_build_command(process_env, which=which)
        run_step("Building web frontend...", web_cmd, repo_root / "web", process_env)
    pyi_cmd = pyinstaller_build_command(
        uv,
        distpath=distpath,
        workpath=workpath,
        spec_path=TAURI_PYINSTALLER_SPEC,
    )
    run_step("Packaging Tauri backend sidecar with PyInstaller...", pyi_cmd, repo_root, process_env)
    cargo_cmd = cargo_build_command(cargo)
    run_step("Building Tauri desktop shell with Cargo...", cargo_cmd, repo_root, process_env)

    dist_root = Path(distpath)
    resolved_dist = dist_root if dist_root.is_absolute() else repo_root / dist_root
    package_dir = resolved_dist / "conflua"
    if target_system == "macos":
        app_bundle = resolved_dist / "Conflua.app"
        if copy_shell_binary:
            shell_source = repo_root / "desktop" / "target" / "release" / "conflua"
            assemble_macos_tauri_app(
                repo_root,
                sidecar_dir=package_dir,
                shell_binary=shell_source,
                app_bundle=app_bundle,
                version=version or __version__,
                icon_generator=icon_generator,
            )
        return app_bundle

    if copy_shell_binary:
        shell_source = repo_root / "desktop" / "target" / "release" / "conflua.exe"
        if not shell_source.is_file():
            raise FileNotFoundError(f"Built Tauri shell binary not found: {shell_source}")
        package_dir.mkdir(parents=True, exist_ok=True)
        shutil.copy2(shell_source, package_dir / "conflua.exe")
    return package_dir


def require_tauri_signing_key(env: Mapping[str, str] | None = None) -> None:
    """Ensure a Tauri updater minisign private key is configured for signed bundle builds."""
    source = os.environ if env is None else env
    key = source.get(TAURI_SIGNING_KEY_ENV, "").strip()
    key_path = source.get(TAURI_SIGNING_KEY_PATH_ENV, "").strip()
    if not key and not key_path:
        raise RuntimeError(
            f"{TAURI_SIGNING_KEY_ENV} (or {TAURI_SIGNING_KEY_PATH_ENV}) is required to build "
            "signed Tauri NSIS updater artifacts. Configure the GitHub Secret / environment "
            "variable (and TAURI_SIGNING_PRIVATE_KEY_PASSWORD if the key is encrypted), "
            "or pass --unsigned-bundle for local unsigned bundle verification."
        )


def format_tauri_windows_sign_command(raw_command: str) -> str:
    """Convert CONFLUA_WIN_SIGN_COMMAND into Tauri v2 ``bundle.windows.signCommand`` (%1)."""
    trimmed = raw_command.strip()
    if not trimmed:
        return ""
    if "{file}" in trimmed:
        return trimmed.replace("{file}", "%1")
    if "%1" in trimmed:
        return trimmed
    return f"{trimmed} %1"


def maybe_run_windows_code_sign(
    target_path: Path,
    *,
    env: Mapping[str, str] | None = None,
    run_step: StepRunner = _default_run_step,
) -> bool:
    """Invoke optional Windows Authenticode signing via CONFLUA_WIN_SIGN_COMMAND."""
    source = os.environ if env is None else env
    raw_command = source.get(WINDOWS_CODE_SIGN_COMMAND_ENV, "").strip()
    if not raw_command:
        return False
    tokens = shlex.split(raw_command, posix=(sys.platform != "win32"))
    cleaned_tokens = [
        token[1:-1]
        if len(token) >= 2 and token[0] == token[-1] and token[0] in {"'", '"'}
        else token
        for token in tokens
    ]
    if not cleaned_tokens:
        return False
    target_str = str(target_path)
    if any("{file}" in token for token in cleaned_tokens):
        command = [token.replace("{file}", target_str) for token in cleaned_tokens]
    else:
        command = [*cleaned_tokens, target_str]
    run_step(
        f"Signing Windows artifact {target_path.name}...",
        command,
        target_path.parent,
        dict(source),
    )
    return True


def resolve_tauri_bundle_command(
    env: Mapping[str, str] | None = None,
    *,
    which: Callable[..., str | None] = shutil.which,
) -> list[str]:
    """Resolve the Tauri CLI command used to build the Windows NSIS bundle."""
    search_path = (os.environ if env is None else env).get("PATH")
    cargo = which("cargo", path=search_path)
    cargo_tauri = which("cargo-tauri", path=search_path)
    if cargo and cargo_tauri:
        return [cargo, "tauri", "build", "--bundles", "nsis"]
    if cargo_tauri:
        return [cargo_tauri, "build", "--bundles", "nsis"]
    pnpm = which("pnpm", path=search_path)
    if pnpm:
        return [pnpm, "dlx", "@tauri-apps/cli", "build", "--bundles", "nsis"]
    corepack = which("corepack", path=search_path)
    if corepack:
        return [corepack, "pnpm", "dlx", "@tauri-apps/cli", "build", "--bundles", "nsis"]
    raise FileNotFoundError(
        "Could not locate `cargo-tauri`, `pnpm`, or `corepack` on PATH for Tauri NSIS bundling"
    )


def validate_updater_manifest(
    data: Any,
    *,
    required_platforms: Sequence[str] = ("windows-x86_64",),
) -> dict[str, Any]:
    """Validate a Tauri updater ``latest.json`` payload against the v2 schema."""
    if not isinstance(data, dict):
        raise ValueError("Updater manifest must be a JSON object")
    version = data.get("version")
    if not isinstance(version, str) or _SEMVER_RE.fullmatch(version.strip()) is None:
        raise ValueError(f"Updater manifest has invalid semver version: {version!r}")
    notes = data.get("notes")
    if not isinstance(notes, str):
        raise ValueError("Updater manifest field 'notes' must be a string")
    pub_date = data.get("pub_date")
    if not isinstance(pub_date, str) or not pub_date.strip():
        raise ValueError("Updater manifest field 'pub_date' must be a non-empty RFC 3339 string")
    try:
        parsed_dt = datetime.fromisoformat(pub_date.strip().replace("Z", "+00:00"))
    except ValueError as exc:
        raise ValueError(f"Updater manifest has invalid RFC 3339 pub_date: {pub_date!r}") from exc
    if parsed_dt.tzinfo is None:
        raise ValueError(f"Updater manifest pub_date must include timezone info: {pub_date!r}")
    platforms = data.get("platforms")
    if not isinstance(platforms, dict) or not platforms:
        raise ValueError("Updater manifest field 'platforms' must be a non-empty object")
    for required_platform in required_platforms:
        if required_platform not in platforms:
            raise ValueError(f"Updater manifest is missing required platform: {required_platform}")
    for plat_name, entry in platforms.items():
        if not isinstance(plat_name, str) or not isinstance(entry, dict):
            raise ValueError(f"Invalid platform entry in updater manifest: {plat_name!r}")
        signature = entry.get("signature")
        url = entry.get("url")
        if not isinstance(signature, str) or not signature.strip():
            raise ValueError(f"Updater manifest platform {plat_name!r} has empty signature")
        if not isinstance(url, str) or not url.strip().startswith("https://"):
            raise ValueError(
                f"Updater manifest platform {plat_name!r} must use an https:// download URL"
            )
    return data


def generate_updater_manifest(
    version: str,
    notes: str,
    pub_date: str,
    installer_url: str,
    signature: str,
    *,
    platform_key: str = "windows-x86_64",
) -> dict[str, Any]:
    """Generate and validate a Tauri updater ``latest.json`` manifest dictionary."""
    manifest: dict[str, Any] = {
        "version": version.strip().lstrip("v"),
        "notes": notes.strip(),
        "pub_date": pub_date.strip(),
        "platforms": {
            platform_key: {
                "signature": signature.strip(),
                "url": installer_url.strip(),
            }
        },
    }
    return validate_updater_manifest(manifest, required_platforms=(platform_key,))


def _locate_nsis_installer(bundle_dir: Path) -> Path:
    nsis_dir = bundle_dir / "nsis"
    if not nsis_dir.is_dir():
        raise FileNotFoundError(f"Tauri NSIS bundle directory not found: {nsis_dir}")
    candidates = sorted(
        path
        for path in nsis_dir.iterdir()
        if path.is_file() and path.name.lower().endswith("-setup.exe")
    )
    if not candidates:
        raise FileNotFoundError(f"No NSIS *-setup.exe installer produced in {nsis_dir}")
    return max(candidates, key=lambda item: item.stat().st_mtime)


def resolve_tauri_updater_pubkey(
    *,
    explicit_pubkey: str | None = None,
    env: Mapping[str, str] | None = None,
) -> str | None:
    """Resolve optional Tauri updater pubkey override from CLI or TAURI_UPDATER_PUBKEY."""
    if explicit_pubkey and explicit_pubkey.strip():
        return explicit_pubkey.strip()
    source = os.environ if env is None else env
    env_key = source.get(TAURI_UPDATER_PUBKEY_ENV, "").strip()
    return env_key or None


def build_tauri_bundle_config_override(
    *,
    repo_root: Path,
    sidecar_dir: Path,
    version: str,
    unsigned_bundle: bool = False,
    updater_pubkey: str | None = None,
    win_sign_command: str | None = None,
) -> dict[str, Any]:
    """Build JSON override passed via ``--config`` to inject sidecar resources and hooks."""
    desktop_dir = repo_root / "desktop"
    cli_rel = os.path.relpath(sidecar_dir / "conflua-cli.exe", desktop_dir).replace("\\", "/")
    internal_rel = os.path.relpath(sidecar_dir / "_internal", desktop_dir).replace("\\", "/")
    bundle_cfg: dict[str, Any] = {
        "resources": {
            cli_rel: "conflua-cli.exe",
            internal_rel: "_internal",
        },
    }
    if unsigned_bundle:
        bundle_cfg["createUpdaterArtifacts"] = False
    if win_sign_command and win_sign_command.strip():
        bundle_cfg["windows"] = {
            "signCommand": format_tauri_windows_sign_command(win_sign_command),
        }
    override: dict[str, Any] = {
        "version": version,
        "bundle": bundle_cfg,
    }
    if updater_pubkey and updater_pubkey.strip():
        override["plugins"] = {"updater": {"pubkey": updater_pubkey.strip()}}
    return override


def build_tauri_bundle(
    repo_root: Path = ROOT,
    *,
    version: str,
    skip_web_build: bool = False,
    unsigned_bundle: bool = False,
    updater_pubkey: str | None = None,
    notes: str | None = None,
    pub_date: str | None = None,
    repo: str | None = None,
    env: Mapping[str, str] | None = None,
    run_step: StepRunner = _default_run_step,
    distpath: Path | str = "dist/tauri",
    workpath: Path | str = "build/pyinstaller-tauri",
    which: Callable[..., str | None] = shutil.which,
) -> dict[str, Path]:
    """Build Windows Tauri NSIS installer, optional updater signature, latest.json, and SHA-256."""
    process_env = dict(os.environ if env is None else env)
    if not unsigned_bundle:
        require_tauri_signing_key(process_env)
    resolved_pubkey = resolve_tauri_updater_pubkey(explicit_pubkey=updater_pubkey, env=process_env)
    uv = resolve_uv_executable(process_env, which=which)
    tauri_cmd = resolve_tauri_bundle_command(process_env, which=which)
    if not skip_web_build:
        web_cmd = resolve_web_build_command(process_env, which=which)
        run_step("Building web frontend...", web_cmd, repo_root / "web", process_env)
    pyi_cmd = pyinstaller_build_command(
        uv,
        distpath=distpath,
        workpath=workpath,
        spec_path=TAURI_PYINSTALLER_SPEC,
    )
    run_step("Packaging Tauri backend sidecar with PyInstaller...", pyi_cmd, repo_root, process_env)

    dist_root = Path(distpath)
    sidecar_dir = (dist_root if dist_root.is_absolute() else repo_root / dist_root) / "conflua"
    sidecar_exe = sidecar_dir / "conflua-cli.exe"
    if sidecar_exe.is_file():
        maybe_run_windows_code_sign(sidecar_exe, env=process_env, run_step=run_step)

    config_override = build_tauri_bundle_config_override(
        repo_root=repo_root,
        sidecar_dir=sidecar_dir,
        version=version,
        unsigned_bundle=unsigned_bundle,
        updater_pubkey=resolved_pubkey,
        win_sign_command=process_env.get(WINDOWS_CODE_SIGN_COMMAND_ENV),
    )
    with tempfile.TemporaryDirectory(prefix="conflua-tauri-cfg-") as cfg_dir:
        config_override_path = Path(cfg_dir) / "override.json"
        config_override_path.write_text(
            json.dumps(config_override, ensure_ascii=False, indent=2) + "\n",
            encoding="utf-8",
        )
        run_step(
            "Bundling Windows Tauri NSIS installer...",
            [*tauri_cmd, "--config", str(config_override_path)],
            repo_root / "desktop",
            process_env,
        )

    bundle_dir = repo_root / "desktop" / "target" / "release" / "bundle"
    source_installer = _locate_nsis_installer(bundle_dir)
    release_dist = repo_root / "dist"
    release_dist.mkdir(parents=True, exist_ok=True)
    installer_name = f"conflua-{version}-windows-x64-tauri-setup.exe"
    installer_dest = release_dist / installer_name
    shutil.copy2(source_installer, installer_dest)
    installer_sha256 = write_sha256_file(installer_dest)

    outputs: dict[str, Path] = {
        "installer": installer_dest,
        "installer_sha256": installer_sha256,
    }
    if not unsigned_bundle:
        source_sig = source_installer.with_name(f"{source_installer.name}.sig")
        if not source_sig.is_file():
            raise FileNotFoundError(
                f"Expected Tauri updater signature file was not generated: {source_sig}"
            )
        sig_text = source_sig.read_text(encoding="utf-8").strip()
        if not sig_text:
            raise ValueError(f"Generated Tauri updater signature file is empty: {source_sig}")
        sig_dest = release_dist / f"{installer_name}.sig"
        sig_dest.write_text(sig_text + "\n", encoding="utf-8")

        target_repo = (repo or process_env.get("GITHUB_REPOSITORY") or TAURI_GITHUB_REPO).strip()
        manifest_pub_date = (pub_date or datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%SZ")).strip()
        manifest_notes = (notes if notes is not None else f"Conflua v{version}").strip()
        installer_url = (
            f"https://github.com/{target_repo}/releases/download/v{version}/{installer_name}"
        )
        manifest = generate_updater_manifest(
            version=version,
            notes=manifest_notes,
            pub_date=manifest_pub_date,
            installer_url=installer_url,
            signature=sig_text,
        )
        latest_json = release_dist / "latest.json"
        latest_json.write_text(
            json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
        )
        latest_json_sha256 = write_sha256_file(latest_json)
        outputs["installer_sig"] = sig_dest
        outputs["latest_json"] = latest_json
        outputs["latest_json_sha256"] = latest_json_sha256
    return outputs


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


def validate_package(
    package: Path,
    system: str,
    architecture: str,
    version: str,
    *,
    edition: DesktopEdition = "pywebview",
) -> Path:
    is_macos = system == "macos"
    is_tauri = edition == "tauri"
    if is_macos and is_tauri:
        runtime = package / "Contents" / "Resources" / "backend" / "_internal"
    elif is_macos:
        runtime = package / "Contents" / "Frameworks"
    else:
        runtime = package / "_internal"
    executables = package / "Contents" / "MacOS" if is_macos else package
    suffix = "" if is_macos else ".exe"
    icon = "conflua-macos.png" if is_macos else "conflua.ico"
    check = f"resources/{PLUGIN_PATH.as_posix()}/skills/check"
    commit = f"resources/{PLUGIN_PATH.as_posix()}/skills/commit"
    flow = f"resources/{PLUGIN_PATH.as_posix()}/skills/flow"
    lead = f"resources/{PLUGIN_PATH.as_posix()}/skills/lead"
    required_files = [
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
    ]
    if not is_tauri:
        required_files.append("webview/js/api.js")
    for relative in required_files:
        if not (runtime / relative).is_file():
            raise FileNotFoundError(f"Incomplete desktop package: {relative}")

    resources = runtime / "resources"
    for legacy_name in ("mcp_config.json", ".mcp.json", "plugin.json"):
        legacy = resources / PLUGIN_PATH / legacy_name
        if legacy.exists() or legacy.is_symlink():
            raise ValueError(f"Unexpected legacy plugin configuration: {legacy}")
    validate_plugin_versions(resources / PLUGIN_PATH, version)
    validate_plugin_marketplace(resources)

    forbidden_set = (
        FORBIDDEN_DEV_PACKAGES | FORBIDDEN_TAURI_PACKAGES if is_tauri else FORBIDDEN_DEV_PACKAGES
    )
    forbidden_entries = sorted(
        entry.name
        for entry in runtime.iterdir()
        if entry.name.lower() in forbidden_set
        or (
            entry.name.lower().endswith(".dist-info")
            and entry.name.lower().removesuffix(".dist-info").rpartition("-")[0].replace("-", "_")
            in forbidden_set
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
    elif is_tauri:
        cli = executables / "conflua-cli.exe"
        if not cli.is_file():
            raise FileNotFoundError(f"Incomplete desktop package: {cli}")
        for target, expected in ((executable, 2), (cli, 3)):
            actual = read_pe_subsystem(target)
            if actual != expected:
                raise ValueError(f"Expected PE subsystem {expected}, got {actual}: {target}")
        unexpected = [
            path
            for path in executables.iterdir()
            if path not in {executable, cli} and path.suffix.lower() in {".exe", ".com"}
        ]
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
        expected_arch = "x86_64" if architecture == "amd64" else "arm64"
        arch_targets: list[Path] = [executable]
        if is_tauri:
            macos_cli = package / "Contents" / "Resources" / "backend" / "conflua-cli"
            if not macos_cli.is_file():
                raise FileNotFoundError(f"Incomplete desktop package: {macos_cli}")
            if not os.access(macos_cli, os.X_OK):
                raise ValueError(f"Not executable: {macos_cli}")
            arch_targets.append(macos_cli)
        for binary_target in arch_targets:
            actual_arch = subprocess.check_output(
                ["/usr/bin/lipo", "-archs", str(binary_target)], text=True
            ).strip()
            if actual_arch != expected_arch:
                raise ValueError(f"Expected {expected_arch}, got {actual_arch}: {binary_target}")
        with (package / "Contents" / "Info.plist").open("rb") as source:
            info = plistlib.load(source)
        if (
            info.get("CFBundleExecutable") != "conflua"
            or info.get("CFBundleShortVersionString") != version
            or info.get("CFBundleVersion") != version
            or info.get("LSBackgroundOnly", False)
            or (is_tauri and info.get("CFBundleIdentifier") != "io.github.leoninew.conflua")
        ):
            raise ValueError("Invalid desktop bundle metadata")
        icon_file = package / "Contents" / "Resources" / info["CFBundleIconFile"]
        if not icon_file.is_file():
            raise FileNotFoundError(f"Missing bundle icon: {icon_file}")

    return executable


def _forbidden_pyz_packages(
    module_names: set[str], *, forbidden: frozenset[str] = FORBIDDEN_DEV_PACKAGES
) -> list[str]:
    return sorted({name.split(".", 1)[0] for name in module_names} & forbidden)


def validate_pyz_hygiene(
    package: Path, system: str, *, edition: DesktopEdition = "pywebview"
) -> None:
    from PyInstaller.archive.readers import (  # type: ignore[import-untyped]
        CArchiveReader,
        ZlibArchiveReader,
    )

    if edition == "tauri":
        binary_path = (
            package / "Contents" / "Resources" / "backend" / "conflua-cli"
            if system == "macos"
            else package / "conflua-cli.exe"
        )
        embedded_pyz = CArchiveReader(str(binary_path)).open_embedded_archive("PYZ.pyz")
        module_names = set(embedded_pyz.toc)
        forbidden = FORBIDDEN_DEV_PACKAGES | FORBIDDEN_TAURI_PACKAGES
    elif system == "windows":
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
        forbidden = FORBIDDEN_DEV_PACKAGES
    else:
        binary_path = package / "Contents" / "MacOS" / "conflua"
        embedded_pyz = CArchiveReader(str(binary_path)).open_embedded_archive("PYZ.pyz")
        module_names = set(embedded_pyz.toc)
        forbidden = FORBIDDEN_DEV_PACKAGES

    if "conflua" not in module_names:
        raise ValueError("Packaged PYZ archive does not contain the conflua package")
    leaked = _forbidden_pyz_packages({name.lower() for name in module_names}, forbidden=forbidden)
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


def smoke_cli(executable: Path, cwd: Path, *, edition: DesktopEdition = "pywebview") -> None:
    if edition == "tauri":
        if executable.suffix.lower() == ".exe":
            targets: tuple[Path, ...] = (executable.parent / "conflua-cli.exe",)
        else:
            targets = (executable.parents[1] / "Resources" / "backend" / "conflua-cli",)
    elif executable.suffix.lower() == ".exe":
        targets = (
            executable,
            executable.with_suffix(".com"),
            executable.parent / "_internal/conflua-cli.exe",
        )
    else:
        targets = (executable,)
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


def _read_sidecar_event(proc: subprocess.Popen[str], *, timeout: float = 30.0) -> dict[str, Any]:
    assert proc.stdout is not None
    lines: list[str] = []

    def _reader() -> None:
        assert proc.stdout is not None
        lines.append(proc.stdout.readline())

    thread = threading.Thread(target=_reader, daemon=True)
    thread.start()
    thread.join(timeout=timeout)
    if thread.is_alive():
        raise TimeoutError(f"Timed out waiting for sidecar stdout event (pid={proc.pid})")
    if not lines or not lines[0].strip():
        stderr_tail = proc.stderr.read()[:400] if proc.stderr is not None else ""
        raise RuntimeError(
            f"Packaged sidecar closed stdout before emitting event "
            f"(code={proc.poll()}): {stderr_tail}"
        )
    parsed: Any = json.loads(lines[0])
    if not isinstance(parsed, dict):
        raise ValueError(f"Expected JSON object from sidecar stdout, got {type(parsed).__name__}")
    return parsed


def smoke_tauri_sidecar(cli_executable: Path, cwd: Path) -> None:
    """Smoke-test packaged ``conflua-cli.exe desktop-host`` in an isolated USERPROFILE."""
    with tempfile.TemporaryDirectory(
        prefix="conflua-tauri-smoke-", ignore_cleanup_errors=True
    ) as temp_dir:
        home_dir = Path(temp_dir) / "home"
        user_root = home_dir / ".conflua"
        user_root.mkdir(parents=True, exist_ok=True)
        (user_root / ".env").write_text(
            "CONFLUA_SERVER__PORT=0\nCONFLUA_REMOTE_ACCESS__ENABLED=false\n",
            encoding="utf-8",
        )
        env = dict(os.environ)
        env["HOME"] = str(home_dir)
        env["USERPROFILE"] = str(home_dir)
        env["CONFLUA_PROFILE"] = ""
        env["PYTHONUTF8"] = "1"
        env["PYTHONUNBUFFERED"] = "1"

        process = subprocess.Popen(
            [
                str(cli_executable),
                "desktop-host",
                "--shell",
                "tauri",
                "--parent-pid",
                str(os.getpid()),
            ],
            cwd=cwd,
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
        )
        try:
            ready = _read_sidecar_event(process, timeout=30.0)
            if ready.get("event") != "ready":
                raise RuntimeError(f"Packaged sidecar failed to reach ready: {ready}")
            url = str(ready.get("url") or "")
            token = str(ready.get("desktopToken") or "")
            if not url.startswith("http://127.0.0.1:") or not token:
                raise ValueError(f"Invalid packaged sidecar ready payload: {ready}")

            opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
            with opener.open(f"{url}/static/", timeout=10) as static_res:
                if static_res.status != 200:
                    raise ValueError(f"Unexpected /static/ status: {static_res.status}")

            try:
                opener.open(f"{url}/local/desktop/shell", timeout=10)
            except urllib.error.HTTPError as exc:
                if exc.code != 403:
                    raise ValueError(
                        f"Expected 403 without desktop token, got {exc.code}"
                    ) from None
            else:
                raise ValueError("Expected /local/desktop/shell without token to return 403")

            shell_req = urllib.request.Request(
                f"{url}/local/desktop/shell",
                headers={"X-Conflua-Desktop-Token": token},
            )
            with opener.open(shell_req, timeout=10) as shell_res:
                shell_data = json.loads(shell_res.read().decode("utf-8"))
                if shell_res.status != 200 or shell_data.get("trayAvailable") is not True:
                    raise ValueError(f"Unexpected /local/desktop/shell response: {shell_data}")

            shutdown_req = urllib.request.Request(
                f"{url}/local/desktop/shutdown",
                data=b'{"notifyOffline":false}',
                method="POST",
                headers={
                    "X-Conflua-Desktop-Token": token,
                    "Content-Type": "application/json",
                },
            )
            with opener.open(shutdown_req, timeout=10) as shutdown_res:
                shutdown_data = json.loads(shutdown_res.read().decode("utf-8"))
                if shutdown_res.status != 200 or shutdown_data.get("status") != "stopping":
                    raise ValueError(f"Unexpected shutdown response: {shutdown_data}")

            stopped = _read_sidecar_event(process, timeout=15.0)
            if stopped != {"event": "stopped"}:
                raise ValueError(f"Expected stopped event, got {stopped}")
            exit_code = process.wait(timeout=15.0)
            if exit_code != 0:
                raise RuntimeError(f"Packaged sidecar exited with non-zero code {exit_code}")

            log_file = user_root / "logs" / "conflua.log"
            if log_file.is_file() and token in log_file.read_text(encoding="utf-8"):
                raise ValueError("Desktop token leaked into packaged sidecar log")
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=5)
            for stream in (process.stdin, process.stdout, process.stderr):
                if stream is not None:
                    stream.close()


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


def write_sha256_file(archive: Path) -> Path:
    digest = hashlib.sha256()
    with archive.open("rb") as handle:
        while chunk := handle.read(64 * 1024):
            digest.update(chunk)
    sha_path = archive.with_name(f"{archive.name}.sha256")
    sha_path.write_text(f"{digest.hexdigest().lower()}  {archive.name}\n", encoding="utf-8")
    return sha_path


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Build, validate, smoke-test, and archive native desktop binaries"
    )
    parser.add_argument(
        "--edition",
        choices=("pywebview", "tauri"),
        default="pywebview",
        help="Desktop shell edition to build or smoke-test",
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
        "--bundle",
        action="store_true",
        help="Build Windows Tauri NSIS installer, .sig updater artifact, latest.json, and SHA-256",
    )
    parser.add_argument(
        "--unsigned-bundle",
        action="store_true",
        help="Allow --bundle without TAURI_SIGNING_PRIVATE_KEY for local unsigned verification",
    )
    parser.add_argument(
        "--updater-pubkey",
        type=str,
        default=None,
        help="Minisign public key injected into plugins.updater.pubkey via --config",
    )
    parser.add_argument(
        "--notes",
        type=str,
        default=None,
        help="Release notes text written into latest.json when using --bundle",
    )
    parser.add_argument(
        "--pub-date",
        type=str,
        default=None,
        help="RFC 3339 UTC timestamp written into latest.json when using --bundle",
    )
    parser.add_argument(
        "--repo",
        type=str,
        default=None,
        help="GitHub repository slug (owner/name) for latest.json download URLs",
    )
    parser.add_argument(
        "--skip-web-build",
        action="store_true",
        help="Skip frontend build when used together with --build or --bundle",
    )
    parser.add_argument(
        "--smoke",
        action="store_true",
        help="Smoke-test the built CLI and stdio MCP server without creating a ZIP",
    )
    arguments = parser.parse_args()
    if arguments.check_version and (
        arguments.build or arguments.bundle or arguments.smoke or arguments.skip_web_build
    ):
        parser.error(
            "--check-version cannot be combined with --build, --bundle, --skip-web-build or --smoke"
        )
    if arguments.bundle and (arguments.build or arguments.smoke):
        parser.error("--bundle cannot be combined with --build or --smoke")
    if arguments.unsigned_bundle and not arguments.bundle:
        parser.error("--unsigned-bundle requires --bundle")
    if arguments.skip_web_build and not (arguments.build or arguments.bundle):
        parser.error("--skip-web-build requires --build or --bundle")

    version = project_version()
    if arguments.check_version:
        print(version)
        return

    edition: DesktopEdition = arguments.edition
    if arguments.bundle and edition != "tauri":
        parser.error("--bundle is only supported with --edition tauri")
    system, architecture = package_target()
    if arguments.bundle and system != "windows":
        raise ValueError(f"Unsupported Tauri NSIS bundle platform: {system}/{architecture}")

    if arguments.bundle:
        try:
            bundle_outputs = build_tauri_bundle(
                repo_root=ROOT,
                version=version,
                skip_web_build=arguments.skip_web_build,
                unsigned_bundle=arguments.unsigned_bundle,
                updater_pubkey=arguments.updater_pubkey,
                notes=arguments.notes,
                pub_date=arguments.pub_date,
                repo=arguments.repo,
            )
        except RuntimeError as exc:
            print(f"Error: {exc}", file=sys.stderr)
            raise SystemExit(1) from None
        if output_path := os.environ.get("GITHUB_OUTPUT"):
            with Path(output_path).open("a", encoding="utf-8") as outputs:
                for key, path in bundle_outputs.items():
                    outputs.write(f"{key}={path.as_posix()}\n")
        for path in bundle_outputs.values():
            print(path)
        return

    if arguments.build:
        if edition == "tauri":
            build_tauri_package(
                repo_root=ROOT,
                skip_web_build=arguments.skip_web_build,
                system=system,
                version=version,
            )
        else:
            build_desktop_package(repo_root=ROOT, skip_web_build=arguments.skip_web_build)

    if arguments.package is not None:
        package = arguments.package.resolve()
    elif edition == "tauri":
        package = ROOT / "dist" / "tauri" / ("Conflua.app" if system == "macos" else "conflua")
    else:
        package = ROOT / "dist" / ("Conflua.app" if system == "macos" else "conflua")

    if system == "windows" and edition == "pywebview":
        shim = package / "conflua.com"
        if (
            not arguments.smoke
            or not shim.is_file()
            or shim.stat().st_mtime < SHIM_SOURCE.stat().st_mtime
        ):
            build_windows_cli_shim(package)
    if edition == "pywebview":
        executable = validate_package(package, system, architecture, version)
        validate_pyz_hygiene(package, system)
        smoke_cli(executable, package.parent)
    else:
        executable = validate_package(package, system, architecture, version, edition=edition)
        validate_pyz_hygiene(package, system, edition=edition)
        smoke_cli(executable, package.parent, edition=edition)
    if arguments.smoke:
        if edition == "tauri":
            cli_executable = (
                package / "Contents" / "Resources" / "backend" / "conflua-cli"
                if system == "macos"
                else package / "conflua-cli.exe"
            )
            asyncio.run(smoke_mcp(cli_executable, package.parent))
            smoke_tauri_sidecar(cli_executable, package.parent)
            print("Packaged Tauri CLI, stdio MCP, and sidecar handshake smoke checks passed")
            return
        mcp_executable = (
            package / "_internal/conflua-cli.exe" if system == "windows" else executable
        )
        asyncio.run(smoke_mcp(mcp_executable, package.parent))
        print("Packaged CLI and stdio MCP smoke checks passed")
        return
    edition_suffix = "-tauri" if edition == "tauri" else ""
    artifact_name = f"conflua-{version}-{system}-{architecture}{edition_suffix}"
    archive_dir = ROOT / "dist" if edition == "tauri" else package.parent
    archive_dir.mkdir(parents=True, exist_ok=True)
    archive = archive_dir / f"{artifact_name}.zip"
    archive_package(package, archive, system)
    sha_file = write_sha256_file(archive) if edition == "tauri" else None
    if output_path := os.environ.get("GITHUB_OUTPUT"):
        with Path(output_path).open("a", encoding="utf-8") as outputs:
            outputs.write(f"artifact_name={artifact_name}\narchive={archive.as_posix()}\n")
            if sha_file is not None:
                outputs.write(f"sha256={sha_file.as_posix()}\n")
    print(archive)


if __name__ == "__main__":
    main()
