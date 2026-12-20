from __future__ import annotations

import json
import os
from pathlib import Path

import pytest

from conflua.application.dto.capabilities import SkillCatalog, SkillOption
from conflua.infrastructure.runtimes.skills import (
    DiscoveredSkill,
    deduplicate_discovered_skills,
    discover_fallback_skills,
    discover_local_skills,
    filter_live_skill_aliases,
    is_newer,
    parse_semver,
    sort_skill_options,
)


def _write_skill(skill_dir: Path, content: str, *, mtime: float | None = None) -> Path:
    skill_dir.mkdir(parents=True, exist_ok=True)
    path = skill_dir / "SKILL.md"
    path.write_text(content, encoding="utf-8")
    if mtime is not None:
        os.utime(path, (mtime, mtime))
    return path


def test_parse_semver_strict_and_non_semver_degradation() -> None:
    assert parse_semver("1.2.3") == parse_semver("v1.2.3")
    assert parse_semver("1.0.0+build.1") == parse_semver("1.0.0+build.2")
    v_alpha = parse_semver("1.0.0-alpha")
    v_alpha_1 = parse_semver("1.0.0-alpha.1")
    v_alpha_2 = parse_semver("1.0.0-alpha.2")
    v_alpha_10 = parse_semver("1.0.0-alpha.10")
    v_alpha_beta = parse_semver("1.0.0-alpha.beta")
    v_release = parse_semver("1.0.0")
    assert v_alpha is not None and v_alpha_1 is not None and v_alpha_2 is not None
    assert v_alpha_10 is not None and v_alpha_beta is not None and v_release is not None
    assert v_alpha < v_alpha_1 < v_alpha_2 < v_alpha_10 < v_alpha_beta < v_release

    for raw in (
        None,
        "",
        "   ",
        "dev",
        "abc1234",
        "2026-12-19",
        "2026.04.01",
        "1.2",
        "latest",
        "1.0.0-01",
    ):
        assert parse_semver(raw) is None


def test_discover_local_skills_returns_empty_without_any_agents_or_workspace(
    tmp_path: Path,
) -> None:
    empty_home = tmp_path / "empty-home"
    empty_home.mkdir()
    missing_workspace = tmp_path / "does-not-exist"

    catalog = discover_local_skills(str(missing_workspace), home=empty_home)

    assert catalog == SkillCatalog(skills=[], errors=[])


def test_discover_local_skills_deduplicates_repo_and_global_by_version_mtime_and_repo_tiebreak(
    tmp_path: Path,
) -> None:
    workspace = tmp_path / "workspace"
    home = tmp_path / "home"

    # 1. Both semver: higher semver wins even with older mtime (global 2.0.0 > repo 1.0.0)
    _write_skill(
        workspace / ".agents" / "skills" / "semver-global-wins",
        "---\nname: semver-global-wins\nversion: 1.0.0\ndescription: Repo v1\n---\n",
        mtime=2000.0,
    )
    _write_skill(
        home / ".agents" / "skills" / "semver-global-wins",
        "---\nname: semver-global-wins\nversion: 2.0.0\ndescription: Global v2\n---\n",
        mtime=1000.0,
    )

    # 2. Equal semver: newer mtime wins (repo mtime 3000 > global mtime 1500)
    _write_skill(
        workspace / ".agents" / "skills" / "semver-equal-mtime",
        "---\nname: semver-equal-mtime\nversion: v1.5.0\ndescription: Repo newer\n---\n",
        mtime=3000.0,
    )
    _write_skill(
        home / ".agents" / "skills" / "semver-equal-mtime",
        "---\nname: semver-equal-mtime\nversion: 1.5.0+build.9\ndescription: Global older\n---\n",
        mtime=1500.0,
    )

    # 3. Non-semver version ("dev" vs "abc1234"): degrades to mtime (global newer wins)
    _write_skill(
        workspace / ".agents" / "skills" / "non-semver-mtime",
        "---\nname: non-semver-mtime\nversion: dev\ndescription: Repo dev older\n---\n",
        mtime=1000.0,
    )
    _write_skill(
        home / ".agents" / "skills" / "non-semver-mtime",
        "---\nname: non-semver-mtime\nversion: abc1234\ndescription: Global hash newer\n---\n",
        mtime=2500.0,
    )

    # 4. One semver + one date tag ("2026-12-19"): degrades to mtime (repo newer wins)
    _write_skill(
        workspace / ".agents" / "skills" / "mixed-semver-date",
        "---\nname: mixed-semver-date\nversion: 2026-12-19\ndescription: Repo date newer\n---\n",
        mtime=4000.0,
    )
    _write_skill(
        home / ".agents" / "skills" / "mixed-semver-date",
        "---\nname: mixed-semver-date\nversion: 9.9.9\ndescription: Global semver older\n---\n",
        mtime=1000.0,
    )

    # 5. Same mtime, no version: tie-breaker prefers repo over global
    _write_skill(
        workspace / ".agents" / "skills" / "tie-repo-wins",
        "---\nname: tie-repo-wins\ndescription: Repo tie\n---\n",
        mtime=5000.0,
    )
    _write_skill(
        home / ".agents" / "skills" / "tie-repo-wins",
        "---\nname: tie-repo-wins\ndescription: Global tie\n---\n",
        mtime=5000.0,
    )

    # 6. Broken YAML with unquoted colon still parses name/description/version
    _write_skill(
        workspace / ".codex" / "skills" / "review",
        "---\nname: review\ndescription: Check: style and bugs\n---\n",
        mtime=1000.0,
    )
    _write_skill(
        home / ".codex" / "skills" / ".system" / "alpha-system",
        "---\nname: alpha-system\ndescription: System skill\n---\n",
        mtime=1000.0,
    )

    catalog = discover_local_skills(str(workspace), runtimes=("codex",), home=home)

    assert catalog.errors == []
    # Strictly repo first (sorted by name.casefold()), then global (sorted by name.casefold())
    assert [(s.scope, s.name, s.description) for s in catalog.skills] == [
        ("repo", "mixed-semver-date", "Repo date newer"),
        ("repo", "review", "Check: style and bugs"),
        ("repo", "semver-equal-mtime", "Repo newer"),
        ("repo", "tie-repo-wins", "Repo tie"),
        ("system", "alpha-system", "System skill"),
        ("user", "non-semver-mtime", "Global hash newer"),
        ("user", "semver-global-wins", "Global v2"),
    ]


def test_discover_local_skills_scopes_per_runtime_and_respects_disabled_plugins(
    tmp_path: Path,
) -> None:
    workspace = tmp_path / "workspace"
    workspace.mkdir()
    home = tmp_path / "home"

    # Antigravity plugins: supports both .antigravity-plugin/plugin.json and root plugin.json
    agy_home = home / ".gemini" / "config"
    (agy_home / "plugins" / "best-practices").mkdir(parents=True)
    (agy_home / "plugins" / "best-practices" / "plugin.json").write_text(
        json.dumps({"name": "best-practices", "version": "2.0.0"}), encoding="utf-8"
    )
    _write_skill(
        agy_home / "plugins" / "best-practices" / "skills" / "dev-commit",
        "---\nname: dev-commit\ndescription: From AGY v2\n---\n",
        mtime=1000.0,
    )
    (agy_home / "plugins" / "disabled-agy" / ".antigravity-plugin").mkdir(parents=True)
    (agy_home / "plugins" / "disabled-agy" / ".antigravity-plugin" / "plugin.json").write_text(
        json.dumps({"name": "disabled-agy"}), encoding="utf-8"
    )
    _write_skill(
        agy_home / "plugins" / "disabled-agy" / "skills" / "hidden",
        "---\nname: hidden\ndescription: Should be skipped\n---\n",
    )
    agy_home.mkdir(parents=True, exist_ok=True)
    (agy_home / "config.json").write_text(
        json.dumps({"plugins": {"disabled-agy": {"enabled": False}}}), encoding="utf-8"
    )

    # Codex plugin cache: picks highest semver and skips plugins absent/disabled in config.toml
    codex_home = home / ".codex"
    for ver, desc in (("0.1.0", "Old version"), ("0.2.0", "New version")):
        pkg = codex_home / "plugins" / "cache" / "local" / "codex-only" / ver
        (pkg / ".codex-plugin").mkdir(parents=True)
        (pkg / ".codex-plugin" / "plugin.json").write_text(
            json.dumps({"name": "codex-only", "version": ver}), encoding="utf-8"
        )
        _write_skill(pkg / "skills" / "lint", f"---\nname: lint\ndescription: {desc}\n---\n")
    removed_pkg = codex_home / "plugins" / "cache" / "local" / "removed" / "1.0.0"
    _write_skill(
        removed_pkg / "skills" / "ghost",
        "---\nname: ghost\ndescription: Uninstalled cache remnant\n---\n",
    )
    codex_home.mkdir(parents=True, exist_ok=True)
    (codex_home / "config.toml").write_text(
        '[plugins."codex-only@local"]\nenabled = true\n', encoding="utf-8"
    )

    # Claude installed_plugins.json + settings.json enabledPlugins
    claude_home = home / ".claude"
    claude_bp = claude_home / "plugins" / "cache" / "bp" / "best-practices" / "1.0.0"
    _write_skill(
        claude_bp / "skills" / "dev-commit",
        "---\nname: dev-commit\ndescription: From Claude v1\n---\n",
        mtime=3000.0,
    )
    claude_extra = claude_home / "plugins" / "cache" / "extra" / "claude-only" / "0.1.0"
    _write_skill(
        claude_extra / "skills" / "audit",
        "---\nname: audit\ndescription: Claude audit skill\n---\n",
    )
    claude_disabled = claude_home / "plugins" / "cache" / "off" / "off-plugin" / "0.1.0"
    _write_skill(
        claude_disabled / "skills" / "muted",
        "---\nname: muted\ndescription: Disabled in Claude\n---\n",
    )
    (claude_home / "plugins").mkdir(parents=True, exist_ok=True)
    (claude_home / "plugins" / "installed_plugins.json").write_text(
        json.dumps(
            {
                "version": 2,
                "plugins": {
                    "best-practices@bp": [{"installPath": str(claude_bp), "version": "1.0.0"}],
                    "claude-only@extra": [{"installPath": str(claude_extra), "version": "0.1.0"}],
                    "off-plugin@off": [{"installPath": str(claude_disabled), "version": "0.1.0"}],
                },
            }
        ),
        encoding="utf-8",
    )
    (claude_home / "settings.json").write_text(
        json.dumps({"enabledPlugins": {"off-plugin@off": False}}), encoding="utf-8"
    )

    # Grok installed-plugins/registry.json + config.toml disabled
    grok_home = home / ".grok"
    grok_pkg = grok_home / "installed-plugins" / "grok-only-123"
    _write_skill(
        grok_pkg / "skills" / "search",
        "---\nname: search\ndescription: Grok search skill\n---\n",
    )
    grok_off = grok_home / "installed-plugins" / "grok-off-456"
    _write_skill(
        grok_off / "skills" / "muted",
        "---\nname: muted\ndescription: Disabled in Grok\n---\n",
    )
    (grok_home / "installed-plugins").mkdir(parents=True, exist_ok=True)
    (grok_home / "installed-plugins" / "registry.json").write_text(
        json.dumps(
            {
                "version": 1,
                "repos": {
                    "grok-only-123": {"path": str(grok_pkg), "plugins": {"grok-only": {}}},
                    "grok-off-456": {"path": str(grok_off), "plugins": {"grok-off": {}}},
                },
            }
        ),
        encoding="utf-8",
    )
    (grok_home / "config.toml").write_text('[plugins]\ndisabled = ["grok-off"]\n', encoding="utf-8")

    # Single-runtime isolation: each runtime only sees its own plugins
    agy_catalog = discover_local_skills(str(workspace), runtimes=("antigravity",), home=home)
    assert [s.name for s in agy_catalog.skills] == ["best-practices:dev-commit"]

    codex_catalog = discover_local_skills(str(workspace), runtimes=("codex",), home=home)
    assert [s.name for s in codex_catalog.skills] == ["codex-only:lint"]
    assert codex_catalog.skills[0].description == "New version"
    assert codex_catalog.skills[0].plugin_id == "codex-only@local"

    claude_catalog = discover_local_skills(str(workspace), runtimes=("claude",), home=home)
    assert [s.name for s in claude_catalog.skills] == [
        "best-practices:dev-commit",
        "claude-only:audit",
    ]

    grok_catalog = discover_local_skills(str(workspace), runtimes=("grok",), home=home)
    assert [s.name for s in grok_catalog.skills] == ["grok-only:search"]

    # Combined scan deduplicates by plugin semver (AGY 2.0.0 > Claude 1.0.0)
    all_catalog = discover_local_skills(str(workspace), home=home)
    by_name = {s.name: s for s in all_catalog.skills}
    assert sorted(by_name) == [
        "best-practices:dev-commit",
        "claude-only:audit",
        "codex-only:lint",
        "grok-only:search",
    ]
    assert by_name["best-practices:dev-commit"].description == "From AGY v2"


def test_discover_fallback_skills_reads_workspace_and_bundled_conflua_plugin_repo_first(
    tmp_path: Path,
) -> None:
    workspace = tmp_path / "workspace"
    bundled = tmp_path / "bundled-conflua"
    (bundled / ".codex-plugin").mkdir(parents=True)
    (bundled / ".codex-plugin" / "plugin.json").write_text(
        json.dumps({"name": "conflua", "version": "1.0.0"}), encoding="utf-8"
    )
    _write_skill(
        bundled / "skills" / "conflua",
        "---\nname: conflua\ndescription: Bundled conflua\n---\n",
        mtime=1000.0,
    )
    _write_skill(
        bundled / "skills" / "specflow",
        "---\nname: specflow\ndescription: Bundled specflow\n---\n",
        mtime=1000.0,
    )
    _write_skill(
        workspace / ".agents" / "skills" / "zeta-local",
        "---\nname: zeta-local\ndescription: Repo zeta\n---\n",
        mtime=1000.0,
    )
    # Repo override with newer semver replaces bundled specflow and appears in repo section
    _write_skill(
        workspace / ".agents" / "skills" / "specflow-override",
        "---\nname: conflua:specflow\nversion: 1.1.0\ndescription: Repo specflow\n---\n",
        mtime=500.0,
    )

    discovered = discover_fallback_skills(str(workspace), bundled_plugin_dir=bundled)
    assert any(item.is_bundled for item in discovered)

    catalog = discover_local_skills(str(workspace), runtimes=(), bundled_plugin_dir=bundled)
    assert catalog.errors == []
    assert [(s.scope, s.name, s.description) for s in catalog.skills] == [
        ("repo", "conflua:specflow", "Repo specflow"),
        ("repo", "zeta-local", "Repo zeta"),
        ("user", "conflua:conflua", "Bundled conflua"),
    ]

    # Missing workspace & missing bundled dir return empty cleanly
    empty = discover_local_skills(
        str(tmp_path / "missing"),
        runtimes=(),
        bundled_plugin_dir=tmp_path / "missing-bundled",
    )
    assert empty == SkillCatalog(skills=[], errors=[])


def test_is_newer_and_deduplicate_prefer_enabled_metadata_and_deterministic_sort() -> None:
    def _opt(
        skill_id: str,
        name: str,
        *,
        scope: str = "user",
        source: str = "plugin",
        enabled: bool = True,
    ) -> SkillOption:
        return SkillOption(
            id=skill_id,
            name=name,
            display_name=name,
            description=skill_id,
            scope=scope,  # type: ignore[arg-type]
            source=source,  # type: ignore[arg-type]
            plugin_id=None,
            enabled=enabled,
        )

    disabled = DiscoveredSkill(
        option=_opt("off", "deploy", scope="repo", enabled=False), mtime=999.0
    )
    enabled = DiscoveredSkill(option=_opt("on", "deploy", scope="user", enabled=True), mtime=10.0)
    assert is_newer(enabled, disabled) is True
    assert is_newer(disabled, enabled) is False

    live = DiscoveredSkill(option=_opt("live", "lead", scope="user"), mtime=None)
    disk = DiscoveredSkill(option=_opt("disk", "lead", scope="user"), mtime=100.0)
    assert is_newer(disk, live) is True
    assert is_newer(live, disk) is False

    deduped = deduplicate_discovered_skills(
        [
            disabled,
            enabled,
            live,
            disk,
            DiscoveredSkill(option=_opt("repo-b", "B-Skill", scope="repo", source="repo")),
            DiscoveredSkill(option=_opt("repo-a", "a-skill", scope="repo", source="repo")),
        ]
    )
    ordered = sort_skill_options(item.option for item in deduped.values())
    assert [(s.scope, s.id) for s in ordered] == [
        ("repo", "repo-a"),
        ("repo", "repo-b"),
        ("user", "on"),
        ("user", "disk"),
    ]


@pytest.mark.parametrize(
    ("cand_ver", "cand_mtime", "curr_ver", "curr_mtime", "expected"),
    [
        ("1.2.0", 10.0, "1.1.9", 999.0, True),
        ("1.1.9", 999.0, "1.2.0", 10.0, False),
        ("1.2.0", 200.0, "1.2.0", 100.0, True),
        ("dev", 200.0, "9.9.9", 100.0, True),
        ("9.9.9", 100.0, "dev", 200.0, False),
        (None, 200.0, "1.0.0", 100.0, True),
    ],
)
def test_is_newer_version_and_mtime_matrix(
    cand_ver: str | None,
    cand_mtime: float,
    curr_ver: str | None,
    curr_mtime: float,
    expected: bool,
) -> None:
    opt = SkillOption(
        id="id",
        name="demo",
        display_name="demo",
        description="",
        scope="user",
        source="user",
        plugin_id=None,
        enabled=True,
    )
    assert (
        is_newer(
            DiscoveredSkill(option=opt, version_raw=cand_ver, mtime=cand_mtime),
            DiscoveredSkill(option=opt, version_raw=curr_ver, mtime=curr_mtime),
        )
        is expected
    )


def test_discover_local_skills_scans_antigravity_builtin_and_skips_disable_slash_command(
    tmp_path: Path,
) -> None:
    workspace = tmp_path / "workspace"
    workspace.mkdir()
    home = tmp_path / "home"
    builtin_dir = home / ".gemini" / "antigravity-cli" / "builtin" / "skills"

    _write_skill(
        builtin_dir / "antigravity_guide",
        (
            "---\n"
            "name: antigravity-guide\n"
            "description: >-\n"
            "  Guide for Antigravity\n"
            "  features and plans.\n"
            "---\n"
        ),
        mtime=1000.0,
    )
    _write_skill(
        builtin_dir / "native_swarm",
        "---\nname: swarm\ndescription: Swarm v1\ndisable-model-invocation: true\n---\n",
        mtime=1000.0,
    )
    _write_skill(
        builtin_dir / "native_swarm_coordination",
        "---\nname: swarm\ndescription: Swarm newer\ndisable-model-invocation: true\n---\n",
        mtime=2000.0,
    )
    _write_skill(
        builtin_dir / "swarm_monitor",
        (
            "---\n"
            "name: swarm_monitor\n"
            "description: Internal monitor\n"
            "disable-slash-command: true\n"
            "---\n"
        ),
        mtime=3000.0,
    )
    _write_skill(
        builtin_dir / "broken_disabled",
        (
            "---\n"
            "name: broken-disabled\n"
            "description: Invalid: yaml: line\n"
            "disable-slash-command: true\n"
            "---\n"
        ),
        mtime=3000.0,
    )

    agy_catalog = discover_local_skills(str(workspace), runtimes=("antigravity",), home=home)
    actual = [(s.scope, s.source, s.name, s.description, s.plugin_id) for s in agy_catalog.skills]
    assert actual == [
        (
            "system",
            "system",
            "antigravity-guide",
            "Guide for Antigravity features and plans.",
            None,
        ),
        ("system", "system", "swarm", "Swarm newer", None),
    ]

    for other in ("codex", "claude", "grok"):
        other_catalog = discover_local_skills(str(workspace), runtimes=(other,), home=home)
        assert other_catalog.skills == []


def test_filter_live_skill_aliases_collapses_plugin_bare_names_only() -> None:
    def _disc(
        skill_id: str,
        name: str,
        *,
        scope: str = "user",
        source: str = "plugin",
        plugin_id: str | None = None,
        mtime: float | None = 100.0,
    ) -> DiscoveredSkill:
        return DiscoveredSkill(
            option=SkillOption(
                id=skill_id,
                name=name,
                display_name=name,
                description=name,
                scope=scope,  # type: ignore[arg-type]
                source=source,  # type: ignore[arg-type]
                plugin_id=plugin_id,
                enabled=True,
            ),
            mtime=mtime,
        )

    disk_skills = [
        _disc("d-specflow", "conflua:specflow", plugin_id="conflua"),
        _disc("d-commit", "Best-Practices:Dev-Commit", plugin_id="best-practices"),
        _disc("d-helper-1", "foo:helper", plugin_id="foo"),
        _disc("d-helper-2", "bar:helper", plugin_id="bar"),
        _disc("d-deploy-plugin", "ops:deploy", plugin_id="ops"),
        _disc("d-deploy-repo", "deploy", scope="repo", source="repo"),
    ]
    live_skills = [
        _disc("l-specflow", "specflow", scope="system", source="system", mtime=None),
        _disc("l-commit", "dev-commit", scope="system", source="system", mtime=None),
        _disc("l-helper", "helper", scope="system", source="system", mtime=None),
        _disc("l-deploy", "deploy", scope="system", source="system", mtime=None),
        _disc("l-compact", "compact", scope="system", source="system", mtime=None),
        _disc("l-qualified", "claude:live-only", scope="user", source="user", mtime=None),
    ]

    filtered = filter_live_skill_aliases(live_skills, disk_skills)
    assert [item.option.name for item in filtered] == ["deploy", "compact", "claude:live-only"]
