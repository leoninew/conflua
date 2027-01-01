"""Build and install the release Rust ``conflua-cli`` binary as ``conflua[.exe]``."""

from __future__ import annotations

import argparse
import contextlib
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path

_SCRIPTS_DIR = str(Path(__file__).resolve().parent)
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

from project_meta import (  # noqa: E402
    CLI_RECEIPT_FILENAME,
    CLI_RECEIPT_KIND,
    cli_binary_name,
    read_workspace_version,
)

REPO_ROOT = Path(__file__).resolve().parent.parent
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


def _run_uv_query(
    args: Sequence[str],
    repo_root: Path,
    *,
    env: Mapping[str, str],
    run_subprocess: RunSubprocess,
    find_command: Callable[[str], str | None],
) -> Path | None:
    if find_command("uv") is None:
        return None
    try:
        completed = run_subprocess(
            ["uv", *args],
            cwd=repo_root,
            env=dict(env),
            capture_output=True,
            text=True,
            encoding="utf-8",
            check=False,
        )
    except OSError:
        return None
    if completed.returncode != 0 or not completed.stdout.strip():
        return None
    return Path(completed.stdout.strip())


def _uv_tool_dir(
    repo_root: Path,
    *,
    env: Mapping[str, str],
    run_subprocess: RunSubprocess,
    find_command: Callable[[str], str | None],
) -> Path | None:
    return _run_uv_query(
        ("tool", "dir"),
        repo_root,
        env=env,
        run_subprocess=run_subprocess,
        find_command=find_command,
    )


def _uv_tool_bin_dir(
    repo_root: Path,
    *,
    env: Mapping[str, str],
    run_subprocess: RunSubprocess,
    find_command: Callable[[str], str | None],
) -> Path | None:
    return _run_uv_query(
        ("tool", "dir", "--bin"),
        repo_root,
        env=env,
        run_subprocess=run_subprocess,
        find_command=find_command,
    )


def resolve_install_dir(
    repo_root: Path = REPO_ROOT,
    *,
    explicit_dir: Path | None = None,
    env: Mapping[str, str] | None = None,
    run_subprocess: RunSubprocess = subprocess.run,
    find_command: Callable[[str], str | None] = shutil.which,
    uv_bin_dir: Path | None = None,
    use_cached_uv_bin: bool = False,
) -> Path:
    """Resolve install dir: explicit/--install-dir -> CONFLUA_INSTALL_DIR -> uv bin -> cargo bin."""
    active_env = os.environ if env is None else env
    if explicit_dir is not None:
        return explicit_dir.expanduser().resolve()
    env_dir = active_env.get("CONFLUA_INSTALL_DIR", "").strip()
    if env_dir:
        return Path(env_dir).expanduser().resolve()
    resolved_uv_bin = (
        uv_bin_dir
        if use_cached_uv_bin
        else _uv_tool_bin_dir(
            repo_root, env=active_env, run_subprocess=run_subprocess, find_command=find_command
        )
    )
    if resolved_uv_bin is not None:
        return resolved_uv_bin.expanduser().resolve()
    cargo_home = active_env.get("CARGO_HOME", "").strip()
    if cargo_home:
        return (Path(cargo_home).expanduser() / "bin").resolve()
    return (_home_dir(active_env) / ".cargo" / "bin").resolve()


def _cargo_release_binary(repo_root: Path, env: Mapping[str, str]) -> Path:
    raw_target = env.get("CARGO_TARGET_DIR", "").strip()
    if raw_target:
        target_root = Path(raw_target).expanduser()
        if not target_root.is_absolute():
            target_root = repo_root / target_root
    else:
        target_root = repo_root / "target"
    exe_name = "conflua-cli.exe" if sys.platform == "win32" else "conflua-cli"
    return target_root / "release" / exe_name


def _sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(HASH_CHUNK_SIZE), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _iter_fingerprint_inputs(repo_root: Path) -> list[Path]:
    paths: list[Path] = []
    for rel in ("Cargo.toml", "Cargo.lock"):
        candidate = repo_root / rel
        if candidate.is_file():
            paths.append(candidate)

    crates_dir = repo_root / "crates"
    if crates_dir.is_dir():
        for root_str, dirnames, filenames in os.walk(crates_dir):
            dirnames[:] = sorted(name for name in dirnames if name != "target")
            root_path = Path(root_str)
            for filename in sorted(filenames):
                paths.append(root_path / filename)

    migrations_dir = repo_root / "migrations"
    if migrations_dir.is_dir():
        for sql_file in sorted(migrations_dir.rglob("*.sql")):
            if sql_file.is_file():
                paths.append(sql_file)

    return sorted(paths, key=lambda item: item.relative_to(repo_root).as_posix())


def compute_source_fingerprint(repo_root: Path = REPO_ROOT) -> str:
    """Compute a deterministic SHA-256 fingerprint for Rust CLI build inputs."""
    digest = hashlib.sha256()
    for path in _iter_fingerprint_inputs(repo_root):
        rel = path.relative_to(repo_root).as_posix().encode("utf-8")
        digest.update(rel)
        digest.update(b"\0")
        with path.open("rb") as fh:
            for chunk in iter(lambda: fh.read(HASH_CHUNK_SIZE), b""):
                digest.update(chunk)
        digest.update(b"\0")
    return digest.hexdigest()


def _read_receipt(receipt_path: Path) -> dict[str, object] | None:
    if not receipt_path.is_file():
        return None
    try:
        data = json.loads(receipt_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return None
    return data if isinstance(data, dict) else None


def is_rust_cli_up_to_date(
    repo_root: Path,
    install_dir: Path,
    *,
    version: str,
    source_fingerprint: str,
) -> bool:
    """Return True when the installed Rust binary matches the current workspace fingerprint."""
    target_path = install_dir / cli_binary_name()
    if target_path.is_symlink() or not target_path.is_file():
        return False
    receipt = _read_receipt(install_dir / CLI_RECEIPT_FILENAME)
    if receipt is None:
        return False
    if receipt.get("kind") != CLI_RECEIPT_KIND:
        return False
    if receipt.get("version") != version:
        return False
    if receipt.get("source_fingerprint") != source_fingerprint:
        return False
    recorded_root = receipt.get("repo_root")
    if not isinstance(recorded_root, str) or recorded_root != _normalize_path(repo_root):
        return False
    recorded_hash = receipt.get("binary_sha256")
    if not isinstance(recorded_hash, str):
        return False
    try:
        return _sha256_file(target_path) == recorded_hash
    except OSError:
        return False


def _is_legacy_uv_tool_installed(tool_dir: Path | None) -> bool:
    if tool_dir is None:
        return False
    tool_env = tool_dir / PROJECT_NAME
    return (tool_env / "uv-receipt.toml").is_file() or tool_env.is_dir()


def _atomic_install_binary(source_binary: Path, target_path: Path) -> str:
    """Atomically install ``source_binary`` to ``target_path`` and return its SHA-256."""
    target_path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=".conflua-cli-", dir=target_path.parent)
    tmp_path = Path(tmp_name)
    digest = hashlib.sha256()
    try:
        with os.fdopen(fd, "wb") as dst, source_binary.open("rb") as src:
            for chunk in iter(lambda: src.read(HASH_CHUNK_SIZE), b""):
                dst.write(chunk)
                digest.update(chunk)
        if sys.platform != "win32":
            tmp_path.chmod(0o755)
        os.replace(tmp_path, target_path)
    except OSError:
        with contextlib.suppress(OSError):
            tmp_path.unlink(missing_ok=True)
        raise
    return digest.hexdigest()


def _atomic_write_receipt(receipt_path: Path, payload: Mapping[str, object]) -> None:
    content = (json.dumps(payload, indent=2, sort_keys=True) + "\n").encode("utf-8")
    fd, tmp_name = tempfile.mkstemp(prefix=".conflua-receipt-", dir=receipt_path.parent)
    tmp_path = Path(tmp_name)
    try:
        with os.fdopen(fd, "wb") as dst:
            dst.write(content)
        os.replace(tmp_path, receipt_path)
    except OSError:
        with contextlib.suppress(OSError):
            tmp_path.unlink(missing_ok=True)
        raise


def _print_windows_lock_hint(action: str) -> None:
    if sys.platform == "win32":
        print(
            f"Hint: if {action} failed with Access is denied (os error 5), close agent sessions "
            "running `conflua mcp` and retry `make install`.",
            file=sys.stderr,
        )


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--force",
        action="store_true",
        help="Force cargo release rebuild and reinstall even if the fingerprint is up to date",
    )
    parser.add_argument(
        "--install-dir",
        type=Path,
        default=None,
        help="Install directory override (takes precedence over CONFLUA_INSTALL_DIR)",
    )
    parser.add_argument(
        "--cleanup-legacy-uv",
        action="store_true",
        help=(
            "Uninstall any legacy `uv tool conflua` even when --install-dir targets a separate "
            "isolated directory"
        ),
    )
    return parser


def main(
    argv: Sequence[str] | None = None,
    *,
    repo_root: Path | None = None,
    env: Mapping[str, str] | None = None,
    run_subprocess: RunSubprocess = subprocess.run,
    find_command: Callable[[str], str | None] = shutil.which,
) -> int:
    args = build_parser().parse_args(argv)
    active_repo = (repo_root or REPO_ROOT).resolve()
    active_env = os.environ if env is None else env

    uv_bin_dir = _uv_tool_bin_dir(
        active_repo, env=active_env, run_subprocess=run_subprocess, find_command=find_command
    )
    uv_tool_dir = _uv_tool_dir(
        active_repo, env=active_env, run_subprocess=run_subprocess, find_command=find_command
    )
    install_dir = resolve_install_dir(
        active_repo,
        explicit_dir=args.install_dir,
        env=active_env,
        run_subprocess=run_subprocess,
        find_command=find_command,
        uv_bin_dir=uv_bin_dir,
        use_cached_uv_bin=True,
    )
    target_path = install_dir / cli_binary_name()
    legacy_uv_present = _is_legacy_uv_tool_installed(uv_tool_dir)
    targets_uv_bin = uv_bin_dir is not None and _normalize_path(install_dir) == _normalize_path(
        uv_bin_dir
    )
    should_cleanup_legacy_uv = args.install_dir is None or targets_uv_bin or args.cleanup_legacy_uv

    version = read_workspace_version(active_repo)
    source_fingerprint = compute_source_fingerprint(active_repo)

    if (
        not args.force
        and not (legacy_uv_present and should_cleanup_legacy_uv)
        and is_rust_cli_up_to_date(
            active_repo, install_dir, version=version, source_fingerprint=source_fingerprint
        )
    ):
        print(
            f"conflua Rust CLI ({version}) is already installed and up to date at {target_path}; "
            "skipping cargo build."
        )
        return 0

    build_command = ["cargo", "build", "--release", "-p", "conflua-cli", "--locked"]
    try:
        build_result = run_subprocess(
            build_command,
            cwd=active_repo,
            env=dict(active_env),
            check=False,
        )
    except OSError as exc:
        print(f"Failed to execute cargo build: {exc}", file=sys.stderr)
        return 1
    if build_result.returncode != 0:
        return int(build_result.returncode)

    source_binary = _cargo_release_binary(active_repo, active_env)
    if not source_binary.is_file():
        print(f"Built Rust CLI binary not found: {source_binary}", file=sys.stderr)
        return 1

    if legacy_uv_present:
        if should_cleanup_legacy_uv:
            print("Removing legacy `uv tool conflua` shim to avoid PATH shadowing...")
            try:
                uninstall_result = run_subprocess(
                    ["uv", "tool", "uninstall", PROJECT_NAME],
                    cwd=active_repo,
                    env=dict(active_env),
                    check=False,
                )
            except OSError as exc:
                print(f"Failed to execute uv tool uninstall: {exc}", file=sys.stderr)
                return 1
            if uninstall_result.returncode != 0:
                _print_windows_lock_hint("uv tool uninstall")
                return int(uninstall_result.returncode)
        else:
            print(
                f"Note: legacy `uv tool conflua` is still installed in {uv_tool_dir}; "
                "leaving it untouched because --install-dir targets an isolated directory "
                "(pass --cleanup-legacy-uv to remove it).",
                file=sys.stderr,
            )

    try:
        binary_sha256 = _atomic_install_binary(source_binary, target_path)
        receipt_payload: dict[str, object] = {
            "schema_version": 1,
            "kind": CLI_RECEIPT_KIND,
            "version": version,
            "repo_root": _normalize_path(active_repo),
            "install_path": str(target_path),
            "binary_sha256": binary_sha256,
            "source_fingerprint": source_fingerprint,
        }
        _atomic_write_receipt(install_dir / CLI_RECEIPT_FILENAME, receipt_payload)
    except OSError as exc:
        print(f"Failed to install {target_path}: {exc}", file=sys.stderr)
        _print_windows_lock_hint("installing conflua.exe")
        return 1

    print(f"Installed Rust conflua CLI ({version}) to {target_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
