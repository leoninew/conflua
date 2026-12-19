"""Refresh package files in existing Conflua plugin installations."""

from __future__ import annotations

import argparse
import json
import logging
import re
from pathlib import Path
from tempfile import NamedTemporaryFile

from agent import (
    CLIENTS,
    ClientTarget,
    CommandRunner,
    PluginSpec,
    SyncError,
    _collect_agy_plugin_files,
    configure_logging,
    exact_record,
    load_manifest,
    records,
    select_targets,
)

MARKETPLACE_ROOTS = {
    "codex": ".codex/plugins/cache",
    "claude": ".claude/plugins/cache",
}
MANIFESTS = {
    "codex": ".codex-plugin/plugin.json",
    "claude": ".claude-plugin/plugin.json",
    "grok": ".claude-plugin/plugin.json",
    "agy": ".antigravity-plugin/plugin.json",
}
MCP_FILES = {
    Path(".claude-plugin/mcp.json"),
    Path(".codex-plugin/mcp.json"),
}
LEGACY_INSTALLED_FILES = (
    Path("mcp_config.json"),
    Path(".mcp.json"),
    Path("plugin.json"),
)


def validate_manifest(path: Path, expected_name: str, client_name: str) -> None:
    if not path.is_file():
        raise SyncError(f"missing {client_name} manifest: {path}")
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict) or data.get("name") != expected_name:
        raise SyncError(f"invalid {client_name} manifest name in {path}")


def installed_package(
    plugin: PluginSpec,
    marketplace_name: str,
    target: ClientTarget,
    runner: CommandRunner,
    home: Path,
) -> tuple[Path, Path] | None:
    arguments: tuple[str, ...] = ("plugin", "list", "--json")
    if target.name == "codex":
        arguments = (
            "plugin",
            "list",
            "--marketplace",
            marketplace_name,
            "--json",
        )
    payload = runner.inspect(target, arguments)
    name = plugin.name
    if target.name in MARKETPLACE_ROOTS:
        root = home / MARKETPLACE_ROOTS[target.name] / marketplace_name / name
        selector = f"{name}@{marketplace_name}"
        if target.name == "codex":
            record = exact_record(records(payload, "installed"), "pluginId", selector)
            if record is None:
                return None
            version = record.get("version")
            if not isinstance(version, str) or not re.fullmatch(r"[0-9][0-9A-Za-z.+_-]*", version):
                raise SyncError("Codex did not report a usable installed plugin version")
            return root, root / version
        user_plugins = (item for item in records(payload, "plugins") if item.get("scope") == "user")
        record = exact_record(user_plugins, "id", selector)
        path_field = "installPath"
    else:
        directory = ".gemini/config/plugins" if target.name == "agy" else ".grok/installed-plugins"
        root = home / directory
        record = exact_record(records(payload, "plugins"), "name", name)
        path_field = "path"
    if record is None:
        return None
    path = record.get(path_field)
    if not isinstance(path, str) or not path:
        raise SyncError("Client did not report the installed plugin path")
    return root, Path(path)


def checked_package(root: Path, destination: Path, source: Path) -> Path:
    if not destination.is_absolute():
        raise SyncError(f"Expected an absolute plugin path: {destination}")
    resolved = destination.resolve(strict=True)
    if resolved == source:
        return resolved
    if root.resolve() != root or resolved != destination or destination.parent != root:
        raise SyncError(f"Plugin directory is outside its installation path: {destination}")
    if not destination.is_dir():
        raise SyncError(f"Plugin path is not a directory: {destination}")
    return destination


def package_files(source: Path) -> list[Path]:
    files = []
    for directory, subdirectories, filenames in source.walk():
        subdirectories[:] = sorted(name for name in subdirectories if name != "__pycache__")
        for name in sorted(filenames):
            path = directory / name
            if path.is_symlink() or not path.is_file():
                raise SyncError(f"Expected a regular package file: {path}")
            if path.suffix not in {".pyc", ".pyo"}:
                files.append(path.relative_to(source))
    return files


def package_content(source: Path, relative: Path, previous: bytes | None) -> bytes:
    content = (source / relative).read_bytes()
    if relative not in MCP_FILES or previous is None or previous == content:
        return content
    previous_command = json.loads(previous)["mcpServers"]["conflua"]["command"]
    if not isinstance(previous_command, str) or not Path(previous_command).is_absolute():
        return content
    config = json.loads(content)
    config["mcpServers"]["conflua"]["command"] = previous_command
    return (json.dumps(config, ensure_ascii=False, indent=2) + "\n").encode()


def refresh(source: Path, destination: Path, files: list[Path], *, dry_run: bool) -> int:
    updates = []
    for relative in files:
        target = destination / relative
        if target.resolve() != target:
            raise SyncError(f"Refusing to overwrite a linked package path: {target}")
        previous = target.read_bytes() if target.exists() else None
        content = package_content(source, relative, previous)
        if content != previous:
            updates.append((target, content))

    legacy_removals: list[Path] = []
    if destination != source:
        for legacy_rel in LEGACY_INSTALLED_FILES:
            legacy = destination / legacy_rel
            if legacy.exists() or legacy.is_symlink():
                if legacy.resolve() != legacy or not legacy.is_file():
                    raise SyncError(f"Expected a regular installed plugin file: {legacy}")
                legacy_removals.append(legacy)
    if not dry_run:
        for target, content in updates:
            target.parent.mkdir(parents=True, exist_ok=True)
            with NamedTemporaryFile(dir=target.parent, delete=False) as temporary:
                staged = Path(temporary.name)
            try:
                staged.write_bytes(content)
                staged.replace(target)
            finally:
                staged.unlink(missing_ok=True)
        for legacy in legacy_removals:
            legacy.unlink()
    return len(updates) + len(legacy_removals)


def main() -> int:
    configure_logging()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dry-run", action="store_true", help="List changes without writing files")
    args = parser.parse_args()

    manifest_data = load_manifest(Path(__file__).resolve().parent.parent)
    if not manifest_data.plugins or manifest_data.marketplace is None:
        raise SyncError("agent.json does not declare a Conflua plugin")
    plugin = manifest_data.plugins[0]
    marketplace_name = manifest_data.marketplace.name
    source = plugin.package.resolve(strict=True)
    files = package_files(source)
    home = Path.home().resolve()
    runner = CommandRunner(plugin.root)
    targets, _ = select_targets(CLIENTS, explicit=False, strict=False, asset_label="plugin")
    found = False
    failed = False
    for target in targets:
        try:
            installed = installed_package(plugin, marketplace_name, target, runner, home)
            if installed is None:
                logging.info("%s: Conflua plugin is not installed", target.name)
                continue
            destination = checked_package(*installed, source)
            found = True
            manifest = MANIFESTS[target.name]
            validate_manifest(source / manifest, plugin.name, target.name)
            validate_manifest(destination / manifest, plugin.name, target.name)
            target_files = (
                [Path(*rel.split("/")) for rel in sorted(_collect_agy_plugin_files(source))]
                if target.name == "agy"
                else files
            )
            count = refresh(source, destination, target_files, dry_run=args.dry_run)
            action = "would update" if args.dry_run else "updated"
            logging.info("%s: %s %d file(s) in %s", target.name, action, count, destination)
        except (OSError, ValueError, KeyError, TypeError, SyncError) as error:
            logging.error("%s: %s", target.name, error)
            failed = True
    if not found and not failed:
        logging.error(
            "No installed Conflua plugin found. Launch Conflua (desktop/webapi) to sync it first."
        )
    return int(failed or not found)


if __name__ == "__main__":
    raise SystemExit(main())
