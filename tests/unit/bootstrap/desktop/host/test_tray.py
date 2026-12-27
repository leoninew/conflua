from __future__ import annotations

from pathlib import Path

from conflua.bootstrap.desktop.host.tray import _resolve_tray_icon_path, render_tray_icon_bytes

REPO_ROOT = Path(__file__).resolve().parents[5]


def test_resolve_tray_icon_path_finds_packaged_macos_icon(tmp_path: Path) -> None:
    assets_dir = tmp_path / "assets"
    assets_dir.mkdir(parents=True)
    macos_icon = assets_dir / "conflua-macos.png"
    macos_icon.write_bytes(b"png")

    assert _resolve_tray_icon_path(tmp_path, platform="darwin") == macos_icon
    assert _resolve_tray_icon_path(tmp_path, platform="win32") == macos_icon


def test_resolve_tray_icon_path_finds_packaged_windows_ico(tmp_path: Path) -> None:
    assets_dir = tmp_path / "assets"
    assets_dir.mkdir(parents=True)
    win_icon = assets_dir / "conflua.ico"
    win_icon.write_bytes(b"ico")

    assert _resolve_tray_icon_path(tmp_path, platform="win32") == win_icon
    assert _resolve_tray_icon_path(tmp_path, platform="darwin") == win_icon


def test_resolve_tray_icon_path_prefers_platform_icon_when_both_exist(tmp_path: Path) -> None:
    assets_dir = tmp_path / "assets"
    assets_dir.mkdir(parents=True)
    default_icon = assets_dir / "conflua.png"
    macos_icon = assets_dir / "conflua-macos.png"
    default_icon.write_bytes(b"default")
    macos_icon.write_bytes(b"macos")

    assert _resolve_tray_icon_path(tmp_path, platform="darwin") == macos_icon
    assert _resolve_tray_icon_path(tmp_path, platform="win32") == default_icon
    assert _resolve_tray_icon_path(tmp_path, platform="linux") == default_icon


def test_resolve_tray_icon_path_returns_none_when_missing(tmp_path: Path) -> None:
    assert _resolve_tray_icon_path(tmp_path, platform="darwin") is None


def test_render_tray_icon_bytes_uses_macos_brand_icon_instead_of_fallback() -> None:
    icon_path = _resolve_tray_icon_path(REPO_ROOT, platform="darwin")
    assert icon_path == REPO_ROOT / "assets" / "conflua-macos.png"

    normal_png = render_tray_icon_bytes(icon_path, unread=False, image_format="PNG")
    unread_png = render_tray_icon_bytes(icon_path, unread=True, image_format="PNG")
    fallback_png = render_tray_icon_bytes(None, unread=False, image_format="PNG")

    assert normal_png.startswith(b"\x89PNG\r\n\x1a\n")
    assert unread_png.startswith(b"\x89PNG\r\n\x1a\n")
    assert normal_png != fallback_png
    assert unread_png != normal_png
