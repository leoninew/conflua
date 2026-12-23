from __future__ import annotations

import logging
import os
import re
import subprocess
import threading
import time
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path

from conflua.domain.rooms.errors import RoomInputError
from conflua.domain.rooms.repository import normalize_repository_url
from conflua.domain.rooms.rules import normalize_workspace_identity

logger = logging.getLogger(__name__)

DEFAULT_GIT_CONFIG_TIMEOUT_SECONDS = 2.0
DEFAULT_FS_PROBE_TIMEOUT_SECONDS = 0.5
DEFAULT_NEGATIVE_CACHE_TTL_SECONDS = 10.0
DEFAULT_BLOCKED_COOLDOWN_SECONDS = 30.0
DEFAULT_MAX_CONCURRENT_PROBES = 4
DEFAULT_MAX_CACHE_ENTRIES = 1024

_SECTION_PATTERN = re.compile(
    r'^\[(?P<section>[A-Za-z0-9.-]+)(?:\s+"(?P<subsection>(?:\\.|[^"\\])*)")?\s*\](?:\s*(?:[#;].*)?)?$'
)


@dataclass(frozen=True)
class _CacheEntry:
    tracked_files: tuple[tuple[str, int, int], ...]
    repository_key: str | None
    cached_at: float
    is_negative: bool


class _InflightProbe:
    __slots__ = ("completed", "done", "result", "timed_out")

    def __init__(self) -> None:
        self.done = threading.Event()
        self.result: str | None = None
        self.completed = False
        self.timed_out = False


def _unescape_git_string(raw: str) -> str:
    result: list[str] = []
    escaped = False
    for char in raw:
        if escaped:
            if char == "n":
                result.append("\n")
            elif char == "t":
                result.append("\t")
            elif char == "b":
                result.append("\b")
            else:
                result.append(char)
            escaped = False
        elif char == "\\":
            escaped = True
        else:
            result.append(char)
    if escaped:
        result.append("\\")
    return "".join(result)


def _parse_git_config_value(raw: str) -> str:
    value = raw.strip()
    if not value:
        return ""
    output: list[str] = []
    in_quotes = False
    escaped = False
    for char in value:
        if escaped:
            if char == "n":
                output.append("\n")
            elif char == "t":
                output.append("\t")
            elif char == "b":
                output.append("\b")
            else:
                output.append(char)
            escaped = False
            continue
        if char == "\\" and in_quotes:
            escaped = True
            continue
        if char == '"':
            in_quotes = not in_quotes
            continue
        if not in_quotes and char in {"#", ";"}:
            break
        output.append(char)
    return "".join(output).strip()


def _parse_git_config_remotes(text: str) -> tuple[dict[str, list[str]], bool]:
    remotes: dict[str, list[str]] = {}
    current_remote: str | None = None
    has_includes = False

    for raw_line in text.splitlines():
        line = raw_line.strip()
        if not line or line.startswith(("#", ";")):
            continue
        if line.startswith("["):
            match = _SECTION_PATTERN.fullmatch(line)
            if match is None:
                current_remote = None
                continue
            section = match.group("section").lower()
            subsection = match.group("subsection")
            if section == "remote" and subsection is not None:
                current_remote = _unescape_git_string(subsection)
            else:
                if section in {"include", "includeif"}:
                    has_includes = True
                current_remote = None
            continue
        if current_remote is None or "=" not in line:
            continue
        key, _, raw_value = line.partition("=")
        if key.strip().lower() != "url":
            continue
        url = _parse_git_config_value(raw_value)
        if url:
            remotes.setdefault(current_remote, []).append(url)

    return remotes, has_includes


def _select_repository_key(remotes: Mapping[str, Sequence[str]]) -> str | None:
    origin_urls = remotes.get("origin")
    if origin_urls:
        for url in origin_urls:
            normalized = normalize_repository_url(url)
            if normalized is not None:
                return normalized
    for remote_name in sorted(name for name in remotes if name != "origin"):
        for url in remotes[remote_name]:
            normalized = normalize_repository_url(url)
            if normalized is not None:
                return normalized
    return None


def _stat_file(path: Path) -> tuple[str, int, int] | None:
    try:
        stat = os.stat(path)
    except OSError:
        return None
    return (str(path), stat.st_mtime_ns, stat.st_size)


def _find_dot_git(start: Path) -> Path | None:
    try:
        if not start.is_dir():
            return None
        resolved = start.resolve()
    except OSError:
        return None
    for candidate_root in (resolved, *resolved.parents):
        dot_git = candidate_root / ".git"
        try:
            if dot_git.exists():
                return dot_git
        except OSError:
            return None
    return None


def _resolve_common_dir(git_dir: Path) -> Path:
    commondir_file = git_dir / "commondir"
    try:
        if commondir_file.is_file():
            raw = commondir_file.read_text(encoding="utf-8", errors="replace")
            for line in raw.splitlines():
                stripped = line.strip()
                if stripped:
                    return (git_dir / stripped).resolve()
    except OSError:
        return git_dir
    return git_dir


def _resolve_git_config_files(dot_git: Path) -> tuple[list[Path], list[Path]]:
    """Return ``(tracked_files, config_files)`` for a ``.git`` directory or worktree pointer."""
    tracked: list[Path] = []
    configs: list[Path] = []
    try:
        if dot_git.is_dir():
            git_dir = dot_git
        elif dot_git.is_file():
            tracked.append(dot_git)
            raw = dot_git.read_text(encoding="utf-8", errors="replace")
            gitdir_value: str | None = None
            for line in raw.splitlines():
                stripped = line.strip()
                if stripped.lower().startswith("gitdir:"):
                    gitdir_value = stripped[len("gitdir:") :].strip()
                    break
            if not gitdir_value:
                return tracked, configs
            git_dir = (dot_git.parent / gitdir_value).resolve()
        else:
            return tracked, configs

        common_dir = _resolve_common_dir(git_dir)
        common_config = common_dir / "config"
        if common_config.is_file():
            tracked.append(common_config)
            configs.append(common_config)
        if git_dir != common_dir:
            worktree_config = git_dir / "config.worktree"
            if worktree_config.is_file():
                tracked.append(worktree_config)
                configs.append(worktree_config)
    except OSError:
        return tracked, configs
    return tracked, configs


def _workspace_cache_key(workspace_path: str) -> str:
    try:
        return normalize_workspace_identity(workspace_path)
    except RoomInputError:
        return workspace_path.strip()


class GitRepositoryResolver:
    """Resolve and cache normalized Git repository keys for workspace directories."""

    def __init__(
        self,
        *,
        timeout_seconds: float = DEFAULT_GIT_CONFIG_TIMEOUT_SECONDS,
        fs_timeout_seconds: float | None = None,
        negative_ttl_seconds: float = DEFAULT_NEGATIVE_CACHE_TTL_SECONDS,
        blocked_cooldown_seconds: float = DEFAULT_BLOCKED_COOLDOWN_SECONDS,
        max_workers: int = DEFAULT_MAX_CONCURRENT_PROBES,
        max_entries: int = DEFAULT_MAX_CACHE_ENTRIES,
        monotonic_fn: Callable[[], float] = time.monotonic,
    ) -> None:
        self._timeout_seconds = min(max(0.1, timeout_seconds), DEFAULT_GIT_CONFIG_TIMEOUT_SECONDS)
        if fs_timeout_seconds is None:
            self._fs_timeout_seconds = min(DEFAULT_FS_PROBE_TIMEOUT_SECONDS, self._timeout_seconds)
        else:
            self._fs_timeout_seconds = max(0.01, fs_timeout_seconds)
        self._negative_ttl_seconds = max(0.0, negative_ttl_seconds)
        self._blocked_cooldown_seconds = max(0.0, blocked_cooldown_seconds)
        self._max_workers = max(1, max_workers)
        self._max_entries = max(1, max_entries)
        self._monotonic = monotonic_fn
        self._lock = threading.Lock()
        self._cache: dict[str, _CacheEntry] = {}
        self._inflight: dict[str, _InflightProbe] = {}
        self._blocked_until: dict[str, float] = {}
        self._logged_blocked: set[str] = set()
        self._active_probes = 0
        self._generation = 0

    def clear(self) -> None:
        with self._lock:
            self._generation += 1
            self._cache.clear()
            self._blocked_until.clear()
            self._logged_blocked.clear()

    def _store_cached(self, cache_key: str, entry: _CacheEntry, *, generation: int) -> None:
        with self._lock:
            if generation != self._generation:
                return
            if cache_key not in self._cache and len(self._cache) >= self._max_entries:
                oldest_key = next(iter(self._cache))
                self._cache.pop(oldest_key, None)
            self._cache[cache_key] = entry

    def _resolve_via_git_cli(self, workspace: Path) -> str | None:
        try:
            result = subprocess.run(
                ["git", "-C", str(workspace), "config", "--get-regexp", r"^remote\..*\.url$"],
                stdin=subprocess.DEVNULL,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=self._timeout_seconds,
                check=False,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
        except (OSError, subprocess.TimeoutExpired):
            return None
        if result.returncode != 0 or not result.stdout:
            return None
        remotes: dict[str, list[str]] = {}
        for raw_line in result.stdout.splitlines():
            key, sep, value = raw_line.strip().partition(" ")
            if not sep or not key.startswith("remote.") or not key.endswith(".url"):
                continue
            remote_name = key[len("remote.") : -len(".url")]
            if remote_name and value.strip():
                remotes.setdefault(remote_name, []).append(value.strip())
        return _select_repository_key(remotes)

    def _probe_workspace(
        self,
        cache_key: str,
        workspace_path: str,
        cached_entry: _CacheEntry | None,
        *,
        generation: int,
    ) -> str | None:
        if cached_entry is not None and not cached_entry.is_negative:
            unchanged = True
            for file_path, expected_mtime_ns, expected_size in cached_entry.tracked_files:
                try:
                    stat = os.stat(file_path)
                except OSError:
                    unchanged = False
                    break
                if stat.st_mtime_ns != expected_mtime_ns or stat.st_size != expected_size:
                    unchanged = False
                    break
            if unchanged:
                return cached_entry.repository_key

        now = self._monotonic()
        workspace = Path(workspace_path)
        dot_git = _find_dot_git(workspace)
        if dot_git is None:
            self._store_cached(
                cache_key,
                _CacheEntry(
                    tracked_files=(),
                    repository_key=None,
                    cached_at=now,
                    is_negative=True,
                ),
                generation=generation,
            )
            return None

        tracked_paths, config_paths = _resolve_git_config_files(dot_git)
        tracked_stats: list[tuple[str, int, int]] = []
        for tracked_path in tracked_paths:
            file_stat = _stat_file(tracked_path)
            if file_stat is not None:
                tracked_stats.append(file_stat)

        remotes: dict[str, list[str]] = {}
        has_includes = False
        read_error = False
        for config_path in config_paths:
            try:
                content = config_path.read_text(encoding="utf-8", errors="replace")
            except OSError:
                read_error = True
                continue
            parsed_remotes, file_has_includes = _parse_git_config_remotes(content)
            if file_has_includes:
                has_includes = True
            for name, urls in parsed_remotes.items():
                remotes.setdefault(name, []).extend(urls)

        repository_key = _select_repository_key(remotes)
        should_fallback = (
            not config_paths or read_error or (has_includes and "origin" not in remotes)
        )
        if should_fallback:
            cli_key = self._resolve_via_git_cli(workspace)
            if cli_key is not None:
                repository_key = cli_key

        entry = _CacheEntry(
            tracked_files=tuple(tracked_stats),
            repository_key=repository_key,
            cached_at=now,
            is_negative=not tracked_stats,
        )
        self._store_cached(cache_key, entry, generation=generation)
        return repository_key

    def _run_probe(
        self,
        cache_key: str,
        workspace_path: str,
        cached_entry: _CacheEntry | None,
        stale_value: str | None,
        generation: int,
        probe: _InflightProbe,
    ) -> None:
        resolved = stale_value
        succeeded = False
        try:
            resolved = self._probe_workspace(
                cache_key,
                workspace_path,
                cached_entry,
                generation=generation,
            )
            succeeded = True
        except Exception:
            logger.warning(
                "Git repository probe failed unexpectedly; returning degraded value (workspace=%s)",
                workspace_path,
                exc_info=True,
            )
        finally:
            with self._lock:
                probe.result = resolved
                probe.completed = True
                if succeeded:
                    self._blocked_until.pop(cache_key, None)
                    self._logged_blocked.discard(cache_key)
                if self._inflight.get(cache_key) is probe:
                    self._inflight.pop(cache_key, None)
                self._active_probes = max(0, self._active_probes - 1)
                probe.done.set()

    def resolve(self, workspace_path: str) -> str | None:
        if not workspace_path or not workspace_path.strip():
            return None
        cache_key = _workspace_cache_key(workspace_path)
        worker: threading.Thread | None = None
        should_log_saturated = False

        with self._lock:
            entry = self._cache.get(cache_key)
            stale_value = (
                entry.repository_key if entry is not None and not entry.is_negative else None
            )
            now = self._monotonic()
            if (
                entry is not None
                and entry.is_negative
                and (now - entry.cached_at) < self._negative_ttl_seconds
            ):
                return entry.repository_key

            blocked_until = self._blocked_until.get(cache_key)
            if blocked_until is not None and now < blocked_until:
                return stale_value

            existing_probe = self._inflight.get(cache_key)
            if existing_probe is not None:
                if existing_probe.timed_out:
                    self._blocked_until[cache_key] = now + self._blocked_cooldown_seconds
                    return stale_value
                probe = existing_probe
            elif self._active_probes >= self._max_workers:
                if cache_key not in self._logged_blocked:
                    self._logged_blocked.add(cache_key)
                    should_log_saturated = True
                probe = None
            else:
                probe = _InflightProbe()
                generation = self._generation
                self._inflight[cache_key] = probe
                self._active_probes += 1
                worker = threading.Thread(
                    target=self._run_probe,
                    args=(cache_key, workspace_path, entry, stale_value, generation, probe),
                    name="conflua-git-probe",
                    daemon=True,
                )

        if probe is None:
            if should_log_saturated:
                logger.warning(
                    "Git repository probe skipped because background probe pool is saturated "
                    "(max_workers=%d, workspace=%s)",
                    self._max_workers,
                    workspace_path,
                )
            return stale_value

        if worker is not None:
            try:
                worker.start()
            except RuntimeError:
                with self._lock:
                    if self._inflight.get(cache_key) is probe:
                        self._inflight.pop(cache_key, None)
                    self._active_probes = max(0, self._active_probes - 1)
                    probe.result = stale_value
                    probe.completed = True
                    probe.done.set()
                logger.warning(
                    "Failed to start Git repository probe thread (workspace=%s)",
                    workspace_path,
                    exc_info=True,
                )
                return stale_value

        if probe.done.wait(timeout=self._fs_timeout_seconds):
            return probe.result

        should_log_timeout = False
        with self._lock:
            probe.timed_out = True
            self._blocked_until[cache_key] = self._monotonic() + self._blocked_cooldown_seconds
            if cache_key not in self._logged_blocked:
                self._logged_blocked.add(cache_key)
                should_log_timeout = True
        if should_log_timeout:
            logger.warning(
                "Git repository probe timed out after %.2fs; returning degraded value "
                "(workspace=%s). Check slow storage or macOS folder permissions.",
                self._fs_timeout_seconds,
                workspace_path,
            )
        return stale_value
