import json
import shutil
import subprocess
import sys
from pathlib import Path
from unittest.mock import Mock, call

import pytest

from conflua import __version__
from conflua.application.runtimes.ports import ClaudeRuntimeConfig, GrokRuntimeConfig
from conflua.bootstrap import plugin_sync as sync
from conflua.resources import CLAUDE_MARKETPLACE_FILE, resource_root


def installed(version: str, *, enabled: bool = True) -> dict[str, object]:
    return {
        "pluginId": sync.SELECTOR,
        "name": "conflua",
        "version": version,
        "marketplaceName": sync.MARKETPLACE,
        "enabled": enabled,
    }


@pytest.mark.parametrize("host_name", ["codex", "agy", "claude", "grok"])
@pytest.mark.parametrize("version", [__version__, "99.0.0", "unknown"])
def test_existing_plugin_that_does_not_need_upgrade_is_read_only(
    host_name: str, version: str, tmp_path: Path
) -> None:
    host = Mock()
    host.name = host_name
    plugin = installed(version)
    if host_name == "claude":
        plugin.update(id=sync.SELECTOR, scope="user")
    host.query.return_value = {"installed": [plugin]} if host_name == "codex" else [plugin]
    stage_root = tmp_path / "plugin-stage"

    sync._sync_host(host, resource_root(), stage_root, tmp_path / "moved" / "conflua.exe")

    expected_query = (
        ("plugin", "list", "--marketplace", sync.MARKETPLACE)
        if host_name == "codex"
        else ("plugin", "list")
    )
    host.query.assert_called_once_with(*expected_query)
    host.run.assert_not_called()
    assert not stage_root.exists()


@pytest.mark.parametrize("has_cli", [False, True])
def test_missing_codex_plugin_registers_and_installs_with_rendered_paths(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, has_cli: bool
) -> None:
    host = Mock()
    host.name = "codex"
    host.command_timeout = sync.COMMAND_TIMEOUT
    host.query.side_effect = [
        {"installed": [{"name": "conflua", "marketplaceName": "other", "version": "99.0.0"}]},
        {"marketplaces": []},
        {"installed": [installed(__version__)]},
    ]
    stage_root = tmp_path / "plugin-stage"
    executable = tmp_path / "new package" / "conflua.exe"
    cli = executable.parent / "_internal" / "conflua-cli.exe"
    if has_cli:
        cli.parent.mkdir(parents=True)
        cli.touch()
    monkeypatch.setattr(sys, "platform", "win32")
    resources = resource_root()
    claude_config = resources / sync.PLUGIN / ".claude-plugin" / "mcp.json"
    codex_config = resources / sync.PLUGIN / ".codex-plugin" / "mcp.json"
    claude_raw = claude_config.read_bytes()
    codex_raw = codex_config.read_bytes()

    sync._sync_host(host, resources, stage_root, executable)

    (stage,) = stage_root.iterdir()
    assert host.run.call_args_list == [
        call("plugin", "marketplace", "add", str(stage), "--json"),
        call("plugin", "add", sync.SELECTOR, "--json"),
    ]
    expected_command = str(cli if has_cli else executable)
    expected_claude = json.loads(claude_raw)
    expected_claude["mcpServers"]["conflua"]["command"] = expected_command
    expected_codex = json.loads(codex_raw)
    expected_codex["mcpServers"]["conflua"]["command"] = expected_command
    staged_claude = stage / sync.PLUGIN / ".claude-plugin" / "mcp.json"
    staged_codex = stage / sync.PLUGIN / ".codex-plugin" / "mcp.json"
    assert json.loads(staged_claude.read_bytes()) == expected_claude
    assert json.loads(staged_codex.read_bytes()) == expected_codex
    assert claude_config.read_bytes() == claude_raw
    assert codex_config.read_bytes() == codex_raw
    assert not (stage / sync.PLUGIN / "mcp_config.json").exists()
    assert not (stage / sync.PLUGIN / ".mcp.json").exists()
    assert not (stage / sync.PLUGIN / "plugin.json").exists()


def test_codex_updates_only_owned_marketplace_and_restores_disabled_state_after_failure(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    host = Mock()
    host.name = "codex"
    host.command_timeout = sync.COMMAND_TIMEOUT
    resources = resource_root()
    old_root = tmp_path / "checkout"
    market = old_root / sync.MARKETPLACE_FILE
    market.parent.mkdir(parents=True)
    shutil.copyfile(resources / sync.MARKETPLACE_FILE, market)
    existing = {"installed": [installed("0.1.0", enabled=False)]}
    registration = {"marketplaces": [{"name": sync.MARKETPLACE, "root": str(old_root)}]}
    host.query.side_effect = [existing, registration]
    host.run.side_effect = subprocess.TimeoutExpired("plugin add", 1)
    edit = Mock()
    monkeypatch.setattr(sync, "_codex_edit", edit)
    stage_root = tmp_path / "plugin-stage"
    executable = tmp_path / "moved" / "conflua.exe"

    with pytest.raises(subprocess.TimeoutExpired):
        sync._sync_host(host, resources, stage_root, executable)

    (stage,) = stage_root.iterdir()
    host.run.assert_called_once_with(
        "plugin", "add", sync.SELECTOR, "--json", reserve=2 * sync.COMMAND_TIMEOUT
    )
    assert edit.call_args_list == [
        call(host, "marketplaces.conflua-local.source", str(stage)),
        call(host, f"plugins.{sync.SELECTOR}.enabled", False),
    ]
    host.query.side_effect = [
        existing,
        {"marketplaces": [{"name": sync.MARKETPLACE, "root": str(stage)}]},
        {"installed": [installed(__version__, enabled=False)]},
    ]
    host.run.side_effect = None
    edit.reset_mock()

    sync._sync_host(host, resources, stage_root, executable)

    edit.assert_called_once_with(host, f"plugins.{sync.SELECTOR}.enabled", False)


def test_codex_skips_install_if_restore_budget_is_unavailable(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    host = sync.HostCli("codex", "codex", tmp_path, {}, deadline=110)
    monkeypatch.setattr(sync, "monotonic", lambda: 100)
    query = Mock(return_value={"marketplaces": [{"name": sync.MARKETPLACE, "root": str(tmp_path)}]})
    monkeypatch.setattr(sync.HostCli, "query", query)
    run = Mock()
    monkeypatch.setattr(sync.HostCli, "run", run)
    edit = Mock()
    monkeypatch.setattr(sync, "_codex_edit", edit)

    with pytest.raises(TimeoutError, match="deadline reached"):
        sync._codex_install(host, tmp_path.resolve(), False)

    run.assert_not_called()
    edit.assert_not_called()


def test_codex_does_not_redirect_a_marketplace_with_other_plugins(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    resources = resource_root()
    old_root = tmp_path / "checkout"
    marketplace = old_root / sync.MARKETPLACE_FILE
    marketplace.parent.mkdir(parents=True)
    source_market = json.loads((resources / sync.MARKETPLACE_FILE).read_bytes())
    source_market["plugins"].append({"name": "another-plugin"})
    marketplace.write_text(json.dumps(source_market), encoding="utf-8")
    host = Mock()
    host.query.return_value = {"marketplaces": [{"name": sync.MARKETPLACE, "root": str(old_root)}]}
    edit = Mock()
    monkeypatch.setattr(sync, "_codex_edit", edit)

    with pytest.raises(ValueError, match="dedicated Conflua marketplace"):
        sync._codex_install(host, tmp_path / "stage", True)

    edit.assert_not_called()
    host.run.assert_not_called()


def test_agy_restores_disabled_state_if_install_resets_it(tmp_path: Path) -> None:
    host = Mock()
    host.name = "agy"
    host.query.side_effect = [
        [installed("0.1.0", enabled=False)],
        [installed(__version__)],
        [installed(__version__, enabled=False)],
    ]
    stage_root = tmp_path / "plugin-stage"

    sync._sync_host(host, resource_root(), stage_root, tmp_path / "conflua.exe")

    (stage,) = stage_root.iterdir()
    plugin = str(stage / sync.PLUGIN)
    assert host.run.call_args_list == [
        call("plugin", "validate", plugin),
        call("plugin", "install", plugin),
        call("plugin", "disable", "conflua"),
    ]


def test_claude_updates_user_install_and_repoints_owned_marketplace(tmp_path: Path) -> None:
    host = Mock()
    host.name = "claude"
    resources = resource_root()
    old_plugin = {
        "id": sync.SELECTOR,
        "version": "0.1.0",
        "scope": "user",
        "enabled": False,
    }
    host.query.side_effect = [
        [old_plugin, {**old_plugin, "scope": "project"}],
        [{"name": sync.MARKETPLACE, "source": "directory", "path": str(resources)}],
        [{**old_plugin, "folderVersion": __version__}],
    ]
    stage_root = tmp_path / "plugin-stage"

    sync._sync_host(host, resources, stage_root, tmp_path / "conflua.exe")

    (stage,) = stage_root.iterdir()
    assert (stage / CLAUDE_MARKETPLACE_FILE).is_file()
    assert host.run.call_args_list == [
        call("plugin", "marketplace", "add", str(stage), "--scope", "user"),
        call("plugin", "update", sync.SELECTOR, "--scope", "user"),
    ]


def test_grok_switches_to_staged_source_using_native_commands(tmp_path: Path) -> None:
    host = Mock()
    host.name = "grok"
    stage_root = tmp_path / "plugin-stage"
    resources = resource_root()
    executable = tmp_path / "conflua.exe"
    plugin = sync._stage(resources, stage_root, executable, __version__) / sync.PLUGIN
    host.query.side_effect = [
        [{"name": "conflua", "version": "0.1.0", "source": str(resources / sync.PLUGIN)}],
        [{"name": "conflua", "version": __version__, "source": str(plugin)}],
    ]

    sync._sync_host(host, resources, stage_root, executable)

    assert host.run.call_args_list == [
        call("plugin", "validate", str(plugin)),
        call("plugin", "uninstall", "conflua", "--confirm", "--keep-data"),
        call("plugin", "install", str(plugin), "--trust"),
    ]


def test_desktop_attempts_all_four_hosts(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    thread = Mock()
    monkeypatch.setattr(sync, "Thread", thread)

    config = Mock()
    config.grok_config.return_value = GrokRuntimeConfig(command=("grok", "agent"), timeout=5)
    config.claude_config.return_value = ClaudeRuntimeConfig(
        command=("custom-claude",), timeout=5, https_proxy="http://proxy:1234"
    )
    sync.start_plugin_sync(config, tmp_path, tmp_path)

    workers = {entry.kwargs["args"][0]: entry.kwargs["args"][1] for entry in thread.call_args_list}
    assert workers.keys() == {"codex", "agy", "claude", "grok"}
    assert workers["grok"]() == ("grok", "")
    assert workers["claude"]() == ("custom-claude", "http://proxy:1234")
    assert thread.return_value.start.call_count == 4


def test_desktop_plugin_sync_uses_configured_grok_command_and_proxy(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    path = str(tmp_path / "custom-grok.exe")
    proxy = "http://localhost:1234"
    config = Mock()
    config.grok_config.return_value = GrokRuntimeConfig(
        command=(path, "--no-auto-update", "agent", "stdio"), timeout=5, https_proxy=proxy
    )
    thread = Mock()
    monkeypatch.setattr(sync, "Thread", thread)
    monkeypatch.setattr(shutil, "which", lambda command: path if command == path else None)
    resources = resource_root()
    stage = sync._stage(
        resources, tmp_path / "plugin-stage", Path(sys.executable).absolute(), __version__
    )
    installed = json.dumps(
        [{"name": "conflua", "version": __version__, "source": str(stage / sync.PLUGIN)}]
    )
    run = Mock(
        side_effect=[
            subprocess.CompletedProcess([], 0, stdout=output)
            for output in ("[]", "", "", installed)
        ]
    )
    monkeypatch.setattr(subprocess, "run", run)

    sync.start_plugin_sync(config, resources, tmp_path)
    (grok_worker,) = (
        entry.kwargs for entry in thread.call_args_list if entry.kwargs["args"][0] == "grok"
    )
    grok_worker["target"](*grok_worker["args"])

    assert [invocation.args[0][2:4] for invocation in run.call_args_list] == [
        ["plugin", "list"],
        ["plugin", "validate"],
        ["plugin", "install"],
        ["plugin", "list"],
    ]
    for invocation in run.call_args_list:
        assert invocation.args[0][:2] == [path, "--no-auto-update"]
        assert invocation.kwargs["env"]["HTTPS_PROXY"] == proxy
        assert invocation.kwargs["env"]["https_proxy"] == proxy


def test_host_failures_are_isolated_and_missing_hosts_skip(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    monkeypatch.setattr(shutil, "which", lambda command: None if command == "agy" else command)
    sync_host = Mock(side_effect=subprocess.TimeoutExpired("codex", 8))
    monkeypatch.setattr(sync, "_sync_host", sync_host)

    sync._sync_safely("codex", lambda: ("configured-codex", ""), tmp_path, tmp_path, tmp_path)
    sync._sync_safely("agy", lambda: ("agy", ""), tmp_path, tmp_path, tmp_path)

    assert sync_host.call_count == 1
    assert sync_host.call_args.args[0].executable == "configured-codex"
    assert "codex Conflua plugin synchronization failed" in caplog.text


@pytest.mark.parametrize("host_name", ["codex", "agy", "claude", "grok"])
def test_missing_client_does_not_create_stage_or_log_warning(
    host_name: sync.Host,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> None:
    monkeypatch.setattr(shutil, "which", lambda _: None)

    sync._sync_safely(host_name, lambda: (host_name, ""), tmp_path, tmp_path, tmp_path)

    assert list(tmp_path.iterdir()) == []
    assert caplog.records == []
