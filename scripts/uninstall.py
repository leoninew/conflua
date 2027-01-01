"""Uninstall the Conflua CLI tool, agent plugins, and marketplace registrations."""

from __future__ import annotations

import argparse
import hashlib
import json
import logging
import os
import shutil
import subprocess
import sys
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path

_SCRIPTS_DIR = str(Path(__file__).resolve().parent)
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

from agent import (  # noqa: E402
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
from project_meta import CLI_RECEIPT_FILENAME, CLI_RECEIPT_KIND, cli_binary_name  # noqa: E402

PROJECT_NAME = "conflua"
HASH_CHUNK_SIZE = 256 * 1024
RunSubprocess = Callable[..., subprocess.CompletedProcess[str]]


def _normalize_path(path: Path | str) -> str:
    text = str(Path(path).resolve())
    if text.startswith("\\\\?\\"):
        text = text[4:]
    return os.path.normcase(os.path.normpath(text))


def _home_dir(env: Mapping[str, str]) -> Path:
    if sys.platform == "win32":
        profile = env.get("USERPROFILE", "").strip()
        if profile:
            return Path(profile)
    home = env.get("HOME", "").strip()
    if home:
        return Path(home)
    return Path.home()


def _sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(HASH_CHUNK_SIZE), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _run_uv_dir_query(
    args: Sequence[str],
    repo_root: Path,
    *,
    env: Mapping[str, str] | None = None,
    run_subprocess: RunSubprocess = subprocess.run,
) -> Path | None:
    kwargs: dict[str, object] = {
        "cwd": repo_root,
        "capture_output": True,
        "text": True,
        "encoding": "utf-8",
        "check": False,
    }
    if env is not None:
        kwargs["env"] = dict(env)
    try:
        completed = run_subprocess(["uv", *args], **kwargs)
    except OSError:
        return None
    if completed.returncode != 0 or not completed.stdout.strip():
        return None
    return Path(completed.stdout.strip())


def _uv_tool_dir(
    repo_root: Path,
    *,
    env: Mapping[str, str] | None = None,
    run_subprocess: RunSubprocess = subprocess.run,
) -> Path | None:
    return _run_uv_dir_query(["tool", "dir"], repo_root, env=env, run_subprocess=run_subprocess)


def _uv_tool_bin_dir(
    repo_root: Path,
    *,
    env: Mapping[str, str] | None = None,
    run_subprocess: RunSubprocess = subprocess.run,
) -> Path | None:
    return _run_uv_dir_query(
        ["tool", "dir", "--bin"], repo_root, env=env, run_subprocess=run_subprocess
    )


def _is_uv_tool_installed(
    project_name: str,
    repo_root: Path,
    *,
    env: Mapping[str, str] | None = None,
    run_subprocess: RunSubprocess = subprocess.run,
) -> bool:
    tool_dir = _uv_tool_dir(repo_root, env=env, run_subprocess=run_subprocess)
    if tool_dir is None:
        return False
    tool_env = tool_dir / project_name
    return (tool_env / "uv-receipt.toml").is_file() or tool_env.is_dir()


def _candidate_cli_dirs(
    repo_root: Path,
    *,
    install_dir: Path | None,
    env: Mapping[str, str],
    run_subprocess: RunSubprocess,
) -> list[Path]:
    raw_dirs: list[Path] = []
    if install_dir is not None:
        raw_dirs.append(install_dir.expanduser())
    env_dir = env.get("CONFLUA_INSTALL_DIR", "").strip()
    if env_dir:
        raw_dirs.append(Path(env_dir).expanduser())
    uv_bin = _uv_tool_bin_dir(repo_root, env=env, run_subprocess=run_subprocess)
    if uv_bin is not None:
        raw_dirs.append(uv_bin.expanduser())
    cargo_home = env.get("CARGO_HOME", "").strip()
    if cargo_home:
        raw_dirs.append(Path(cargo_home).expanduser() / "bin")
    raw_dirs.append(_home_dir(env) / ".cargo" / "bin")

    seen: set[str] = set()
    unique: list[Path] = []
    for candidate in raw_dirs:
        key = _normalize_path(candidate)
        if key in seen:
            continue
        seen.add(key)
        unique.append(candidate.resolve())
    return unique


def _remove_rust_cli_from_dir(install_dir: Path, *, dry_run: bool) -> tuple[bool, bool]:
    """Remove receipt-verified Rust ``conflua[.exe]``. Returns ``(found, failed)``."""
    receipt_path = install_dir / CLI_RECEIPT_FILENAME
    if not receipt_path.is_file():
        return False, False
    try:
        receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        logging.warning(
            "cli=%s dir=%s action=skip reason=unreadable install receipt",
            PROJECT_NAME,
            install_dir,
        )
        return False, False
    if not isinstance(receipt, dict) or receipt.get("kind") != CLI_RECEIPT_KIND:
        return False, False

    binary_path = install_dir / cli_binary_name()
    recorded_hash = receipt.get("binary_sha256")
    if binary_path.exists() or binary_path.is_symlink():
        if binary_path.is_symlink():
            logging.warning(
                "cli=%s path=%s action=skip reason=target is a symlink, not a Rust binary",
                PROJECT_NAME,
                binary_path,
            )
            return True, False
        if not isinstance(recorded_hash, str) or _sha256_file(binary_path) != recorded_hash:
            logging.warning(
                "cli=%s path=%s action=skip reason=binary hash does not match install receipt",
                PROJECT_NAME,
                binary_path,
            )
            return True, False
        if dry_run:
            logging.info(
                "cli=%s path=%s action=remove rust cli (dry-run)", PROJECT_NAME, binary_path
            )
            return True, False
        try:
            binary_path.unlink()
            receipt_path.unlink(missing_ok=True)
        except OSError as exc:
            logging.error(
                "cli=%s path=%s action=failed reason=%s",
                PROJECT_NAME,
                binary_path,
                exc,
            )
            if sys.platform == "win32":
                print(
                    "Hint: if removing conflua.exe failed with Access is denied, close agent "
                    "sessions running `conflua mcp` and retry `make uninstall`.",
                    file=sys.stderr,
                )
            return True, True
        logging.info("cli=%s path=%s action=removed rust cli", PROJECT_NAME, binary_path)
        return True, False

    if dry_run:
        logging.info(
            "cli=%s path=%s action=remove stale rust cli receipt (dry-run)",
            PROJECT_NAME,
            receipt_path,
        )
        return True, False
    try:
        receipt_path.unlink(missing_ok=True)
    except OSError as exc:
        logging.error("cli=%s path=%s action=failed reason=%s", PROJECT_NAME, receipt_path, exc)
        return True, True
    logging.info("cli=%s path=%s action=removed stale rust cli receipt", PROJECT_NAME, receipt_path)
    return True, False


def uninstall_cli(
    repo_root: Path,
    *,
    dry_run: bool,
    install_dir: Path | None = None,
    env: Mapping[str, str] | None = None,
    run_subprocess: RunSubprocess = subprocess.run,
) -> bool:
    """Remove receipt-verified Rust ``conflua[.exe]`` and legacy ``uv tool conflua``."""
    active_env = os.environ if env is None else env
    failed = False
    found_any = False

    for candidate_dir in _candidate_cli_dirs(
        repo_root, install_dir=install_dir, env=active_env, run_subprocess=run_subprocess
    ):
        found, dir_failed = _remove_rust_cli_from_dir(candidate_dir, dry_run=dry_run)
        found_any = found_any or found
        failed = failed or dir_failed

    if _is_uv_tool_installed(
        PROJECT_NAME, repo_root, env=active_env, run_subprocess=run_subprocess
    ):
        found_any = True
        if dry_run:
            logging.info("cli=%s action=uninstall uv tool %s (dry-run)", PROJECT_NAME, PROJECT_NAME)
        else:
            logging.info("cli=%s action=uninstall uv tool %s", PROJECT_NAME, PROJECT_NAME)
            try:
                completed = run_subprocess(
                    ["uv", "tool", "uninstall", PROJECT_NAME],
                    cwd=repo_root,
                    env=dict(active_env),
                    check=False,
                )
            except OSError as exc:
                logging.error("cli=%s action=failed reason=%s", PROJECT_NAME, exc)
                failed = True
            else:
                if completed.returncode != 0:
                    logging.error(
                        "cli=%s action=failed reason=uv tool uninstall exited with code %s",
                        PROJECT_NAME,
                        completed.returncode,
                    )
                    if sys.platform == "win32":
                        print(
                            "Hint: if uv failed with Access is denied (os error 5), close agent "
                            "sessions running `conflua mcp` and retry `make uninstall`.",
                            file=sys.stderr,
                        )
                    failed = True

    if not found_any:
        logging.info("cli=%s action=remove state=absent", PROJECT_NAME)
    return failed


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
    parser.add_argument(
        "--install-dir",
        type=Path,
        default=None,
        help="Additional directory to check for a receipt-tracked Rust conflua binary",
    )
    return parser


def main(
    argv: Sequence[str] | None = None,
    *,
    repo_root: Path | None = None,
    env: Mapping[str, str] | None = None,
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

        failed = (
            uninstall_cli(
                root,
                dry_run=args.dry_run,
                install_dir=args.install_dir,
                env=env,
                run_subprocess=run_subprocess,
            )
            or failed
        )
    except SyncError as error:
        logging.error("command=uninstall failed: %s", error)
        return 1

    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
