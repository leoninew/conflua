from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path

from conflua.application.dto.agent_setup import AgentInstallStatus, AgentSetupPlatform
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.agent_setup.catalog import (
    detect_platform,
    get_catalog_entry,
)
from conflua.infrastructure.runtimes.network import child_environment

VERSION_PROBE_TIMEOUT_SECONDS = 3.0
VERSION_TEXT_MAX_LENGTH = 80
_SEMVER_RE = re.compile(r"\bv?(\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?)\b")
_WIN_ENV_VAR_RE = re.compile(r"%([^%]+)%")


@dataclass(frozen=True)
class ExecutableProbe:
    runtime: AgentRuntime
    configured_path: str
    status: AgentInstallStatus
    resolved_path: str | None = None
    detected_default_path: str | None = None


def is_explicit_path(configured_path: str) -> bool:
    trimmed = configured_path.strip()
    if not trimmed:
        return False
    if "/" in trimmed or "\\" in trimmed:
        return True
    return len(trimmed) >= 2 and trimmed[1] == ":" and trimmed[0].isalpha()


def _is_default_command_name(runtime: AgentRuntime, command_name: str) -> bool:
    default_cmd = get_catalog_entry(runtime).default_command.lower()
    normalized = command_name.strip().lower()
    return normalized in {default_cmd, f"{default_cmd}.exe"}


def _expand_windows_vars(raw: str, env: Mapping[str, str]) -> str:
    lookup = {key.upper(): value for key, value in env.items()}

    def replace(match: re.Match[str]) -> str:
        name = match.group(1)
        return lookup.get(name.upper(), match.group(0))

    return _WIN_ENV_VAR_RE.sub(replace, raw)


def _read_windows_registry_path() -> list[str]:
    if sys.platform != "win32":
        return []
    try:
        import winreg
    except ImportError:
        return []
    entries: list[str] = []
    locations = (
        (winreg.HKEY_CURRENT_USER, r"Environment"),
        (
            winreg.HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        ),
    )
    for hive, subkey in locations:
        try:
            with winreg.OpenKey(hive, subkey) as key:
                value, _ = winreg.QueryValueEx(key, "Path")
        except OSError:
            continue
        if isinstance(value, str) and value.strip():
            entries.extend(part.strip().strip('"') for part in value.split(";") if part.strip())
    return entries


def refreshed_user_path_dirs(
    *,
    platform: AgentSetupPlatform | None = None,
    home: Path | None = None,
    env: Mapping[str, str] | None = None,
) -> tuple[Path, ...]:
    resolved_platform = detect_platform() if platform is None else platform
    resolved_home = Path.home() if home is None else home
    resolved_env = os.environ if env is None else env

    raw_dirs: list[Path] = []
    if resolved_platform == "windows":
        reg_entries = _read_windows_registry_path() if env is None else []
        for item in reg_entries:
            expanded = _expand_windows_vars(item, resolved_env)
            if expanded:
                raw_dirs.append(Path(expanded))
    elif resolved_platform == "macos":
        raw_dirs.extend(
            (
                resolved_home / ".local" / "bin",
                Path("/opt/homebrew/bin"),
                Path("/usr/local/bin"),
            )
        )
    else:
        raw_dirs.extend(
            (
                resolved_home / ".local" / "bin",
                Path("/usr/local/bin"),
            )
        )

    deduped: list[Path] = []
    seen: set[str] = set()
    for directory in raw_dirs:
        key = str(directory).lower() if resolved_platform == "windows" else str(directory)
        if key not in seen:
            seen.add(key)
            deduped.append(directory)
    return tuple(deduped)


def default_executable_candidates(
    runtime: AgentRuntime,
    *,
    platform: AgentSetupPlatform | None = None,
    home: Path | None = None,
    env: Mapping[str, str] | None = None,
) -> tuple[Path, ...]:
    resolved_platform = detect_platform() if platform is None else platform
    resolved_home = Path.home() if home is None else home
    resolved_env = os.environ if env is None else env

    if resolved_platform == "windows":
        local_app_data_raw = resolved_env.get("LOCALAPPDATA", "").strip()
        local_app_data = (
            Path(local_app_data_raw) if local_app_data_raw else resolved_home / "AppData" / "Local"
        )
        if runtime == "codex":
            return (
                local_app_data / "Programs" / "OpenAI" / "Codex" / "bin" / "codex.exe",
                resolved_home / ".codex" / "bin" / "codex.exe",
                resolved_home / ".local" / "bin" / "codex.exe",
                local_app_data / "Programs" / "OpenAI" / "Codex" / "bin" / "codex",
                resolved_home / ".codex" / "bin" / "codex",
                resolved_home / ".local" / "bin" / "codex",
            )
        if runtime == "antigravity":
            return (
                local_app_data / "agy" / "bin" / "agy.exe",
                resolved_home / ".gemini" / "antigravity" / "bin" / "agy.exe",
                resolved_home / ".local" / "bin" / "agy.exe",
                local_app_data / "agy" / "bin" / "agy",
                resolved_home / ".gemini" / "antigravity" / "bin" / "agy",
                resolved_home / ".local" / "bin" / "agy",
            )
        if runtime == "grok":
            return (
                resolved_home / ".grok" / "bin" / "grok.exe",
                resolved_home / ".local" / "bin" / "grok.exe",
                resolved_home / ".grok" / "bin" / "grok",
                resolved_home / ".local" / "bin" / "grok",
            )
        return (
            resolved_home / ".local" / "bin" / "claude.exe",
            resolved_home / ".local" / "bin" / "claude",
        )

    if runtime == "codex":
        return (
            resolved_home / ".local" / "bin" / "codex",
            resolved_home / ".codex" / "bin" / "codex",
        )
    if runtime == "antigravity":
        if resolved_platform == "macos":
            return (
                resolved_home / ".local" / "bin" / "agy",
                resolved_home / ".gemini" / "antigravity" / "bin" / "agy",
                resolved_home / "Library" / "Application Support" / "Antigravity" / "bin" / "agy",
            )
        return (
            resolved_home / ".local" / "bin" / "agy",
            resolved_home / ".gemini" / "antigravity" / "bin" / "agy",
        )
    if runtime == "grok":
        return (
            resolved_home / ".grok" / "bin" / "grok",
            resolved_home / ".local" / "bin" / "grok",
        )
    return (resolved_home / ".local" / "bin" / "claude",)


def _find_in_directories(
    command_name: str,
    directories: tuple[Path, ...],
    *,
    platform: AgentSetupPlatform,
) -> str | None:
    has_suffix = bool(Path(command_name).suffix)
    for directory in directories:
        candidates = (
            (directory / f"{command_name}.exe", directory / command_name)
            if platform == "windows" and not has_suffix
            else (directory / command_name,)
        )
        for candidate in candidates:
            resolved = shutil.which(str(candidate))
            if resolved is not None:
                return resolved
    return None


def _find_in_default_dirs(
    runtime: AgentRuntime,
    *,
    platform: AgentSetupPlatform,
    home: Path | None = None,
    env: Mapping[str, str] | None = None,
) -> str | None:
    for candidate in default_executable_candidates(runtime, platform=platform, home=home, env=env):
        resolved = shutil.which(str(candidate))
        if resolved is not None:
            return resolved
    return None


def fallback_agent_executable(
    runtime: AgentRuntime,
    command_name: str | None = None,
    *,
    platform: AgentSetupPlatform | None = None,
    home: Path | None = None,
    env: Mapping[str, str] | None = None,
) -> str | None:
    """Resolve a bare agent CLI name via refreshed user PATH and official default install dirs."""
    resolved_platform = detect_platform() if platform is None else platform
    name = (
        get_catalog_entry(runtime).default_command if command_name is None else command_name.strip()
    )
    if not name or is_explicit_path(name):
        return None

    refreshed_dirs = refreshed_user_path_dirs(platform=resolved_platform, home=home, env=env)
    found = _find_in_directories(name, refreshed_dirs, platform=resolved_platform)
    if found is not None:
        return found

    if _is_default_command_name(runtime, name):
        return _find_in_default_dirs(runtime, platform=resolved_platform, home=home, env=env)
    return None


def _find_default_executable(
    runtime: AgentRuntime,
    *,
    platform: AgentSetupPlatform,
    home: Path | None = None,
    env: Mapping[str, str] | None = None,
) -> str | None:
    default_cmd = get_catalog_entry(runtime).default_command
    found = shutil.which(default_cmd)
    if found is not None:
        return found
    return fallback_agent_executable(runtime, default_cmd, platform=platform, home=home, env=env)


def resolve_agent_executable(
    runtime: AgentRuntime,
    configured_path: str,
    *,
    platform: AgentSetupPlatform | None = None,
    home: Path | None = None,
    env: Mapping[str, str] | None = None,
) -> ExecutableProbe:
    resolved_platform = detect_platform() if platform is None else platform
    trimmed = configured_path.strip()
    if not trimmed:
        detected = _find_default_executable(runtime, platform=resolved_platform, home=home, env=env)
        return ExecutableProbe(
            runtime=runtime,
            configured_path=trimmed,
            status="missing",
            resolved_path=None,
            detected_default_path=detected,
        )

    if is_explicit_path(trimmed):
        expanded = os.path.expanduser(trimmed)
        resolved = shutil.which(expanded)
        if resolved is not None:
            return ExecutableProbe(
                runtime=runtime,
                configured_path=trimmed,
                status="installed",
                resolved_path=resolved,
                detected_default_path=None,
            )
        detected = _find_default_executable(runtime, platform=resolved_platform, home=home, env=env)
        return ExecutableProbe(
            runtime=runtime,
            configured_path=trimmed,
            status="invalid_path",
            resolved_path=None,
            detected_default_path=detected,
        )

    resolved = shutil.which(trimmed)
    if resolved is None:
        resolved = fallback_agent_executable(
            runtime, trimmed, platform=resolved_platform, home=home, env=env
        )
    if resolved is not None:
        return ExecutableProbe(
            runtime=runtime,
            configured_path=trimmed,
            status="installed",
            resolved_path=resolved,
            detected_default_path=None,
        )

    detected = (
        None
        if _is_default_command_name(runtime, trimmed)
        else _find_default_executable(runtime, platform=resolved_platform, home=home, env=env)
    )
    return ExecutableProbe(
        runtime=runtime,
        configured_path=trimmed,
        status="missing",
        resolved_path=None,
        detected_default_path=detected,
    )


def _wrap_runtime_command(runtime: AgentRuntime, command: list[str]) -> list[str]:
    if runtime == "codex":
        from conflua.infrastructure.codex.rpc import resolve_codex_command

        return resolve_codex_command(command)
    if runtime == "claude":
        from conflua.infrastructure.claude.protocol import resolve_claude_command

        return resolve_claude_command(command)
    from conflua.infrastructure.acp.rpc import resolve_acp_command

    label = "Antigravity" if runtime == "antigravity" else "Grok"
    return resolve_acp_command(command, runtime_label=label)


def parse_version_output(stdout: str, stderr: str = "") -> str | None:
    text = stdout.strip() or stderr.strip()
    if not text:
        return None
    match = _SEMVER_RE.search(text)
    if match is not None:
        return match.group(1)[:VERSION_TEXT_MAX_LENGTH]
    for line in text.splitlines():
        compact = " ".join(line.split())
        if compact:
            return compact[:VERSION_TEXT_MAX_LENGTH]
    return None


def probe_agent_version(
    runtime: AgentRuntime,
    resolved_path: str,
    *,
    timeout: float = VERSION_PROBE_TIMEOUT_SECONDS,
) -> str | None:
    try:
        argv = _wrap_runtime_command(runtime, [resolved_path, "--version"])
        overrides: Mapping[str, str] | None = None
        if runtime == "antigravity":
            from conflua.infrastructure.antigravity.dialect import ANTIGRAVITY_CHILD_ENV

            overrides = ANTIGRAVITY_CHILD_ENV
        completed = subprocess.run(
            argv,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
            check=False,
            env=child_environment(overrides),
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
    except Exception:
        return None
    if completed.returncode != 0:
        return None
    return parse_version_output(completed.stdout or "", completed.stderr or "")
