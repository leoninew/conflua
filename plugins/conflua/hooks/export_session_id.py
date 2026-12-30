#!/usr/bin/env python3
"""Claude Code SessionStart hook: export session_id to CLAUDE_ENV_FILE as CONFLUA_SESSION_ID.

Reads Claude Code's SessionStart JSON payload from stdin, validates ``session_id`` as a
canonical UUID, and appends a shell-safe ``export CONFLUA_SESSION_ID='...'`` line to
``$CLAUDE_ENV_FILE`` using LF line endings (compatible with macOS, Linux, and Windows
Git Bash). Never writes to stdout or stderr and exits 0 silently if ``CLAUDE_ENV_FILE``
is unset or the payload is absent/invalid.
"""

from __future__ import annotations

import json
import os
import sys
import uuid
from collections.abc import Mapping
from pathlib import Path
from typing import TextIO


def extract_session_id(raw_stdin: str) -> str | None:
    """Return a canonical lowercase UUID string from hook stdin JSON, or None."""
    text = raw_stdin.strip()
    if not text:
        return None
    try:
        payload = json.loads(text)
    except json.JSONDecodeError:
        return None
    if not isinstance(payload, dict):
        return None
    raw_session_id = payload.get("session_id")
    if not isinstance(raw_session_id, str):
        return None
    candidate = raw_session_id.strip()
    if not candidate:
        return None
    try:
        return str(uuid.UUID(candidate))
    except ValueError:
        return None


def append_session_env(env_file: Path, session_id: str) -> bool:
    """Append a shell-safe CONFLUA_SESSION_ID export statement to env_file."""
    try:
        canonical = str(uuid.UUID(session_id.strip()))
    except ValueError:
        return False
    line = f"export CONFLUA_SESSION_ID='{canonical}'\n"
    try:
        env_file.parent.mkdir(parents=True, exist_ok=True)
        with env_file.open("a", encoding="utf-8", newline="\n") as handle:
            handle.write(line)
    except OSError:
        return False
    return True


def main(
    stdin: TextIO | None = None,
    environ: Mapping[str, str] | None = None,
) -> int:
    env = os.environ if environ is None else environ
    raw_env_file = env.get("CLAUDE_ENV_FILE", "").strip()
    if not raw_env_file:
        return 0
    stream = sys.stdin if stdin is None else stdin
    try:
        raw_stdin = stream.read()
    except OSError:
        return 0
    session_id = extract_session_id(raw_stdin)
    if session_id is None:
        return 0
    append_session_env(Path(raw_env_file), session_id)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
