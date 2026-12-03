"""Install or verify the editable Conflua CLI tool via uv without unnecessary reinstalls."""

from __future__ import annotations

import argparse
import importlib.metadata
import os
import subprocess
import sys
import tomllib
from pathlib import Path

from packaging.requirements import Requirement
from packaging.utils import canonicalize_name
from packaging.version import InvalidVersion, Version

REPO_ROOT = Path(__file__).resolve().parent.parent


def _normalize_path(path: Path | str) -> str:
    text = str(Path(path).resolve())
    if text.startswith("\\\\?\\"):
        text = text[4:]
    return os.path.normcase(os.path.normpath(text))


def _uv_tool_dir() -> Path | None:
    completed = subprocess.run(
        ["uv", "tool", "dir"],
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )
    if completed.returncode != 0 or not completed.stdout.strip():
        return None
    return Path(completed.stdout.strip())


def _site_packages_dir(tool_env: Path) -> Path | None:
    windows_path = tool_env / "Lib" / "site-packages"
    if windows_path.is_dir():
        return windows_path
    unix_paths = sorted((tool_env / "lib").glob("python*/site-packages"))
    return unix_paths[0] if unix_paths else None


def _installed_versions(site_packages: Path) -> dict[str, Version]:
    versions: dict[str, Version] = {}
    for dist in importlib.metadata.distributions(path=[str(site_packages)]):
        name = dist.metadata.get("Name")
        raw_version = dist.version
        if not name or not raw_version:
            continue
        try:
            versions[canonicalize_name(name)] = Version(raw_version)
        except InvalidVersion:
            continue
    return versions


def is_editable_tool_up_to_date(repo_root: Path = REPO_ROOT) -> bool:
    pyproject_path = repo_root / "pyproject.toml"
    with pyproject_path.open("rb") as file:
        pyproject = tomllib.load(file)
    project = pyproject.get("project")
    if not isinstance(project, dict):
        return False
    project_name = project.get("name")
    if not isinstance(project_name, str) or not project_name:
        return False

    tool_dir = _uv_tool_dir()
    if tool_dir is None:
        return False
    tool_env = tool_dir / project_name
    receipt_path = tool_env / "uv-receipt.toml"
    if not receipt_path.is_file():
        return False
    try:
        with receipt_path.open("rb") as file:
            receipt = tomllib.load(file)
    except OSError:
        return False

    tool_meta = receipt.get("tool")
    if not isinstance(tool_meta, dict):
        return False
    requirements = tool_meta.get("requirements")
    if not isinstance(requirements, list):
        return False
    expected_root = _normalize_path(repo_root)
    if not any(
        isinstance(item, dict)
        and item.get("name") == project_name
        and isinstance(item.get("editable"), str)
        and _normalize_path(item["editable"]) == expected_root
        for item in requirements
    ):
        return False

    expected_scripts = set((project.get("scripts") or {}).keys())
    entrypoints = tool_meta.get("entrypoints")
    if not isinstance(entrypoints, list):
        return False
    found_scripts: set[str] = set()
    for entry in entrypoints:
        if not isinstance(entry, dict):
            continue
        name = entry.get("name")
        install_path = entry.get("install-path")
        if isinstance(name, str) and isinstance(install_path, str) and Path(install_path).is_file():
            found_scripts.add(name)
    if not expected_scripts.issubset(found_scripts):
        return False

    site_packages = _site_packages_dir(tool_env)
    if site_packages is None:
        return False
    installed = _installed_versions(site_packages)
    if canonicalize_name(project_name) not in installed:
        return False

    for raw_dep in project.get("dependencies") or ():
        requirement = Requirement(raw_dep)
        if requirement.marker is not None and not requirement.marker.evaluate():
            continue
        version = installed.get(canonicalize_name(requirement.name))
        if version is None or not requirement.specifier.contains(version, prereleases=True):
            return False
    return True


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--force",
        action="store_true",
        help="Force uv tool reinstall even if the editable install is already up to date",
    )
    args = parser.parse_args(argv)

    if not args.force and is_editable_tool_up_to_date():
        print("conflua editable CLI is already installed and up to date; skipping uv tool install.")
        return 0

    command = ["uv", "tool", "install", "--editable", "."]
    if args.force:
        command.append("--force")
    completed = subprocess.run(command, cwd=REPO_ROOT, check=False)
    if completed.returncode != 0 and sys.platform == "win32":
        print(
            "Hint: if uv failed with Access is denied (os error 5), close agent sessions "
            "running `conflua mcp` and retry `make install`.",
            file=sys.stderr,
        )
    return completed.returncode


if __name__ == "__main__":
    raise SystemExit(main())
