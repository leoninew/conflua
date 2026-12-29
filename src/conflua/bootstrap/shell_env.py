from __future__ import annotations

import logging
import os
import re
import subprocess
import sys
from collections.abc import Iterable, MutableMapping
from pathlib import Path

from conflua.infrastructure.runtimes.network import sanitize_host_terminal_env

logger = logging.getLogger("conflua.desktop.shell_env")

_START_MARKER = "__CONFLUA_ENV_START__"
_END_MARKER = "__CONFLUA_ENV_END__"
_PROBE_COMMAND = (
    f"/usr/bin/printf '\\n{_START_MARKER}\\n'; /usr/bin/env; /usr/bin/printf '\\n{_END_MARKER}\\n'"
)
_ENV_KEY_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")
_INTERACTIVE_SHELLS = frozenset({"zsh", "bash", "ksh", "fish"})
_DEFAULT_MACOS_SYSTEM_PATHS = frozenset({"/usr/bin", "/bin", "/usr/sbin", "/sbin"})
_IGNORED_ENV_KEYS = frozenset(
    {
        "PWD",
        "OLDPWD",
        "SHLVL",
        "TERM",
        "TERM_PROGRAM",
        "TERM_PROGRAM_VERSION",
        "PS1",
        "PS2",
        "PROMPT",
        "RPROMPT",
        "ZDOTDIR",
        "FPATH",
        "INFOPATH",
        "MANPATH",
        "HISTFILE",
        "HISTSIZE",
        "SAVEHIST",
        "IFS",
        "OPTIND",
        "OPTARG",
        "LINENO",
        "RANDOM",
        "SECONDS",
        "COLUMNS",
        "LINES",
        "PPID",
        "UID",
        "EUID",
        "GROUPS",
        "SHELL_SESSION_ID",
        "SHELL_SESSION_DID_INIT",
        "SHELL_SESSION_DID_HISTORY_CHECK",
        "TMPDIR",
        "SECURITYSESSIONID",
        "LaunchInstanceID",
        "COMMAND_MODE",
        "OSLogRateLimit",
        "XPC_FLAGS",
        "XPC_SERVICE_NAME",
    }
)
_IGNORED_ENV_PREFIXES = ("_", "CONFLUA_", "PYINSTALLER_", "DYLD_", "LD_", "ORCA_")
_PROBE_STRIPPED_KEYS = frozenset({"PYTHONHOME", "PYTHONPATH"})
_PROBE_STRIPPED_PREFIXES = ("DYLD_", "_PYI_", "_MEIPASS")


def _fallback_path_entries(home: Path) -> tuple[str, ...]:
    candidates = (
        Path("/opt/homebrew/bin"),
        Path("/opt/homebrew/sbin"),
        Path("/usr/local/bin"),
        home / ".local" / "bin",
        home / ".grok" / "bin",
        home / ".gemini" / "antigravity" / "bin",
        home / "Library" / "Application Support" / "Antigravity" / "bin",
    )
    return tuple(str(path) for path in candidates if path.is_dir())


def _resolve_user_shell(environ: MutableMapping[str, str]) -> str:
    configured = environ.get("SHELL", "").strip()
    if configured and os.path.isfile(configured) and os.access(configured, os.X_OK):
        return configured
    if sys.platform != "win32":
        try:
            import pwd

            account_shell = pwd.getpwuid(os.getuid()).pw_shell.strip()
            if (
                account_shell
                and os.path.isfile(account_shell)
                and os.access(account_shell, os.X_OK)
            ):
                return account_shell
        except (ImportError, KeyError, OSError):
            pass
    for candidate in ("/bin/zsh", "/bin/bash", "/bin/sh"):
        if os.path.isfile(candidate) and os.access(candidate, os.X_OK):
            return candidate
    return "/bin/sh"


def _sanitize_probe_env(environ: MutableMapping[str, str]) -> dict[str, str]:
    return {
        key: value
        for key, value in sanitize_host_terminal_env(environ).items()
        if key not in _PROBE_STRIPPED_KEYS and not key.startswith(_PROBE_STRIPPED_PREFIXES)
    }


def _parse_marked_env(output: str) -> dict[str, str] | None:
    start_token = f"{_START_MARKER}\n"
    start_index = output.find(start_token)
    if start_index == -1:
        return None
    body_start = start_index + len(start_token)
    end_index = output.find(f"\n{_END_MARKER}", body_start)
    if end_index == -1:
        return None
    parsed: dict[str, str] = {}
    for line in output[body_start:end_index].splitlines():
        key, sep, value = line.partition("=")
        if sep and _ENV_KEY_RE.fullmatch(key):
            parsed[key] = value
    return parsed


def _probe_login_shell_env(
    shell: str,
    probe_env: dict[str, str],
    *,
    cwd: str | None,
    interactive_timeout: float = 5.0,
    login_timeout: float = 3.0,
) -> dict[str, str] | None:
    shell_name = Path(shell).name.lower()
    attempts: list[tuple[str, float]] = []
    if shell_name in _INTERACTIVE_SHELLS:
        attempts.append(("-lic", interactive_timeout))
    attempts.append(("-lc", login_timeout))

    for flag, timeout in attempts:
        try:
            completed = subprocess.run(
                [shell, flag, _PROBE_COMMAND],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=timeout,
                env=probe_env,
                cwd=cwd,
                start_new_session=True,
            )
        except (OSError, subprocess.SubprocessError) as exc:
            logger.warning("macOS login shell probe (%s %s) failed: %s", shell, flag, exc)
            continue
        parsed = _parse_marked_env(completed.stdout)
        if parsed is not None:
            return parsed
        logger.warning(
            "macOS login shell probe (%s %s) exited with code %s without environment markers",
            shell,
            flag,
            completed.returncode,
        )
    return None


def _split_path(raw: str) -> list[str]:
    return [entry for entry in raw.split(os.pathsep) if entry]


def _merge_path(
    current_raw: str,
    shell_raw: str | None,
    fallback_entries: Iterable[str],
) -> str:
    current_entries = _split_path(current_raw)
    shell_entries = _split_path(shell_raw or "")
    current_is_minimal = not current_entries or set(current_entries).issubset(
        _DEFAULT_MACOS_SYSTEM_PATHS
    )
    ordered = (
        [*shell_entries, *current_entries, *fallback_entries]
        if current_is_minimal
        else [*current_entries, *shell_entries, *fallback_entries]
    )
    merged: list[str] = []
    seen: set[str] = set()
    for entry in ordered:
        if entry and entry not in seen:
            seen.add(entry)
            merged.append(entry)
    return os.pathsep.join(merged)


def _should_import_env_key(key: str) -> bool:
    upper = key.upper()
    if upper == "PATH" or key in _IGNORED_ENV_KEYS or upper in _IGNORED_ENV_KEYS:
        return False
    return not upper.startswith(_IGNORED_ENV_PREFIXES)


def hydrate_macos_shell_environment(
    environ: MutableMapping[str, str] | None = None,
    *,
    home: Path | None = None,
) -> bool:
    """Hydrate macOS GUI process PATH and missing shell env vars from the user's login shell."""
    if sys.platform != "darwin":
        return False
    target_env = os.environ if environ is None else environ
    active_home = home or Path.home()
    shell = _resolve_user_shell(target_env)
    cwd = str(active_home) if active_home.is_dir() else None
    shell_env = _probe_login_shell_env(shell, _sanitize_probe_env(target_env), cwd=cwd)

    merged_path = _merge_path(
        target_env.get("PATH", ""),
        shell_env.get("PATH") if shell_env is not None else None,
        _fallback_path_entries(active_home),
    )
    changed = False
    if merged_path and merged_path != target_env.get("PATH", ""):
        target_env["PATH"] = merged_path
        changed = True

    if shell_env is not None:
        for key, value in shell_env.items():
            if not _should_import_env_key(key):
                continue
            if key not in target_env:
                target_env[key] = value
                changed = True

    if changed:
        logger.info("Hydrated macOS desktop shell environment via %s", shell)
    return changed
