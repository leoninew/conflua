#!/usr/bin/env python3
"""Derive Conflua's version from Git history; preview changes by default.

Rules (x is fixed at 0):
  * y, z start at 0
  * a commit whose subject starts with "feat"  -> y += 1, z = 0
  * any other commit                           -> z += 1

``--no-dry-run`` updates the single workspace version source in the root
``Cargo.toml`` (``[workspace.package].version``), the Conflua plugin manifests,
the default ``androidVersionName`` / ``androidVersionCode`` values in
``mobile/android/app/build.gradle``, ``desktop/tauri.conf.json``,
``Cargo.lock``, and (when explicitly pinned) ``desktop/Cargo.toml`` (otherwise
verifies ``version.workspace = true`` without rewriting it). While
``src/conflua/__init__.py`` still exists, its ``__version__`` is synced as an
optional companion file and skipped automatically once deleted.
The target defaults to this script's repository, independently of the current
working directory.
The About dialog and CLI ``--version`` use this runtime version in source and
packaged applications.

Usage:

    uv run --locked --no-sync python scripts/version_calc.py
    uv run --locked --no-sync python scripts/version_calc.py --no-dry-run
    uv run --locked --no-sync python scripts/version_calc.py --version 0.106.0 --no-dry-run
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tomllib
from collections.abc import Iterator
from pathlib import Path

DEFAULT_TARGET = Path(__file__).resolve().parents[1]
PACKAGE_VERSION_RE = re.compile(rb"^(\s*__version__\s*=\s*\")([^\"]+)(\")", re.MULTILINE)
SEMVER_RE = re.compile(r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
AGENT_MANIFEST = "agent.json"
PLUGIN_MANIFESTS = (
    "plugins/conflua/.antigravity-plugin/plugin.json",
    "plugins/conflua/.codex-plugin/plugin.json",
    "plugins/conflua/.claude-plugin/plugin.json",
)
ANDROID_BUILD_GRADLE = "mobile/android/app/build.gradle"
ANDROID_VERSION_CODE_MAX = 2_147_483_647
ANDROID_VERSION_NAME_RE = re.compile(
    rb"^(\s*def\s+androidVersionName\s*=\s*System\.getenv\(\s*'CONFLUA_ANDROID_VERSION_NAME'\s*\)\s*\?:\s*')([^']+)(')",
    re.MULTILINE,
)
ANDROID_VERSION_CODE_RE = re.compile(
    rb"^(\s*def\s+androidVersionCode\s*=\s*\(\s*System\.getenv\(\s*'CONFLUA_ANDROID_VERSION_CODE'\s*\)\s*\?:\s*')([0-9]+)('\s*\)\.toInteger\(\))",
    re.MULTILINE,
)
TAURI_CONFIG_FILE = "desktop/tauri.conf.json"
TAURI_CARGO_TOML = "desktop/Cargo.toml"
WORKSPACE_CARGO_TOML = "Cargo.toml"
TAURI_CARGO_LOCK = "Cargo.lock"
TAURI_PACKAGE_NAME = "conflua-desktop"
WORKSPACE_PACKAGE_NAMES: tuple[str, ...] = (
    TAURI_PACKAGE_NAME,
    "conflua-domain",
    "conflua-storage",
    "conflua-workspace",
    "conflua-desktop-host",
    "conflua-remote",
    "conflua-runtimes",
    "conflua-http",
    "conflua-server",
    "conflua-cli",
)
TOML_SECTION_HEADER_RE = re.compile(rb"^[ \t]*\[", re.MULTILINE)
TOML_PACKAGE_HEADER_RE = re.compile(rb"^[ \t]*\[package\][ \t]*(?:#.*)?\r?$", re.MULTILINE)
TOML_WORKSPACE_PACKAGE_HEADER_RE = re.compile(
    rb"^[ \t]*\[workspace\.package\][ \t]*(?:#.*)?\r?$", re.MULTILINE
)
CARGO_LOCK_PACKAGE_HEADER_RE = re.compile(rb"^[ \t]*\[\[package\]\][ \t]*\r?$", re.MULTILINE)
TOML_VERSION_RE = re.compile(rb'^([ \t]*version[ \t]*=[ \t]*")([^"]+)("[ \t]*\r?)$', re.MULTILINE)
COMMIT_FIELD_COUNT = 3


def write_output(message: str = "") -> None:
    """Write one user-facing line to standard output."""
    sys.stdout.write(f"{message}\n")


def resolve_target_dir(path: Path) -> Path:
    """Resolve a target directory to the root of its Git repository."""
    target = path.expanduser().resolve()
    if not target.is_dir():
        raise RuntimeError(f"target directory does not exist: {path}")

    completed = subprocess.run(
        ["git", "rev-parse", "--show-toplevel"],
        cwd=target,
        capture_output=True,
        check=True,
        text=True,
        encoding="utf-8",
    )
    repository = Path(completed.stdout.strip()).resolve()
    if not (repository / "Cargo.toml").is_file():
        raise RuntimeError(f"target repository has no Cargo.toml: {repository}")
    return repository


def run_git(repository: Path, *args: str) -> str:
    """Run Git in the target repository and return standard output."""
    completed = subprocess.run(
        ["git", *args],
        cwd=repository,
        capture_output=True,
        check=True,
        text=True,
        encoding="utf-8",
    )
    return completed.stdout


def is_feature(subject: str) -> bool:
    """Return whether a commit subject advances the minor version."""
    return subject.lstrip().lower().startswith("feat")


def iter_commits(repository: Path) -> Iterator[tuple[str, str, str]]:
    """Yield (full_hash, ISO date, subject) from oldest to newest."""
    log = run_git(repository, "log", "--reverse", "--pretty=format:%H%x1f%aI%x1f%s")
    for line in log.splitlines():
        parts = line.split("\x1f", 2)
        if len(parts) == COMMIT_FIELD_COUNT:
            full_hash, date, subject = parts
            yield full_hash, date, subject


def calculate_version(repository: Path) -> str:
    """Walk Git history and return the calculated x.y.z version."""
    major = 0
    minor = 0
    patch = 0
    saw_commit = False

    for full_hash, date, subject in iter_commits(repository):
        saw_commit = True
        if is_feature(subject):
            minor += 1
            patch = 0
        else:
            patch += 1
        write_output(f"{date}  {full_hash[:8]}  {subject[:50]}  {major}.{minor}.{patch}")

    if not saw_commit:
        raise RuntimeError("no commits found; cannot derive version")

    return f"{major}.{minor}.{patch}"


def package_version_files(repository: Path) -> tuple[Path, ...]:
    """Return optional legacy Python package version file when it still exists."""
    path = repository / "src" / "conflua" / "__init__.py"
    return (path,) if path.is_file() else ()


def prepare_package_version_update(
    path: Path, repository: Path, version: str
) -> tuple[str, bytes, bytes]:
    """Return the current package version, original body, and updated body."""
    original = path.read_bytes()
    matches = list(PACKAGE_VERSION_RE.finditer(original))
    if len(matches) != 1:
        relative_path = path.relative_to(repository)
        raise RuntimeError(f"expected one static __version__ in {relative_path}")
    match = matches[0]

    previous = match.group(2).decode("utf-8")
    value_start, value_end = match.span(2)
    updated = original[:value_start] + version.encode("utf-8") + original[value_end:]
    return previous, original, updated


def prepare_agent_manifest_version_update(path: Path, version: str) -> tuple[str, bytes, bytes]:
    original = path.read_bytes()
    manifest = json.loads(original)
    if not isinstance(manifest, dict):
        raise ValueError(f"invalid agent manifest: {path}")
    plugins = manifest.get("plugins")
    if not isinstance(plugins, list):
        raise ValueError(f"expected plugins list in {path}")
    matches = [item for item in plugins if isinstance(item, dict) and item.get("name") == "conflua"]
    if len(matches) != 1:
        raise ValueError(f"expected one 'conflua' plugin entry in {path}")
    plugin = matches[0]
    previous = plugin.get("version")
    if not isinstance(previous, str) or not previous:
        raise ValueError(f"expected a static plugin version in {path}")
    if previous == version:
        return previous, original, original
    plugin["version"] = version
    updated = (json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
    return previous, original, updated


def prepare_plugin_version_update(path: Path, version: str) -> tuple[str, bytes, bytes]:
    original = path.read_bytes()
    manifest = json.loads(original)
    if not isinstance(manifest, dict) or manifest.get("name") != "conflua":
        raise ValueError(f"invalid Conflua plugin manifest: {path}")
    previous = manifest.get("version")
    if not isinstance(previous, str) or not previous:
        raise ValueError(f"expected a static plugin version in {path}")
    if previous == version:
        return previous, original, original
    manifest["version"] = version
    updated = (json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
    return previous, original, updated


def calculate_android_version_code(version: str) -> int:
    """Compute Android versionCode matching .github/workflows/build-android.yml."""
    match = SEMVER_RE.fullmatch(version)
    if match is None:
        raise ValueError(f"invalid version {version!r}; expected MAJOR.MINOR.PATCH")
    major, minor, patch = (int(part) for part in match.groups())
    if minor >= 1000 or patch >= 1000:
        raise ValueError(
            f"version {version!r} exceeds Android versionCode component limit (< 1000)"
        )
    code = major * 1_000_000 + minor * 1_000 + patch
    if code > ANDROID_VERSION_CODE_MAX:
        raise ValueError(
            f"Android versionCode {code} for {version!r} exceeds int32 max"
            f" ({ANDROID_VERSION_CODE_MAX})"
        )
    return max(1, code)


def prepare_android_version_update(
    path: Path, repository: Path, version: str
) -> tuple[str, int, int, bytes, bytes]:
    """Return current Android versionName/versionCode, target code, original, and updated body."""
    relative_path = path.relative_to(repository).as_posix()
    if not path.is_file():
        raise RuntimeError(f"target repository has no Android Gradle file: {relative_path}")
    original = path.read_bytes()
    name_matches = list(ANDROID_VERSION_NAME_RE.finditer(original))
    if len(name_matches) != 1:
        raise RuntimeError(f"expected one default androidVersionName in {relative_path}")
    code_matches = list(ANDROID_VERSION_CODE_RE.finditer(original))
    if len(code_matches) != 1:
        raise RuntimeError(f"expected one default androidVersionCode in {relative_path}")

    name_match = name_matches[0]
    code_match = code_matches[0]
    previous_name = name_match.group(2).decode("utf-8")
    previous_code = int(code_match.group(2).decode("utf-8"))
    target_code = calculate_android_version_code(version)

    replacements = sorted(
        (
            (name_match.span(2), version.encode("utf-8")),
            (code_match.span(2), str(target_code).encode("utf-8")),
        ),
        key=lambda item: item[0][0],
        reverse=True,
    )
    updated = original
    for (start, end), replacement in replacements:
        updated = updated[:start] + replacement + updated[end:]
    return previous_name, previous_code, target_code, original, updated


def _section_span(data: bytes, header_match: re.Match[bytes]) -> tuple[int, int]:
    body_start = header_match.end()
    next_header = TOML_SECTION_HEADER_RE.search(data, body_start)
    body_end = next_header.start() if next_header is not None else len(data)
    return body_start, body_end


def prepare_tauri_config_version_update(
    path: Path, repository: Path, version: str
) -> tuple[str, bytes, bytes]:
    relative_path = path.relative_to(repository).as_posix()
    if not path.is_file():
        raise RuntimeError(f"target repository has no Tauri config file: {relative_path}")
    original = path.read_bytes()
    manifest = json.loads(original)
    if not isinstance(manifest, dict):
        raise ValueError(f"invalid Tauri config: {relative_path}")
    previous = manifest.get("version")
    if not isinstance(previous, str) or not previous:
        raise ValueError(f"expected a static version in {relative_path}")
    if previous == version:
        return previous, original, original
    manifest["version"] = version
    updated = (json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
    return previous, original, updated


def prepare_cargo_toml_version_update(
    path: Path,
    repository: Path,
    version: str,
    *,
    workspace_package: bool = False,
) -> tuple[str, bytes, bytes]:
    relative_path = path.relative_to(repository).as_posix()
    if not path.is_file():
        raise RuntimeError(f"target repository has no Cargo manifest: {relative_path}")
    original = path.read_bytes()
    header_re = TOML_WORKSPACE_PACKAGE_HEADER_RE if workspace_package else TOML_PACKAGE_HEADER_RE
    section_label = "[workspace.package]" if workspace_package else "[package]"
    headers = list(header_re.finditer(original))
    if len(headers) != 1:
        raise RuntimeError(f"expected one {section_label} section in {relative_path}")
    if not workspace_package:
        try:
            parsed = tomllib.loads(original.decode("utf-8"))
        except (UnicodeDecodeError, tomllib.TOMLDecodeError) as exc:
            raise RuntimeError(f"invalid TOML in {relative_path}: {exc}") from exc
        package = parsed.get("package")
        raw_version = package.get("version") if isinstance(package, dict) else None
        if isinstance(raw_version, dict) and raw_version.get("workspace") is True:
            return "workspace", original, original
    body_start, body_end = _section_span(original, headers[0])
    section = original[body_start:body_end]
    matches = list(TOML_VERSION_RE.finditer(section))
    if len(matches) != 1:
        raise RuntimeError(f"expected one {section_label} version in {relative_path}")
    match = matches[0]
    previous = match.group(2).decode("utf-8")
    if previous == version:
        return previous, original, original
    start = body_start + match.start(2)
    end = body_start + match.end(2)
    updated = original[:start] + version.encode("utf-8") + original[end:]
    return previous, original, updated


def prepare_cargo_lock_version_update(
    path: Path,
    repository: Path,
    version: str,
    *,
    package_name: str = TAURI_PACKAGE_NAME,
    extra_package_names: tuple[str, ...] = WORKSPACE_PACKAGE_NAMES[1:],
) -> tuple[str, bytes, bytes]:
    relative_path = path.relative_to(repository).as_posix()
    if not path.is_file():
        raise RuntimeError(f"target repository has no Cargo lockfile: {relative_path}")
    original = path.read_bytes()

    def _find_package_version_span(
        content: bytes, target_name: str, *, required: bool
    ) -> tuple[int, int, str] | None:
        name_re = re.compile(
            rf'^[ \t]*name[ \t]*=[ \t]*"{re.escape(target_name)}"[ \t]*\r?$'.encode(),
            re.MULTILINE,
        )
        target_spans: list[tuple[int, int]] = []
        for header in CARGO_LOCK_PACKAGE_HEADER_RE.finditer(content):
            body_start, body_end = _section_span(content, header)
            if name_re.search(content[body_start:body_end]) is not None:
                target_spans.append((body_start, body_end))
        if not target_spans and not required:
            return None
        if len(target_spans) != 1:
            raise RuntimeError(
                f"expected one [[package]] entry for {target_name!r} in {relative_path}"
            )
        body_start, body_end = target_spans[0]
        section = content[body_start:body_end]
        matches = list(TOML_VERSION_RE.finditer(section))
        if len(matches) != 1:
            raise RuntimeError(f"expected one version field for {target_name!r} in {relative_path}")
        match = matches[0]
        return (
            body_start + match.start(2),
            body_start + match.end(2),
            match.group(2).decode("utf-8"),
        )

    primary = _find_package_version_span(original, package_name, required=True)
    assert primary is not None
    previous = primary[2]
    replacements: list[tuple[int, int]] = [(primary[0], primary[1])]
    for extra in extra_package_names:
        found = _find_package_version_span(original, extra, required=False)
        if found is not None:
            replacements.append((found[0], found[1]))

    updated = original
    version_bytes = version.encode("utf-8")
    for start, end in sorted(replacements, reverse=True):
        if updated[start:end] != version_bytes:
            updated = updated[:start] + version_bytes + updated[end:]
    if updated == original:
        return previous, original, original
    return previous, original, updated


def restore_version_files(version_files: dict[Path, bytes]) -> None:
    """Restore version metadata after an unsuccessful write."""
    for path, content in version_files.items():
        path.write_bytes(content)


def apply_version(repository: Path, version: str) -> None:
    """Update workspace Cargo, plugin, Android Gradle, desktop, and optional Python versions."""
    package_updates = {
        path: prepare_package_version_update(path, repository, version)
        for path in package_version_files(repository)
    }
    plugin_updates = {
        path: prepare_plugin_version_update(path, version)
        for path in (repository / relative for relative in PLUGIN_MANIFESTS)
    }
    agent_path = repository / AGENT_MANIFEST
    agent_updates = (
        {agent_path: prepare_agent_manifest_version_update(agent_path, version)}
        if agent_path.is_file()
        else {}
    )
    android_path = repository / ANDROID_BUILD_GRADLE
    android_update = prepare_android_version_update(android_path, repository, version)
    previous_android_name, previous_android_code, target_android_code, android_orig, android_new = (
        android_update
    )
    workspace_cargo_toml_path = repository / WORKSPACE_CARGO_TOML
    tauri_config_path = repository / TAURI_CONFIG_FILE
    cargo_toml_path = repository / TAURI_CARGO_TOML
    cargo_lock_path = repository / TAURI_CARGO_LOCK
    desktop_updates = {
        workspace_cargo_toml_path: prepare_cargo_toml_version_update(
            workspace_cargo_toml_path, repository, version, workspace_package=True
        ),
        tauri_config_path: prepare_tauri_config_version_update(
            tauri_config_path, repository, version
        ),
        cargo_toml_path: prepare_cargo_toml_version_update(cargo_toml_path, repository, version),
        cargo_lock_path: prepare_cargo_lock_version_update(cargo_lock_path, repository, version),
    }

    version_updates = desktop_updates | agent_updates | plugin_updates | package_updates
    all_writes: dict[Path, tuple[bytes, bytes]] = {
        path: (original, updated) for path, (_, original, updated) in version_updates.items()
    }
    all_writes[android_path] = (android_orig, android_new)

    try:
        for path, (original, updated) in all_writes.items():
            if updated != original:
                path.write_bytes(updated)
    except OSError:
        original_versions = {path: original for path, (original, _) in all_writes.items()}
        restore_version_files(original_versions)
        raise

    for path, (previous_version, _, _) in version_updates.items():
        relative_path = path.relative_to(repository).as_posix()
        if path == cargo_toml_path and previous_version == "workspace":
            write_output(
                f"unchanged {relative_path} -> version.workspace = true (inherits {version!r})"
            )
            continue
        field = "__version__" if path in package_updates else "version"
        if previous_version == version:
            write_output(f"unchanged {relative_path} -> {field} = {version!r}")
        else:
            write_output(f"updated {relative_path} -> {field} {previous_version!r} -> {version!r}")

    android_rel = android_path.relative_to(repository).as_posix()
    if previous_android_name == version and previous_android_code == target_android_code:
        write_output(
            f"unchanged {android_rel} -> versionName = {version!r},"
            f" versionCode = {target_android_code}"
        )
    else:
        write_output(
            f"updated {android_rel} -> versionName {previous_android_name!r} -> {version!r},"
            f" versionCode {previous_android_code} -> {target_android_code}"
        )


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    """Parse command-line arguments."""
    parser = argparse.ArgumentParser(
        description="Calculate or set Conflua's version; apply with --no-dry-run"
    )
    parser.add_argument(
        "target_dir",
        type=Path,
        nargs="?",
        default=DEFAULT_TARGET,
        metavar="TARGET_DIR",
        help="Conflua checkout to calculate (default: this script's repository)",
    )
    parser.add_argument(
        "--version",
        dest="explicit_version",
        default=None,
        help="explicit MAJOR.MINOR.PATCH version to apply instead of deriving from Git history",
    )
    parser.add_argument(
        "--dry-run",
        action=argparse.BooleanOptionalAction,
        default=True,
        help="preview the version; use --no-dry-run to write version metadata",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    """Run the version calculation command."""
    args = parse_args(argv)
    repository = resolve_target_dir(args.target_dir)
    if args.explicit_version is not None:
        if SEMVER_RE.fullmatch(args.explicit_version) is None:
            raise ValueError(
                f"invalid version {args.explicit_version!r}; expected MAJOR.MINOR.PATCH"
            )
        version = args.explicit_version
    else:
        version = calculate_version(repository)
        write_output()
    write_output(f"version: {version}")
    write_output(f"android_version_code: {calculate_android_version_code(version)}")
    if not args.dry_run:
        apply_version(repository, version)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except subprocess.CalledProcessError as error:
        sys.stderr.write(f"command failed: {error}\n")
        sys.exit(1)
    except (OSError, RuntimeError, ValueError, re.error) as error:
        sys.stderr.write(f"{error}\n")
        sys.exit(1)
    except KeyboardInterrupt:
        sys.exit(130)
