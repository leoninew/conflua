from __future__ import annotations

import json
import logging
import os
import re
import shutil
import stat
import subprocess
import sys
import time
import tomllib
import uuid
from collections.abc import Callable
from dataclasses import dataclass
from functools import partial
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Thread
from time import monotonic
from typing import Any, Literal

from conflua.application.runtimes.ports import AgentRuntimeConfigProvider
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.agent_setup.locator import resolve_agent_executable
from conflua.infrastructure.antigravity.dialect import ANTIGRAVITY_CHILD_ENV
from conflua.infrastructure.claude.protocol import resolve_claude_command
from conflua.infrastructure.codex.rpc import resolve_codex_command, write_codex_config
from conflua.infrastructure.runtimes.hosted import (
    resolve_conflua_mcp_command,
    resolve_frozen_cli_executable,
)
from conflua.infrastructure.runtimes.network import child_environment, https_proxy_overrides
from conflua.resources import (
    AGY_PLUGIN_MANIFEST,
    CLAUDE_MARKETPLACE_FILE,
    CLAUDE_PLUGIN_MANIFEST,
    CLAUDE_PLUGIN_MCP,
    CODEX_PLUGIN_MANIFEST,
    CODEX_PLUGIN_MCP,
    CONFLUA_MARKETPLACE,
    CONFLUA_MARKETPLACE_FILE,
    CONFLUA_PLUGIN_DIR,
    CONFLUA_PLUGIN_MCP_FILES,
    validate_conflua_marketplace,
)

logger = logging.getLogger(__name__)
MARKETPLACE = CONFLUA_MARKETPLACE
SELECTOR = f"conflua@{MARKETPLACE}"
PLUGIN = CONFLUA_PLUGIN_DIR
MARKETPLACE_FILE = CONFLUA_MARKETPLACE_FILE
HOST_TIMEOUT = 45.0
COMMAND_TIMEOUT = 8.0
OUTPUT_SUMMARY_LIMIT = 300
OUTPUT_SUMMARY_LINES = 3
AGY_LOCK_RETRIES = 3
WINDOWS_LOCK_RETRIES = 5
AGY_LOCK_TOKENS = ("access is denied", "being used by another process")
VERSION_PATTERN = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")

type Host = Literal["codex", "agy", "claude", "grok"]
HOST_MANIFESTS: dict[Host, str] = {
    "codex": CODEX_PLUGIN_MANIFEST,
    "agy": AGY_PLUGIN_MANIFEST,
    "claude": CLAUDE_PLUGIN_MANIFEST,
    "grok": CLAUDE_PLUGIN_MANIFEST,
}
_HOST_TO_RUNTIME: dict[Host, AgentRuntime] = {
    "codex": "codex",
    "agy": "antigravity",
    "claude": "claude",
    "grok": "grok",
}
_RUNTIME_TO_HOST: dict[AgentRuntime, Host] = {
    "codex": "codex",
    "antigravity": "agy",
    "claude": "claude",
    "grok": "grok",
}


def _summarize_output(stderr: str | None, stdout: str | None) -> str:
    text = stderr if stderr and stderr.strip() else (stdout or "")
    lines = [" ".join(line.split()) for line in text.splitlines() if line.strip()]
    if not lines:
        return ""
    summary = " | ".join(lines[:OUTPUT_SUMMARY_LINES])
    if len(summary) > OUTPUT_SUMMARY_LIMIT:
        return summary[: OUTPUT_SUMMARY_LIMIT - 3] + "..."
    return summary


@dataclass(frozen=True)
class HostCli:
    name: Host
    executable: str
    cwd: Path
    env: dict[str, str]
    deadline: float
    command_timeout: float = COMMAND_TIMEOUT

    def timeout(self, *, reserve: float = 0) -> float:
        remaining = min(self.command_timeout, self.deadline - monotonic() - reserve)
        if remaining <= 0:
            raise TimeoutError(f"{self.name} plugin synchronization deadline reached")
        return remaining

    def command(self, *args: str) -> list[str]:
        command = [self.executable, *args]
        if self.name == "codex":
            return resolve_codex_command(command)
        if self.name == "grok":
            return [self.executable, "--no-auto-update", *args]
        if self.name == "claude":
            return resolve_claude_command(command)
        if Path(self.executable).suffix.lower() in {".cmd", ".bat", ".ps1"}:
            raise ValueError(f"Expected a native {self.name} executable")
        return command

    def run(self, *args: str, reserve: float = 0) -> str:
        env_overrides = {**ANTIGRAVITY_CHILD_ENV, **self.env} if self.name == "agy" else self.env
        completed = subprocess.run(
            self.command(*args),
            cwd=self.cwd,
            env=child_environment(env_overrides),
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=self.timeout(reserve=reserve),
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        if completed.returncode:
            detail = _summarize_output(completed.stderr, completed.stdout)
            message = f"{' '.join(args[:3])} exited with status {completed.returncode}"
            if detail:
                message = f"{message}: {detail}"
            raise RuntimeError(message)
        return completed.stdout

    def query(self, *args: str) -> Any:
        return json.loads(self.run(*args, "--json"))


def _version(value: object) -> tuple[int, ...] | None:
    if not isinstance(value, str) or (match := VERSION_PATTERN.fullmatch(value)) is None:
        return None
    return tuple(int(part) for part in match.groups())


def _object(value: Any) -> dict[str, Any]:
    if not isinstance(value, dict):
        raise ValueError("Expected a plugin JSON object")
    return value


def _records(value: Any) -> list[dict[str, Any]]:
    if not isinstance(value, list):
        raise ValueError("Expected a list of host plugin records")
    return [_object(record) for record in value]


def _unique(records: list[dict[str, Any]]) -> dict[str, Any] | None:
    if len(records) > 1:
        raise ValueError("Host reported duplicate Conflua records")
    return records[0] if records else None


def _check_marketplace(root: Path) -> None:
    validate_conflua_marketplace(root)


def has_bundled_plugin(resources: Path) -> bool:
    if not (resources / PLUGIN).is_dir():
        return False
    try:
        validate_conflua_marketplace(resources)
        validate_conflua_marketplace(resources, claude=True)
    except (OSError, ValueError):
        return False
    return True


def _resolve_mcp_command(executable: Path) -> tuple[str, list[str]]:
    resolved_command, resolved_args = resolve_conflua_mcp_command()
    target = executable.absolute()
    if target == Path(sys.executable).absolute():
        return str(Path(resolved_command).absolute()), list(resolved_args)
    if getattr(sys, "frozen", False):
        return str(resolve_frozen_cli_executable(target)), list(resolved_args)
    return str(target), list(resolved_args)


def _tree_digest(root: Path) -> str:
    hasher = sha256()
    for current_root, dirnames, filenames in os.walk(root, followlinks=False):
        current = Path(current_root)
        dirnames[:] = sorted(
            dirname
            for dirname in dirnames
            if dirname != "__pycache__" and not _is_link_or_junction(current / dirname)
        )
        for filename in sorted(filenames):
            if filename.endswith((".pyc", ".pyo")):
                continue
            path = current / filename
            if _is_link_or_junction(path) or not path.is_file():
                continue
            rel = path.relative_to(root).as_posix()
            data = path.read_bytes()
            hasher.update(rel.encode("utf-8"))
            hasher.update(b"\0")
            hasher.update(str(len(data)).encode("ascii"))
            hasher.update(b"\0")
            hasher.update(data)
            hasher.update(b"\0")
    return hasher.hexdigest()


def _stage(resources: Path, stage_root: Path, executable: Path, version: str) -> Path:
    mcp_command, mcp_args = _resolve_mcp_command(executable)
    content_digest = _tree_digest(resources / PLUGIN)
    fingerprint = json.dumps(
        [mcp_command, mcp_args, content_digest], ensure_ascii=False, separators=(",", ":")
    )
    location = sha256(fingerprint.encode("utf-8")).hexdigest()[:24]
    target = stage_root / f"{version}-{location}-v6"
    stage_root.mkdir(parents=True, exist_ok=True)
    if target.is_dir():
        _check_marketplace(target)
        validate_conflua_marketplace(target, claude=True)
        return target

    with TemporaryDirectory(dir=stage_root) as temporary:
        stage = Path(temporary) / "marketplace"
        plugin = stage / PLUGIN
        shutil.copytree(
            resources / PLUGIN,
            plugin,
            ignore=shutil.ignore_patterns("__pycache__", "*.pyc", "*.pyo"),
        )
        for relative_mcp in CONFLUA_PLUGIN_MCP_FILES:
            config_file = plugin / relative_mcp
            config = _object(json.loads(config_file.read_bytes()))
            server = _object(_object(config.get("mcpServers")).get("conflua"))
            server["command"] = mcp_command
            server["args"] = list(mcp_args)
            config_file.write_text(
                json.dumps(config, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
            )
        for relative in (MARKETPLACE_FILE, CLAUDE_MARKETPLACE_FILE):
            marketplace = stage / relative
            marketplace.parent.mkdir(parents=True)
            shutil.copyfile(resources / relative, marketplace)
        _check_marketplace(stage)
        validate_conflua_marketplace(stage, claude=True)
        try:
            stage.rename(target)
        except OSError:
            if not target.is_dir():
                raise
    return target


def _normalize_reported_path(value: object) -> Path | None:
    if not isinstance(value, str):
        return None
    text = value.strip()
    if not text:
        return None
    if text.startswith("\\\\?\\"):
        text = text[4:]
    return Path(text)


def _is_link_or_junction(path: Path) -> bool:
    if path.is_symlink():
        return True
    is_junction = getattr(path, "is_junction", None)
    if callable(is_junction):
        try:
            if bool(is_junction()):
                return True
        except OSError:
            pass
    try:
        st = os.lstat(path)
    except OSError:
        return False
    if stat.S_ISLNK(st.st_mode):
        return True
    reparse_flag = getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0)
    file_attrs = getattr(st, "st_file_attributes", 0)
    return bool(reparse_flag and (file_attrs & reparse_flag))


def _retry_on_permission_error(operation: Callable[[], Any], description: str) -> None:
    for attempt in range(WINDOWS_LOCK_RETRIES):
        try:
            operation()
            return
        except PermissionError as error:
            if attempt == WINDOWS_LOCK_RETRIES - 1:
                raise RuntimeError(f"{description} failed due to file lock: {error}") from error
            time.sleep(0.15 * (attempt + 1))


def _sync_directory_in_place(source: Path, destination: Path) -> None:
    if _is_link_or_junction(destination) or not destination.is_dir():
        raise RuntimeError(f"Cannot in-place sync non-directory destination: {destination}")

    expected: dict[str, Path] = {}
    for current_root, dirnames, filenames in os.walk(source, followlinks=False):
        current = Path(current_root)
        dirnames[:] = sorted(
            dirname for dirname in dirnames if not _is_link_or_junction(current / dirname)
        )
        for filename in sorted(filenames):
            src = current / filename
            if not _is_link_or_junction(src) and src.is_file():
                expected[src.relative_to(source).as_posix()] = src

    for rel, src in expected.items():
        rel_path = Path(*rel.split("/"))
        current_dest = destination
        for part in rel_path.parts[:-1]:
            current_dest = current_dest / part
            if _is_link_or_junction(current_dest):
                raise RuntimeError(f"Refusing to traverse linked plugin directory: {current_dest}")
        dest = destination / rel_path
        if _is_link_or_junction(dest):
            raise RuntimeError(f"Refusing to overwrite linked plugin file: {dest}")
        dest.parent.mkdir(parents=True, exist_ok=True)
        src_bytes = src.read_bytes()
        if dest.is_file() and dest.read_bytes() == src_bytes:
            continue
        tmp_dest = dest.parent / f".{dest.name}.tmp-{uuid.uuid4().hex}"
        try:
            shutil.copy2(src, tmp_dest)
            _retry_on_permission_error(
                partial(tmp_dest.replace, dest),
                f"updating plugin file {dest}",
            )
        finally:
            tmp_dest.unlink(missing_ok=True)

    subdirs: list[Path] = []
    for current_root, dirnames, filenames in os.walk(destination, topdown=True, followlinks=False):
        current = Path(current_root)
        safe_dirs: list[str] = []
        for dirname in dirnames:
            dirpath = current / dirname
            if _is_link_or_junction(dirpath):
                continue
            safe_dirs.append(dirname)
            subdirs.append(dirpath)
        dirnames[:] = safe_dirs
        for filename in filenames:
            path = current / filename
            rel = path.relative_to(destination).as_posix()
            if rel not in expected:
                _retry_on_permission_error(
                    partial(path.unlink, missing_ok=True),
                    f"removing stale plugin file {path}",
                )

    for dirpath in reversed(subdirs):
        try:
            if not any(dirpath.iterdir()):
                dirpath.rmdir()
        except OSError:
            pass


def _validate_agy_in_place_target(installed: dict[str, Any] | None) -> Path | None:
    if installed is None:
        return None
    target = _normalize_reported_path(installed.get("path"))
    if target is None or not target.is_absolute() or target.name != "conflua":
        return None
    if _is_link_or_junction(target) or not target.is_dir():
        return None
    manifest_path = target / AGY_PLUGIN_MANIFEST
    if (
        _is_link_or_junction(manifest_path.parent)
        or _is_link_or_junction(manifest_path)
        or not manifest_path.is_file()
    ):
        return None
    try:
        manifest = json.loads(manifest_path.read_bytes())
    except (OSError, ValueError):
        return None
    if not isinstance(manifest, dict) or manifest.get("name") != "conflua":
        return None
    return target


def _is_agy_windows_lock_error(error: Exception) -> bool:
    if sys.platform != "win32":
        return False
    detail = str(error).lower()
    return any(token in detail for token in AGY_LOCK_TOKENS)


def _has_agy_retry_budget(host: HostCli, delay: float) -> bool:
    deadline = getattr(host, "deadline", None)
    if not isinstance(deadline, (int, float)):
        return True
    return deadline - monotonic() > delay + 0.5


def _agy_install(
    host: HostCli, plugin: Path, installed: dict[str, Any] | None, enabled: bool | None
) -> None:
    host.run("plugin", "validate", str(plugin))
    last_lock_error: Exception | None = None
    for attempt in range(AGY_LOCK_RETRIES + 1):
        try:
            host.run("plugin", "install", str(plugin))
            last_lock_error = None
            break
        except Exception as error:
            if not _is_agy_windows_lock_error(error):
                raise
            last_lock_error = error
            if attempt < AGY_LOCK_RETRIES:
                delay = 0.25 * (attempt + 1)
                if _has_agy_retry_budget(host, delay):
                    time.sleep(delay)
                    continue
            break

    if last_lock_error is not None:
        target = _validate_agy_in_place_target(installed)
        if target is None:
            raise last_lock_error
        logger.warning(
            "agy plugin install hit a Windows directory lock; syncing %s in place",
            target,
        )
        _sync_directory_in_place(plugin, target)

    if enabled is not None:
        refreshed = _installed_plugin(host)
        if refreshed is not None and refreshed.get("enabled") is not enabled:
            host.run("plugin", "enable" if enabled else "disable", "conflua")


def _extract_mcp_spec(server: object) -> tuple[str, list[str] | None] | None:
    if not isinstance(server, dict):
        return None
    command = server.get("command")
    if not isinstance(command, str) or not command.strip():
        return None
    raw_args = server.get("args")
    args = (
        list(raw_args)
        if isinstance(raw_args, list) and all(isinstance(item, str) for item in raw_args)
        else None
    )
    return command, args


def _read_mcp_spec(config_file: Path) -> tuple[str, list[str] | None] | None:
    try:
        if not config_file.is_file():
            return None
        config = json.loads(config_file.read_bytes())
    except (OSError, ValueError):
        return None
    if not isinstance(config, dict):
        return None
    servers = config.get("mcpServers")
    if not isinstance(servers, dict):
        return None
    return _extract_mcp_spec(servers.get("conflua"))


def _needs_mcp_spec_repair(
    spec: tuple[str, list[str] | None] | None, expected_args: list[str]
) -> bool:
    if spec is None:
        return False
    command, args = spec
    candidate = _normalize_reported_path(command)
    if candidate is None or not candidate.is_absolute():
        return False
    if not candidate.is_file():
        return True
    return args != expected_args


def _needs_same_version_mcp_repair(
    host_name: Host, installed: dict[str, Any], executable: Path
) -> bool:
    if host_name == "agy":
        return False
    expected_command, expected_args = _resolve_mcp_command(executable)
    expected_cli = _normalize_reported_path(expected_command)
    if expected_cli is None or not expected_cli.is_file():
        return False

    if host_name == "claude":
        inline_spec: tuple[str, list[str] | None] | None = None
        servers = installed.get("mcpServers")
        if isinstance(servers, dict):
            inline_spec = _extract_mcp_spec(servers.get("conflua"))
            if inline_spec is not None:
                command, args = inline_spec
                candidate = _normalize_reported_path(command)
                if candidate is None or not candidate.is_absolute():
                    return False
                if not candidate.is_file():
                    return True
                if args is not None:
                    return args != expected_args
        for key in ("readFromFolder", "installPath"):
            folder = _normalize_reported_path(installed.get(key))
            if folder is None or not folder.is_absolute():
                continue
            spec = _read_mcp_spec(folder / CLAUDE_PLUGIN_MCP)
            if spec is not None:
                return _needs_mcp_spec_repair(spec, expected_args)
        return inline_spec is not None

    if host_name == "codex":
        source = installed.get("source")
        if not isinstance(source, dict):
            return False
        source_path = _normalize_reported_path(source.get("path"))
        if source_path is None or not source_path.is_absolute():
            return False
        if not source_path.is_dir():
            return True
        return _needs_mcp_spec_repair(_read_mcp_spec(source_path / CODEX_PLUGIN_MCP), expected_args)

    if host_name == "grok":
        install_path = _normalize_reported_path(installed.get("path"))
        if install_path is None or not install_path.is_absolute():
            return False
        if not install_path.is_dir():
            return True
        return _needs_mcp_spec_repair(
            _read_mcp_spec(install_path / CLAUDE_PLUGIN_MCP), expected_args
        )

    return False


def _installed_plugin_dir(host_name: Host, installed: dict[str, Any]) -> Path | None:
    if host_name in ("agy", "grok"):
        return _normalize_reported_path(installed.get("path"))
    if host_name == "codex":
        source = installed.get("source")
        if not isinstance(source, dict):
            return None
        return _normalize_reported_path(source.get("path"))
    if host_name == "claude":
        for key in ("readFromFolder", "installPath"):
            folder = _normalize_reported_path(installed.get(key))
            if folder is not None and folder.is_absolute() and folder.is_dir():
                return folder
    return None


def _needs_same_version_content_repair(
    host_name: Host, installed: dict[str, Any], resources: Path
) -> bool:
    installed_dir = _installed_plugin_dir(host_name, installed)
    if (
        installed_dir is None
        or not installed_dir.is_absolute()
        or _is_link_or_junction(installed_dir)
        or not installed_dir.is_dir()
    ):
        return False
    installed_skills = installed_dir / "skills"
    bundled_skills = resources / PLUGIN / "skills"
    if (
        _is_link_or_junction(installed_skills)
        or not installed_skills.is_dir()
        or not bundled_skills.is_dir()
    ):
        return False
    return _tree_digest(installed_skills) != _tree_digest(bundled_skills)


def _grok_config_path(installed: dict[str, Any], host: HostCli | None = None) -> Path | None:
    install_path = _normalize_reported_path(installed.get("path"))
    if (
        install_path is not None
        and install_path.is_absolute()
        and install_path.parent.name == "installed-plugins"
    ):
        return install_path.parent.parent / "config.toml"
    if isinstance(host, HostCli):
        grok_home = host.env.get("GROK_HOME")
        if grok_home:
            return Path(grok_home) / "config.toml"
    return None


def _grok_enabled(installed: dict[str, Any], *, host: HostCli | None = None) -> bool | None:
    enabled = installed.get("enabled")
    if isinstance(enabled, bool):
        return enabled
    status = installed.get("status")
    if isinstance(status, str) and status.lower() == "disabled":
        return False
    config_path = _grok_config_path(installed, host)
    if config_path is None or not config_path.is_file():
        return None
    try:
        data = tomllib.loads(config_path.read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError):
        return None
    plugins = data.get("plugins")
    if not isinstance(plugins, dict):
        return None
    enabled_list = plugins.get("enabled")
    disabled_list = plugins.get("disabled")
    is_enabled = isinstance(enabled_list, list) and "conflua" in enabled_list
    is_disabled = isinstance(disabled_list, list) and "conflua" in disabled_list
    if is_disabled and not is_enabled:
        return False
    if is_enabled and not is_disabled:
        return True
    return None


def _installed_enabled(
    host_name: Host, installed: dict[str, Any], *, host: HostCli | None = None
) -> bool | None:
    if host_name == "grok":
        return _grok_enabled(installed, host=host)
    enabled = installed.get("enabled")
    if not isinstance(enabled, bool):
        raise ValueError("Host did not report the Conflua plugin's enabled state")
    return enabled


def _codex_config_path(host: HostCli) -> Path | None:
    if not isinstance(host, HostCli):
        return None
    codex_home = host.env.get("CODEX_HOME") or os.environ.get("CODEX_HOME")
    base = Path(codex_home) if codex_home else Path.home() / ".codex"
    return base / "config.toml"


def _codex_heal_missing_marketplace(
    host: HostCli, resources: Path, stage_root: Path, executable: Path, bundled: str
) -> Path | None:
    config_path = _codex_config_path(host)
    if config_path is None or not config_path.is_file():
        return None
    try:
        data = tomllib.loads(config_path.read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError):
        return None
    marketplaces = data.get("marketplaces")
    if not isinstance(marketplaces, dict):
        return None
    entry = marketplaces.get(MARKETPLACE)
    if not isinstance(entry, dict) or entry.get("source_type") != "local":
        return None
    old_stage = _normalize_reported_path(entry.get("source"))
    if old_stage is None or not old_stage.is_absolute() or old_stage.exists():
        return None
    stage = _stage(resources, stage_root, executable, bundled)
    logger.warning(
        "codex marketplace %s points to missing path %s; repointing to %s",
        MARKETPLACE,
        old_stage,
        stage,
    )
    _codex_edit(host, f"marketplaces.{MARKETPLACE}.source", str(stage))
    return stage


def _codex_edit(host: HostCli, key: str, value: str | bool) -> None:
    write_codex_config(host.executable, key, value, env=host.env, timeout=host.timeout)


def _codex_install(host: HostCli, stage: Path, enabled: bool | None) -> None:
    payload = _object(host.query("plugin", "marketplace", "list"))
    registration = _unique(
        [
            record
            for record in _records(payload.get("marketplaces"))
            if record.get("name") == MARKETPLACE
        ]
    )
    if registration is None:
        host.run("plugin", "marketplace", "add", str(stage), "--json")
    else:
        old_stage = _normalize_reported_path(registration.get("root"))
        if old_stage is None or not old_stage.is_absolute():
            raise ValueError("Codex reported an invalid local marketplace root")
        old_stage = old_stage.resolve()
        if old_stage != stage:
            if old_stage.exists():
                _check_marketplace(old_stage)
            _codex_edit(host, f"marketplaces.{MARKETPLACE}.source", str(stage))

    if enabled is False:
        restore_budget = 2 * host.command_timeout
        host.timeout(reserve=restore_budget)
        try:
            host.run("plugin", "add", SELECTOR, "--json", reserve=restore_budget)
        finally:
            _codex_edit(host, f"plugins.{SELECTOR}.enabled", False)
    else:
        host.run("plugin", "add", SELECTOR, "--json")


def _installed_plugin(host: HostCli) -> dict[str, Any] | None:
    if host.name == "codex":
        payload = host.query("plugin", "list", "--marketplace", MARKETPLACE)
    else:
        payload = host.query("plugin", "list")
    if host.name == "codex":
        return _unique(
            [
                record
                for record in _records(_object(payload).get("installed"))
                if record.get("pluginId") == SELECTOR
                and record.get("name") == "conflua"
                and record.get("marketplaceName") == MARKETPLACE
            ]
        )
    records = _records(payload.get("plugins") if isinstance(payload, dict) else payload)
    if host.name == "claude":
        return _unique(
            [
                record
                for record in records
                if record.get("id") == SELECTOR and record.get("scope") == "user"
            ]
        )
    return _unique([record for record in records if record.get("name") == "conflua"])


def _claude_install(
    host: HostCli,
    stage: Path,
    installed: dict[str, Any] | None,
    *,
    same_version_repair: bool = False,
    enabled: bool | None = None,
) -> None:
    registration = _unique(
        [
            record
            for record in _records(host.query("plugin", "marketplace", "list"))
            if record.get("name") == MARKETPLACE
        ]
    )
    old_stage = None
    if registration is not None:
        path = registration.get("path")
        if registration.get("source") != "directory" or not isinstance(path, str):
            raise ValueError("Claude reported an unexpected Conflua marketplace source")
        old_stage = Path(path)
        if not old_stage.is_absolute():
            raise ValueError("Claude reported a relative Conflua marketplace source")
        old_stage = old_stage.resolve()
        if old_stage != stage and old_stage.exists():
            validate_conflua_marketplace(old_stage, claude=True)
    if old_stage != stage:
        host.run("plugin", "marketplace", "add", str(stage), "--scope", "user")
    if same_version_repair and installed is not None:
        host.run("plugin", "uninstall", SELECTOR, "--scope", "user")
        host.run("plugin", "install", SELECTOR, "--scope", "user")
        if enabled is False:
            host.run("plugin", "disable", SELECTOR, "--scope", "user")
    else:
        host.run(
            "plugin", "install" if installed is None else "update", SELECTOR, "--scope", "user"
        )


def _grok_install(
    host: HostCli,
    plugin: Path,
    installed: dict[str, Any] | None,
    *,
    same_version_repair: bool = False,
    enabled: bool | None = None,
) -> None:
    host.run("plugin", "validate", str(plugin))
    if installed is not None:
        source = installed.get("source")
        if not isinstance(source, str) or not Path(source).is_absolute():
            raise ValueError("Grok reported an unexpected Conflua plugin source")
        if not same_version_repair and Path(source).resolve() == plugin:
            host.run("plugin", "update", "conflua")
            if enabled is False:
                host.run("plugin", "disable", "conflua")
            return
        host.run("plugin", "uninstall", "conflua", "--confirm", "--keep-data")
    host.run("plugin", "install", str(plugin), "--trust")
    if enabled is False:
        host.run("plugin", "disable", "conflua")


def _sync_host(host: HostCli, resources: Path, stage_root: Path, executable: Path) -> None:
    manifest_name = HOST_MANIFESTS[host.name]
    manifest = resources / PLUGIN / manifest_name
    bundled = _object(json.loads(manifest.read_bytes())).get("version")
    bundled_version = _version(bundled)
    if not isinstance(bundled, str) or bundled_version is None:
        raise ValueError("Invalid bundled Conflua plugin version")

    stage: Path | None = None
    codex_marketplace_healed = False
    try:
        installed = _installed_plugin(host)
    except RuntimeError:
        if host.name != "codex":
            raise
        stage = _codex_heal_missing_marketplace(host, resources, stage_root, executable, bundled)
        if stage is None:
            raise
        codex_marketplace_healed = True
        installed = _installed_plugin(host)

    enabled = None
    same_version_repair = False
    if installed is not None:
        installed_version = _version(installed.get("folderVersion", installed.get("version")))
        if installed_version is None:
            logger.warning("%s Conflua plugin has an unreadable version", host.name)
            return
        if installed_version > bundled_version:
            logger.info("%s Conflua plugin version already satisfies %s", host.name, bundled)
            return
        if installed_version == bundled_version:
            mcp_repair = codex_marketplace_healed or _needs_same_version_mcp_repair(
                host.name, installed, executable
            )
            content_repair = _needs_same_version_content_repair(host.name, installed, resources)
            if mcp_repair or content_repair:
                same_version_repair = True
                reason = "a stale MCP path" if mcp_repair else "updated bundled skills"
                logger.info(
                    "%s Conflua plugin version %s has %s; refreshing",
                    host.name,
                    bundled,
                    reason,
                )
            else:
                logger.info("%s Conflua plugin version already satisfies %s", host.name, bundled)
                logger.debug("Same-version MCP paths remain unchanged after moving the executable")
                return
        enabled = _installed_enabled(host.name, installed, host=host)

    if stage is None:
        stage = _stage(resources, stage_root, executable, bundled)
    if host.name == "codex":
        _codex_install(host, stage, enabled)
    elif host.name == "claude":
        _claude_install(
            host,
            stage,
            installed,
            same_version_repair=same_version_repair,
            enabled=enabled,
        )
    elif host.name == "grok":
        _grok_install(
            host,
            stage / PLUGIN,
            installed,
            same_version_repair=same_version_repair,
            enabled=enabled,
        )
    else:
        _agy_install(host, stage / PLUGIN, installed, enabled)

    refreshed = _installed_plugin(host)
    if host.name == "grok" and refreshed is not None:
        source = refreshed.get("source")
        if not isinstance(source, str) or Path(source).resolve() != stage / PLUGIN:
            raise RuntimeError("Grok did not confirm the staged Conflua plugin source")
    refreshed_enabled = (
        None
        if refreshed is None
        else (
            _grok_enabled(refreshed, host=host) if host.name == "grok" else refreshed.get("enabled")
        )
    )
    if (
        refreshed is None
        or refreshed.get("folderVersion", refreshed.get("version")) != bundled
        or (enabled is not None and refreshed_enabled is not enabled)
    ):
        raise RuntimeError("Host did not confirm the Conflua plugin version and enabled state")
    logger.info("%s Conflua plugin synchronized to %s", host.name, bundled)


def _sync_safely(
    host_name: Host,
    configured: Callable[[], tuple[str, str]],
    resources: Path,
    user_root: Path,
    executable: Path,
    *,
    host_timeout: float = HOST_TIMEOUT,
    command_timeout: float = COMMAND_TIMEOUT,
) -> None:
    try:
        path, proxy = configured()
        runtime = _HOST_TO_RUNTIME[host_name]
        resolved = resolve_agent_executable(runtime, path).resolved_path
        if resolved is None and path != host_name:
            resolved = resolve_agent_executable(runtime, host_name).resolved_path
        if resolved is None:
            logger.info("Skipping Conflua plugin synchronization for unavailable %s", host_name)
            return
        host = HostCli(
            host_name,
            resolved,
            user_root,
            https_proxy_overrides(proxy),
            monotonic() + host_timeout,
            command_timeout=command_timeout,
        )
        _sync_host(host, resources, user_root / "plugin-stage", executable)
    except Exception as error:
        logger.warning("%s Conflua plugin synchronization failed: %s", host_name, error)


def _configured_host(
    host_name: Host, config: AgentRuntimeConfigProvider
) -> Callable[[], tuple[str, str]]:
    if host_name == "codex":

        def codex() -> tuple[str, str]:
            runtime = config.codex_config()
            return runtime.command[0], runtime.https_proxy

        return codex
    if host_name == "agy":

        def agy() -> tuple[str, str]:
            runtime = config.antigravity_config()
            return runtime.command[0], runtime.https_proxy

        return agy
    if host_name == "grok":

        def grok() -> tuple[str, str]:
            runtime = config.grok_config()
            return runtime.command[0], runtime.https_proxy

        return grok

    def claude() -> tuple[str, str]:
        runtime = config.claude_config()
        return runtime.command[0], runtime.https_proxy

    return claude


def sync_host_plugin_async(
    runtime: AgentRuntime,
    config: AgentRuntimeConfigProvider,
    resources: Path,
    user_root: Path,
    *,
    host_timeout: float = HOST_TIMEOUT,
    command_timeout: float = COMMAND_TIMEOUT,
) -> bool:
    if not has_bundled_plugin(resources):
        logger.debug(
            "Skipping Conflua plugin synchronization; bundled plugin missing in %s", resources
        )
        return False
    host_name = _RUNTIME_TO_HOST[runtime]
    executable = Path(sys.executable).absolute()
    Thread(
        target=_sync_safely,
        args=(host_name, _configured_host(host_name, config), resources, user_root, executable),
        kwargs={"host_timeout": host_timeout, "command_timeout": command_timeout},
        name=f"conflua-plugin-sync-{host_name}",
        daemon=True,
    ).start()
    return True


def start_plugin_sync(
    config: AgentRuntimeConfigProvider,
    resources: Path,
    user_root: Path,
    *,
    host_timeout: float = HOST_TIMEOUT,
    command_timeout: float = COMMAND_TIMEOUT,
) -> None:
    if not has_bundled_plugin(resources):
        logger.debug(
            "Skipping Conflua plugin synchronization; bundled plugin missing in %s", resources
        )
        return
    executable = Path(sys.executable).absolute()
    hosts: tuple[Host, ...] = ("codex", "agy", "claude", "grok")
    for host_name in hosts:
        Thread(
            target=_sync_safely,
            args=(host_name, _configured_host(host_name, config), resources, user_root, executable),
            kwargs={"host_timeout": host_timeout, "command_timeout": command_timeout},
            name=f"conflua-plugin-sync-{host_name}",
            daemon=True,
        ).start()
