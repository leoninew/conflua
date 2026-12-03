#!/usr/bin/env python3
"""Derive Conflua's version from Git history; preview changes by default.

Rules (x is fixed at 0):
  * y, z start at 0
  * a commit whose subject starts with "feat"  -> y += 1, z = 0
  * any other commit                           -> z += 1

``--no-dry-run`` updates the single Python version source in
``src/conflua/__init__.py`` (which ``pyproject.toml`` reads dynamically via
Hatchling, so neither ``pyproject.toml`` nor ``uv.lock`` needs to change) and
the Conflua plugin manifests. The target defaults to this script's repository,
independently of the current working directory.
The About dialog and CLI ``--version`` use this runtime version in source and
packaged applications.

Usage:

    uv run --locked --no-sync python scripts/version-calc.py
    uv run --locked --no-sync python scripts/version-calc.py --no-dry-run
    uv run --locked --no-sync python scripts/version-calc.py --version 0.106.0 --no-dry-run
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from collections.abc import Iterator
from pathlib import Path

DEFAULT_TARGET = Path(__file__).resolve().parents[1]
PACKAGE_VERSION_RE = re.compile(rb"^(\s*__version__\s*=\s*\")([^\"]+)(\")", re.MULTILINE)
SEMVER_RE = re.compile(r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
PLUGIN_MANIFESTS = (
    "plugins/conflua/plugin.json",
    "plugins/conflua/.codex-plugin/plugin.json",
    "plugins/conflua/.claude-plugin/plugin.json",
)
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
    if not (repository / "pyproject.toml").is_file():
        raise RuntimeError(f"target repository has no pyproject.toml: {repository}")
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
    """Require the runtime version used by the API, CLI, packaging, and desktop app."""
    path = repository / "src" / "conflua" / "__init__.py"
    if not path.is_file():
        raise RuntimeError(f"target repository has no Conflua package: {repository}")
    return (path,)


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


def restore_version_files(version_files: dict[Path, bytes]) -> None:
    """Restore version metadata after an unsuccessful write."""
    for path, content in version_files.items():
        path.write_bytes(content)


def apply_version(repository: Path, version: str) -> None:
    """Update the single Python version source and plugin manifests as one operation."""
    package_updates = {
        path: prepare_package_version_update(path, repository, version)
        for path in package_version_files(repository)
    }
    plugin_updates = {
        path: prepare_plugin_version_update(path, version)
        for path in (repository / relative for relative in PLUGIN_MANIFESTS)
    }
    version_updates = package_updates | plugin_updates

    try:
        for path, (_, original, updated) in version_updates.items():
            if updated != original:
                path.write_bytes(updated)
    except OSError:
        original_versions = {path: original for path, (_, original, _) in version_updates.items()}
        restore_version_files(original_versions)
        raise

    for path, (previous_version, _, _) in version_updates.items():
        relative_path = path.relative_to(repository).as_posix()
        field = "__version__" if path in package_updates else "version"
        if previous_version == version:
            write_output(f"unchanged {relative_path} -> {field} = {version!r}")
        else:
            write_output(f"updated {relative_path} -> {field} {previous_version!r} -> {version!r}")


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
