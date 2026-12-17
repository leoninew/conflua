from __future__ import annotations

import json
import subprocess
from collections.abc import Sequence
from importlib import import_module
from pathlib import Path
from typing import Any

import pytest


def _load_uninstall(monkeypatch: pytest.MonkeyPatch) -> Any:
    monkeypatch.syspath_prepend(str(Path(__file__).resolve().parents[3] / "scripts"))
    return import_module("uninstall")


def _write_fake_repo(tmp_path: Path) -> Path:
    repo = tmp_path / "repo"
    (repo / "plugins" / "conflua" / "skills" / "conflua").mkdir(parents=True)
    (repo / "plugins" / "conflua" / "skills" / "conflua" / "SKILL.md").write_text(
        "---\nname: conflua\ndescription: Test skill\n---\nBody\n",
        encoding="utf-8",
    )
    (repo / "pyproject.toml").write_text(
        '[project]\nname = "conflua"\nversion = "0.1.0"\n',
        encoding="utf-8",
    )
    (repo / "agent.json").write_text(
        json.dumps(
            {
                "schemaVersion": 1,
                "marketplace": {
                    "name": "conflua-local",
                    "displayName": "Conflua",
                    "description": "Local marketplace",
                    "owner": "Conflua contributors",
                },
                "plugins": [
                    {
                        "name": "conflua",
                        "path": "./plugins/conflua",
                        "version": "0.1.0",
                        "description": "Conflua plugin",
                    }
                ],
                "skills": [],
                "mcpServers": {},
            }
        ),
        encoding="utf-8",
    )
    return repo


class FakeRunner:
    def __init__(
        self,
        *,
        claude_plugins: list[dict[str, Any]] | None = None,
        claude_marketplaces: list[dict[str, Any]] | None = None,
        codex_plugins: list[dict[str, Any]] | None = None,
        codex_marketplaces: list[dict[str, Any]] | None = None,
        grok_plugins: list[dict[str, Any]] | None = None,
        agy_plugins: list[dict[str, Any]] | None = None,
        codex_stale_marketplace: str | None = None,
        unavailable: frozenset[str] = frozenset(),
    ) -> None:
        self.claude_plugins = list(claude_plugins or [])
        self.claude_marketplaces = list(claude_marketplaces or [])
        self.codex_plugins = list(codex_plugins or [])
        self.codex_marketplaces = list(codex_marketplaces or [])
        self.grok_plugins = list(grok_plugins or [])
        self.agy_plugins = list(agy_plugins or [])
        self.codex_stale_marketplace = codex_stale_marketplace
        self.unavailable = unavailable
        self.inspected: list[tuple[str, tuple[str, ...]]] = []
        self.changes: list[tuple[str, tuple[str, ...]]] = []

    def _ensure_runnable(self, target: Any) -> None:
        if target.name in self.unavailable:
            agent_mod = import_module("agent")
            raise agent_mod.ClientUnavailableError(
                f"could not execute {target.name} CLI: [Errno 8] Exec format error"
            )

    def inspect(self, target: Any, arguments: Sequence[str]) -> Any:
        args = tuple(arguments)
        self.inspected.append((target.name, args))
        self._ensure_runnable(target)
        if target.name == "claude":
            if args == ("plugin", "list", "--json"):
                return {"plugins": list(self.claude_plugins)}
            if args == ("plugin", "marketplace", "list", "--json"):
                return {"marketplaces": list(self.claude_marketplaces)}
        elif target.name == "codex":
            if args == ("plugin", "marketplace", "list", "--json"):
                if self.codex_stale_marketplace is not None:
                    agent_mod = import_module("agent")
                    raise agent_mod.SyncError(
                        f"failed to load marketplace `{self.codex_stale_marketplace}`: "
                        f"{agent_mod.STALE_MARKETPLACE_MARKER}"
                    )
                return {"marketplaces": list(self.codex_marketplaces)}
            if args[:3] == ("plugin", "list", "--marketplace"):
                return {"installed": list(self.codex_plugins)}
        elif target.name == "grok" and args == ("plugin", "list", "--json"):
            return {"plugins": list(self.grok_plugins)}
        elif target.name == "agy" and args == ("plugin", "list", "--json"):
            return {"plugins": list(self.agy_plugins)}
        raise AssertionError(f"unexpected inspect: {target.name} {args}")

    def change(self, target: Any, arguments: Sequence[str]) -> str:
        args = tuple(arguments)
        self._ensure_runnable(target)
        self.changes.append((target.name, args))
        if target.name == "claude":
            if args[:2] == ("plugin", "uninstall"):
                selector = args[2]
                self.claude_plugins = [p for p in self.claude_plugins if p.get("id") != selector]
                return ""
            if args[:3] == ("plugin", "marketplace", "remove"):
                name = args[3]
                self.claude_marketplaces = [
                    m for m in self.claude_marketplaces if m.get("name") != name
                ]
                return ""
        elif target.name == "codex":
            if args[:2] == ("plugin", "remove"):
                selector = args[2]
                self.codex_plugins = [
                    p
                    for p in self.codex_plugins
                    if f"{p.get('name')}@{p.get('marketplaceName')}" != selector
                ]
                return "{}"
            if args[:3] == ("plugin", "marketplace", "remove"):
                name = args[3]
                if self.codex_stale_marketplace == name:
                    self.codex_stale_marketplace = None
                self.codex_marketplaces = [
                    m for m in self.codex_marketplaces if m.get("name") != name
                ]
                return "{}"
        elif target.name == "grok" and args[:2] == ("plugin", "uninstall"):
            name = args[2]
            self.grok_plugins = [p for p in self.grok_plugins if p.get("name") != name]
            return ""
        elif target.name == "agy" and args[:2] == ("plugin", "uninstall"):
            name = args[2]
            self.agy_plugins = [p for p in self.agy_plugins if p.get("name") != name]
            return ""
        raise AssertionError(f"unexpected change: {target.name} {args}")


def _make_fake_uv(
    tool_dir: Path,
    *,
    installed: bool = True,
    uninstall_returncode: int = 0,
) -> tuple[Any, list[list[str]]]:
    calls: list[list[str]] = []
    tool_env = tool_dir / "conflua"
    if installed:
        tool_env.mkdir(parents=True, exist_ok=True)
        (tool_env / "uv-receipt.toml").write_text("", encoding="utf-8")

    def fake_run(command: list[str], **kwargs: Any) -> subprocess.CompletedProcess[str]:
        calls.append(list(command))
        if command == ["uv", "tool", "dir"]:
            return subprocess.CompletedProcess(command, 0, stdout=f"{tool_dir}\n", stderr="")
        if command == ["uv", "tool", "uninstall", "conflua"]:
            if uninstall_returncode == 0 and tool_env.exists():
                for child in tool_env.iterdir():
                    child.unlink()
                tool_env.rmdir()
            return subprocess.CompletedProcess(command, uninstall_returncode, stdout="", stderr="")
        raise AssertionError(f"unexpected subprocess command: {command}")

    return fake_run, calls


def test_uninstall_removes_plugins_marketplaces_and_cli_idempotently(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    uninstall = _load_uninstall(monkeypatch)
    repo = _write_fake_repo(tmp_path)
    runner = FakeRunner(
        claude_plugins=[{"id": "conflua@conflua-local"}],
        claude_marketplaces=[{"name": "conflua-local", "path": str(repo)}],
        codex_plugins=[
            {
                "pluginId": "conflua@conflua-local",
                "name": "conflua",
                "marketplaceName": "conflua-local",
            }
        ],
        codex_marketplaces=[
            {
                "name": "conflua-local",
                "root": str(tmp_path / ".conflua" / "plugin-stage" / "0.186.0"),
            }
        ],
        grok_plugins=[{"name": "conflua"}],
        agy_plugins=[{"name": "conflua"}],
    )
    fake_uv, uv_calls = _make_fake_uv(tmp_path / "uv-tools", installed=True)

    rc = uninstall.main(
        [],
        repo_root=repo,
        find_command=lambda name: f"/usr/bin/{name}",
        runner=runner,
        run_subprocess=fake_uv,
    )

    assert rc == 0
    assert runner.changes == [
        ("claude", ("plugin", "uninstall", "conflua@conflua-local", "--scope", "user")),
        ("codex", ("plugin", "remove", "conflua@conflua-local", "--json")),
        ("grok", ("plugin", "uninstall", "conflua", "--confirm")),
        ("agy", ("plugin", "uninstall", "conflua")),
        ("claude", ("plugin", "marketplace", "remove", "conflua-local", "--scope", "user")),
        ("codex", ("plugin", "marketplace", "remove", "conflua-local", "--json")),
    ]
    assert ["uv", "tool", "uninstall", "conflua"] in uv_calls

    runner.changes.clear()
    uv_calls.clear()
    rc_second = uninstall.main(
        [],
        repo_root=repo,
        find_command=lambda name: f"/usr/bin/{name}",
        runner=runner,
        run_subprocess=fake_uv,
    )
    assert rc_second == 0
    assert runner.changes == []
    assert uv_calls == [["uv", "tool", "dir"]]


def test_uninstall_dry_run_makes_no_writes(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    uninstall = _load_uninstall(monkeypatch)
    repo = _write_fake_repo(tmp_path)
    runner = FakeRunner(
        claude_plugins=[{"id": "conflua@conflua-local"}],
        claude_marketplaces=[{"name": "conflua-local", "path": str(repo)}],
        codex_plugins=[
            {
                "pluginId": "conflua@conflua-local",
                "name": "conflua",
                "marketplaceName": "conflua-local",
            }
        ],
        codex_marketplaces=[{"name": "conflua-local", "root": str(repo)}],
        grok_plugins=[{"name": "conflua"}],
        agy_plugins=[{"name": "conflua"}],
    )
    fake_uv, uv_calls = _make_fake_uv(tmp_path / "uv-tools", installed=True)

    rc = uninstall.main(
        ["--dry-run"],
        repo_root=repo,
        find_command=lambda name: f"/usr/bin/{name}",
        runner=runner,
        run_subprocess=fake_uv,
    )

    assert rc == 0
    assert runner.changes == []
    assert uv_calls == [["uv", "tool", "dir"]]
    assert (tmp_path / "uv-tools" / "conflua" / "uv-receipt.toml").is_file()


def test_uninstall_clears_stale_codex_conflua_marketplace(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    uninstall = _load_uninstall(monkeypatch)
    repo = _write_fake_repo(tmp_path)
    runner = FakeRunner(
        codex_marketplaces=[{"name": "conflua-local", "root": "/missing/plugin-stage"}],
        codex_stale_marketplace="conflua-local",
    )
    fake_uv, _ = _make_fake_uv(tmp_path / "uv-tools", installed=False)

    rc = uninstall.main(
        [],
        repo_root=repo,
        find_command=lambda name: "/usr/bin/codex" if name == "codex" else None,
        runner=runner,
        run_subprocess=fake_uv,
    )

    assert rc == 0
    assert runner.changes == [
        ("codex", ("plugin", "marketplace", "remove", "conflua-local", "--json"))
    ]


def test_uninstall_does_not_remove_other_stale_codex_marketplace(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    uninstall = _load_uninstall(monkeypatch)
    repo = _write_fake_repo(tmp_path)
    runner = FakeRunner(
        claude_plugins=[{"id": "conflua@conflua-local"}],
        claude_marketplaces=[{"name": "conflua-local", "path": str(repo)}],
        codex_stale_marketplace="other-local",
    )
    fake_uv, uv_calls = _make_fake_uv(tmp_path / "uv-tools", installed=True)

    rc = uninstall.main(
        [],
        repo_root=repo,
        find_command=lambda name: f"/usr/bin/{name}" if name in {"claude", "codex"} else None,
        runner=runner,
        run_subprocess=fake_uv,
    )

    assert rc == 1
    assert ("codex", ("plugin", "marketplace", "remove", "other-local", "--json")) not in (
        runner.changes
    )
    assert ("claude", ("plugin", "marketplace", "remove", "conflua-local", "--scope", "user")) in (
        runner.changes
    )
    assert ["uv", "tool", "uninstall", "conflua"] in uv_calls


def test_uninstall_keeps_marketplace_when_other_plugins_remain(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    uninstall = _load_uninstall(monkeypatch)
    repo = _write_fake_repo(tmp_path)
    runner = FakeRunner(
        claude_plugins=[
            {"id": "conflua@conflua-local"},
            {"id": "other@conflua-local"},
        ],
        claude_marketplaces=[{"name": "conflua-local", "path": str(repo)}],
        codex_plugins=[
            {
                "pluginId": "conflua@conflua-local",
                "name": "conflua",
                "marketplaceName": "conflua-local",
            },
            {
                "pluginId": "other@conflua-local",
                "name": "other",
                "marketplaceName": "conflua-local",
            },
        ],
        codex_marketplaces=[{"name": "conflua-local", "root": str(repo)}],
    )
    fake_uv, _ = _make_fake_uv(tmp_path / "uv-tools", installed=False)

    rc = uninstall.main(
        [],
        repo_root=repo,
        find_command=lambda name: f"/usr/bin/{name}" if name in {"claude", "codex"} else None,
        runner=runner,
        run_subprocess=fake_uv,
    )

    assert rc == 0
    assert runner.changes == [
        ("claude", ("plugin", "uninstall", "conflua@conflua-local", "--scope", "user")),
        ("codex", ("plugin", "remove", "conflua@conflua-local", "--json")),
    ]


def test_uninstall_handles_no_agent_clis_and_cli_uninstall_failure(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    uninstall = _load_uninstall(monkeypatch)
    repo = _write_fake_repo(tmp_path)
    fake_uv_ok, uv_calls_ok = _make_fake_uv(tmp_path / "uv-tools-ok", installed=True)

    rc_ok = uninstall.main(
        [],
        repo_root=repo,
        find_command=lambda _name: None,
        run_subprocess=fake_uv_ok,
    )
    assert rc_ok == 0
    assert ["uv", "tool", "uninstall", "conflua"] in uv_calls_ok

    fake_uv_fail, _ = _make_fake_uv(
        tmp_path / "uv-tools-fail", installed=True, uninstall_returncode=1
    )
    rc_fail = uninstall.main(
        [],
        repo_root=repo,
        find_command=lambda _name: None,
        run_subprocess=fake_uv_fail,
    )
    assert rc_fail == 1


@pytest.mark.parametrize("broken", ["claude", "codex"])
def test_uninstall_skips_agent_cli_that_cannot_run(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, broken: str
) -> None:
    uninstall = _load_uninstall(monkeypatch)
    repo = _write_fake_repo(tmp_path)
    runner = FakeRunner(
        claude_plugins=[{"id": "conflua@conflua-local"}],
        claude_marketplaces=[{"name": "conflua-local", "path": str(repo)}],
        codex_plugins=[
            {
                "pluginId": "conflua@conflua-local",
                "name": "conflua",
                "marketplaceName": "conflua-local",
            }
        ],
        codex_marketplaces=[{"name": "conflua-local", "root": str(repo)}],
        grok_plugins=[{"name": "conflua"}],
        agy_plugins=[{"name": "conflua"}],
        unavailable=frozenset({broken}),
    )
    fake_uv, uv_calls = _make_fake_uv(tmp_path / "uv-tools", installed=True)

    rc = uninstall.main(
        [],
        repo_root=repo,
        find_command=lambda name: f"/usr/bin/{name}",
        runner=runner,
        run_subprocess=fake_uv,
    )

    assert rc == 0
    assert all(client != broken for client, _args in runner.changes)
    assert {client for client, _args in runner.changes} == {"claude", "codex", "grok", "agy"} - {
        broken
    }
    assert len([client for client, _args in runner.inspected if client == broken]) == 1
    assert ["uv", "tool", "uninstall", "conflua"] in uv_calls
