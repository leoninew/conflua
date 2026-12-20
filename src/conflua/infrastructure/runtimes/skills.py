from __future__ import annotations

import hashlib
import json
import os
import re
import tomllib
from collections.abc import Iterable, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Literal

import yaml

from conflua.application.dto.capabilities import SkillCatalog, SkillOption
from conflua.domain.rooms.models import AgentRuntime
from conflua.resources import CONFLUA_PLUGIN_DIR, CONFLUA_PLUGIN_MANIFESTS, resource_root

_MAX_SKILL_READ_BYTES = 128 * 1024
_FRONTMATTER_RE = re.compile(r"^---\s*\r?\n(.*?)\r?\n---(?:\s*$|\r?\n)", re.DOTALL)
_FALLBACK_NAME_RE = re.compile(r"^name:\s*['\"]?([^'\"\r\n#]+)", re.MULTILINE)
_FALLBACK_DESC_RE = re.compile(r"^description:\s*['\"]?([^\r\n]+)", re.MULTILINE)
_FALLBACK_VERSION_RE = re.compile(r"^version:\s*['\"]?([^'\"\r\n#]+)", re.MULTILINE)
_FALLBACK_DISABLE_SLASH_RE = re.compile(
    r"^disable-slash-command:\s*true\b", re.MULTILINE | re.IGNORECASE
)
_SEMVER_RE = re.compile(
    r"^v?(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?"
    r"(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$"
)

_ALL_RUNTIMES: tuple[AgentRuntime, ...] = ("antigravity", "codex", "claude", "grok")
_WORKSPACE_RUNTIME_DIRS: dict[AgentRuntime, tuple[str, ...]] = {
    "codex": (".codex", "skills"),
    "claude": (".claude", "skills"),
    "grok": (".grok", "skills"),
    "antigravity": (".gemini", "skills"),
}


@dataclass(frozen=True, order=True)
class SemanticVersion:
    major: int
    minor: int
    patch: int
    is_release: int
    prerelease: tuple[tuple[int, int, str], ...] = ()


@dataclass(frozen=True)
class DiscoveredSkill:
    option: SkillOption
    version_raw: str | None = None
    mtime: float | None = None
    is_bundled: bool = False


def parse_semver(version_raw: str | None) -> SemanticVersion | None:
    """Parse a strict SemVer string into a comparable version; return None when non-semver."""
    if not isinstance(version_raw, str):
        return None
    cleaned = version_raw.strip()
    if not cleaned:
        return None
    match = _SEMVER_RE.fullmatch(cleaned)
    if match is None:
        return None
    major, minor, patch = int(match.group(1)), int(match.group(2)), int(match.group(3))
    raw_pre = match.group(4)
    if raw_pre is None:
        return SemanticVersion(major=major, minor=minor, patch=patch, is_release=1)
    tokens: list[tuple[int, int, str]] = []
    for part in raw_pre.split("."):
        if part.isdigit():
            if len(part) > 1 and part.startswith("0"):
                return None
            tokens.append((0, int(part), ""))
        else:
            tokens.append((1, 0, part))
    return SemanticVersion(
        major=major,
        minor=minor,
        patch=patch,
        is_release=0,
        prerelease=tuple(tokens),
    )


def is_newer(candidate: DiscoveredSkill, current: DiscoveredSkill) -> bool:
    """Return True when ``candidate`` should replace ``current`` for the same skill name."""
    if candidate.option.enabled != current.option.enabled:
        return candidate.option.enabled
    cand_ver = parse_semver(candidate.version_raw)
    curr_ver = parse_semver(current.version_raw)
    if cand_ver is not None and curr_ver is not None and cand_ver != curr_ver:
        return cand_ver > curr_ver
    if candidate.mtime is not None and current.mtime is not None:
        if candidate.mtime != current.mtime:
            return candidate.mtime > current.mtime
    elif candidate.mtime is not None and current.mtime is None:
        return True
    elif candidate.mtime is None and current.mtime is not None:
        return False
    cand_is_repo = candidate.option.scope == "repo"
    curr_is_repo = current.option.scope == "repo"
    if cand_is_repo != curr_is_repo:
        return cand_is_repo
    return False


def filter_live_skill_aliases(
    live_skills: Sequence[DiscoveredSkill],
    disk_skills: Sequence[DiscoveredSkill],
) -> list[DiscoveredSkill]:
    """Drop bare live skill names that alias a disk plugin skill without a standalone match."""
    standalone_names = {
        item.option.name.casefold() for item in disk_skills if ":" not in item.option.name
    }
    plugin_bare_names = {
        item.option.name.split(":", 1)[1].casefold()
        for item in disk_skills
        if item.option.source == "plugin" and ":" in item.option.name
    }
    filtered: list[DiscoveredSkill] = []
    for candidate in live_skills:
        name = candidate.option.name
        if ":" not in name:
            bare = name.casefold()
            if bare not in standalone_names and bare in plugin_bare_names:
                continue
        filtered.append(candidate)
    return filtered


def deduplicate_discovered_skills(
    candidates: Iterable[DiscoveredSkill],
) -> dict[str, DiscoveredSkill]:
    """Keep a single freshest entry per ``name.casefold()`` across repo and global scopes."""
    selected: dict[str, DiscoveredSkill] = {}
    for candidate in candidates:
        key = candidate.option.name.casefold()
        current = selected.get(key)
        if current is None or is_newer(candidate, current):
            selected[key] = candidate
    return selected


def sort_skill_options(skills: Iterable[SkillOption]) -> list[SkillOption]:
    """Order skills with ``repo`` entries strictly before global entries, then by name."""
    return sorted(
        skills,
        key=lambda skill: (0 if skill.scope == "repo" else 1, skill.name.casefold()),
    )


def _collapse_whitespace(text: str) -> str:
    return " ".join(text.split())


def _normalize_version_value(raw: object) -> str | None:
    if isinstance(raw, bool) or raw is None:
        return None
    if isinstance(raw, str):
        cleaned = raw.strip()
        return cleaned or None
    if isinstance(raw, (int, float)):
        return str(raw)
    return None


def _parse_frontmatter(skill_md: Path) -> tuple[str | None, str, str | None, bool]:
    try:
        with skill_md.open("rb") as handle:
            raw = handle.read(_MAX_SKILL_READ_BYTES)
    except OSError:
        return None, "", None, False
    text = raw.decode("utf-8-sig", errors="replace")
    match = _FRONTMATTER_RE.match(text)
    if match is None:
        return None, "", None, False
    block = match.group(1)
    try:
        parsed = yaml.safe_load(block)
    except yaml.YAMLError:
        parsed = None
    if isinstance(parsed, dict):
        raw_name = parsed.get("name")
        raw_desc = parsed.get("description")
        raw_ver = parsed.get("version")
        if raw_ver is None and isinstance(parsed.get("metadata"), dict):
            raw_ver = parsed["metadata"].get("version")
        disable_slash = parsed.get("disable-slash-command") is True
        name = raw_name.strip() if isinstance(raw_name, str) and raw_name.strip() else None
        description = _collapse_whitespace(raw_desc) if isinstance(raw_desc, str) else ""
        return name, description, _normalize_version_value(raw_ver), disable_slash
    name_match = _FALLBACK_NAME_RE.search(block)
    desc_match = _FALLBACK_DESC_RE.search(block)
    ver_match = _FALLBACK_VERSION_RE.search(block)
    disable_slash = _FALLBACK_DISABLE_SLASH_RE.search(block) is not None
    name = name_match.group(1).strip() if name_match and name_match.group(1).strip() else None
    raw_desc_text = desc_match.group(1).strip().strip("'\"") if desc_match else ""
    description = (
        "" if raw_desc_text in {"|", ">", "|-", ">-"} else _collapse_whitespace(raw_desc_text)
    )
    version = ver_match.group(1).strip() if ver_match and ver_match.group(1).strip() else None
    return name, description, version, disable_slash


def _read_json_dict(path: Path) -> dict[str, Any]:
    try:
        if not path.is_file():
            return {}
        loaded = json.loads(path.read_bytes().decode("utf-8-sig", errors="replace"))
    except (OSError, ValueError):
        return {}
    return loaded if isinstance(loaded, dict) else {}


def _read_toml_dict(path: Path) -> dict[str, Any]:
    try:
        if not path.is_file():
            return {}
        loaded = tomllib.loads(path.read_text(encoding="utf-8", errors="replace"))
    except (OSError, tomllib.TOMLDecodeError):
        return {}
    return loaded if isinstance(loaded, dict) else {}


def _safe_subdirs(directory: Path) -> list[Path]:
    try:
        if not directory.is_dir():
            return []
        entries = sorted(directory.iterdir(), key=lambda p: p.name.casefold())
    except OSError:
        return []
    result: list[Path] = []
    for entry in entries:
        try:
            if entry.is_dir():
                result.append(entry)
        except OSError:
            continue
    return result


def _safe_mtime(path: Path) -> float | None:
    try:
        return path.stat().st_mtime
    except OSError:
        return None


def _make_skill_option(
    skill_md: Path,
    *,
    name: str,
    description: str,
    scope: Literal["user", "repo", "system", "admin"],
    source: Literal["plugin", "user", "repo", "system", "admin"],
    plugin_id: str | None,
) -> SkillOption:
    identity = json.dumps(
        ["local", scope, source, plugin_id, name, str(skill_md)], ensure_ascii=False
    )
    return SkillOption(
        id="skill-" + hashlib.sha256(identity.encode("utf-8")).hexdigest(),
        name=name,
        display_name=name,
        description=description,
        scope=scope,
        source=source,
        plugin_id=plugin_id,
        enabled=True,
    )


def _scan_skills_dir(
    skills_dir: Path,
    *,
    scope: Literal["user", "repo", "system", "admin"],
    source: Literal["plugin", "user", "repo", "system", "admin"],
    plugin_name: str | None = None,
    plugin_id: str | None = None,
    plugin_version: str | None = None,
    is_bundled: bool = False,
) -> list[DiscoveredSkill]:
    discovered: list[DiscoveredSkill] = []
    for child in _safe_subdirs(skills_dir):
        if child.name.startswith(".") or child.name == "__pycache__":
            continue
        skill_md = child / "SKILL.md"
        try:
            if not skill_md.is_file():
                continue
        except OSError:
            continue
        fm_name, description, fm_version, disable_slash = _parse_frontmatter(skill_md)
        if disable_slash:
            continue
        base_name = fm_name or child.name
        if not base_name:
            continue
        if plugin_name and not base_name.startswith(f"{plugin_name}:"):
            qualified_name = f"{plugin_name}:{base_name}"
        else:
            qualified_name = base_name
        option = _make_skill_option(
            skill_md,
            name=qualified_name,
            description=description,
            scope=scope,
            source=source,
            plugin_id=plugin_id,
        )
        discovered.append(
            DiscoveredSkill(
                option=option,
                version_raw=fm_version or plugin_version,
                mtime=_safe_mtime(skill_md),
                is_bundled=is_bundled,
            )
        )
    return discovered


def _client_homes(home: Path | None) -> tuple[Path, dict[AgentRuntime, Path]]:
    if home is not None:
        return home, {
            "codex": home / ".codex",
            "claude": home / ".claude",
            "grok": home / ".grok",
            "antigravity": home / ".gemini" / "config",
        }
    base = Path.home()
    codex_env = os.environ.get("CODEX_HOME", "").strip()
    claude_env = os.environ.get("CLAUDE_CONFIG_DIR", "").strip()
    grok_env = os.environ.get("GROK_HOME", "").strip()
    agy_env = (
        os.environ.get("AGY_CONFIG_DIR", "").strip()
        or os.environ.get("GEMINI_CONFIG_DIR", "").strip()
    )
    return base, {
        "codex": Path(codex_env).expanduser() if codex_env else base / ".codex",
        "claude": Path(claude_env).expanduser() if claude_env else base / ".claude",
        "grok": Path(grok_env).expanduser() if grok_env else base / ".grok",
        "antigravity": Path(agy_env).expanduser() if agy_env else base / ".gemini" / "config",
    }


def _plugin_manifest_info(
    plugin_dir: Path, candidates: Sequence[Path], *, default_name: str | None = None
) -> tuple[str, str | None]:
    found_name: str | None = None
    found_version: str | None = None
    for rel in candidates:
        manifest = _read_json_dict(plugin_dir / rel)
        if not manifest:
            continue
        if found_name is None:
            raw_name = manifest.get("name")
            if isinstance(raw_name, str) and raw_name.strip():
                found_name = raw_name.strip()
        if found_version is None:
            found_version = _normalize_version_value(manifest.get("version"))
        if found_name is not None and found_version is not None:
            break
    return found_name or default_name or plugin_dir.name, found_version


def _pick_newest_version_dir(version_dirs: Sequence[Path]) -> Path:
    best = version_dirs[0]
    best_ver = parse_semver(best.name)
    best_mtime = _safe_mtime(best)
    for candidate in version_dirs[1:]:
        cand_ver = parse_semver(candidate.name)
        cand_mtime = _safe_mtime(candidate)
        if cand_ver is not None and best_ver is not None and cand_ver != best_ver:
            replace = cand_ver > best_ver
        elif cand_mtime is not None and best_mtime is not None and cand_mtime != best_mtime:
            replace = cand_mtime > best_mtime
        elif cand_mtime is not None and best_mtime is None:
            replace = True
        elif cand_mtime is None and best_mtime is not None:
            replace = False
        else:
            replace = candidate.name > best.name
        if replace:
            best = candidate
            best_ver = cand_ver
            best_mtime = cand_mtime
    return best


def _scan_antigravity_plugins(agy_home: Path) -> list[DiscoveredSkill]:
    config = _read_json_dict(agy_home / "config.json")
    raw_plugins = config.get("plugins")
    config_plugins = raw_plugins if isinstance(raw_plugins, dict) else {}
    discovered: list[DiscoveredSkill] = []
    for plugin_dir in _safe_subdirs(agy_home / "plugins"):
        if plugin_dir.name.startswith("."):
            continue
        plugin_name, plugin_version = _plugin_manifest_info(
            plugin_dir,
            (Path(".antigravity-plugin") / "plugin.json", Path("plugin.json")),
        )
        disabled = False
        for key in (plugin_name, plugin_dir.name):
            entry = config_plugins.get(key)
            if isinstance(entry, dict) and entry.get("enabled") is False:
                disabled = True
                break
        if disabled:
            continue
        discovered.extend(
            _scan_skills_dir(
                plugin_dir / "skills",
                scope="user",
                source="plugin",
                plugin_name=plugin_name,
                plugin_id=plugin_name,
                plugin_version=plugin_version,
            )
        )
    return discovered


def _scan_codex_plugins(codex_home: Path) -> list[DiscoveredSkill]:
    config = _read_toml_dict(codex_home / "config.toml")
    raw_plugins = config.get("plugins")
    plugins_table = raw_plugins if isinstance(raw_plugins, dict) else None
    discovered: list[DiscoveredSkill] = []
    cache_root = codex_home / "plugins" / "cache"
    for mp_dir in _safe_subdirs(cache_root):
        if mp_dir.name.startswith("."):
            continue
        for plugin_dir in _safe_subdirs(mp_dir):
            if plugin_dir.name.startswith("."):
                continue
            plugin_key = f"{plugin_dir.name}@{mp_dir.name}"
            if plugins_table is not None:
                entry = plugins_table.get(plugin_key)
                if not isinstance(entry, dict) or entry.get("enabled") is False:
                    continue
            version_dirs = [d for d in _safe_subdirs(plugin_dir) if not d.name.startswith(".")]
            if not version_dirs:
                continue
            active_dir = _pick_newest_version_dir(version_dirs)
            plugin_name, manifest_version = _plugin_manifest_info(
                active_dir,
                (
                    Path(".codex-plugin") / "plugin.json",
                    Path(".claude-plugin") / "plugin.json",
                ),
                default_name=plugin_dir.name,
            )
            discovered.extend(
                _scan_skills_dir(
                    active_dir / "skills",
                    scope="user",
                    source="plugin",
                    plugin_name=plugin_name,
                    plugin_id=plugin_key,
                    plugin_version=manifest_version or active_dir.name,
                )
            )
    return discovered


def _scan_claude_plugins(claude_home: Path) -> list[DiscoveredSkill]:
    installed = _read_json_dict(claude_home / "plugins" / "installed_plugins.json")
    raw_plugins = installed.get("plugins")
    if not isinstance(raw_plugins, dict):
        return []
    settings = _read_json_dict(claude_home / "settings.json")
    raw_enabled = settings.get("enabledPlugins")
    enabled_plugins = raw_enabled if isinstance(raw_enabled, dict) else {}
    discovered: list[DiscoveredSkill] = []
    for plugin_key in sorted(raw_plugins):
        if not isinstance(plugin_key, str) or enabled_plugins.get(plugin_key) is False:
            continue
        entries = raw_plugins[plugin_key]
        if not isinstance(entries, list):
            continue
        install_dir: Path | None = None
        entry_version: str | None = None
        for entry in reversed(entries):
            if not isinstance(entry, dict):
                continue
            raw_path = entry.get("installPath")
            if not isinstance(raw_path, str) or not raw_path.strip():
                continue
            candidate = Path(raw_path)
            try:
                if candidate.is_dir():
                    install_dir = candidate
                    entry_version = _normalize_version_value(entry.get("version"))
                    break
            except OSError:
                continue
        if install_dir is None:
            continue
        plugin_name = plugin_key.split("@", 1)[0]
        _, manifest_version = _plugin_manifest_info(
            install_dir,
            (Path(".claude-plugin") / "plugin.json",),
            default_name=plugin_name,
        )
        discovered.extend(
            _scan_skills_dir(
                install_dir / "skills",
                scope="user",
                source="plugin",
                plugin_name=plugin_name,
                plugin_id=plugin_key,
                plugin_version=manifest_version or entry_version,
            )
        )
    return discovered


def _scan_grok_plugins(grok_home: Path) -> list[DiscoveredSkill]:
    registry = _read_json_dict(grok_home / "installed-plugins" / "registry.json")
    raw_repos = registry.get("repos")
    if not isinstance(raw_repos, dict):
        return []
    config = _read_toml_dict(grok_home / "config.toml")
    raw_plugins_cfg = config.get("plugins")
    disabled: set[str] = set()
    if isinstance(raw_plugins_cfg, dict):
        raw_disabled = raw_plugins_cfg.get("disabled")
        if isinstance(raw_disabled, list):
            disabled = {item for item in raw_disabled if isinstance(item, str)}
    discovered: list[DiscoveredSkill] = []
    for repo_key in sorted(raw_repos):
        entry = raw_repos[repo_key]
        if not isinstance(entry, dict):
            continue
        raw_path = entry.get("path")
        if not isinstance(raw_path, str) or not raw_path.strip():
            continue
        plugin_root = Path(raw_path)
        try:
            if not plugin_root.is_dir():
                continue
        except OSError:
            continue
        manifest_name, manifest_version = _plugin_manifest_info(
            plugin_root,
            (Path(".claude-plugin") / "plugin.json",),
        )
        plugin_name = ""
        repo_plugins = entry.get("plugins")
        if isinstance(repo_plugins, dict):
            for key in repo_plugins:
                if isinstance(key, str) and key.strip():
                    plugin_name = key.strip()
                    break
        if not plugin_name:
            plugin_name = manifest_name
        if plugin_name in disabled:
            continue
        entry_version = _normalize_version_value(entry.get("version"))
        discovered.extend(
            _scan_skills_dir(
                plugin_root / "skills",
                scope="user",
                source="plugin",
                plugin_name=plugin_name,
                plugin_id=plugin_name,
                plugin_version=manifest_version or entry_version,
            )
        )
    return discovered


def discover_bundled_skills(
    *,
    bundled_plugin_dir: Path | None = None,
) -> list[DiscoveredSkill]:
    """Read Conflua's bundled plugin skills without touching any external agent home."""
    plugin_dir = (
        bundled_plugin_dir
        if bundled_plugin_dir is not None
        else resource_root() / CONFLUA_PLUGIN_DIR
    )
    try:
        if not plugin_dir.is_dir():
            return []
    except OSError:
        return []
    plugin_name, plugin_version = _plugin_manifest_info(
        plugin_dir,
        tuple(Path(rel) for rel in CONFLUA_PLUGIN_MANIFESTS),
        default_name="conflua",
    )
    return _scan_skills_dir(
        plugin_dir / "skills",
        scope="user",
        source="plugin",
        plugin_name=plugin_name,
        plugin_id=plugin_name,
        plugin_version=plugin_version,
        is_bundled=True,
    )


def _scan_workspace_dir(
    workspace_path: str, rel_dirs: Sequence[tuple[str, ...]]
) -> list[DiscoveredSkill]:
    workspace = Path(workspace_path)
    try:
        if not workspace.is_dir():
            return []
    except OSError:
        return []
    discovered: list[DiscoveredSkill] = []
    for rel in rel_dirs:
        discovered.extend(_scan_skills_dir(workspace.joinpath(*rel), scope="repo", source="repo"))
    return discovered


def discover_fallback_skills(
    workspace_path: str,
    *,
    bundled_plugin_dir: Path | None = None,
) -> list[DiscoveredSkill]:
    """Discover workspace ``.agents/skills`` plus bundled Conflua plugin skills."""
    return [
        *_scan_workspace_dir(workspace_path, ((".agents", "skills"),)),
        *discover_bundled_skills(bundled_plugin_dir=bundled_plugin_dir),
    ]


def discover_runtime_skills(
    workspace_path: str,
    runtime: AgentRuntime,
    *,
    home: Path | None = None,
) -> list[DiscoveredSkill]:
    """Discover disk skills belonging to a single target runtime and its workspace."""
    rel_dirs: list[tuple[str, ...]] = [(".agents", "skills")]
    runtime_workspace_dir = _WORKSPACE_RUNTIME_DIRS.get(runtime)
    if runtime_workspace_dir is not None:
        rel_dirs.append(runtime_workspace_dir)
    discovered = _scan_workspace_dir(workspace_path, rel_dirs)

    base_home, homes = _client_homes(home)
    discovered.extend(
        _scan_skills_dir(base_home / ".agents" / "skills", scope="user", source="user")
    )
    rt_home = homes[runtime]
    discovered.extend(_scan_skills_dir(rt_home / "skills", scope="user", source="user"))
    if runtime == "antigravity":
        discovered.extend(
            _scan_skills_dir(
                rt_home.parent / "antigravity-cli" / "builtin" / "skills",
                scope="system",
                source="system",
            )
        )
        discovered.extend(_scan_antigravity_plugins(rt_home))
    elif runtime == "codex":
        discovered.extend(
            _scan_skills_dir(rt_home / "skills" / ".system", scope="system", source="system")
        )
        discovered.extend(_scan_codex_plugins(rt_home))
    elif runtime == "claude":
        discovered.extend(_scan_claude_plugins(rt_home))
    elif runtime == "grok":
        discovered.extend(_scan_grok_plugins(rt_home))
    return discovered


def discover_local_skills(
    workspace_path: str,
    *,
    runtimes: Sequence[AgentRuntime] | None = None,
    home: Path | None = None,
    bundled_plugin_dir: Path | None = None,
) -> SkillCatalog:
    """Discover, deduplicate by freshness, and sort local skills without invoking any CLI."""
    if runtimes is not None and len(runtimes) == 0:
        candidates = discover_fallback_skills(workspace_path, bundled_plugin_dir=bundled_plugin_dir)
    else:
        active_runtimes: tuple[AgentRuntime, ...] = (
            tuple(dict.fromkeys(runtimes)) if runtimes is not None else _ALL_RUNTIMES
        )
        candidates = []
        for rt in active_runtimes:
            candidates.extend(discover_runtime_skills(workspace_path, rt, home=home))
    deduped = deduplicate_discovered_skills(candidates)
    return SkillCatalog(
        skills=sort_skill_options(item.option for item in deduped.values()),
        errors=[],
    )
