"""Build, validate, smoke-test, and archive native desktop Conflua packages."""

from __future__ import annotations

import argparse
import asyncio
import contextlib
import hashlib
import json
import os
import platform
import plistlib
import re
import secrets
import shlex
import shutil
import subprocess
import sys
import tempfile
import threading
import urllib.error
import urllib.request
from collections.abc import Callable, Iterator, Mapping, Sequence
from dataclasses import dataclass, field
from datetime import UTC, datetime
from pathlib import Path
from typing import Any, Literal
from zipfile import ZIP_DEFLATED, ZipFile

from dotenv import dotenv_values

from conflua import __version__
from conflua.resources import (
    CONFLUA_PLUGIN_DIR,
    CONFLUA_PLUGIN_MANIFESTS,
    validate_conflua_marketplace,
    validate_conflua_plugin_versions,
)

ROOT = Path(__file__).resolve().parents[1]
TAURI_PYINSTALLER_SPEC = Path("packaging") / "tauri" / "backend.spec"
TAURI_CONFIG_FILE = Path("desktop") / "tauri.conf.json"
TAURI_CARGO_MANIFEST = Path("desktop") / "Cargo.toml"
TAURI_GITHUB_REPO = "leoninew/conflua"
TAURI_SIGNING_KEY_ENV = "TAURI_SIGNING_PRIVATE_KEY"
TAURI_SIGNING_KEY_PATH_ENV = "TAURI_SIGNING_PRIVATE_KEY_PATH"
TAURI_SIGNING_PASSWORD_ENV = "TAURI_SIGNING_PRIVATE_KEY_PASSWORD"
TAURI_UPDATER_PUBKEY_ENV = "TAURI_UPDATER_PUBKEY"
WINDOWS_CODE_SIGN_COMMAND_ENV = "CONFLUA_WIN_SIGN_COMMAND"
WINDOWS_REQUIRE_SIGNED_ENV = "CONFLUA_WINDOWS_REQUIRE_SIGNED"
WINDOWS_SIGNING_ENV_KEYS = frozenset(
    {
        TAURI_SIGNING_KEY_ENV,
        TAURI_SIGNING_KEY_PATH_ENV,
        TAURI_SIGNING_PASSWORD_ENV,
        TAURI_UPDATER_PUBKEY_ENV,
        WINDOWS_CODE_SIGN_COMMAND_ENV,
        WINDOWS_REQUIRE_SIGNED_ENV,
    }
)
WINDOWS_SIGNING_MODE = Literal["signed", "unsigned"]
DESKTOP_SIDECAR_KIND = Literal["rust", "python"]
DESKTOP_SIDECAR_ENV = "CONFLUA_DESKTOP_SIDECAR"
MACOS_RUST_TARGETS: dict[str, str] = {
    "amd64": "x86_64-apple-darwin",
    "arm64": "aarch64-apple-darwin",
}
MACOS_BUNDLE_IDENTIFIER = "io.github.leoninew.conflua"
MACOS_DEFAULT_ENTITLEMENTS = Path("packaging") / "macos" / "entitlements.plist"
MACOS_SIGNING_P12_PATH_ENV = "CONFLUA_MACOS_SIGNING_P12_PATH"
MACOS_SIGNING_P12_PASSWORD_ENV = "CONFLUA_MACOS_SIGNING_P12_PASSWORD"
MACOS_CODESIGN_IDENTITY_ENV = "CONFLUA_MACOS_CODESIGN_IDENTITY"
MACOS_REQUIRE_SIGNED_ENV = "CONFLUA_MACOS_REQUIRE_SIGNED"
MACOS_HARDENED_RUNTIME_ENV = "CONFLUA_MACOS_HARDENED_RUNTIME"
MACOS_ENTITLEMENTS_FILE_ENV = "CONFLUA_MACOS_ENTITLEMENTS_FILE"
MACOS_SIGNING_ENV_KEYS = frozenset(
    {
        MACOS_SIGNING_P12_PATH_ENV,
        MACOS_SIGNING_P12_PASSWORD_ENV,
        MACOS_CODESIGN_IDENTITY_ENV,
        MACOS_REQUIRE_SIGNED_ENV,
        MACOS_HARDENED_RUNTIME_ENV,
        MACOS_ENTITLEMENTS_FILE_ENV,
    }
)
MACOS_SIGNING_MODE = Literal["p12", "keychain", "adhoc"]
_TOML_SECTION_HEADER_RE = re.compile(r"^[ \t]*\[", re.MULTILINE)
_TOML_PACKAGE_HEADER_RE = re.compile(r"^[ \t]*\[package\][ \t]*(?:#.*)?$", re.MULTILINE)
_TOML_VERSION_RE = re.compile(r'^[ \t]*version[ \t]*=[ \t]*"([^"]+)"[ \t]*$', re.MULTILINE)
_FIND_IDENTITY_LINE_RE = re.compile(
    r'^\s*\d+\)\s+([0-9A-Fa-f]{40})\s+"([^"]+)"(?:\s+\([^)]*\))?\s*$'
)
_SHA1_RE = re.compile(r"^[0-9A-Fa-f]{40}$")
_MACHO_MAGICS = frozenset(
    {
        b"\xfe\xed\xfa\xce",
        b"\xce\xfa\xed\xfe",
        b"\xfe\xed\xfa\xcf",
        b"\xcf\xfa\xed\xfe",
    }
)
_MACHO_FAT_MAGIC = b"\xca\xfe\xba\xbe"
_MACOS_NESTED_BUNDLE_SUFFIXES = (".framework", ".app", ".bundle", ".xpc")
_MACOS_ENTITLEMENT_BUNDLE_SUFFIXES = (".app", ".xpc")
_SEMVER_RE = re.compile(r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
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


def _read_cargo_package_version(cargo_toml: Path) -> str:
    content = cargo_toml.read_text(encoding="utf-8")
    headers = list(_TOML_PACKAGE_HEADER_RE.finditer(content))
    if len(headers) != 1:
        raise ValueError(f"Expected one [package] section in {cargo_toml}")
    body_start = headers[0].end()
    next_header = _TOML_SECTION_HEADER_RE.search(content, body_start)
    body_end = next_header.start() if next_header is not None else len(content)
    matches = list(_TOML_VERSION_RE.finditer(content[body_start:body_end]))
    if len(matches) != 1:
        raise ValueError(f"Expected one [package] version in {cargo_toml}")
    return matches[0].group(1)


def validate_tauri_versions(repo_root: Path, version: str) -> None:
    tauri_conf = repo_root / TAURI_CONFIG_FILE
    if not tauri_conf.is_file():
        raise FileNotFoundError(f"Tauri config not found: {tauri_conf}")
    conf_data = json.loads(tauri_conf.read_text(encoding="utf-8"))
    if not isinstance(conf_data, dict):
        raise ValueError(f"Invalid Tauri config JSON object: {tauri_conf}")
    conf_version = conf_data.get("version")
    if conf_version != version:
        raise ValueError(
            f"Tauri config version {conf_version!r} does not match project version {version!r}"
        )

    cargo_toml = repo_root / TAURI_CARGO_MANIFEST
    if not cargo_toml.is_file():
        raise FileNotFoundError(f"Tauri Cargo manifest not found: {cargo_toml}")
    cargo_version = _read_cargo_package_version(cargo_toml)
    if cargo_version != version:
        raise ValueError(
            f"Tauri Cargo.toml version {cargo_version!r} does not match project version {version!r}"
        )


def project_version() -> str:
    version = __version__
    if not version:
        raise ValueError("Runtime version in src/conflua/__init__.py must be non-empty")
    validate_plugin_versions(ROOT / PLUGIN_PATH, version)
    validate_tauri_versions(ROOT, version)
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


def resolve_rust_target_triple(
    system: str,
    architecture: str,
    *,
    host_architecture: str,
) -> str | None:
    """Return the Cargo target triple for cross-compilation, or ``None`` for native builds."""
    if system == "windows":
        if architecture != "x64":
            raise ValueError(
                f"Unsupported desktop target architecture for windows: {architecture!r} "
                "(expected 'x64')"
            )
        return None
    if system == "macos":
        if architecture not in MACOS_RUST_TARGETS:
            raise ValueError(
                f"Unsupported desktop target architecture for macos: {architecture!r} "
                "(expected 'amd64' or 'arm64')"
            )
        if architecture == host_architecture:
            return None
        return MACOS_RUST_TARGETS[architecture]
    raise ValueError(f"Unsupported desktop build platform: {system}/{architecture}")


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
    spec_path: Path | str = TAURI_PYINSTALLER_SPEC,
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


def resolve_desktop_sidecar(
    explicit: str | None = None,
    *,
    env: Mapping[str, str] | None = None,
) -> DESKTOP_SIDECAR_KIND:
    """Resolve the active desktop backend sidecar mode (default ``rust``)."""
    source = os.environ if env is None else env
    raw = explicit if explicit is not None else source.get(DESKTOP_SIDECAR_ENV, "")
    normalized = raw.strip().lower()
    if not normalized or normalized == "rust":
        return "rust"
    if normalized == "python":
        return "python"
    raise ValueError(
        f"Invalid desktop sidecar mode {raw!r} (expected 'rust' or 'python'; "
        f"CLI --sidecar or {DESKTOP_SIDECAR_ENV})"
    )


def rust_sidecar_build_command(
    cargo_executable: str,
    *,
    target: str | None = None,
) -> list[str]:
    command = [cargo_executable, "build", "--release", "-p", "conflua-cli", "--locked"]
    if target:
        command.extend(["--target", target])
    return command


def assemble_rust_sidecar(
    repo_root: Path,
    *,
    sidecar_dir: Path,
    target_system: str,
    cli_binary: Path | None = None,
    cargo_target: str | None = None,
) -> Path:
    """Stage ``conflua-cli(.exe)`` and flat ``_internal/resources`` without PyInstaller."""
    is_windows = target_system == "windows"
    exe_name = "conflua-cli.exe" if is_windows else "conflua-cli"
    source_cli = cli_binary or (
        resolve_cargo_target_release_dir(repo_root, target=cargo_target) / exe_name
    )
    if not source_cli.is_file():
        raise FileNotFoundError(f"Built Rust sidecar binary not found: {source_cli}")

    if sidecar_dir.exists():
        shutil.rmtree(sidecar_dir)
    resources_dir = sidecar_dir / "_internal" / "resources"
    resources_dir.mkdir(parents=True, exist_ok=True)

    dest_cli = sidecar_dir / exe_name
    shutil.copy2(source_cli, dest_cli)
    if not is_windows:
        dest_cli.chmod(0o755)

    for rel_dir in ("assets", "web/dist", "plugins/conflua", ".claude-plugin", ".agents"):
        src = repo_root / rel_dir
        if src.is_dir():
            shutil.copytree(src, resources_dir / rel_dir, symlinks=False)
    config_src = repo_root / "config" / "conflua.yaml"
    if config_src.is_file():
        config_dst = resources_dir / "config" / "conflua.yaml"
        config_dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(config_src, config_dst)
    return sidecar_dir


def verify_macos_no_openssl_linkage(
    binary_path: Path,
    *,
    runner: Callable[..., subprocess.CompletedProcess[str]] = subprocess.run,
) -> None:
    """Assert a macOS Mach-O binary does not dynamically link OpenSSL (libssl/libcrypto)."""
    result = runner(
        ["/usr/bin/otool", "-L", str(binary_path)],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    if result.returncode != 0:
        detail = (result.stderr or result.stdout or "").strip()
        raise ValueError(
            f"otool -L failed for {binary_path} (exit {result.returncode})"
            + (f": {detail}" if detail else "")
        )
    if re.search(r"lib(ssl|crypto)", result.stdout or "", re.IGNORECASE):
        raise ValueError(f"Unexpected dynamic OpenSSL linkage in {binary_path}:\n{result.stdout}")


def cargo_build_command(
    cargo_executable: str,
    *,
    manifest_path: Path | str = TAURI_CARGO_MANIFEST,
    target: str | None = None,
) -> list[str]:
    command = [
        cargo_executable,
        "build",
        "--release",
        "--features",
        "custom-protocol",
        "--manifest-path",
        Path(manifest_path).as_posix(),
        "--locked",
    ]
    if target:
        command.extend(["--target", target])
    return command


def _default_run_step(
    label: str,
    command: Sequence[str],
    cwd: Path,
    env: dict[str, str],
) -> None:
    print(label, flush=True)
    subprocess.run(list(command), cwd=cwd, env=env, check=True)


@dataclass(frozen=True)
class WindowsSigningConfig:
    mode: WINDOWS_SIGNING_MODE
    key_source: Literal["env", "file"] | None = None
    key_path: Path | None = None
    require_signed: bool = False
    has_authenticode: bool = False


@dataclass(frozen=True)
class MacosSigningConfig:
    mode: MACOS_SIGNING_MODE
    p12_path: Path | None = None
    p12_password: str | None = field(default=None, repr=False)
    identity: str | None = None
    require_signed: bool = False
    hardened_runtime: bool = False
    explicit_hardened_runtime: bool | None = None
    entitlements_file: Path | None = None
    identifier: str = MACOS_BUNDLE_IDENTIFIER


def _parse_bool_env(raw: str | None, *, name: str) -> bool | None:
    if raw is None:
        return None
    normalized = raw.strip().lower()
    if not normalized:
        return None
    if normalized in {"1", "true", "yes"}:
        return True
    if normalized in {"0", "false", "no"}:
        return False
    raise ValueError(f"Invalid boolean value for {name}: {raw!r} (expected 1/0/true/false/yes/no)")


def _redact_secrets(text: str, *secrets_to_hide: str | None) -> str:
    sanitized = text
    for secret in secrets_to_hide:
        if secret:
            sanitized = sanitized.replace(secret, "***")
    return sanitized


def _resolve_explicit_repo_file(raw_path: str, repo_root: Path) -> Path | None:
    """Resolve an explicitly configured file path relative to repo_root (or absolute)."""
    cleaned = raw_path.strip()
    if not cleaned:
        return None
    try:
        candidate = Path(cleaned).expanduser()
        resolved = (
            candidate.resolve() if candidate.is_absolute() else (repo_root / candidate).resolve()
        )
        return resolved if resolved.is_file() else None
    except OSError:
        return None


def _strip_tauri_signing_env(env: dict[str, str]) -> dict[str, str]:
    for key in (TAURI_SIGNING_KEY_ENV, TAURI_SIGNING_KEY_PATH_ENV, TAURI_SIGNING_PASSWORD_ENV):
        env.pop(key, None)
    return env


def build_windows_signing_env(
    repo_root: Path = ROOT,
    *,
    profile: str = "release",
    base_env: Mapping[str, str] | None = None,
) -> dict[str, str]:
    """Merge Windows Tauri signing variables from .env.<profile> under base_env."""
    env = dict(os.environ if base_env is None else base_env)
    has_explicit_key = bool((env.get(TAURI_SIGNING_KEY_ENV) or "").strip())
    has_explicit_key_path = bool((env.get(TAURI_SIGNING_KEY_PATH_ENV) or "").strip())
    env_file = repo_root / f".env.{profile}"
    if env_file.is_file():
        loaded = dotenv_values(env_file, encoding="utf-8", interpolate=False)
        for key, value in loaded.items():
            if key not in WINDOWS_SIGNING_ENV_KEYS or value is None or env.get(key):
                continue
            if key == TAURI_SIGNING_KEY_PATH_ENV and has_explicit_key:
                continue
            if key == TAURI_SIGNING_KEY_ENV and has_explicit_key_path:
                continue
            env[key] = value
    return env


def resolve_tauri_signing_key_file(raw_path: str, repo_root: Path) -> Path | None:
    """Resolve an explicitly configured Tauri minisign private key file path."""
    return _resolve_explicit_repo_file(raw_path, repo_root)


def resolve_windows_signing_config(
    repo_root: Path = ROOT,
    *,
    env: Mapping[str, str] | None = None,
    profile: str = "release",
    unsigned_bundle: bool = False,
) -> tuple[WindowsSigningConfig, dict[str, str]]:
    """Resolve Windows Tauri NSIS updater signing mode and normalized environment."""
    merged = build_windows_signing_env(repo_root, profile=profile, base_env=env)
    require_signed = bool(
        _parse_bool_env(merged.get(WINDOWS_REQUIRE_SIGNED_ENV), name=WINDOWS_REQUIRE_SIGNED_ENV)
    )
    has_authenticode = bool((merged.get(WINDOWS_CODE_SIGN_COMMAND_ENV) or "").strip())

    if unsigned_bundle:
        if require_signed:
            raise ValueError(
                f"--unsigned-bundle cannot be combined with {WINDOWS_REQUIRE_SIGNED_ENV}=1"
            )
        _strip_tauri_signing_env(merged)
        return (
            WindowsSigningConfig(
                mode="unsigned",
                require_signed=False,
                has_authenticode=has_authenticode,
            ),
            merged,
        )

    raw_key = (merged.get(TAURI_SIGNING_KEY_ENV) or "").strip()
    raw_key_path = (merged.get(TAURI_SIGNING_KEY_PATH_ENV) or "").strip()
    raw_password = (merged.get(TAURI_SIGNING_PASSWORD_ENV) or "").strip()

    if raw_key:
        if "\n" not in raw_key and not raw_key.startswith("untrusted comment:"):
            try:
                resolved_inline_path = resolve_tauri_signing_key_file(raw_key, repo_root)
            except OSError:
                resolved_inline_path = None
            if resolved_inline_path is not None:
                key_content = resolved_inline_path.read_text(encoding="utf-8").strip()
                if not key_content:
                    raise ValueError(
                        f"Configured Tauri signing private key file is empty: "
                        f"{resolved_inline_path}"
                    )
                merged[TAURI_SIGNING_KEY_ENV] = key_content
                merged.pop(TAURI_SIGNING_KEY_PATH_ENV, None)
                return (
                    WindowsSigningConfig(
                        mode="signed",
                        key_source="file",
                        key_path=resolved_inline_path,
                        require_signed=require_signed,
                        has_authenticode=has_authenticode,
                    ),
                    merged,
                )
        merged[TAURI_SIGNING_KEY_ENV] = raw_key
        merged.pop(TAURI_SIGNING_KEY_PATH_ENV, None)
        return (
            WindowsSigningConfig(
                mode="signed",
                key_source="env",
                require_signed=require_signed,
                has_authenticode=has_authenticode,
            ),
            merged,
        )

    if raw_key_path:
        resolved_key = resolve_tauri_signing_key_file(raw_key_path, repo_root)
        if resolved_key is None:
            raise FileNotFoundError(
                f"Configured Tauri signing private key not found: {raw_key_path}"
            )
        key_content = resolved_key.read_text(encoding="utf-8").strip()
        if not key_content:
            raise ValueError(f"Configured Tauri signing private key file is empty: {resolved_key}")
        # Pass raw key content via TAURI_SIGNING_PRIVATE_KEY and drop TAURI_SIGNING_PRIVATE_KEY_PATH
        # so both `tauri build` and `tauri signer sign` work identically without clap env conflicts.
        merged[TAURI_SIGNING_KEY_ENV] = key_content
        merged.pop(TAURI_SIGNING_KEY_PATH_ENV, None)
        return (
            WindowsSigningConfig(
                mode="signed",
                key_source="file",
                key_path=resolved_key,
                require_signed=require_signed,
                has_authenticode=has_authenticode,
            ),
            merged,
        )

    if require_signed:
        raise RuntimeError(
            f"{WINDOWS_REQUIRE_SIGNED_ENV} is enabled, but neither {TAURI_SIGNING_KEY_ENV} "
            f"nor {TAURI_SIGNING_KEY_PATH_ENV} is configured."
        )

    if raw_password:
        raise ValueError(
            f"{TAURI_SIGNING_KEY_ENV} or {TAURI_SIGNING_KEY_PATH_ENV} is required when "
            f"{TAURI_SIGNING_PASSWORD_ENV} is configured"
        )

    _strip_tauri_signing_env(merged)
    return (
        WindowsSigningConfig(
            mode="unsigned",
            require_signed=False,
            has_authenticode=has_authenticode,
        ),
        merged,
    )


def describe_windows_signing_config(config: WindowsSigningConfig) -> str:
    """Return a log-safe summary of the resolved Windows NSIS signing configuration."""
    auth_label = "enabled" if config.has_authenticode else "disabled"
    if config.mode == "unsigned":
        return (
            f"unsigned fallback (skipping .sig and latest.json; authenticode={auth_label}; "
            f"set {TAURI_SIGNING_KEY_PATH_ENV} in .env.release or {TAURI_SIGNING_KEY_ENV} to sign)"
        )
    if config.key_source == "file" and config.key_path is not None:
        return (
            f"signed (key_path={config.key_path}, require_signed="
            f"{str(config.require_signed).lower()}, authenticode={auth_label})"
        )
    return (
        f"signed (key_source=env, require_signed={str(config.require_signed).lower()}, "
        f"authenticode={auth_label})"
    )


def build_macos_signing_env(
    repo_root: Path = ROOT,
    *,
    profile: str = "release",
    base_env: Mapping[str, str] | None = None,
) -> dict[str, str]:
    """Merge CONFLUA_MACOS_* signing variables from .env.<profile> under base_env."""
    env = dict(os.environ if base_env is None else base_env)
    env_file = repo_root / f".env.{profile}"
    if env_file.is_file():
        loaded = dotenv_values(env_file, encoding="utf-8", interpolate=False)
        for key, value in loaded.items():
            if key in MACOS_SIGNING_ENV_KEYS and value is not None and not env.get(key):
                env[key] = value
    return env


def resolve_macos_p12_file(
    raw_path: str,
    repo_root: Path,
) -> Path | None:
    """Resolve an explicitly configured macOS .p12 path relative to repo_root or absolute."""
    return _resolve_explicit_repo_file(raw_path, repo_root)


def resolve_macos_signing_config(
    repo_root: Path = ROOT,
    *,
    env: Mapping[str, str] | None = None,
    profile: str = "release",
) -> MacosSigningConfig:
    """Resolve macOS code-signing mode and parameters without exposing passwords."""
    merged = build_macos_signing_env(repo_root, profile=profile, base_env=env)
    require_signed = bool(
        _parse_bool_env(merged.get(MACOS_REQUIRE_SIGNED_ENV), name=MACOS_REQUIRE_SIGNED_ENV)
    )
    explicit_hr = _parse_bool_env(
        merged.get(MACOS_HARDENED_RUNTIME_ENV), name=MACOS_HARDENED_RUNTIME_ENV
    )
    raw_p12 = (merged.get(MACOS_SIGNING_P12_PATH_ENV) or "").strip()
    p12_password = merged.get(MACOS_SIGNING_P12_PASSWORD_ENV)
    identity = (merged.get(MACOS_CODESIGN_IDENTITY_ENV) or "").strip() or None

    raw_entitlements = (merged.get(MACOS_ENTITLEMENTS_FILE_ENV) or "").strip()
    entitlements_file: Path | None = None
    if raw_entitlements:
        entitlements_file = _resolve_explicit_repo_file(raw_entitlements, repo_root)
        if entitlements_file is None:
            raise FileNotFoundError(
                f"Configured macOS entitlements plist not found: {raw_entitlements}"
            )

    p12_path = resolve_macos_p12_file(raw_p12, repo_root)
    if raw_p12 and p12_path is None:
        raise FileNotFoundError(f"Configured macOS signing certificate not found: {raw_p12}")

    mode: MACOS_SIGNING_MODE
    if p12_path is not None:
        if not p12_password:
            raise ValueError(
                f"{MACOS_SIGNING_P12_PASSWORD_ENV} is required when using "
                f"macOS signing certificate {p12_path}"
            )
        mode = "p12"
    elif p12_password:
        raise ValueError(
            f"{MACOS_SIGNING_P12_PATH_ENV} is required when "
            f"{MACOS_SIGNING_P12_PASSWORD_ENV} is configured"
        )
    elif identity is not None:
        mode = "keychain"
    else:
        if require_signed:
            raise RuntimeError(
                f"{MACOS_REQUIRE_SIGNED_ENV} is enabled, but neither "
                f"{MACOS_SIGNING_P12_PATH_ENV} nor {MACOS_CODESIGN_IDENTITY_ENV} is configured."
            )
        return MacosSigningConfig(
            mode="adhoc",
            require_signed=False,
            hardened_runtime=False,
            explicit_hardened_runtime=explicit_hr,
            identifier=MACOS_BUNDLE_IDENTIFIER,
        )

    if explicit_hr is not None:
        hardened_runtime = explicit_hr
    else:
        hardened_runtime = bool(identity and identity.startswith("Developer ID Application:"))

    if hardened_runtime and entitlements_file is None:
        default_ent = repo_root / MACOS_DEFAULT_ENTITLEMENTS
        if not default_ent.is_file():
            raise FileNotFoundError(
                f"macOS entitlements plist not found for hardened runtime: {default_ent}"
            )
        entitlements_file = default_ent

    return MacosSigningConfig(
        mode=mode,
        p12_path=p12_path,
        p12_password=p12_password if mode == "p12" else None,
        identity=identity,
        require_signed=require_signed,
        hardened_runtime=hardened_runtime,
        explicit_hardened_runtime=explicit_hr,
        entitlements_file=entitlements_file,
        identifier=MACOS_BUNDLE_IDENTIFIER,
    )


def describe_macos_signing_config(config: MacosSigningConfig) -> str:
    """Return a log-safe summary of the resolved macOS signing configuration."""
    if config.mode == "adhoc":
        return f"adhoc (identifier={config.identifier})"
    identity_label = config.identity or "auto"
    hr_label = (
        str(config.hardened_runtime).lower()
        if config.explicit_hardened_runtime is not None or config.mode == "keychain"
        else f"auto(current={str(config.hardened_runtime).lower()})"
    )
    if config.mode == "p12":
        return (
            f"p12 (path={config.p12_path}, identity={identity_label}, "
            f"hardened_runtime={hr_label}, require_signed={str(config.require_signed).lower()})"
        )
    return (
        f"keychain (identity={identity_label}, "
        f"hardened_runtime={hr_label}, require_signed={str(config.require_signed).lower()})"
    )


def parse_codesigning_identities(output: str) -> list[tuple[str, str]]:
    """Parse ``security find-identity -p codesigning`` output without ``-v``."""
    identities: list[tuple[str, str]] = []
    seen: set[str] = set()
    for line in output.splitlines():
        if line.strip() == "Valid identities only":
            break
        match = _FIND_IDENTITY_LINE_RE.match(line)
        if match is None:
            continue
        sha1 = match.group(1).upper()
        label = match.group(2)
        if sha1 in seen:
            continue
        seen.add(sha1)
        identities.append((sha1, label))
    return identities


def select_codesigning_identity(
    identities: Sequence[tuple[str, str]],
    requested_identity: str | None = None,
) -> tuple[str, str]:
    """Select one ``(sha1, label)`` identity from parsed keychain entries."""
    if not identities:
        raise RuntimeError("No code-signing identities found in macOS signing keychain")
    if requested_identity is None or not requested_identity.strip():
        if len(identities) != 1:
            raise RuntimeError(
                f"Expected exactly 1 code-signing identity in macOS .p12, found {len(identities)}; "
                f"set {MACOS_CODESIGN_IDENTITY_ENV}"
            )
        return identities[0]

    req = requested_identity.strip()
    if _SHA1_RE.fullmatch(req):
        target_sha1 = req.upper()
        matches = [item for item in identities if item[0].upper() == target_sha1]
    else:
        matches = [item for item in identities if item[1] == req]
        if not matches:
            matches = [item for item in identities if req in item[1]]

    if len(matches) == 1:
        return matches[0]
    available = ", ".join(f"{sha1} ({label})" for sha1, label in identities)
    if not matches:
        raise RuntimeError(
            f"Requested macOS signing identity {req!r} not found in keychain; "
            f"available: {available}"
        )
    raise RuntimeError(
        f"Requested macOS signing identity {req!r} is ambiguous; matches: "
        + ", ".join(f"{sha1} ({label})" for sha1, label in matches)
    )


def parse_macos_keychain_list(output: str) -> list[str]:
    """Parse ``security list-keychains -d user`` output into deduplicated paths."""
    keychains: list[str] = []
    seen: set[str] = set()
    for raw_line in output.splitlines():
        entry = raw_line.strip()
        if not entry:
            continue
        if len(entry) >= 2 and entry[0] == '"' and entry[-1] == '"':
            entry = entry[1:-1]
        if entry and entry not in seen:
            seen.add(entry)
            keychains.append(entry)
    return keychains


@contextlib.contextmanager
def temporary_macos_keychain(
    p12_path: Path,
    p12_password: str,
    *,
    requested_identity: str | None = None,
    runner: Callable[..., subprocess.CompletedProcess[str]] = subprocess.run,
) -> Iterator[tuple[Path, str, str]]:
    """Import a .p12 into an ephemeral keychain, yield (path, sha1, label), and always delete it."""
    keychain_password = secrets.token_urlsafe(32)
    with tempfile.TemporaryDirectory(prefix="conflua-codesign-") as tmp_dir:
        keychain_path = Path(tmp_dir).resolve() / "conflua-signing.keychain-db"
        created = False
        original_keychains: list[str] = []
        search_list_updated = False

        def _run_security(args: Sequence[str], *, step: str) -> subprocess.CompletedProcess[str]:
            result = runner(
                ["/usr/bin/security", *args],
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                check=False,
            )
            if result.returncode != 0:
                detail = _redact_secrets(
                    (result.stderr or result.stdout or "").strip(),
                    p12_password,
                    keychain_password,
                )
                raise RuntimeError(
                    f"macOS security step '{step}' failed (exit {result.returncode})"
                    + (f": {detail}" if detail else "")
                )
            return result

        try:
            _run_security(
                ["create-keychain", "-p", keychain_password, str(keychain_path)],
                step="create-keychain",
            )
            created = True
            _run_security(
                ["set-keychain-settings", "-lut", "21600", str(keychain_path)],
                step="set-keychain-settings",
            )
            _run_security(
                ["unlock-keychain", "-p", keychain_password, str(keychain_path)],
                step="unlock-keychain",
            )
            _run_security(
                [
                    "import",
                    str(p12_path),
                    "-k",
                    str(keychain_path),
                    "-P",
                    p12_password,
                    "-T",
                    "/usr/bin/codesign",
                    "-T",
                    "/usr/bin/security",
                ],
                step="import-p12",
            )
            _run_security(
                [
                    "set-key-partition-list",
                    "-S",
                    "apple-tool:,apple:,codesign:",
                    "-s",
                    "-k",
                    keychain_password,
                    str(keychain_path),
                ],
                step="set-key-partition-list",
            )
            # `codesign --keychain <path>` requires the keychain to also be in the
            # user domain search list (see `man codesign`).
            listed_keychains = _run_security(
                ["list-keychains", "-d", "user"],
                step="list-keychains",
            )
            original_keychains = parse_macos_keychain_list(listed_keychains.stdout or "")
            search_keychains = [
                str(keychain_path),
                *[item for item in original_keychains if item != str(keychain_path)],
            ]
            _run_security(
                ["list-keychains", "-d", "user", "-s", *search_keychains],
                step="set-keychain-search-list",
            )
            search_list_updated = True
            # Intentionally omit -v so untrusted self-signed certs are not dropped.
            listed = _run_security(
                ["find-identity", "-p", "codesigning", str(keychain_path)],
                step="find-identity",
            )
            identities = parse_codesigning_identities(listed.stdout or "")
            sha1, label = select_codesigning_identity(identities, requested_identity)
            yield keychain_path, sha1, label
        finally:
            if search_list_updated:
                with contextlib.suppress(OSError):
                    runner(
                        [
                            "/usr/bin/security",
                            "list-keychains",
                            "-d",
                            "user",
                            "-s",
                            *original_keychains,
                        ],
                        capture_output=True,
                        text=True,
                        encoding="utf-8",
                        errors="replace",
                        check=False,
                    )
            if created:
                with contextlib.suppress(OSError):
                    runner(
                        ["/usr/bin/security", "delete-keychain", str(keychain_path)],
                        capture_output=True,
                        text=True,
                        encoding="utf-8",
                        errors="replace",
                        check=False,
                    )


def _is_macho_file(path: Path) -> bool:
    try:
        with path.open("rb") as handle:
            header = handle.read(8)
    except OSError:
        return False
    if len(header) < 4:
        return False
    magic = header[:4]
    if magic in _MACHO_MAGICS:
        return True
    if magic == _MACHO_FAT_MAGIC and len(header) == 8:
        nfat_arch = int.from_bytes(header[4:8], "big")
        return 1 <= nfat_arch <= 20
    return False


def discover_macos_signing_targets(
    app_bundle: Path,
) -> tuple[list[Path], list[Path], Path | None, Path]:
    """Return inside-out signing targets: (macho_files, nested_bundles, sidecar_cli, main_exe)."""
    main_exe = app_bundle / "Contents" / "MacOS" / "conflua"
    sidecar_cli = app_bundle / "Contents" / "Resources" / "backend" / "conflua-cli"
    excluded_files = {main_exe, sidecar_cli}

    scan_roots = [
        app_bundle / "Contents" / "Resources" / "backend" / "_internal",
        app_bundle / "Contents" / "Frameworks",
    ]

    macho_files: list[Path] = []
    nested_bundles: list[Path] = []
    seen_files: set[Path] = set()
    seen_bundles: set[Path] = set()

    for scan_root in scan_roots:
        if not scan_root.is_dir():
            continue
        for current_root, dirnames, filenames in os.walk(scan_root, followlinks=False):
            current = Path(current_root)
            for dirname in dirnames:
                dir_path = current / dirname
                if dir_path.is_symlink():
                    continue
                if (
                    dir_path.name.lower().endswith(_MACOS_NESTED_BUNDLE_SUFFIXES)
                    and dir_path not in seen_bundles
                ):
                    seen_bundles.add(dir_path)
                    nested_bundles.append(dir_path)
            for filename in filenames:
                file_path = current / filename
                if file_path.is_symlink() or file_path in excluded_files:
                    continue
                if file_path not in seen_files and _is_macho_file(file_path):
                    seen_files.add(file_path)
                    macho_files.append(file_path)

    macho_files.sort(key=lambda item: (-len(item.parts), str(item)))
    nested_bundles.sort(key=lambda item: (-len(item.parts), str(item)))
    return macho_files, nested_bundles, sidecar_cli, main_exe


def build_codesign_command(
    target: Path,
    *,
    signing_mode: MACOS_SIGNING_MODE,
    sign_target: str,
    keychain_path: Path | None = None,
    hardened_runtime: bool = False,
    entitlements_file: Path | None = None,
    identifier: str | None = None,
) -> list[str]:
    """Build one ``/usr/bin/codesign`` command for an inside-out bundle signing step."""
    command = ["/usr/bin/codesign", "--force", "--sign", sign_target]
    if signing_mode == "adhoc":
        if identifier:
            command.extend(["--identifier", identifier])
        command.append(str(target))
        return command

    if keychain_path is not None:
        command.extend(["--keychain", str(keychain_path)])
    if hardened_runtime:
        command.extend(["--options", "runtime", "--timestamp"])
        if entitlements_file is not None:
            command.extend(["--entitlements", str(entitlements_file)])
    else:
        command.append("--timestamp=none")
    if identifier:
        command.extend(["--identifier", identifier])
    command.append(str(target))
    return command


def _sign_macos_targets(
    app_bundle: Path,
    *,
    signing_mode: MACOS_SIGNING_MODE,
    sign_target: str,
    keychain_path: Path | None,
    hardened_runtime: bool,
    entitlements_file: Path | None,
    identifier: str,
    secrets_to_hide: Sequence[str | None],
    runner: Callable[..., subprocess.CompletedProcess[str]],
) -> None:
    macho_files, nested_bundles, sidecar_cli, main_exe = discover_macos_signing_targets(app_bundle)
    steps: list[tuple[Path, Path | None, str | None]] = []
    for macho_file in macho_files:
        steps.append((macho_file, None, None))
    for nested_bundle in nested_bundles:
        nested_ent = (
            entitlements_file
            if nested_bundle.name.lower().endswith(_MACOS_ENTITLEMENT_BUNDLE_SUFFIXES)
            else None
        )
        steps.append((nested_bundle, nested_ent, None))
    if sidecar_cli is not None and sidecar_cli.is_file():
        steps.append((sidecar_cli, entitlements_file, None))
    if not main_exe.is_file():
        raise FileNotFoundError(f"macOS app executable not found for signing: {main_exe}")
    steps.append((main_exe, entitlements_file, None))
    steps.append((app_bundle, entitlements_file, identifier))

    for target, target_entitlements, target_identifier in steps:
        cmd = build_codesign_command(
            target,
            signing_mode=signing_mode,
            sign_target=sign_target,
            keychain_path=keychain_path,
            hardened_runtime=hardened_runtime,
            entitlements_file=target_entitlements,
            identifier=target_identifier,
        )
        result = runner(
            cmd,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            check=False,
        )
        if result.returncode != 0:
            detail = _redact_secrets(
                (result.stderr or result.stdout or "").strip(),
                *secrets_to_hide,
            )
            raise RuntimeError(
                f"macOS codesign failed for {target} (exit {result.returncode})"
                + (f": {detail}" if detail else "")
            )


def sign_macos_app_bundle(
    app_bundle: Path,
    *,
    signing_config: MacosSigningConfig,
    repo_root: Path = ROOT,
    runner: Callable[..., subprocess.CompletedProcess[str]] = subprocess.run,
) -> MacosSigningConfig:
    """Sign macOS ``Conflua.app`` inside-out via .p12, keychain identity, or canonical ad-hoc."""
    if not app_bundle.is_dir():
        raise FileNotFoundError(f"macOS app bundle not found for signing: {app_bundle}")

    print(f"macOS signing mode: {describe_macos_signing_config(signing_config)}", flush=True)
    if signing_config.mode == "adhoc":
        _sign_macos_targets(
            app_bundle,
            signing_mode="adhoc",
            sign_target="-",
            keychain_path=None,
            hardened_runtime=False,
            entitlements_file=None,
            identifier=signing_config.identifier,
            secrets_to_hide=(),
            runner=runner,
        )
        return signing_config

    if signing_config.mode == "keychain":
        assert signing_config.identity is not None
        _sign_macos_targets(
            app_bundle,
            signing_mode="keychain",
            sign_target=signing_config.identity,
            keychain_path=None,
            hardened_runtime=signing_config.hardened_runtime,
            entitlements_file=signing_config.entitlements_file,
            identifier=signing_config.identifier,
            secrets_to_hide=(),
            runner=runner,
        )
        return signing_config

    assert signing_config.p12_path is not None
    assert signing_config.p12_password is not None
    with temporary_macos_keychain(
        signing_config.p12_path,
        signing_config.p12_password,
        requested_identity=signing_config.identity,
        runner=runner,
    ) as (keychain_path, sha1, label):
        effective_hardened_runtime = (
            signing_config.hardened_runtime
            if signing_config.explicit_hardened_runtime is not None
            else label.startswith("Developer ID Application:")
        )
        effective_entitlements = signing_config.entitlements_file
        if effective_hardened_runtime and effective_entitlements is None:
            default_ent = repo_root / MACOS_DEFAULT_ENTITLEMENTS
            if not default_ent.is_file():
                raise FileNotFoundError(
                    f"macOS entitlements plist not found for hardened runtime: {default_ent}"
                )
            effective_entitlements = default_ent
        print(
            f"Signing {app_bundle.name} with identity {sha1} ({label}), "
            f"hardened_runtime={str(effective_hardened_runtime).lower()}",
            flush=True,
        )
        _sign_macos_targets(
            app_bundle,
            signing_mode="p12",
            sign_target=sha1,
            keychain_path=keychain_path,
            hardened_runtime=effective_hardened_runtime,
            entitlements_file=effective_entitlements,
            identifier=signing_config.identifier,
            secrets_to_hide=(signing_config.p12_password,),
            runner=runner,
        )
        return MacosSigningConfig(
            mode="p12",
            p12_path=signing_config.p12_path,
            p12_password=signing_config.p12_password,
            identity=sha1,
            require_signed=signing_config.require_signed,
            hardened_runtime=effective_hardened_runtime,
            explicit_hardened_runtime=signing_config.explicit_hardened_runtime,
            entitlements_file=effective_entitlements,
            identifier=signing_config.identifier,
        )


def verify_macos_code_signature(
    app_bundle: Path,
    *,
    signing_config: MacosSigningConfig | None = None,
    expected_identifier: str = MACOS_BUNDLE_IDENTIFIER,
    runner: Callable[..., subprocess.CompletedProcess[str]] = subprocess.run,
) -> None:
    """Verify macOS bundle signature integrity and certificate-anchored DR when signed."""
    verify_result = runner(
        ["/usr/bin/codesign", "--verify", "--deep", "--strict", "--verbose=2", str(app_bundle)],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    if verify_result.returncode != 0:
        detail = (verify_result.stderr or verify_result.stdout or "").strip()
        raise ValueError(
            f"macOS code signature verification failed for {app_bundle}"
            + (f": {detail}" if detail else "")
        )

    if signing_config is None or signing_config.mode == "adhoc":
        return

    inspect_result = runner(
        ["/usr/bin/codesign", "-dv", "--requirements", "-", str(app_bundle)],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    combined = "\n".join(part for part in (inspect_result.stdout, inspect_result.stderr) if part)
    if inspect_result.returncode != 0:
        raise ValueError(
            f"macOS designated requirement check failed for {app_bundle}: {combined.strip()}"
        )
    if re.search(r"^Signature=adhoc\b", combined, re.MULTILINE | re.IGNORECASE):
        raise ValueError(
            f"Expected certificate-anchored macOS signature for {app_bundle}, got Signature=adhoc"
        )
    dr_match = re.search(r"designated\s*=>\s*(.+)", combined)
    if dr_match is None:
        raise ValueError(f"Missing designated requirement in codesign output for {app_bundle}")
    dr_clause = dr_match.group(1).strip()
    expected_id_clause = f'identifier "{expected_identifier}"'
    if expected_id_clause not in dr_clause:
        raise ValueError(
            f"macOS designated requirement must anchor {expected_id_clause}, got: {dr_clause}"
        )
    if re.search(r"\bcertificate\b", dr_clause) is None:
        raise ValueError(
            f"macOS designated requirement must anchor a certificate (got non-certificate DR): "
            f"{dr_clause}"
        )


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
    sidecar: str | None = None,
    env: Mapping[str, str] | None = None,
    run_step: StepRunner = _default_run_step,
    distpath: Path | str = "dist",
    workpath: Path | str = "build/pyinstaller",
    which: Callable[..., str | None] = shutil.which,
    copy_shell_binary: bool = True,
    system: str | None = None,
    version: str | None = None,
    icon_generator: Callable[[Path, Path], None] = generate_macos_icns,
    macos_signing: MacosSigningConfig | None = None,
    sign_macos: bool = True,
    signing_runner: Callable[..., subprocess.CompletedProcess[str]] = subprocess.run,
    cargo_target: str | None = None,
) -> Path:
    """Build web frontend, backend sidecar (Rust default or Python fallback), and Tauri shell."""
    target_system = system or ("macos" if sys.platform == "darwin" else "windows")
    process_env = dict(os.environ if env is None else env)
    effective_sidecar = resolve_desktop_sidecar(sidecar, env=process_env)
    if cargo_target and effective_sidecar != "rust":
        raise ValueError(f"Cross-target desktop build ({cargo_target}) requires --sidecar rust")
    cargo = resolve_cargo_executable(process_env, which=which)
    if not skip_web_build:
        web_cmd = resolve_web_build_command(process_env, which=which)
        run_step("Building web frontend...", web_cmd, repo_root / "web", process_env)

    dist_root = Path(distpath)
    resolved_dist = dist_root if dist_root.is_absolute() else repo_root / dist_root
    package_dir = resolved_dist / "conflua"

    if effective_sidecar == "rust":
        cli_cmd = rust_sidecar_build_command(cargo, target=cargo_target)
        run_step("Building Rust backend sidecar (conflua-cli)...", cli_cmd, repo_root, process_env)
        if copy_shell_binary:
            assemble_rust_sidecar(
                repo_root,
                sidecar_dir=package_dir,
                target_system=target_system,
                cargo_target=cargo_target,
            )
    else:
        uv = resolve_uv_executable(process_env, which=which)
        pyi_cmd = pyinstaller_build_command(
            uv,
            distpath=distpath,
            workpath=workpath,
            spec_path=TAURI_PYINSTALLER_SPEC,
        )
        run_step(
            "Packaging Tauri backend sidecar with PyInstaller...", pyi_cmd, repo_root, process_env
        )
    cargo_cmd = cargo_build_command(cargo, target=cargo_target)
    run_step("Building Tauri desktop shell with Cargo...", cargo_cmd, repo_root, process_env)
    if target_system == "macos":
        app_bundle = resolved_dist / "Conflua.app"
        if copy_shell_binary:
            shell_source = (
                resolve_cargo_target_release_dir(repo_root, target=cargo_target) / "conflua"
            )
            assemble_macos_tauri_app(
                repo_root,
                sidecar_dir=package_dir,
                shell_binary=shell_source,
                app_bundle=app_bundle,
                version=version or __version__,
                icon_generator=icon_generator,
            )
            if sign_macos:
                effective_signing = macos_signing or resolve_macos_signing_config(
                    repo_root, env=process_env
                )
                sign_macos_app_bundle(
                    app_bundle,
                    signing_config=effective_signing,
                    repo_root=repo_root,
                    runner=signing_runner,
                )
        return app_bundle

    if copy_shell_binary:
        shell_source = (
            resolve_cargo_target_release_dir(repo_root, target=cargo_target) / "conflua.exe"
        )
        if not shell_source.is_file():
            raise FileNotFoundError(f"Built Tauri shell binary not found: {shell_source}")
        package_dir.mkdir(parents=True, exist_ok=True)
        shutil.copy2(shell_source, package_dir / "conflua.exe")
    return package_dir


def resolve_cargo_target_release_dir(repo_root: Path, *, target: str | None = None) -> Path:
    """Resolve Cargo's release target directory (workspace root when Cargo.toml exists)."""
    subpath = Path(target) / "release" if target else Path("release")
    workspace_target = repo_root / "target" / subpath
    desktop_target = repo_root / "desktop" / "target" / subpath
    if ((repo_root / "Cargo.toml").is_file() or workspace_target.is_dir()) and (
        workspace_target.is_dir() or not desktop_target.is_dir()
    ):
        return workspace_target
    return desktop_target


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
    sidecar: str | None = None,
    unsigned_bundle: bool = False,
    updater_pubkey: str | None = None,
    notes: str | None = None,
    pub_date: str | None = None,
    repo: str | None = None,
    env: Mapping[str, str] | None = None,
    run_step: StepRunner = _default_run_step,
    distpath: Path | str = "dist",
    workpath: Path | str = "build/pyinstaller",
    which: Callable[..., str | None] = shutil.which,
) -> dict[str, Path]:
    """Build Windows Tauri NSIS installer, optional updater signature, latest.json, and SHA-256."""
    signing_config, process_env = resolve_windows_signing_config(
        repo_root,
        env=env,
        unsigned_bundle=unsigned_bundle,
    )
    effective_sidecar = resolve_desktop_sidecar(sidecar, env=process_env)
    effective_unsigned = signing_config.mode == "unsigned"
    print(
        f"Windows NSIS bundle signing: {describe_windows_signing_config(signing_config)}",
        flush=True,
    )
    resolved_pubkey = resolve_tauri_updater_pubkey(explicit_pubkey=updater_pubkey, env=process_env)
    tauri_cmd = resolve_tauri_bundle_command(process_env, which=which)
    if not skip_web_build:
        web_cmd = resolve_web_build_command(process_env, which=which)
        run_step("Building web frontend...", web_cmd, repo_root / "web", process_env)

    dist_root = Path(distpath)
    sidecar_dir = (dist_root if dist_root.is_absolute() else repo_root / dist_root) / "conflua"
    if effective_sidecar == "rust":
        cargo = resolve_cargo_executable(process_env, which=which)
        cli_cmd = rust_sidecar_build_command(cargo)
        run_step("Building Rust backend sidecar (conflua-cli)...", cli_cmd, repo_root, process_env)
        assemble_rust_sidecar(
            repo_root,
            sidecar_dir=sidecar_dir,
            target_system="windows",
        )
    else:
        uv = resolve_uv_executable(process_env, which=which)
        pyi_cmd = pyinstaller_build_command(
            uv,
            distpath=distpath,
            workpath=workpath,
            spec_path=TAURI_PYINSTALLER_SPEC,
        )
        run_step(
            "Packaging Tauri backend sidecar with PyInstaller...", pyi_cmd, repo_root, process_env
        )
    sidecar_exe = sidecar_dir / "conflua-cli.exe"
    if sidecar_exe.is_file():
        maybe_run_windows_code_sign(sidecar_exe, env=process_env, run_step=run_step)

    config_override = build_tauri_bundle_config_override(
        repo_root=repo_root,
        sidecar_dir=sidecar_dir,
        version=version,
        unsigned_bundle=effective_unsigned,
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

    bundle_dir = resolve_cargo_target_release_dir(repo_root) / "bundle"
    source_installer = _locate_nsis_installer(bundle_dir)
    release_dist = repo_root / "dist"
    release_dist.mkdir(parents=True, exist_ok=True)
    installer_name = f"conflua-{version}-windows-x64-setup.exe"
    installer_dest = release_dist / installer_name
    shutil.copy2(source_installer, installer_dest)
    installer_sha256 = write_sha256_file(installer_dest)

    outputs: dict[str, Path] = {
        "installer": installer_dest,
        "installer_sha256": installer_sha256,
    }
    if not effective_unsigned:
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
    sidecar: str | None = None,
    signing_config: MacosSigningConfig | None = None,
) -> Path:
    effective_sidecar = resolve_desktop_sidecar(sidecar)
    is_macos = system == "macos"
    runtime = (
        package / "Contents" / "Resources" / "backend" / "_internal"
        if is_macos
        else package / "_internal"
    )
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
    ]
    if effective_sidecar == "python":
        required_files.extend(
            [
                "resources/alembic.ini",
                "resources/migrations/sqlite/env.py",
                "conflua/logging.yaml",
            ]
        )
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

    forbidden_set = FORBIDDEN_DEV_PACKAGES | FORBIDDEN_TAURI_PACKAGES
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
    else:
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
    if unexpected:
        raise ValueError(f"Unexpected desktop executables: {unexpected}")

    if is_macos:
        if not os.access(executable, os.X_OK):
            raise ValueError(f"Not executable: {executable}")
        expected_arch = "x86_64" if architecture == "amd64" else "arm64"
        macos_cli = package / "Contents" / "Resources" / "backend" / "conflua-cli"
        if not macos_cli.is_file():
            raise FileNotFoundError(f"Incomplete desktop package: {macos_cli}")
        if not os.access(macos_cli, os.X_OK):
            raise ValueError(f"Not executable: {macos_cli}")
        for binary_target in (executable, macos_cli):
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
            or info.get("CFBundleIdentifier") != MACOS_BUNDLE_IDENTIFIER
        ):
            raise ValueError("Invalid desktop bundle metadata")
        icon_file = package / "Contents" / "Resources" / info["CFBundleIconFile"]
        if not icon_file.is_file():
            raise FileNotFoundError(f"Missing bundle icon: {icon_file}")
        if effective_sidecar == "rust":
            verify_macos_no_openssl_linkage(macos_cli)
        verify_macos_code_signature(package, signing_config=signing_config)

    return executable


def _forbidden_pyz_packages(
    module_names: set[str], *, forbidden: frozenset[str] = FORBIDDEN_DEV_PACKAGES
) -> list[str]:
    return sorted({name.split(".", 1)[0] for name in module_names} & forbidden)


def validate_pyz_hygiene(package: Path, system: str) -> None:
    from PyInstaller.archive.readers import (  # type: ignore[import-untyped]
        CArchiveReader,
    )

    binary_path = (
        package / "Contents" / "Resources" / "backend" / "conflua-cli"
        if system == "macos"
        else package / "conflua-cli.exe"
    )
    embedded_pyz = CArchiveReader(str(binary_path)).open_embedded_archive("PYZ.pyz")
    module_names = set(embedded_pyz.toc)
    forbidden = FORBIDDEN_DEV_PACKAGES | FORBIDDEN_TAURI_PACKAGES

    if "conflua" not in module_names:
        raise ValueError("Packaged PYZ archive does not contain the conflua package")
    leaked = _forbidden_pyz_packages({name.lower() for name in module_names}, forbidden=forbidden)
    if leaked:
        raise ValueError(f"Unexpected dev-only modules in packaged PYZ: {', '.join(leaked)}")


def smoke_cli(executable: Path, cwd: Path) -> None:
    if executable.suffix.lower() == ".exe":
        targets: tuple[Path, ...] = (executable.parent / "conflua-cli.exe",)
    else:
        targets = (executable.parents[1] / "Resources" / "backend" / "conflua-cli",)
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


def _build_restart_argv(arguments: argparse.Namespace) -> list[str]:
    restart_argv: list[str] = []
    if arguments.sidecar is not None:
        restart_argv.extend(["--sidecar", arguments.sidecar])
    if arguments.detach:
        restart_argv.append("--detach")
    if arguments.delay is not None:
        restart_argv.extend(["--delay", str(arguments.delay)])
    if arguments.fast:
        restart_argv.append("--fast")
    if arguments.skip_web_build:
        restart_argv.append("--skip-web-build")
    if arguments.install_dir is not None:
        restart_argv.extend(["--install-dir", str(arguments.install_dir)])
    if arguments.no_restart:
        restart_argv.append("--no-restart")
    if arguments.log_file is not None:
        restart_argv.extend(["--log-file", str(arguments.log_file)])
    return restart_argv


def _run_desktop_restart(argv: Sequence[str]) -> int:
    scripts_dir = str(Path(__file__).resolve().parent)
    if scripts_dir not in sys.path:
        sys.path.insert(0, scripts_dir)
    import desktop_restart

    return int(desktop_restart.main(argv))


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
        "--bundle",
        action="store_true",
        help="Build Windows Tauri NSIS installer, .sig updater artifact, latest.json, and SHA-256",
    )
    parser.add_argument(
        "--unsigned-bundle",
        action="store_true",
        help=(
            "Force an unsigned Windows NSIS bundle "
            "(skip .sig and latest.json even if a signing key is configured)"
        ),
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
        "--sidecar",
        choices=("rust", "python"),
        default=None,
        help=(
            "Backend sidecar implementation to build/validate "
            f"(default: rust, or {DESKTOP_SIDECAR_ENV} env)"
        ),
    )
    parser.add_argument(
        "--target-arch",
        choices=("x64", "amd64", "arm64"),
        default=None,
        help=(
            "Target desktop architecture override "
            "(macOS Rust sidecar supports cross-compiling amd64/arm64)"
        ),
    )
    parser.add_argument(
        "--smoke",
        action="store_true",
        help="Smoke-test the built CLI and stdio MCP server without creating a ZIP",
    )
    parser.add_argument(
        "--restart",
        action="store_true",
        help=(
            "Rebuild desktop package, stop running Conflua processes, install/replace "
            "the macOS .app bundle in Applications, and relaunch"
        ),
    )
    parser.add_argument(
        "--fast",
        action="store_true",
        help="With --restart, run smoke validation instead of archiving the release ZIP",
    )
    parser.add_argument(
        "--detach",
        action="store_true",
        help="With --restart, run rebuild/update/relaunch in a detached background process",
    )
    parser.add_argument(
        "--delay",
        type=int,
        default=None,
        help="With --restart, seconds to wait before stopping running Conflua processes",
    )
    parser.add_argument(
        "--install-dir",
        type=Path,
        default=None,
        help=(
            "With --restart on macOS, destination directory or .app bundle path "
            "(default: /Applications/Conflua.app, fallback ~/Applications/Conflua.app)"
        ),
    )
    parser.add_argument(
        "--no-restart",
        action="store_true",
        help="With --restart, rebuild and install (macOS) without launching Conflua afterward",
    )
    parser.add_argument(
        "--log-file",
        type=Path,
        default=None,
        help="With --restart, transcript log path (default: build/desktop-restart.log)",
    )
    arguments = parser.parse_args()
    restart_only_used = any(
        (
            arguments.fast,
            arguments.detach,
            arguments.delay is not None,
            arguments.install_dir is not None,
            arguments.no_restart,
            arguments.log_file is not None,
        )
    )
    if restart_only_used and not arguments.restart:
        parser.error(
            "--fast, --detach, --delay, --install-dir, --no-restart, and --log-file "
            "require --restart"
        )
    if arguments.delay is not None and arguments.delay < 0:
        parser.error("--delay must be >= 0")
    if arguments.restart and (
        arguments.check_version
        or arguments.bundle
        or arguments.smoke
        or arguments.package is not None
        or arguments.target_arch is not None
    ):
        parser.error(
            "--restart cannot be combined with --check-version, --bundle, --smoke, "
            "--package, or --target-arch"
        )
    if arguments.check_version and (
        arguments.build
        or arguments.bundle
        or arguments.smoke
        or arguments.skip_web_build
        or arguments.target_arch is not None
    ):
        parser.error(
            "--check-version cannot be combined with --build, --bundle, --skip-web-build, "
            "--smoke, or --target-arch"
        )
    if arguments.bundle and (
        arguments.build or arguments.smoke or arguments.target_arch is not None
    ):
        parser.error("--bundle cannot be combined with --build, --smoke, or --target-arch")
    if arguments.unsigned_bundle and not arguments.bundle:
        parser.error("--unsigned-bundle requires --bundle")
    if arguments.skip_web_build and not (arguments.build or arguments.bundle or arguments.restart):
        parser.error("--skip-web-build requires --build, --bundle, or --restart")

    if arguments.restart:
        rc = _run_desktop_restart(_build_restart_argv(arguments))
        if rc != 0:
            raise SystemExit(rc)
        return

    effective_sidecar = resolve_desktop_sidecar(arguments.sidecar)

    version = project_version()
    if arguments.check_version:
        print(version)
        return

    system, host_architecture = package_target()
    architecture = arguments.target_arch or host_architecture
    try:
        cargo_target = resolve_rust_target_triple(
            system,
            architecture,
            host_architecture=host_architecture,
        )
    except ValueError as exc:
        print(f"Error: {exc}", file=sys.stderr)
        raise SystemExit(1) from None
    if arguments.build and cargo_target is not None and effective_sidecar != "rust":
        print(
            f"Error: Cross-architecture desktop build ({host_architecture} -> {architecture}) "
            "requires --sidecar rust",
            file=sys.stderr,
        )
        raise SystemExit(1)
    if arguments.bundle and system != "windows":
        raise ValueError(f"Unsupported Tauri NSIS bundle platform: {system}/{architecture}")

    if arguments.bundle:
        try:
            bundle_outputs = build_tauri_bundle(
                repo_root=ROOT,
                version=version,
                skip_web_build=arguments.skip_web_build,
                sidecar=effective_sidecar,
                unsigned_bundle=arguments.unsigned_bundle,
                updater_pubkey=arguments.updater_pubkey,
                notes=arguments.notes,
                pub_date=arguments.pub_date,
                repo=arguments.repo,
            )
        except (RuntimeError, ValueError, FileNotFoundError) as exc:
            print(f"Error: {exc}", file=sys.stderr)
            raise SystemExit(1) from None
        if output_path := os.environ.get("GITHUB_OUTPUT"):
            with Path(output_path).open("a", encoding="utf-8") as outputs:
                for key, path in bundle_outputs.items():
                    outputs.write(f"{key}={path.as_posix()}\n")
        for path in bundle_outputs.values():
            print(path)
        return

    macos_signing: MacosSigningConfig | None = None
    if system == "macos":
        try:
            macos_signing = resolve_macos_signing_config(ROOT)
        except (RuntimeError, ValueError, FileNotFoundError) as exc:
            print(f"Error: {exc}", file=sys.stderr)
            raise SystemExit(1) from None

    if arguments.build:
        try:
            build_tauri_package(
                repo_root=ROOT,
                skip_web_build=arguments.skip_web_build,
                sidecar=effective_sidecar,
                system=system,
                version=version,
                macos_signing=macos_signing,
                cargo_target=cargo_target,
            )
        except RuntimeError as exc:
            print(f"Error: {exc}", file=sys.stderr)
            raise SystemExit(1) from None

    if arguments.package is not None:
        package = arguments.package.resolve()
    else:
        package = ROOT / "dist" / ("Conflua.app" if system == "macos" else "conflua")

    executable = validate_package(
        package,
        system,
        architecture,
        version,
        sidecar=effective_sidecar,
        signing_config=macos_signing,
    )
    if effective_sidecar == "python":
        validate_pyz_hygiene(package, system)
    smoke_cli(executable, package.parent)
    if arguments.smoke:
        cli_executable = (
            package / "Contents" / "Resources" / "backend" / "conflua-cli"
            if system == "macos"
            else package / "conflua-cli.exe"
        )
        asyncio.run(smoke_mcp(cli_executable, package.parent))
        smoke_tauri_sidecar(cli_executable, package.parent)
        print("Packaged Tauri CLI, stdio MCP, and sidecar handshake smoke checks passed")
        return
    artifact_name = f"conflua-{version}-{system}-{architecture}"
    archive_dir = ROOT / "dist"
    archive_dir.mkdir(parents=True, exist_ok=True)
    archive = archive_dir / f"{artifact_name}.zip"
    archive_package(package, archive, system)
    sha_file = write_sha256_file(archive)
    if output_path := os.environ.get("GITHUB_OUTPUT"):
        with Path(output_path).open("a", encoding="utf-8") as outputs:
            outputs.write(f"package={package.as_posix()}\n")
            outputs.write(f"artifact_name={artifact_name}\narchive={archive.as_posix()}\n")
            outputs.write(f"sha256={sha_file.as_posix()}\n")
    print(archive)


if __name__ == "__main__":
    main()
