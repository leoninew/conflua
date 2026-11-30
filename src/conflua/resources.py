import json
import sys
from pathlib import Path, PurePosixPath

CONFLUA_MARKETPLACE = "conflua-local"
CONFLUA_PLUGIN_DIR = Path("plugins/conflua")
CONFLUA_MARKETPLACE_FILE = Path(".agents/plugins/marketplace.json")
CONFLUA_PLUGIN_MANIFESTS = ("plugin.json", ".codex-plugin/plugin.json")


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


def validate_conflua_marketplace(root: Path) -> None:
    """Validate that ``root`` hosts a dedicated local marketplace for Conflua only."""
    path = root / CONFLUA_MARKETPLACE_FILE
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
    source_path = source.get("path") if isinstance(source, dict) else None
    if (
        not isinstance(source, dict)
        or source.get("source") != "local"
        or not isinstance(source_path, str)
        or PurePosixPath(source_path) != PurePosixPath(CONFLUA_PLUGIN_DIR.as_posix())
    ):
        raise ValueError(
            f"Marketplace Conflua source must be './{CONFLUA_PLUGIN_DIR.as_posix()}': {path}"
        )
