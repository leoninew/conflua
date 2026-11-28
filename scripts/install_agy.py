"""Validate and install the Conflua plugin into Antigravity CLI when `agy` is available."""

from __future__ import annotations

import argparse
import shutil
import subprocess
import sys
from collections.abc import Sequence
from pathlib import Path

DEFAULT_PLUGIN_DIR = Path(__file__).resolve().parent.parent / "plugins" / "conflua"


def _run_step(command: Sequence[str]) -> int:
    completed = subprocess.run(command, check=False)
    return completed.returncode


def run_install_agy(
    action: str,
    *,
    plugin_dir: Path = DEFAULT_PLUGIN_DIR,
    agy_executable: str = "agy",
) -> int:
    resolved_dir = plugin_dir.resolve()
    if not resolved_dir.is_dir():
        print(f"Plugin directory not found: {resolved_dir}", file=sys.stderr)
        return 2

    executable = shutil.which(agy_executable)
    if executable is None:
        print("Antigravity CLI (agy) not found on PATH; skipping Antigravity plugin sync.")
        return 0

    code = _run_step([executable, "plugin", "validate", str(resolved_dir)])
    if code != 0:
        return code

    if action == "apply":
        return _run_step([executable, "plugin", "install", str(resolved_dir)])

    return 0


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Validate or install the Conflua plugin for Antigravity CLI."
    )
    parser.add_argument("action", choices=("check", "apply"))
    parser.add_argument(
        "--plugin-dir",
        type=Path,
        default=DEFAULT_PLUGIN_DIR,
        help="Path to the Conflua plugin directory.",
    )
    parser.add_argument(
        "--agy",
        default="agy",
        help="Antigravity CLI executable name or path.",
    )
    args = parser.parse_args(argv)
    return run_install_agy(
        args.action,
        plugin_dir=args.plugin_dir,
        agy_executable=args.agy,
    )


if __name__ == "__main__":
    raise SystemExit(main())
