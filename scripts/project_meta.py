"""Standard-library repository metadata and plugin manifest validation helpers."""

from __future__ import annotations

import json
import sys
import tomllib
from pathlib import Path, PurePosixPath

WORKSPACE_CARGO_TOML = Path("Cargo.toml")
TAURI_CARGO_MANIFEST = Path("desktop") / "Cargo.toml"
CLI_RECEIPT_FILENAME = ".conflua-cli-receipt.json"
CLI_RECEIPT_KIND = "conflua-rust-cli"


def cli_binary_name(platform: str | None = None) -> str:
    """Return the installed Conflua CLI filename for the target platform."""
    active_platform = sys.platform if platform is None else platform
    return "conflua.exe" if active_platform == "win32" else "conflua"


CONFLUA_MARKETPLACE = "conflua-local"
CONFLUA_PLUGIN_DIR = Path("plugins/conflua")
CONFLUA_MARKETPLACE_FILE = Path(".agents/plugins/marketplace.json")
CLAUDE_MARKETPLACE_FILE = Path(".claude-plugin/marketplace.json")
AGY_PLUGIN_MANIFEST = ".antigravity-plugin/plugin.json"
CODEX_PLUGIN_MANIFEST = ".codex-plugin/plugin.json"
CLAUDE_PLUGIN_MANIFEST = ".claude-plugin/plugin.json"
CLAUDE_PLUGIN_MCP = ".claude-plugin/mcp.json"
CODEX_PLUGIN_MCP = ".codex-plugin/mcp.json"
CONFLUA_PLUGIN_MANIFESTS = (
    AGY_PLUGIN_MANIFEST,
    CODEX_PLUGIN_MANIFEST,
    CLAUDE_PLUGIN_MANIFEST,
)
CONFLUA_PLUGIN_MCP_FILES = (
    CLAUDE_PLUGIN_MCP,
    CODEX_PLUGIN_MCP,
)


def _load_toml(path: Path) -> dict[str, object]:
    with path.open("rb") as file:
        data = tomllib.load(file)
    return data


def read_workspace_version(repo_root: Path) -> str:
    """Read ``[workspace.package].version`` from the repository root ``Cargo.toml``."""
    cargo_toml = repo_root / WORKSPACE_CARGO_TOML
    if not cargo_toml.is_file():
        raise FileNotFoundError(f"Workspace Cargo manifest not found: {cargo_toml}")
    data = _load_toml(cargo_toml)
    workspace = data.get("workspace")
    package = workspace.get("package") if isinstance(workspace, dict) else None
    version = package.get("version") if isinstance(package, dict) else None
    if not isinstance(version, str) or not version.strip():
        raise ValueError(f"Expected non-empty [workspace.package].version in {cargo_toml}")
    return version.strip()


def read_tauri_cargo_version(repo_root: Path) -> str:
    """Read ``desktop/Cargo.toml`` package version, supporting ``version.workspace = true``."""
    cargo_toml = repo_root / TAURI_CARGO_MANIFEST
    if not cargo_toml.is_file():
        raise FileNotFoundError(f"Tauri Cargo manifest not found: {cargo_toml}")
    data = _load_toml(cargo_toml)
    package = data.get("package")
    if not isinstance(package, dict):
        raise ValueError(f"Expected [package] table in {cargo_toml}")
    raw_version = package.get("version")
    if isinstance(raw_version, dict):
        if raw_version.get("workspace") is True:
            return read_workspace_version(repo_root)
        raise ValueError(f"Unsupported [package].version specification in {cargo_toml}")
    if isinstance(raw_version, str) and raw_version.strip():
        return raw_version.strip()
    raise ValueError(f"Expected [package].version or version.workspace = true in {cargo_toml}")


def validate_conflua_plugin_versions(plugin_dir: Path, version: str) -> None:
    """Ensure every packaged Conflua plugin manifest matches ``version``."""
    for relative in CONFLUA_PLUGIN_MANIFESTS:
        path = plugin_dir / relative
        manifest = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(manifest, dict) or manifest.get("name") != "conflua":
            raise ValueError(f"Invalid Conflua plugin manifest: {path}")
        if manifest.get("version") != version:
            raise ValueError(
                f"Plugin version {manifest.get('version')!r} does not match {version!r}: {path}"
            )


def validate_conflua_marketplace(root: Path, *, claude: bool = False) -> None:
    """Validate that ``root`` hosts a dedicated local marketplace for Conflua only."""
    path = root / (CLAUDE_MARKETPLACE_FILE if claude else CONFLUA_MARKETPLACE_FILE)
    marketplace = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(marketplace, dict) or marketplace.get("name") != CONFLUA_MARKETPLACE:
        raise ValueError(f"Expected a dedicated Conflua marketplace: {path}")
    plugins = marketplace.get("plugins")
    if (
        not isinstance(plugins, list)
        or len(plugins) != 1
        or not isinstance(plugins[0], dict)
        or plugins[0].get("name") != "conflua"
    ):
        raise ValueError(
            f"Expected a dedicated Conflua marketplace containing only Conflua: {path}"
        )
    source = plugins[0].get("source")
    if claude:
        owner = marketplace.get("owner")
        name = owner.get("name") if isinstance(owner, dict) else None
        if not isinstance(name, str) or not name.strip():
            raise ValueError(f"Expected a Claude marketplace owner name: {path}")
        source_path = source
    else:
        source_path = (
            source.get("path")
            if isinstance(source, dict) and source.get("source") == "local"
            else None
        )
    if (
        not isinstance(source_path, str)
        or not source_path.startswith("./")
        or PurePosixPath(source_path) != PurePosixPath(CONFLUA_PLUGIN_DIR.as_posix())
    ):
        raise ValueError(
            f"Marketplace Conflua source must be './{CONFLUA_PLUGIN_DIR.as_posix()}': {path}"
        )
