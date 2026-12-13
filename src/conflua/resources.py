import json
import sys
from pathlib import Path, PurePosixPath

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


def resource_root() -> Path:
    if getattr(sys, "frozen", False):
        extraction_root = Path(getattr(sys, "_MEIPASS", None) or Path(sys.executable).parent)
        return (extraction_root / "resources").resolve()
    return Path(__file__).resolve().parents[2]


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
