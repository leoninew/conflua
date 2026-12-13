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
    for rel in (".claude-plugin/mcp.json", ".codex-plugin/mcp.json"):
        src_mcp = source / rel
        src_mcp.parent.mkdir(parents=True, exist_ok=True)
        src_mcp.write_text(json.dumps(config))
    command = str(tmp_path / "package/_internal/conflua-cli.exe")
    installed_config = {"mcpServers": {"conflua": {"command": command, "args": []}}}
    installed_mcps = []
    for rel in (".claude-plugin/mcp.json", ".codex-plugin/mcp.json"):
        dst_mcp = destination / rel
        dst_mcp.parent.mkdir(parents=True, exist_ok=True)
        dst_mcp.write_text(json.dumps(installed_config))
        installed_mcps.append(dst_mcp)
    legacy_files = [
        destination / "mcp_config.json",
        destination / ".mcp.json",
        destination / "plugin.json",
    ]
    for legacy in legacy_files:
        legacy.touch()
    unrelated = destination / "other.json"
    unrelated.touch()

    files = script.package_files(source)
    assert script.refresh(source, destination, files, dry_run=True) == 5
    assert all(f.is_file() for f in legacy_files)
    assert json.loads(installed_mcps[0].read_bytes()) == installed_config
    assert script.refresh(source, destination, files, dry_run=False) == 5
    assert all(not f.exists() for f in legacy_files) and unrelated.is_file()
    for dst_mcp in installed_mcps:
        assert json.loads(dst_mcp.read_bytes())["mcpServers"]["conflua"] == {
            "command": command,
            "args": ["mcp"],
        }
    assert script.refresh(source, destination, files, dry_run=False) == 0

    source_legacy = source / "mcp_config.json"
    source_legacy.touch()
    assert script.refresh(source, source, script.package_files(source), dry_run=False) == 0
    assert source_legacy.is_file()
