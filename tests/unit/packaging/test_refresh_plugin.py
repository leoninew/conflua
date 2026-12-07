import json
from importlib import import_module
from pathlib import Path

import pytest


def test_refresh_removes_only_installed_legacy_mcp(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.syspath_prepend(str(Path(__file__).resolve().parents[3] / "scripts"))
    script = import_module("refresh_plugin")
    source = tmp_path / "source"
    source.mkdir()
    destination = tmp_path / "installed"
    destination.mkdir()
    config = {"mcpServers": {"conflua": {"command": "conflua", "args": ["mcp"]}}}
    (source / ".mcp.json").write_text(json.dumps(config))
    command = str(tmp_path / "package/_internal/conflua-cli.exe")
    config["mcpServers"]["conflua"]["command"] = command
    config["mcpServers"]["conflua"]["args"] = []
    installed_mcp = destination / ".mcp.json"
    installed_mcp.write_text(json.dumps(config))
    legacy = destination / "mcp_config.json"
    legacy.touch()
    unrelated = destination / "other.json"
    unrelated.touch()

    files = script.package_files(source)
    assert script.refresh(source, destination, files, dry_run=True) == 2
    assert legacy.is_file() and json.loads(installed_mcp.read_bytes()) == config
    assert script.refresh(source, destination, files, dry_run=False) == 2
    assert not legacy.exists() and unrelated.is_file()
    assert json.loads(installed_mcp.read_bytes())["mcpServers"]["conflua"] == {
        "command": command,
        "args": ["mcp"],
    }
    assert script.refresh(source, destination, files, dry_run=False) == 0

    source_legacy = source / legacy.name
    source_legacy.touch()
    assert script.refresh(source, source, script.package_files(source), dry_run=False) == 0
    assert source_legacy.is_file()
