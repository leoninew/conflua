import errno
import json
import shutil
import subprocess
import sys
import time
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
    resources = resource_root()
    monkeypatch.setattr(sys, "platform", "win32")
    monkeypatch.setattr(sys, "frozen", True, raising=False)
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
    expected_claude["mcpServers"]["conflua"]["args"] = ["mcp"]
    expected_codex = json.loads(codex_raw)
    expected_codex["mcpServers"]["conflua"]["command"] = expected_command
    expected_codex["mcpServers"]["conflua"]["args"] = ["mcp"]
    staged_claude = stage / sync.PLUGIN / ".claude-plugin" / "mcp.json"
    staged_codex = stage / sync.PLUGIN / ".codex-plugin" / "mcp.json"
    assert json.loads(staged_claude.read_bytes()) == expected_claude
    assert json.loads(staged_codex.read_bytes()) == expected_codex
    assert claude_config.read_bytes() == claude_raw
    assert codex_config.read_bytes() == codex_raw
    assert not (stage / sync.PLUGIN / "mcp_config.json").exists()
    assert not (stage / sync.PLUGIN / ".mcp.json").exists()
    assert not (stage / sync.PLUGIN / "plugin.json").exists()


def test_stage_renders_dev_command_and_args_and_separates_stage_hash_from_frozen(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    resources = resource_root()
    stage_root = tmp_path / "plugin-stage"
    executable = tmp_path / ".venv" / "bin" / "python"

    monkeypatch.setattr(sys, "frozen", False, raising=False)
    dev_stage = sync._stage(resources, stage_root, executable, __version__)
    for relative_mcp in (".claude-plugin/mcp.json", ".codex-plugin/mcp.json"):
        staged = json.loads((dev_stage / sync.PLUGIN / relative_mcp).read_bytes())
        assert staged["mcpServers"]["conflua"]["command"] == str(executable)
        assert staged["mcpServers"]["conflua"]["args"] == ["-m", "conflua.cli", "mcp"]
    codex_staged = json.loads((dev_stage / sync.PLUGIN / ".codex-plugin/mcp.json").read_bytes())
    assert codex_staged["mcpServers"]["conflua"]["env_vars"] == [
        "CONFLUA_URL",
        "CONFLUA_HTTP_TIMEOUT",
    ]

    monkeypatch.setattr(sys, "frozen", True, raising=False)
    frozen_stage = sync._stage(resources, stage_root, executable, __version__)
    assert frozen_stage != dev_stage
    for relative_mcp in (".claude-plugin/mcp.json", ".codex-plugin/mcp.json"):
        staged = json.loads((frozen_stage / sync.PLUGIN / relative_mcp).read_bytes())
        assert staged["mcpServers"]["conflua"]["command"] == str(executable)
        assert staged["mcpServers"]["conflua"]["args"] == ["mcp"]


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
    sync.start_plugin_sync(config, resource_root(), tmp_path)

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
    monkeypatch.setattr(
        shutil,
        "which",
        lambda command: command if command in {"configured-codex", "broken-claude"} else None,
    )
    sync_host = Mock(
        side_effect=[
            subprocess.TimeoutExpired("codex", 8),
            OSError(errno.ENOEXEC, "Exec format error"),
        ]
    )
    monkeypatch.setattr(sync, "_sync_host", sync_host)

    sync._sync_safely("codex", lambda: ("configured-codex", ""), tmp_path, tmp_path, tmp_path)
    sync._sync_safely("claude", lambda: ("broken-claude", ""), tmp_path, tmp_path, tmp_path)
    sync._sync_safely("agy", lambda: ("agy", ""), tmp_path, tmp_path, tmp_path)

    assert sync_host.call_count == 2
    assert sync_host.call_args_list[0].args[0].executable == "configured-codex"
    assert sync_host.call_args_list[1].args[0].executable == "broken-claude"
    assert "codex Conflua plugin synchronization failed" in caplog.text
    assert "claude Conflua plugin synchronization failed" in caplog.text
    assert "Exec format error" in caplog.text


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


def test_host_cli_run_includes_bounded_stderr_and_falls_back_to_stdout(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    host = sync.HostCli("agy", "agy", tmp_path, {}, deadline=1000.0)
    monkeypatch.setattr(sync, "monotonic", lambda: 100.0)

    long_stderr = "\n  line one   detail  \n\nline two\nline three " + ("x" * 320) + "\nline four\n"
    monkeypatch.setattr(
        subprocess,
        "run",
        Mock(return_value=subprocess.CompletedProcess([], 1, stdout="ignored", stderr=long_stderr)),
    )
    with pytest.raises(RuntimeError) as exc_info:
        host.run("plugin", "install", str(tmp_path))
    message = str(exc_info.value)
    prefix = "plugin install " + str(tmp_path) + " exited with status 1: "
    assert message.startswith(prefix)
    detail = message.removeprefix(prefix)
    assert len(detail) == sync.OUTPUT_SUMMARY_LIMIT
    assert detail.startswith("line one detail | line two | line three ")
    assert detail.endswith("...")
    assert "line four" not in detail

    monkeypatch.setattr(
        subprocess,
        "run",
        Mock(
            return_value=subprocess.CompletedProcess(
                [], 2, stdout="  stdout line 1\nstdout line 2\n", stderr="   \n\t "
            )
        ),
    )
    with pytest.raises(
        RuntimeError, match=r"plugin list exited with status 2: stdout line 1 \| stdout line 2$"
    ):
        host.run("plugin", "list")

    monkeypatch.setattr(
        subprocess,
        "run",
        Mock(return_value=subprocess.CompletedProcess([], 3, stdout="", stderr="")),
    )
    with pytest.raises(RuntimeError, match=r"^plugin list exited with status 3$"):
        host.run("plugin", "list")


def test_host_cli_run_disables_agy_auto_update(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.delenv("AGY_CLI_DISABLE_AUTO_UPDATE", raising=False)
    monkeypatch.setenv("ORCA_PANE_KEY", "pane-leak")
    monkeypatch.setenv("TERM_PROGRAM", "Orca")
    monkeypatch.setenv("TERM_PROGRAM_VERSION", "1.0.0")
    monkeypatch.setattr(sync, "monotonic", lambda: 100.0)
    run = Mock(return_value=subprocess.CompletedProcess([], 0, stdout="[]", stderr=""))
    monkeypatch.setattr(subprocess, "run", run)

    agy_host = sync.HostCli("agy", "agy", tmp_path, {}, deadline=1000.0)
    agy_host.run("plugin", "list")
    agy_env = run.call_args.kwargs["env"]
    assert agy_env["AGY_CLI_DISABLE_AUTO_UPDATE"] == "true"
    assert not any(key.upper().startswith("ORCA_") for key in agy_env)
    assert not any(key.upper() in {"TERM_PROGRAM", "TERM_PROGRAM_VERSION"} for key in agy_env)
    assert run.call_args.kwargs["creationflags"] == getattr(subprocess, "CREATE_NO_WINDOW", 0)

    run.reset_mock()
    codex_host = sync.HostCli("codex", "codex", tmp_path, {}, deadline=1000.0)
    codex_host.run("plugin", "list")
    codex_env = run.call_args.kwargs["env"]
    assert isinstance(codex_env, dict)
    assert "AGY_CLI_DISABLE_AUTO_UPDATE" not in codex_env
    assert not any(key.upper().startswith("ORCA_") for key in codex_env)
    assert not any(key.upper() in {"TERM_PROGRAM", "TERM_PROGRAM_VERSION"} for key in codex_env)


def test_agy_windows_lock_retries_and_succeeds_without_fallback(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(sys, "platform", "win32")
    sleeps: list[float] = []
    monkeypatch.setattr(time, "sleep", sleeps.append)
    in_place = Mock()
    monkeypatch.setattr(sync, "_sync_directory_in_place", in_place)

    host = Mock()
    host.name = "agy"
    host.deadline = 1000.0
    monkeypatch.setattr(sync, "monotonic", lambda: 100.0)
    host.query.side_effect = [
        [installed("0.1.0", enabled=True)],
        [installed(__version__, enabled=True)],
        [installed(__version__, enabled=True)],
    ]
    host.run.side_effect = [
        "",
        RuntimeError("plugin install exited with status 1: rename Access is denied."),
        "",
    ]

    sync._sync_host(host, resource_root(), tmp_path / "plugin-stage", tmp_path / "conflua.exe")

    assert sleeps == [0.25]
    in_place.assert_not_called()
    assert host.run.call_count == 3


def test_agy_windows_lock_falls_back_to_in_place_sync_and_preserves_disabled_state(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    monkeypatch.setattr(sys, "platform", "win32")
    sleeps: list[float] = []
    monkeypatch.setattr(time, "sleep", sleeps.append)
    monkeypatch.setattr(sync, "monotonic", lambda: 100.0)

    resources = resource_root()
    target = tmp_path / "plugins" / "conflua"
    shutil.copytree(resources / sync.PLUGIN, target)
    manifest_file = target / ".antigravity-plugin" / "plugin.json"
    manifest_data = json.loads(manifest_file.read_bytes())
    manifest_data["version"] = "0.1.0"
    manifest_file.write_text(json.dumps(manifest_data), encoding="utf-8")
    stale_dir = target / "stale-dir" / "nested"
    stale_dir.mkdir(parents=True)
    stale_file = stale_dir / "old.txt"
    stale_file.write_text("stale", encoding="utf-8")

    unchanged_file = target / "skills" / "conflua" / "SKILL.md"
    assert unchanged_file.is_file()
    replace_targets: list[Path] = []
    original_replace = Path.replace

    def track_replace(self: Path, dest: Path) -> Path:
        replace_targets.append(dest)
        return original_replace(self, dest)

    monkeypatch.setattr(Path, "replace", track_replace)

    host = Mock()
    host.name = "agy"
    host.deadline = 1000.0
    old_record = {**installed("0.1.0", enabled=False), "path": str(target)}
    host.query.side_effect = [
        [old_record],
        [{**installed(__version__, enabled=True), "path": str(target)}],
        [{**installed(__version__, enabled=False), "path": str(target)}],
    ]

    def run_side_effect(*args: str) -> str:
        if args[:2] == ("plugin", "install"):
            raise RuntimeError(
                "plugin install exited with status 1: "
                "The process cannot access the file because it is being used by another process."
            )
        return ""

    host.run.side_effect = run_side_effect

    with caplog.at_level("WARNING"):
        sync._sync_host(host, resources, tmp_path / "plugin-stage", tmp_path / "conflua.exe")

    assert sleeps == [0.25, 0.5, 0.75]
    assert json.loads(manifest_file.read_bytes())["version"] == __version__
    assert not stale_file.exists()
    assert not (target / "stale-dir").exists()
    assert manifest_file in replace_targets
    assert unchanged_file not in replace_targets
    assert "syncing" in caplog.text and "in place" in caplog.text
    assert host.run.call_args_list[-1] == call("plugin", "disable", "conflua")


def test_agy_windows_lock_skips_retries_when_deadline_budget_is_exhausted(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(sys, "platform", "win32")
    sleeps: list[float] = []
    monkeypatch.setattr(time, "sleep", sleeps.append)
    monkeypatch.setattr(sync, "monotonic", lambda: 100.0)

    resources = resource_root()
    target = tmp_path / "plugins" / "conflua"
    shutil.copytree(resources / sync.PLUGIN, target)
    manifest_file = target / ".antigravity-plugin" / "plugin.json"
    manifest_data = json.loads(manifest_file.read_bytes())
    manifest_data["version"] = "0.1.0"
    manifest_file.write_text(json.dumps(manifest_data), encoding="utf-8")

    host = sync.HostCli("agy", "agy", tmp_path, {}, deadline=100.3)
    run_calls: list[tuple[str, ...]] = []

    def fake_run(self: sync.HostCli, *args: str, reserve: float = 0) -> str:
        run_calls.append(args)
        if args[:2] == ("plugin", "install"):
            raise RuntimeError("plugin install exited with status 1: Access is denied")
        return ""

    monkeypatch.setattr(sync.HostCli, "run", fake_run)
    monkeypatch.setattr(
        sync.HostCli,
        "query",
        Mock(
            side_effect=[
                [{**installed("0.1.0", enabled=True), "path": str(target)}],
                [{**installed(__version__, enabled=True), "path": str(target)}],
                [{**installed(__version__, enabled=True), "path": str(target)}],
            ]
        ),
    )

    sync._sync_host(host, resources, tmp_path / "plugin-stage", tmp_path / "conflua.exe")

    assert sleeps == []
    assert sum(1 for args in run_calls if args[:2] == ("plugin", "install")) == 1
    assert json.loads(manifest_file.read_bytes())["version"] == __version__


@pytest.mark.parametrize(
    ("platform", "error_msg", "target_kind"),
    [
        ("linux", "plugin install exited with status 1: Access is denied", "valid"),
        ("win32", "plugin install exited with status 1: invalid manifest", "valid"),
        ("win32", "plugin install exited with status 1: Access is denied", "wrong_name"),
        ("win32", "plugin install exited with status 1: Access is denied", "relative"),
        ("win32", "plugin install exited with status 1: Access is denied", "missing_manifest"),
        ("win32", "plugin install exited with status 1: Access is denied", "other_plugin"),
        ("win32", "plugin install exited with status 1: Access is denied", "link"),
    ],
)
def test_agy_windows_lock_rejects_unsafe_targets_and_non_windows_platforms(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    platform: str,
    error_msg: str,
    target_kind: str,
) -> None:
    monkeypatch.setattr(sys, "platform", platform)
    monkeypatch.setattr(time, "sleep", lambda _s: None)
    monkeypatch.setattr(sync, "monotonic", lambda: 100.0)

    resources = resource_root()
    if target_kind == "wrong_name":
        target = tmp_path / "plugins" / "not-conflua"
    else:
        target = tmp_path / "plugins" / "conflua"
    shutil.copytree(resources / sync.PLUGIN, target)
    manifest_file = target / ".antigravity-plugin" / "plugin.json"
    if target_kind == "missing_manifest":
        manifest_file.unlink()
    elif target_kind == "other_plugin":
        manifest_file.write_text(
            json.dumps({"name": "other", "version": "0.1.0"}), encoding="utf-8"
        )
    else:
        data = json.loads(manifest_file.read_bytes())
        data["version"] = "0.1.0"
        manifest_file.write_text(json.dumps(data), encoding="utf-8")

    if target_kind == "link":
        monkeypatch.setattr(sync, "_is_link_or_junction", lambda p: p == target)

    reported_path = "plugins/conflua" if target_kind == "relative" else str(target)
    host = Mock()
    host.name = "agy"
    host.deadline = 1000.0
    host.query.return_value = [{**installed("0.1.0", enabled=True), "path": reported_path}]

    def run_side_effect(*args: str) -> str:
        if args[:2] == ("plugin", "install"):
            raise RuntimeError(error_msg)
        return ""

    host.run.side_effect = run_side_effect

    with pytest.raises(RuntimeError, match="exited with status 1"):
        sync._sync_host(host, resources, tmp_path / "plugin-stage", tmp_path / "conflua.exe")

    if manifest_file.exists() and target_kind != "other_plugin":
        assert json.loads(manifest_file.read_bytes())["version"] == "0.1.0"


def test_sync_directory_in_place_retries_transient_permission_error_and_blocks_links(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    sleeps: list[float] = []
    monkeypatch.setattr(time, "sleep", sleeps.append)

    source = tmp_path / "src"
    dest = tmp_path / "dest"
    source.mkdir()
    dest.mkdir()
    (source / "a.txt").write_text("new-a", encoding="utf-8")
    (dest / "a.txt").write_text("old-a", encoding="utf-8")
    (dest / "stale.txt").write_text("stale", encoding="utf-8")

    original_replace = Path.replace
    attempts = {"replace": 0}

    def flaky_replace(self: Path, target: Path) -> Path:
        attempts["replace"] += 1
        if attempts["replace"] == 1:
            raise PermissionError("locked once")
        return original_replace(self, target)

    monkeypatch.setattr(Path, "replace", flaky_replace)

    sync._sync_directory_in_place(source, dest)

    assert attempts["replace"] == 2
    assert sleeps == [0.15]
    assert (dest / "a.txt").read_text(encoding="utf-8") == "new-a"
    assert not (dest / "stale.txt").exists()

    linked_file = dest / "a.txt"
    monkeypatch.setattr(sync, "_is_link_or_junction", lambda p: p == linked_file)
    with pytest.raises(RuntimeError, match="Refusing to overwrite linked plugin file"):
        sync._sync_directory_in_place(source, dest)


def test_same_version_stale_mcp_path_repairs_claude_and_preserves_disabled_state(
    tmp_path: Path,
) -> None:
    resources = resource_root()
    executable = tmp_path / "new-app" / "conflua.exe"
    executable.parent.mkdir(parents=True)
    executable.touch()
    missing_old_exe = tmp_path / "deleted-app" / "conflua.exe"

    host = Mock()
    host.name = "claude"
    old_plugin = {
        "id": sync.SELECTOR,
        "version": __version__,
        "folderVersion": __version__,
        "scope": "user",
        "enabled": False,
        "mcpServers": {"conflua": {"command": str(missing_old_exe), "args": ["mcp"]}},
    }
    host.query.side_effect = [
        [old_plugin],
        [{"name": sync.MARKETPLACE, "source": "directory", "path": str(resources)}],
        [{**old_plugin, "mcpServers": {"conflua": {"command": str(executable), "args": ["mcp"]}}}],
    ]
    stage_root = tmp_path / "plugin-stage"

    sync._sync_host(host, resources, stage_root, executable)

    (stage,) = stage_root.iterdir()
    assert host.run.call_args_list == [
        call("plugin", "marketplace", "add", str(stage), "--scope", "user"),
        call("plugin", "uninstall", sync.SELECTOR, "--scope", "user"),
        call("plugin", "install", sync.SELECTOR, "--scope", "user"),
        call("plugin", "disable", sync.SELECTOR, "--scope", "user"),
    ]


def test_same_version_stale_mcp_path_repairs_claude_via_folder_mcp_fallback(
    tmp_path: Path,
) -> None:
    executable = tmp_path / "new-app" / "conflua.exe"
    executable.parent.mkdir(parents=True)
    executable.touch()

    old_folder = tmp_path / "old-folder"
    mcp_file = old_folder / ".claude-plugin" / "mcp.json"
    mcp_file.parent.mkdir(parents=True)
    mcp_file.write_text(
        json.dumps(
            {"mcpServers": {"conflua": {"command": str(tmp_path / "gone" / "conflua.exe")}}}
        ),
        encoding="utf-8",
    )

    assert sync._needs_same_version_mcp_repair(
        "claude",
        {"id": sync.SELECTOR, "readFromFolder": str(old_folder)},
        executable,
    )


@pytest.mark.parametrize("missing_source_dir", [False, True])
def test_same_version_stale_mcp_path_repairs_codex_and_preserves_disabled_state(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, missing_source_dir: bool
) -> None:
    resources = resource_root()
    executable = tmp_path / "new-app" / "conflua.exe"
    executable.parent.mkdir(parents=True)
    executable.touch()

    old_source = tmp_path / "old-stage" / sync.PLUGIN
    if not missing_source_dir:
        mcp_file = old_source / ".codex-plugin" / "mcp.json"
        mcp_file.parent.mkdir(parents=True)
        mcp_file.write_text(
            json.dumps(
                {"mcpServers": {"conflua": {"command": str(tmp_path / "deleted" / "conflua.exe")}}}
            ),
            encoding="utf-8",
        )

    host = Mock()
    host.name = "codex"
    host.command_timeout = sync.COMMAND_TIMEOUT
    old_record = {
        **installed(__version__, enabled=False),
        "source": {"source": "local", "path": str(old_source)},
    }
    host.query.side_effect = [
        {"installed": [old_record]},
        {"marketplaces": [{"name": sync.MARKETPLACE, "root": str(tmp_path / "deleted-old-root")}]},
        {"installed": [installed(__version__, enabled=False)]},
    ]
    edit = Mock()
    monkeypatch.setattr(sync, "_codex_edit", edit)
    stage_root = tmp_path / "plugin-stage"

    sync._sync_host(host, resources, stage_root, executable)

    (stage,) = stage_root.iterdir()
    assert edit.call_args_list == [
        call(host, f"marketplaces.{sync.MARKETPLACE}.source", str(stage)),
        call(host, f"plugins.{sync.SELECTOR}.enabled", False),
    ]
    host.run.assert_called_once_with(
        "plugin", "add", sync.SELECTOR, "--json", reserve=2 * sync.COMMAND_TIMEOUT
    )


@pytest.mark.parametrize("missing_install_dir", [False, True])
def test_same_version_stale_mcp_path_repairs_grok_and_preserves_disabled_state(
    tmp_path: Path, missing_install_dir: bool
) -> None:
    resources = resource_root()
    executable = tmp_path / "new-app" / "conflua.exe"
    executable.parent.mkdir(parents=True)
    executable.touch()

    grok_home = tmp_path / "grok-home"
    grok_home.mkdir()
    config_toml = grok_home / "config.toml"
    config_toml.write_text('[plugins]\nenabled = []\ndisabled = ["conflua"]\n', encoding="utf-8")
    old_install_path = grok_home / "installed-plugins" / "repo-old"
    if not missing_install_dir:
        mcp_file = old_install_path / ".claude-plugin" / "mcp.json"
        mcp_file.parent.mkdir(parents=True)
        mcp_file.write_text(
            json.dumps(
                {"mcpServers": {"conflua": {"command": str(tmp_path / "deleted" / "conflua.exe")}}}
            ),
            encoding="utf-8",
        )

    stage_root = tmp_path / "plugin-stage"
    new_plugin = sync._stage(resources, stage_root, executable, __version__) / sync.PLUGIN
    host = Mock()
    host.name = "grok"
    old_record = {
        "name": "conflua",
        "version": __version__,
        "status": "installed",
        "path": str(old_install_path),
        "source": str(tmp_path / "old-stage" / sync.PLUGIN),
    }
    new_record = {
        "name": "conflua",
        "version": __version__,
        "status": "installed",
        "path": str(grok_home / "installed-plugins" / "repo-new"),
        "source": str(new_plugin),
    }
    host.query.side_effect = [[old_record], [new_record]]

    sync._sync_host(host, resources, stage_root, executable)

    assert host.run.call_args_list == [
        call("plugin", "validate", str(new_plugin)),
        call("plugin", "uninstall", "conflua", "--confirm", "--keep-data"),
        call("plugin", "install", str(new_plugin), "--trust"),
        call("plugin", "disable", "conflua"),
    ]


@pytest.mark.parametrize("frozen", [False, True])
@pytest.mark.parametrize(
    ("host_name", "version", "command_kind"),
    [
        ("claude", __version__, "bare"),
        ("claude", __version__, "existing"),
        ("claude", "99.0.0", "missing"),
        ("codex", __version__, "bare"),
        ("codex", __version__, "existing"),
        ("grok", __version__, "bare"),
        ("grok", __version__, "existing"),
        ("agy", __version__, "missing"),
    ],
)
def test_same_version_stays_read_only_when_repair_is_not_warranted(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    frozen: bool,
    host_name: sync.Host,
    version: str,
    command_kind: str,
) -> None:
    resources = resource_root()
    monkeypatch.setattr(sys, "frozen", frozen, raising=False)
    expected_args = ["mcp"] if frozen else ["-m", "conflua.cli", "mcp"]
    executable = tmp_path / "current" / ("conflua.exe" if frozen else "python")
    executable.parent.mkdir(parents=True)
    executable.touch()

    existing_other = tmp_path / "other-valid" / ("conflua.exe" if frozen else "python")
    existing_other.parent.mkdir(parents=True)
    existing_other.touch()

    command = {
        "bare": "conflua",
        "existing": str(existing_other),
        "missing": str(tmp_path / "deleted" / "conflua.exe"),
    }[command_kind]
    recorded_args = ["mcp"] if command_kind == "bare" else expected_args

    record: dict[str, object] = installed(version)
    if host_name == "claude":
        record.update(
            id=sync.SELECTOR,
            scope="user",
            mcpServers={"conflua": {"command": command, "args": recorded_args}},
        )
    elif host_name == "codex":
        plugin_dir = tmp_path / "codex-plugin"
        mcp_file = plugin_dir / ".codex-plugin" / "mcp.json"
        mcp_file.parent.mkdir(parents=True)
        mcp_file.write_text(
            json.dumps({"mcpServers": {"conflua": {"command": command, "args": recorded_args}}}),
            encoding="utf-8",
        )
        record["source"] = {"source": "local", "path": str(plugin_dir)}
    elif host_name == "grok":
        plugin_dir = tmp_path / "grok-plugin"
        mcp_file = plugin_dir / ".claude-plugin" / "mcp.json"
        mcp_file.parent.mkdir(parents=True)
        mcp_file.write_text(
            json.dumps({"mcpServers": {"conflua": {"command": command, "args": recorded_args}}}),
            encoding="utf-8",
        )
        record["path"] = str(plugin_dir)

    host = Mock()
    host.name = host_name
    host.query.return_value = {"installed": [record]} if host_name == "codex" else [record]
    stage_root = tmp_path / "plugin-stage"

    sync._sync_host(host, resources, stage_root, executable)

    host.run.assert_not_called()
    assert not stage_root.exists()


@pytest.mark.parametrize("host_name", ["claude", "codex", "grok"])
@pytest.mark.parametrize(
    ("frozen", "stale_args"),
    [
        (False, ["mcp"]),
        (True, ["-m", "conflua.cli", "mcp"]),
        (False, None),
    ],
)
def test_same_version_mismatched_mcp_args_triggers_repair(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    host_name: sync.Host,
    frozen: bool,
    stale_args: list[str] | None,
) -> None:
    monkeypatch.setattr(sys, "frozen", frozen, raising=False)
    executable = tmp_path / "current" / ("conflua.exe" if frozen else "python")
    executable.parent.mkdir(parents=True)
    executable.touch()

    server_spec: dict[str, object] = {"command": str(executable)}
    if stale_args is not None:
        server_spec["args"] = stale_args

    record: dict[str, object] = installed(__version__)
    if host_name == "claude":
        record.update(id=sync.SELECTOR, scope="user", mcpServers={"conflua": server_spec})
    elif host_name == "codex":
        plugin_dir = tmp_path / "codex-plugin"
        mcp_file = plugin_dir / ".codex-plugin" / "mcp.json"
        mcp_file.parent.mkdir(parents=True)
        mcp_file.write_text(
            json.dumps({"mcpServers": {"conflua": server_spec}}),
            encoding="utf-8",
        )
        record["source"] = {"source": "local", "path": str(plugin_dir)}
    elif host_name == "grok":
        plugin_dir = tmp_path / "grok-plugin"
        mcp_file = plugin_dir / ".claude-plugin" / "mcp.json"
        mcp_file.parent.mkdir(parents=True)
        mcp_file.write_text(
            json.dumps({"mcpServers": {"conflua": server_spec}}),
            encoding="utf-8",
        )
        record["path"] = str(plugin_dir)

    assert sync._needs_same_version_mcp_repair(host_name, record, executable) is True


def test_claude_same_version_repair_falls_back_to_folder_mcp_when_inline_args_omitted(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(sys, "frozen", False, raising=False)
    executable = tmp_path / "venv" / "bin" / "python"
    executable.parent.mkdir(parents=True)
    executable.touch()

    folder = tmp_path / "claude-plugin"
    mcp_file = folder / ".claude-plugin" / "mcp.json"
    mcp_file.parent.mkdir(parents=True)
    mcp_file.write_text(
        json.dumps(
            {
                "mcpServers": {
                    "conflua": {
                        "command": str(executable),
                        "args": ["-m", "conflua.cli", "mcp"],
                    }
                }
            }
        ),
        encoding="utf-8",
    )

    assert (
        sync._needs_same_version_mcp_repair(
            "claude",
            {
                "id": sync.SELECTOR,
                "mcpServers": {"conflua": {"command": str(executable)}},
                "installPath": str(folder),
            },
            executable,
        )
        is False
    )


def test_same_version_dev_mode_args_mismatch_repairs_codex_to_module_invocation(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    resources = resource_root()
    monkeypatch.setattr(sys, "frozen", False, raising=False)
    executable = tmp_path / ".venv" / "bin" / "python"
    executable.parent.mkdir(parents=True)
    executable.touch()

    old_source = tmp_path / "old-stage" / sync.PLUGIN
    mcp_file = old_source / ".codex-plugin" / "mcp.json"
    mcp_file.parent.mkdir(parents=True)
    mcp_file.write_text(
        json.dumps({"mcpServers": {"conflua": {"command": str(executable), "args": ["mcp"]}}}),
        encoding="utf-8",
    )

    host = Mock()
    host.name = "codex"
    host.command_timeout = sync.COMMAND_TIMEOUT
    old_record = {
        **installed(__version__, enabled=False),
        "source": {"source": "local", "path": str(old_source)},
    }
    host.query.side_effect = [
        {"installed": [old_record]},
        {"marketplaces": [{"name": sync.MARKETPLACE, "root": str(tmp_path / "deleted-old-root")}]},
        {"installed": [installed(__version__, enabled=False)]},
    ]
    edit = Mock()
    monkeypatch.setattr(sync, "_codex_edit", edit)
    stage_root = tmp_path / "plugin-stage"

    sync._sync_host(host, resources, stage_root, executable)

    (stage,) = stage_root.iterdir()
    staged_codex = json.loads((stage / sync.PLUGIN / ".codex-plugin" / "mcp.json").read_bytes())
    assert staged_codex["mcpServers"]["conflua"]["command"] == str(executable)
    assert staged_codex["mcpServers"]["conflua"]["args"] == ["-m", "conflua.cli", "mcp"]
    assert edit.call_args_list == [
        call(host, f"marketplaces.{sync.MARKETPLACE}.source", str(stage)),
        call(host, f"plugins.{sync.SELECTOR}.enabled", False),
    ]
    host.run.assert_called_once_with(
        "plugin", "add", sync.SELECTOR, "--json", reserve=2 * sync.COMMAND_TIMEOUT
    )


def test_codex_allows_repointing_when_old_stage_directory_was_deleted(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    host = Mock()
    host.name = "codex"
    host.command_timeout = sync.COMMAND_TIMEOUT
    missing_old = tmp_path / "deleted-old-stage"
    host.query.return_value = {
        "marketplaces": [{"name": sync.MARKETPLACE, "root": str(missing_old)}]
    }
    edit = Mock()
    monkeypatch.setattr(sync, "_codex_edit", edit)
    stage = (tmp_path / "new-stage").resolve()

    sync._codex_install(host, stage, True)

    edit.assert_called_once_with(host, f"marketplaces.{sync.MARKETPLACE}.source", str(stage))
    host.run.assert_called_once_with("plugin", "add", sync.SELECTOR, "--json")


def test_codex_heals_missing_marketplace_when_plugin_list_fails_and_refuses_existing_dir(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    resources = resource_root()
    executable = tmp_path / "app" / "conflua.exe"
    executable.parent.mkdir(parents=True)
    executable.touch()

    codex_home = tmp_path / "codex-home"
    codex_home.mkdir()
    missing_stage = tmp_path / "deleted-stage"
    (codex_home / "config.toml").write_text(
        f"[marketplaces.{sync.MARKETPLACE}]\nsource_type = \"local\"\nsource = '{missing_stage}'\n",
        encoding="utf-8",
    )

    host = sync.HostCli(
        "codex", "codex", tmp_path, {"CODEX_HOME": str(codex_home)}, deadline=1000.0
    )
    monkeypatch.setattr(sync, "monotonic", lambda: 100.0)
    stage_root = tmp_path / "plugin-stage"
    expected_stage = sync._stage(resources, stage_root, executable, __version__)

    query_mock = Mock(
        side_effect=[
            RuntimeError("plugin list --marketplace exited with status 1: missing manifest"),
            {"installed": [installed(__version__, enabled=False)]},
            {"marketplaces": [{"name": sync.MARKETPLACE, "root": str(expected_stage)}]},
            {"installed": [installed(__version__, enabled=False)]},
        ]
    )
    run_mock = Mock(return_value="{}")
    edit_mock = Mock()
    monkeypatch.setattr(sync.HostCli, "query", query_mock)
    monkeypatch.setattr(sync.HostCli, "run", run_mock)
    monkeypatch.setattr(sync, "_codex_edit", edit_mock)

    sync._sync_host(host, resources, stage_root, executable)

    assert edit_mock.call_args_list == [
        call(host, f"marketplaces.{sync.MARKETPLACE}.source", str(expected_stage)),
        call(host, f"plugins.{sync.SELECTOR}.enabled", False),
    ]
    run_mock.assert_called_once_with(
        "plugin", "add", sync.SELECTOR, "--json", reserve=2 * sync.COMMAND_TIMEOUT
    )

    # Existing custom directory must NOT be healed/overwritten
    existing_dir = tmp_path / "existing-custom-market"
    existing_dir.mkdir()
    (codex_home / "config.toml").write_text(
        f"[marketplaces.{sync.MARKETPLACE}]\nsource_type = \"local\"\nsource = '{existing_dir}'\n",
        encoding="utf-8",
    )
    edit_mock.reset_mock()
    monkeypatch.setattr(
        sync.HostCli,
        "query",
        Mock(side_effect=RuntimeError("plugin list --marketplace exited with status 1: broken")),
    )
    with pytest.raises(RuntimeError, match="broken"):
        sync._sync_host(host, resources, stage_root, executable)
    edit_mock.assert_not_called()


def test_grok_preserves_disabled_state_and_verifies_after_install(tmp_path: Path) -> None:
    resources = resource_root()
    executable = tmp_path / "conflua.exe"
    stage_root = tmp_path / "plugin-stage"
    plugin = sync._stage(resources, stage_root, executable, __version__) / sync.PLUGIN

    # Case 1: disabled via Grok config.toml (real CLI behavior)
    grok_home = tmp_path / "grok-home"
    grok_home.mkdir()
    config_toml = grok_home / "config.toml"
    config_toml.write_text('[plugins]\nenabled = []\ndisabled = ["conflua"]\n', encoding="utf-8")
    inst_path = grok_home / "installed-plugins" / "repo-a"
    inst_path.mkdir(parents=True)

    host = Mock()
    host.name = "grok"
    host.query.side_effect = [
        [
            {
                "name": "conflua",
                "version": "0.1.0",
                "status": "installed",
                "path": str(inst_path),
                "source": str(resources / sync.PLUGIN),
            }
        ],
        [
            {
                "name": "conflua",
                "version": __version__,
                "status": "installed",
                "path": str(inst_path),
                "source": str(plugin),
            }
        ],
    ]

    def run_and_toggle(*args: str) -> str:
        if args[:2] == ("plugin", "install"):
            config_toml.write_text(
                '[plugins]\nenabled = ["conflua"]\ndisabled = ["conflua"]\n', encoding="utf-8"
            )
        elif args == ("plugin", "disable", "conflua"):
            config_toml.write_text(
                '[plugins]\nenabled = []\ndisabled = ["conflua"]\n', encoding="utf-8"
            )
        return ""

    host.run.side_effect = run_and_toggle
    sync._sync_host(host, resources, stage_root, executable)
    assert host.run.call_args_list == [
        call("plugin", "validate", str(plugin)),
        call("plugin", "uninstall", "conflua", "--confirm", "--keep-data"),
        call("plugin", "install", str(plugin), "--trust"),
        call("plugin", "disable", "conflua"),
    ]

    # Case 2: verification fails if disabled state is not restored after install
    host_bad = Mock()
    host_bad.name = "grok"
    host_bad.query.side_effect = [
        [
            {
                "name": "conflua",
                "version": "0.1.0",
                "status": "disabled",
                "source": str(resources / sync.PLUGIN),
            }
        ],
        [{"name": "conflua", "version": __version__, "enabled": True, "source": str(plugin)}],
    ]
    with pytest.raises(RuntimeError, match="version and enabled state"):
        sync._sync_host(host_bad, resources, stage_root, executable)


def test_sync_safely_uses_unified_default_directory_fallback_for_codex_and_agy(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    local_app_data = tmp_path / "Local"
    codex_exe = local_app_data / "Programs" / "OpenAI" / "Codex" / "bin" / "codex.exe"
    agy_exe = local_app_data / "agy" / "bin" / "agy.exe"
    monkeypatch.setattr(sys, "platform", "win32")
    monkeypatch.setattr(Path, "home", lambda: tmp_path)
    monkeypatch.setenv("LOCALAPPDATA", str(local_app_data))
    monkeypatch.setattr(
        "conflua.infrastructure.agent_setup.locator._read_windows_registry_path",
        lambda: [],
    )
    known = {str(codex_exe), str(agy_exe)}
    monkeypatch.setattr(shutil, "which", lambda cmd: cmd if cmd in known else None)

    synced: list[tuple[str, str]] = []
    monkeypatch.setattr(
        sync,
        "_sync_host",
        lambda host, *_args: synced.append((host.name, host.executable)),
    )

    sync._sync_safely("codex", lambda: ("codex", ""), tmp_path, tmp_path, tmp_path)
    sync._sync_safely("agy", lambda: ("agy", ""), tmp_path, tmp_path, tmp_path)

    assert synced == [("codex", str(codex_exe)), ("agy", str(agy_exe))]


def test_sync_host_plugin_async_spawns_single_host_worker(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    thread = Mock()
    monkeypatch.setattr(sync, "Thread", thread)

    config = Mock()
    config.antigravity_config.return_value = Mock(
        command=("agy", "acp", "--stdio"),
        https_proxy="http://127.0.0.1:7897",
    )

    triggered = sync.sync_host_plugin_async("antigravity", config, resource_root(), tmp_path)

    assert triggered is True
    thread.assert_called_once()
    kwargs = thread.call_args.kwargs
    assert kwargs["args"][0] == "agy"
    assert kwargs["args"][1]() == ("agy", "http://127.0.0.1:7897")
    assert kwargs["name"] == "conflua-plugin-sync-agy"
    assert kwargs["daemon"] is True
    thread.return_value.start.assert_called_once()


def test_plugin_sync_skips_when_bundled_plugin_is_missing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    thread = Mock()
    monkeypatch.setattr(sync, "Thread", thread)
    config = Mock()

    sync.start_plugin_sync(config, tmp_path, tmp_path)
    triggered = sync.sync_host_plugin_async("codex", config, tmp_path, tmp_path)

    assert triggered is False
    thread.assert_not_called()


def test_stage_fingerprint_tracks_skill_content_and_ignores_pycache(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    resources = tmp_path / "resources"
    shutil.copytree(resource_root() / sync.PLUGIN, resources / sync.PLUGIN)
    for relative in (sync.MARKETPLACE_FILE, CLAUDE_MARKETPLACE_FILE):
        dst = resources / relative
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(resource_root() / relative, dst)

    stage_root = tmp_path / "plugin-stage"
    executable = tmp_path / ".venv" / "bin" / "python"
    monkeypatch.setattr(sys, "frozen", False, raising=False)

    initial_stage = sync._stage(resources, stage_root, executable, __version__)

    pycache = resources / sync.PLUGIN / "skills" / "flow" / "scripts" / "__pycache__"
    pycache.mkdir(parents=True, exist_ok=True)
    (pycache / "create_document.cpython-312.pyc").write_bytes(b"bytecode")
    assert sync._stage(resources, stage_root, executable, __version__) == initial_stage
    assert not (
        initial_stage / sync.PLUGIN / "skills" / "flow" / "scripts" / "__pycache__"
    ).exists()

    flow_skill = resources / sync.PLUGIN / "skills" / "flow" / "SKILL.md"
    flow_skill.write_text(flow_skill.read_text(encoding="utf-8") + "\n# tweak\n", encoding="utf-8")
    updated_stage = sync._stage(resources, stage_root, executable, __version__)
    assert updated_stage != initial_stage
    assert "# tweak" in (updated_stage / sync.PLUGIN / "skills" / "flow" / "SKILL.md").read_text(
        encoding="utf-8"
    )


@pytest.mark.parametrize("host_name", ["codex", "agy", "claude", "grok"])
def test_same_version_skill_drift_refreshes_and_matching_skills_stay_read_only(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, host_name: sync.Host
) -> None:
    resources = resource_root()
    monkeypatch.setattr(sys, "frozen", False, raising=False)
    executable = tmp_path / ".venv" / "bin" / "python"
    executable.parent.mkdir(parents=True)
    executable.touch()

    installed_dir = tmp_path / f"installed-{host_name}"
    shutil.copytree(resources / sync.PLUGIN, installed_dir)
    for relative_mcp in (".claude-plugin/mcp.json", ".codex-plugin/mcp.json"):
        mcp_file = installed_dir / relative_mcp
        config = json.loads(mcp_file.read_bytes())
        config["mcpServers"]["conflua"]["command"] = str(executable)
        config["mcpServers"]["conflua"]["args"] = ["-m", "conflua.cli", "mcp"]
        mcp_file.write_text(json.dumps(config), encoding="utf-8")

    def build_record(*, source_stage: Path | None = None) -> dict[str, object]:
        record: dict[str, object] = installed(__version__, enabled=True)
        if host_name == "claude":
            record.update(id=sync.SELECTOR, scope="user", installPath=str(installed_dir))
        elif host_name == "codex":
            record["source"] = {"source": "local", "path": str(installed_dir)}
        elif host_name == "grok":
            record["path"] = str(installed_dir)
            record["source"] = str(
                (source_stage / sync.PLUGIN) if source_stage else (tmp_path / "old-stage")
            )
        else:
            record["path"] = str(installed_dir)
        return record

    # Matching skills at same version must stay read-only
    readonly_host = Mock()
    readonly_host.name = host_name
    matching_record = build_record()
    readonly_host.query.return_value = (
        {"installed": [matching_record]} if host_name == "codex" else [matching_record]
    )
    readonly_stage_root = tmp_path / f"stage-readonly-{host_name}"
    sync._sync_host(readonly_host, resources, readonly_stage_root, executable)
    readonly_host.run.assert_not_called()
    assert not readonly_stage_root.exists()

    # Simulate stale skill directory (legacy specflow instead of flow)
    shutil.rmtree(installed_dir / "skills" / "flow")
    legacy_dir = installed_dir / "skills" / "specflow"
    legacy_dir.mkdir(parents=True)
    (legacy_dir / "SKILL.md").write_text("---\nname: specflow\n---\n", encoding="utf-8")

    stage_root = tmp_path / f"stage-refresh-{host_name}"
    expected_stage = sync._stage(resources, stage_root, executable, __version__)
    edit = Mock()
    monkeypatch.setattr(sync, "_codex_edit", edit)

    host = Mock()
    host.name = host_name
    host.command_timeout = sync.COMMAND_TIMEOUT
    stale_record = build_record()
    refreshed_record = build_record(source_stage=expected_stage)
    if host_name == "codex":
        host.query.side_effect = [
            {"installed": [stale_record]},
            {"marketplaces": [{"name": sync.MARKETPLACE, "root": str(tmp_path / "old-market")}]},
            {"installed": [refreshed_record]},
        ]
    elif host_name == "claude":
        host.query.side_effect = [
            [stale_record],
            [{"name": sync.MARKETPLACE, "source": "directory", "path": str(resources)}],
            [refreshed_record],
        ]
    elif host_name == "grok":
        host.query.side_effect = [[stale_record], [refreshed_record]]
    else:
        host.query.side_effect = [[stale_record], [refreshed_record], [refreshed_record]]

    sync._sync_host(host, resources, stage_root, executable)

    assert host.run.called
    assert (expected_stage / sync.PLUGIN / "skills" / "flow" / "SKILL.md").is_file()
    assert not (expected_stage / sync.PLUGIN / "skills" / "specflow").exists()
