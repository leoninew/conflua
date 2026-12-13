from __future__ import annotations

import json
import logging
import re
import shutil
import subprocess
import sys
from collections.abc import Callable
from dataclasses import dataclass
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Thread
from time import monotonic
from typing import Any, Literal

from conflua.application.runtimes.ports import AgentRuntimeConfigProvider
from conflua.infrastructure.claude.protocol import resolve_claude_command
from conflua.infrastructure.codex.rpc import resolve_codex_command, write_codex_config
from conflua.infrastructure.runtimes.hosted import resolve_frozen_cli_executable
from conflua.infrastructure.runtimes.network import child_environment, https_proxy_overrides
from conflua.resources import (
    AGY_PLUGIN_MANIFEST,
    CLAUDE_MARKETPLACE_FILE,
    CLAUDE_PLUGIN_MANIFEST,
    CODEX_PLUGIN_MANIFEST,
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
VERSION_PATTERN = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")

type Host = Literal["codex", "agy", "claude", "grok"]
HOST_MANIFESTS: dict[Host, str] = {
    "codex": CODEX_PLUGIN_MANIFEST,
    "agy": AGY_PLUGIN_MANIFEST,
    "claude": CLAUDE_PLUGIN_MANIFEST,
    "grok": CLAUDE_PLUGIN_MANIFEST,
}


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
        completed = subprocess.run(
            self.command(*args),
            cwd=self.cwd,
            env=child_environment(self.env),
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=self.timeout(reserve=reserve),
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        if completed.returncode:
            raise RuntimeError(f"{' '.join(args[:3])} exited with status {completed.returncode}")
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


def _stage(resources: Path, stage_root: Path, executable: Path, version: str) -> Path:
    executable = resolve_frozen_cli_executable(executable.absolute())
    location = sha256(str(executable).encode("utf-8")).hexdigest()[:24]
    target = stage_root / f"{version}-{location}-v4"
    stage_root.mkdir(parents=True, exist_ok=True)
    if target.is_dir():
        _check_marketplace(target)
        validate_conflua_marketplace(target, claude=True)
        return target

    with TemporaryDirectory(dir=stage_root) as temporary:
        stage = Path(temporary) / "marketplace"
        plugin = stage / PLUGIN
        shutil.copytree(resources / PLUGIN, plugin)
        for relative_mcp in CONFLUA_PLUGIN_MCP_FILES:
            config_file = plugin / relative_mcp
            config = _object(json.loads(config_file.read_bytes()))
            server = _object(_object(config.get("mcpServers")).get("conflua"))
            server["command"] = str(executable)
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
        root = registration.get("root")
        if not isinstance(root, str) or not Path(root).is_absolute():
            raise ValueError("Codex reported an invalid local marketplace root")
        old_stage = Path(root).resolve()
        if old_stage != stage:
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


def _claude_install(host: HostCli, stage: Path, installed: dict[str, Any] | None) -> None:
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
    host.run("plugin", "install" if installed is None else "update", SELECTOR, "--scope", "user")


def _grok_install(host: HostCli, plugin: Path, installed: dict[str, Any] | None) -> None:
    host.run("plugin", "validate", str(plugin))
    if installed is not None:
        source = installed.get("source")
        if not isinstance(source, str) or not Path(source).is_absolute():
            raise ValueError("Grok reported an unexpected Conflua plugin source")
        if Path(source).resolve() == plugin:
            host.run("plugin", "update", "conflua")
            return
        host.run("plugin", "uninstall", "conflua", "--confirm", "--keep-data")
    host.run("plugin", "install", str(plugin), "--trust")


def _sync_host(host: HostCli, resources: Path, stage_root: Path, executable: Path) -> None:
    installed = _installed_plugin(host)
    manifest_name = HOST_MANIFESTS[host.name]
    manifest = resources / PLUGIN / manifest_name
    bundled = _object(json.loads(manifest.read_bytes())).get("version")
    bundled_version = _version(bundled)
    if not isinstance(bundled, str) or bundled_version is None:
        raise ValueError("Invalid bundled Conflua plugin version")
    enabled = None
    if installed is not None:
        installed_version = _version(installed.get("folderVersion", installed.get("version")))
        if installed_version is None:
            logger.warning("%s Conflua plugin has an unreadable version", host.name)
            return
        if installed_version >= bundled_version:
            logger.info("%s Conflua plugin version already satisfies %s", host.name, bundled)
            if installed_version == bundled_version:
                logger.debug("Same-version MCP paths remain unchanged after moving the executable")
            return
        if host.name != "grok":
            enabled = installed.get("enabled")
            if not isinstance(enabled, bool):
                raise ValueError("Host did not report the Conflua plugin's enabled state")

    stage = _stage(resources, stage_root, executable, bundled)
    if host.name == "codex":
        _codex_install(host, stage, enabled)
    elif host.name == "claude":
        _claude_install(host, stage, installed)
    elif host.name == "grok":
        _grok_install(host, stage / PLUGIN, installed)
    else:
        plugin = stage / PLUGIN
        host.run("plugin", "validate", str(plugin))
        host.run("plugin", "install", str(plugin))
        if enabled is not None:
            refreshed = _installed_plugin(host)
            if refreshed is not None and refreshed.get("enabled") is not enabled:
                host.run("plugin", "enable" if enabled else "disable", "conflua")

    refreshed = _installed_plugin(host)
    if host.name == "grok" and refreshed is not None:
        source = refreshed.get("source")
        if not isinstance(source, str) or Path(source).resolve() != stage / PLUGIN:
            raise RuntimeError("Grok did not confirm the staged Conflua plugin source")
    if (
        refreshed is None
        or refreshed.get("folderVersion", refreshed.get("version")) != bundled
        or (enabled is not None and refreshed.get("enabled") is not enabled)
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
        resolved = shutil.which(path) or shutil.which(host_name)
        if resolved is None and host_name in {"claude", "grok"}:
            binary_dir = ".local/bin" if host_name == "claude" else ".grok/bin"
            resolved = shutil.which(str(Path.home() / binary_dir / host_name))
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


def start_plugin_sync(
    config: AgentRuntimeConfigProvider,
    resources: Path,
    user_root: Path,
    *,
    host_timeout: float = HOST_TIMEOUT,
    command_timeout: float = COMMAND_TIMEOUT,
) -> None:
    def codex() -> tuple[str, str]:
        runtime = config.codex_config()
        return runtime.command[0], runtime.https_proxy

    def agy() -> tuple[str, str]:
        runtime = config.antigravity_config()
        return runtime.command[0], runtime.https_proxy

    def grok() -> tuple[str, str]:
        runtime = config.grok_config()
        return runtime.command[0], runtime.https_proxy

    def claude() -> tuple[str, str]:
        runtime = config.claude_config()
        return runtime.command[0], runtime.https_proxy

    executable = Path(sys.executable).absolute()
    workers: tuple[tuple[Host, Callable[[], tuple[str, str]]], ...] = (
        ("codex", codex),
        ("agy", agy),
        ("claude", claude),
        ("grok", grok),
    )
    for host_name, configured in workers:
        Thread(
            target=_sync_safely,
            args=(host_name, configured, resources, user_root, executable),
            kwargs={"host_timeout": host_timeout, "command_timeout": command_timeout},
            name=f"conflua-plugin-sync-{host_name}",
            daemon=True,
        ).start()
