"""Uninstall the Conflua CLI tool, agent plugins, and marketplace registrations."""

from __future__ import annotations

import argparse
import logging
import shutil
import subprocess
import sys
import tomllib
from collections.abc import Callable, Sequence
from pathlib import Path

from agent import (
    CLIENTS,
    STALE_MARKETPLACE_MARKER,
    ClientTarget,
    ClientUnavailableError,
    CommandRunner,
    MarketplaceSpec,
    Outcome,
    SyncError,
    _extract_stale_codex_marketplace,
    configure_logging,
    default_repository_root,
    exact_record,
    load_manifest,
    records,
    resolve_selected_assets,
    run_lifecycle,
    select_targets,
    skip_unavailable_target,
)

RunSubprocess = Callable[..., subprocess.CompletedProcess[str]]


def _project_name(repo_root: Path) -> str:
    pyproject_path = repo_root / "pyproject.toml"
    with pyproject_path.open("rb") as file:
        pyproject = tomllib.load(file)
    project = pyproject.get("project")
    if not isinstance(project, dict):
        raise SyncError(f"missing [project] table in {pyproject_path}")
    name = project.get("name")
    if not isinstance(name, str) or not name.strip():
        raise SyncError(f"missing project.name in {pyproject_path}")
    return name.strip()


def _uv_tool_dir(repo_root: Path, *, run_subprocess: RunSubprocess = subprocess.run) -> Path | None:
    completed = run_subprocess(
        ["uv", "tool", "dir"],
        cwd=repo_root,
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )
    if completed.returncode != 0 or not completed.stdout.strip():
        return None
    return Path(completed.stdout.strip())


def _is_uv_tool_installed(
    project_name: str,
    repo_root: Path,
    *,
    run_subprocess: RunSubprocess = subprocess.run,
) -> bool:
    tool_dir = _uv_tool_dir(repo_root, run_subprocess=run_subprocess)
    if tool_dir is None:
        return False
    tool_env = tool_dir / project_name
    return (tool_env / "uv-receipt.toml").is_file() or tool_env.is_dir()


def uninstall_cli(
    repo_root: Path,
    *,
    dry_run: bool,
    run_subprocess: RunSubprocess = subprocess.run,
) -> bool:
    """Uninstall the editable uv tool for this project. Returns True on failure."""
    project_name = _project_name(repo_root)
    if not _is_uv_tool_installed(project_name, repo_root, run_subprocess=run_subprocess):
        logging.info("cli=%s action=remove state=absent", project_name)
        return False
    if dry_run:
        logging.info("cli=%s action=uninstall uv tool %s (dry-run)", project_name, project_name)
        return False
    logging.info("cli=%s action=uninstall uv tool %s", project_name, project_name)
    completed = run_subprocess(
        ["uv", "tool", "uninstall", project_name],
        cwd=repo_root,
        check=False,
    )
    if completed.returncode != 0:
        logging.error(
            "cli=%s action=failed reason=uv tool uninstall exited with code %s",
            project_name,
            completed.returncode,
        )
        if sys.platform == "win32":
            print(
                "Hint: if uv failed with Access is denied (os error 5), close agent sessions "
                "running `conflua mcp` and retry `make uninstall`.",
                file=sys.stderr,
            )
        return True
    return False


def _clear_stale_codex_marketplace(
    marketplace: MarketplaceSpec,
    target: ClientTarget,
    runner: CommandRunner,
    *,
    dry_run: bool,
) -> bool:
    """Return True if Codex marketplace was stale and removed (or planned in dry-run)."""
    try:
        runner.inspect(target, ("plugin", "marketplace", "list", "--json"))
        return False
    except SyncError as error:
        message = str(error)
        if STALE_MARKETPLACE_MARKER not in message:
            raise
        stale_name = _extract_stale_codex_marketplace(message)
        if stale_name != marketplace.name:
            raise
        if dry_run:
            logging.info(
                "client=codex marketplace=%s action=remove stale marketplace %s (dry-run)",
                marketplace.name,
                marketplace.name,
            )
            return True
        logging.info(
            "client=codex marketplace=%s action=remove stale marketplace %s",
            marketplace.name,
            marketplace.name,
        )
        runner.change(target, ("plugin", "marketplace", "remove", marketplace.name, "--json"))
        return True


def _remove_claude_marketplace(
    marketplace: MarketplaceSpec,
    declared_plugin_names: frozenset[str],
    target: ClientTarget,
    runner: CommandRunner,
    *,
    dry_run: bool,
) -> bool:
    marketplaces = records(
        runner.inspect(target, ("plugin", "marketplace", "list", "--json")),
        "marketplaces",
    )
    if exact_record(marketplaces, "name", marketplace.name) is None:
        logging.info("client=claude marketplace=%s action=remove state=absent", marketplace.name)
        return False

    installed = records(runner.inspect(target, ("plugin", "list", "--json")), "plugins")
    suffix = f"@{marketplace.name}"
    remaining = []
    for item in installed:
        plugin_id = item.get("id")
        if not isinstance(plugin_id, str) or not plugin_id.endswith(suffix):
            continue
        plugin_name = plugin_id[: -len(suffix)]
        if dry_run and plugin_name in declared_plugin_names:
            continue
        remaining.append(plugin_id)
    if remaining:
        logging.warning(
            "client=claude marketplace=%s action=skip reason=plugins still installed (%s)",
            marketplace.name,
            ", ".join(sorted(remaining)),
        )
        return False

    if dry_run:
        logging.info(
            "client=claude marketplace=%s action=remove marketplace %s (dry-run)",
            marketplace.name,
            marketplace.name,
        )
        return False

    logging.info(
        "client=claude marketplace=%s action=remove marketplace %s",
        marketplace.name,
        marketplace.name,
    )
    runner.change(target, ("plugin", "marketplace", "remove", marketplace.name, "--scope", "user"))
    after = records(
        runner.inspect(target, ("plugin", "marketplace", "list", "--json")),
        "marketplaces",
    )
    if exact_record(after, "name", marketplace.name) is not None:
        raise SyncError(f"claude still reports marketplace {marketplace.name}")
    return False


def _remove_codex_marketplace(
    marketplace: MarketplaceSpec,
    declared_plugin_names: frozenset[str],
    target: ClientTarget,
    runner: CommandRunner,
    *,
    dry_run: bool,
) -> bool:
    marketplaces = records(
        runner.inspect(target, ("plugin", "marketplace", "list", "--json")),
        "marketplaces",
    )
    if exact_record(marketplaces, "name", marketplace.name) is None:
        logging.info("client=codex marketplace=%s action=remove state=absent", marketplace.name)
        return False

    payload = runner.inspect(
        target, ("plugin", "list", "--marketplace", marketplace.name, "--json")
    )
    remaining = []
    for item in records(payload, "installed"):
        if item.get("marketplaceName") != marketplace.name:
            continue
        plugin_name = item.get("name")
        if dry_run and isinstance(plugin_name, str) and plugin_name in declared_plugin_names:
            continue
        remaining.append(str(item.get("pluginId") or plugin_name or "unknown"))
    if remaining:
        logging.warning(
            "client=codex marketplace=%s action=skip reason=plugins still installed (%s)",
            marketplace.name,
            ", ".join(sorted(remaining)),
        )
        return False

    if dry_run:
        logging.info(
            "client=codex marketplace=%s action=remove marketplace %s (dry-run)",
            marketplace.name,
            marketplace.name,
        )
        return False

    logging.info(
        "client=codex marketplace=%s action=remove marketplace %s",
        marketplace.name,
        marketplace.name,
    )
    runner.change(target, ("plugin", "marketplace", "remove", marketplace.name, "--json"))
    after = records(
        runner.inspect(target, ("plugin", "marketplace", "list", "--json")),
        "marketplaces",
    )
    if exact_record(after, "name", marketplace.name) is not None:
        raise SyncError(f"codex still reports marketplace {marketplace.name}")
    return False


def remove_marketplaces(
    marketplace: MarketplaceSpec,
    declared_plugin_names: frozenset[str],
    targets: Sequence[ClientTarget],
    runner: CommandRunner,
    *,
    dry_run: bool,
    outcomes: list[Outcome],
) -> bool:
    failed = False
    for target in targets:
        try:
            if target.name == "claude":
                failed = (
                    _remove_claude_marketplace(
                        marketplace, declared_plugin_names, target, runner, dry_run=dry_run
                    )
                    or failed
                )
            elif target.name == "codex":
                failed = (
                    _remove_codex_marketplace(
                        marketplace, declared_plugin_names, target, runner, dry_run=dry_run
                    )
                    or failed
                )
        except ClientUnavailableError as error:
            skip_unavailable_target(target, error, "marketplace", outcomes)
        except SyncError as error:
            logging.error(
                "client=%s marketplace=%s action=failed reason=%s",
                target.name,
                marketplace.name,
                error,
            )
            failed = True
    return failed


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Preview plugin, marketplace, and CLI uninstall actions without making changes",
    )
    return parser


def main(
    argv: Sequence[str] | None = None,
    *,
    repo_root: Path | None = None,
    find_command: Callable[[str], str | None] = shutil.which,
    runner: CommandRunner | None = None,
    run_subprocess: RunSubprocess = subprocess.run,
) -> int:
    configure_logging()
    args = build_parser().parse_args(argv)
    root = (repo_root or default_repository_root()).resolve()
    failed = False
    outcomes: list[Outcome] = []

    try:
        manifest = load_manifest(root)
        selected_assets = resolve_selected_assets(manifest, "all")
        active_runner = runner or CommandRunner(manifest.root)

        targets, selection = select_targets(
            CLIENTS,
            explicit=False,
            strict=False,
            asset_label="all",
            find_command=find_command,
        )
        outcomes.extend(selection)

        lifecycle_targets = list(targets)
        marketplace_targets = list(targets)
        if manifest.marketplace is not None:
            for target in targets:
                if target.name != "codex":
                    continue
                try:
                    stale = _clear_stale_codex_marketplace(
                        manifest.marketplace, target, active_runner, dry_run=args.dry_run
                    )
                except ClientUnavailableError as error:
                    skip_unavailable_target(target, error, "all", outcomes)
                    lifecycle_targets = [item for item in lifecycle_targets if item.name != "codex"]
                    marketplace_targets = [
                        item for item in marketplace_targets if item.name != "codex"
                    ]
                    continue
                except SyncError as error:
                    logging.error(
                        "client=codex marketplace=%s action=failed reason=%s",
                        manifest.marketplace.name,
                        error,
                    )
                    failed = True
                    lifecycle_targets = [item for item in lifecycle_targets if item.name != "codex"]
                    marketplace_targets = [
                        item for item in marketplace_targets if item.name != "codex"
                    ]
                    continue
                if stale and args.dry_run:
                    lifecycle_targets = [item for item in lifecycle_targets if item.name != "codex"]
                    marketplace_targets = [
                        item for item in marketplace_targets if item.name != "codex"
                    ]

        if lifecycle_targets:
            lifecycle_rc = run_lifecycle(
                manifest,
                "remove",
                selected_assets,
                lifecycle_targets,
                dry_run=args.dry_run,
                outcomes=outcomes,
                runner=active_runner,
                skip_unavailable=True,
            )
            if lifecycle_rc != 0:
                failed = True
            skipped = {outcome.client for outcome in outcomes if outcome.status == "skipped"}
            marketplace_targets = [item for item in marketplace_targets if item.name not in skipped]

        if manifest.marketplace is not None and marketplace_targets:
            declared_plugin_names = frozenset(plugin.name for plugin in manifest.plugins)
            failed = (
                remove_marketplaces(
                    manifest.marketplace,
                    declared_plugin_names,
                    marketplace_targets,
                    active_runner,
                    dry_run=args.dry_run,
                    outcomes=outcomes,
                )
                or failed
            )

        failed = uninstall_cli(root, dry_run=args.dry_run, run_subprocess=run_subprocess) or failed
    except SyncError as error:
        logging.error("command=uninstall failed: %s", error)
        return 1

    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
