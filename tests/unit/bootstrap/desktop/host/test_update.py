from __future__ import annotations

import hashlib
import io
import json
import logging
import ssl
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any
from unittest.mock import Mock
from zipfile import ZipFile

import pytest

import conflua.bootstrap.desktop.host.update as update_pkg
import conflua.bootstrap.desktop.host.update.installer as installer_mod
import conflua.bootstrap.desktop.host.update.manager as update_manager_mod
import conflua.bootstrap.desktop.host.update.transport as transport_mod
from conflua.bootstrap.desktop.host.update import (
    PORTABLE_MIGRATION_FILENAME,
    ArchiveVerificationError,
    DesktopPlatformTarget,
    DesktopUpdateManager,
    IncompleteDownloadError,
    InstallCapability,
    build_macos_updater_script,
    build_windows_updater_script,
    detect_current_install_dir,
    detect_desktop_target,
    detect_install_capability,
    dismiss_portable_migration_marker,
    download_archive_stream,
    expected_desktop_asset_name,
    expected_desktop_asset_names,
    extract_desktop_archive,
    extract_desktop_release_candidate,
    is_newer_version,
    is_trusted_github_url,
    parse_asset_digest,
    parse_semver,
    parse_sha256_text,
    read_portable_migration_marker,
    select_desktop_release_from_list,
    validate_desktop_archive,
)
from conflua.bootstrap.remote_access import DesktopRemoteAccessBridge, DesktopRemoteAccessRuntime


class _FakeHttpResponse:
    def __init__(
        self,
        body: bytes,
        *,
        headers: dict[str, str] | None = None,
        status: int = 200,
    ) -> None:
        self._stream = io.BytesIO(body)
        self.headers = headers if headers is not None else {"Content-Length": str(len(body))}
        self.status = status

    def read(self, size: int = -1) -> bytes:
        return self._stream.read(size)

    def __enter__(self) -> _FakeHttpResponse:
        return self

    def __exit__(self, *_: object) -> None:
        self._stream.close()


def _make_macos_tauri_zip(path: Path) -> bytes:
    with ZipFile(path, "w") as zf:
        zf.writestr("Conflua.app/Contents/MacOS/conflua", b"macho-shell")
        zf.writestr("Conflua.app/Contents/Info.plist", b"<plist/>")
        zf.writestr("Conflua.app/Contents/Resources/backend/conflua-cli", b"macho-cli")
        zf.writestr(
            "Conflua.app/Contents/Resources/backend/_internal/resources/config/conflua.yaml",
            b"profile: app\n",
        )
    return path.read_bytes()


def _make_legacy_macos_zip(path: Path) -> bytes:
    with ZipFile(path, "w") as zf:
        zf.writestr("Conflua.app/Contents/MacOS/conflua", b"macho-binary")
        zf.writestr("Conflua.app/Contents/Info.plist", b"<plist/>")
    return path.read_bytes()


def _make_windows_tauri_zip(path: Path) -> bytes:
    with ZipFile(path, "w") as zf:
        zf.writestr("conflua/conflua.exe", b"pe-shell")
        zf.writestr("conflua/conflua-cli.exe", b"pe-cli")
        zf.writestr("conflua/_internal/resources/config/conflua.yaml", b"profile: app\n")
    return path.read_bytes()


def _make_legacy_windows_zip(path: Path) -> bytes:
    with ZipFile(path, "w") as zf:
        zf.writestr("conflua/conflua.exe", b"pe-shell")
        zf.writestr("conflua/_internal/conflua-cli.exe", b"pe-cli")
    return path.read_bytes()


def _wait_until(predicate: Any, timeout: float = 3.0) -> None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(0.02)
    raise AssertionError("Condition was not met before timeout")


def _stub_macos_ditto_if_needed(monkeypatch: pytest.MonkeyPatch) -> None:
    if sys.platform == "darwin":
        return

    def fake_ditto(cmd: list[str], **_kwargs: Any) -> Mock:
        with ZipFile(cmd[3], "r") as zf:
            zf.extractall(cmd[4])
        return Mock(returncode=0)

    monkeypatch.setattr("conflua.bootstrap.desktop.host.update.archive.subprocess.run", fake_ditto)


def test_removed_legacy_pywebview_and_nsis_bridge_symbols() -> None:
    for symbol in (
        "ShellEdition",
        "AssetKind",
        "MAX_NSIS_INSTALLER_BYTES",
        "expected_desktop_nsis_asset_name",
        "validate_nsis_installer",
        "write_portable_migration_marker",
        "build_windows_nsis_bridge_script",
        "launch_windows_nsis_bridge",
    ):
        assert not hasattr(update_pkg, symbol), f"{symbol} should be removed"

    assert not hasattr(DesktopUpdateManager, "attach_window")
    assert not hasattr(DesktopRemoteAccessBridge, "attach_window")
    assert not hasattr(DesktopRemoteAccessRuntime, "attach_window")


def test_semver_sha256_and_trusted_github_url_helpers() -> None:
    assert parse_semver("v0.140.0") == (0, 140, 0)
    assert parse_semver("1.2.3") == (1, 2, 3)
    assert parse_semver("v0.140.0-rc1") is None
    assert parse_semver("bad") is None

    assert is_newer_version("0.140.0", "0.139.0") is True
    assert is_newer_version("0.139.0", "0.139.0") is False
    assert is_newer_version("0.138.9", "0.139.0") is False

    digest = "a" * 64
    assert parse_sha256_text(f"{digest}  conflua-0.238.0-macos-arm64-tauri.zip\n") == digest
    assert parse_asset_digest(f"sha256:{digest.upper()}") == digest
    assert parse_asset_digest("md5:1234") is None

    assert is_trusted_github_url("https://api.github.com/repos/leoninew/conflua/releases/latest")
    assert is_trusted_github_url(
        "https://github.com/leoninew/conflua/releases/download/v0.238.0/conflua.zip"
    )
    assert is_trusted_github_url("https://objects.githubusercontent.com/github-production/foo.zip")
    assert not is_trusted_github_url("http://github.com/leoninew/conflua/releases/download/a.zip")
    assert not is_trusted_github_url("https://evil-github.com/foo.zip")
    assert not is_trusted_github_url("https://example.com/conflua.zip")


def test_detect_desktop_target_and_expected_asset_names() -> None:
    assert detect_desktop_target(platform_name="win32", machine_name="AMD64") == (
        DesktopPlatformTarget(system="windows", architecture="x64")
    )
    assert detect_desktop_target(platform_name="win32", machine_name="x86_64") == (
        DesktopPlatformTarget(system="windows", architecture="x64")
    )
    assert detect_desktop_target(platform_name="win32", machine_name="ARM64") is None
    assert detect_desktop_target(platform_name="darwin", machine_name="arm64") == (
        DesktopPlatformTarget(system="macos", architecture="arm64")
    )
    assert detect_desktop_target(platform_name="darwin", machine_name="aarch64") == (
        DesktopPlatformTarget(system="macos", architecture="arm64")
    )
    assert detect_desktop_target(platform_name="darwin", machine_name="x86_64") == (
        DesktopPlatformTarget(system="macos", architecture="amd64")
    )
    assert detect_desktop_target(platform_name="linux", machine_name="x86_64") is None

    win_x64 = DesktopPlatformTarget(system="windows", architecture="x64")
    mac_arm64 = DesktopPlatformTarget(system="macos", architecture="arm64")
    mac_amd64 = DesktopPlatformTarget(system="macos", architecture="amd64")

    assert expected_desktop_asset_name("0.240.0", win_x64) == "conflua-0.240.0-windows-x64.zip"
    assert expected_desktop_asset_names("0.240.0", win_x64) == (
        "conflua-0.240.0-windows-x64.zip",
        "conflua-0.240.0-windows-x64-tauri.zip",
    )
    assert expected_desktop_asset_name("0.240.0", mac_arm64) == "conflua-0.240.0-macos-arm64.zip"
    assert expected_desktop_asset_names("0.240.0", mac_arm64) == (
        "conflua-0.240.0-macos-arm64.zip",
        "conflua-0.240.0-macos-arm64-tauri.zip",
    )
    assert expected_desktop_asset_name("0.240.0", mac_amd64) == "conflua-0.240.0-macos-amd64.zip"
    assert expected_desktop_asset_names("0.240.0", mac_amd64) == (
        "conflua-0.240.0-macos-amd64.zip",
        "conflua-0.240.0-macos-amd64-tauri.zip",
    )


def test_extract_and_select_release_supports_dual_matching_for_windows_and_macos() -> None:
    win_x64 = DesktopPlatformTarget(system="windows", architecture="x64")
    arm64 = DesktopPlatformTarget(system="macos", architecture="arm64")
    amd64 = DesktopPlatformTarget(system="macos", architecture="amd64")
    digest = "b" * 64
    base_url = "https://github.com/leoninew/conflua/releases/download"

    releases = [
        {
            "tag_name": "v0.242.0",
            "draft": True,
            "prerelease": False,
            "assets": [
                {
                    "name": "conflua-0.242.0-macos-arm64.zip",
                    "browser_download_url": f"{base_url}/v0.242.0/conflua-0.242.0-macos-arm64.zip",
                    "size": 100,
                }
            ],
        },
        {
            "tag_name": "v0.241.0",
            "draft": False,
            "prerelease": True,
            "assets": [
                {
                    "name": "conflua-0.241.0-windows-x64.zip",
                    "browser_download_url": f"{base_url}/v0.241.0/conflua-0.241.0-windows-x64.zip",
                    "size": 100,
                }
            ],
        },
        {
            "tag_name": "v0.240.0",
            "draft": False,
            "prerelease": False,
            "assets": [
                {
                    "name": "conflua-0.240.0-windows-x64-tauri-setup.exe",
                    "browser_download_url": (
                        f"{base_url}/v0.240.0/conflua-0.240.0-windows-x64-tauri-setup.exe"
                    ),
                    "size": 200,
                },
                {
                    "name": "conflua-0.240.0-macos-arm64.zip",
                    "browser_download_url": "https://evil.example/conflua-0.240.0-macos-arm64.zip",
                    "size": 100,
                },
            ],
        },
        {
            "tag_name": "v0.239.0",
            "name": "Conflua v0.239.0",
            "draft": False,
            "prerelease": False,
            "html_url": "https://github.com/leoninew/conflua/releases/tag/v0.239.0",
            "body": "Transitional -tauri release",
            "published_at": "2026-12-25T08:00:00Z",
            "assets": [
                {
                    "name": "conflua-0.239.0-windows-x64-tauri.zip",
                    "browser_download_url": (
                        f"{base_url}/v0.239.0/conflua-0.239.0-windows-x64-tauri.zip"
                    ),
                    "size": 250,
                    "digest": f"sha256:{digest}",
                },
                {
                    "name": "conflua-0.239.0-windows-x64-tauri.zip.sha256",
                    "browser_download_url": (
                        f"{base_url}/v0.239.0/conflua-0.239.0-windows-x64-tauri.zip.sha256"
                    ),
                    "size": 96,
                },
                {
                    "name": "conflua-0.239.0-macos-amd64-tauri.zip",
                    "browser_download_url": (
                        f"{base_url}/v0.239.0/conflua-0.239.0-macos-amd64-tauri.zip"
                    ),
                    "size": 200,
                },
                {
                    "name": "conflua-0.239.0-macos-arm64-tauri.zip",
                    "browser_download_url": (
                        f"{base_url}/v0.239.0/conflua-0.239.0-macos-arm64-tauri.zip"
                    ),
                    "size": 300,
                    "digest": f"sha256:{digest}",
                },
                {
                    "name": "conflua-0.239.0-macos-arm64-tauri.zip.sha256",
                    "browser_download_url": (
                        f"{base_url}/v0.239.0/conflua-0.239.0-macos-arm64-tauri.zip.sha256"
                    ),
                    "size": 96,
                },
            ],
        },
    ]

    # Falls back to -tauri.zip when non-suffixed ZIP is absent
    win_cand = select_desktop_release_from_list(releases, win_x64)
    assert win_cand is not None
    assert win_cand.version == "0.239.0"
    assert win_cand.asset_name == "conflua-0.239.0-windows-x64-tauri.zip"
    assert win_cand.expected_sha256 == digest
    assert win_cand.sha256_url is not None
    assert win_cand.sha256_url.endswith("conflua-0.239.0-windows-x64-tauri.zip.sha256")
    assert extract_desktop_release_candidate(releases[2], win_x64) is None

    arm_cand = select_desktop_release_from_list(releases, arm64)
    assert arm_cand is not None
    assert arm_cand.version == "0.239.0"
    assert arm_cand.asset_name == "conflua-0.239.0-macos-arm64-tauri.zip"
    assert arm_cand.expected_sha256 == digest
    assert arm_cand.sha256_url is not None
    assert extract_desktop_release_candidate(releases[0], arm64) is None
    assert extract_desktop_release_candidate(releases[2], arm64) is None

    amd64_cand = select_desktop_release_from_list(releases, amd64)
    assert amd64_cand is not None
    assert amd64_cand.asset_name == "conflua-0.239.0-macos-amd64-tauri.zip"

    # Prefers non-suffixed .zip over -tauri.zip when both or only non-suffixed exist
    preferred_release = {
        "tag_name": "v0.240.0",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": "conflua-0.240.0-windows-x64-tauri.zip",
                "browser_download_url": (
                    f"{base_url}/v0.240.0/conflua-0.240.0-windows-x64-tauri.zip"
                ),
                "size": 111,
            },
            {
                "name": "conflua-0.240.0-windows-x64.zip",
                "browser_download_url": f"{base_url}/v0.240.0/conflua-0.240.0-windows-x64.zip",
                "size": 222,
            },
            {
                "name": "conflua-0.240.0-windows-x64.zip.sha256",
                "browser_download_url": (
                    f"{base_url}/v0.240.0/conflua-0.240.0-windows-x64.zip.sha256"
                ),
                "size": 96,
            },
            {
                "name": "conflua-0.240.0-macos-arm64.zip",
                "browser_download_url": f"{base_url}/v0.240.0/conflua-0.240.0-macos-arm64.zip",
                "size": 333,
            },
            {
                "name": "conflua-0.240.0-macos-arm64.zip.sha256",
                "browser_download_url": (
                    f"{base_url}/v0.240.0/conflua-0.240.0-macos-arm64.zip.sha256"
                ),
                "size": 96,
            },
        ],
    }
    win_pref = extract_desktop_release_candidate(preferred_release, win_x64)
    assert win_pref is not None
    assert win_pref.asset_name == "conflua-0.240.0-windows-x64.zip"
    assert win_pref.asset_size == 222
    assert win_pref.sha256_url is not None
    assert win_pref.sha256_url.endswith("conflua-0.240.0-windows-x64.zip.sha256")

    mac_pref = extract_desktop_release_candidate(preferred_release, arm64)
    assert mac_pref is not None
    assert mac_pref.asset_name == "conflua-0.240.0-macos-arm64.zip"
    assert mac_pref.asset_size == 333
    assert mac_pref.sha256_url is not None
    assert mac_pref.sha256_url.endswith("conflua-0.240.0-macos-arm64.zip.sha256")

    # Untrusted preferred URL must reject without downgrading to coexisting -tauri.zip
    untrusted_preferred_release = {
        "tag_name": "v0.240.1",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": "conflua-0.240.1-windows-x64.zip",
                "browser_download_url": "https://evil.example/conflua-0.240.1-windows-x64.zip",
                "size": 100,
            },
            {
                "name": "conflua-0.240.1-windows-x64-tauri.zip",
                "browser_download_url": (
                    f"{base_url}/v0.240.1/conflua-0.240.1-windows-x64-tauri.zip"
                ),
                "size": 100,
            },
            {
                "name": "conflua-0.240.1-macos-arm64.zip",
                "browser_download_url": "https://evil.example/conflua-0.240.1-macos-arm64.zip",
                "size": 100,
            },
            {
                "name": "conflua-0.240.1-macos-arm64-tauri.zip",
                "browser_download_url": (
                    f"{base_url}/v0.240.1/conflua-0.240.1-macos-arm64-tauri.zip"
                ),
                "size": 100,
            },
        ],
    }
    assert extract_desktop_release_candidate(untrusted_preferred_release, win_x64) is None
    assert extract_desktop_release_candidate(untrusted_preferred_release, arm64) is None


def test_validate_and_extract_macos_tauri_archive(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    mac_target = DesktopPlatformTarget(system="macos", architecture="arm64")

    valid_zip = tmp_path / "valid-macos-tauri.zip"
    _make_macos_tauri_zip(valid_zip)
    validate_desktop_archive(valid_zip, mac_target)

    traversal_zip = tmp_path / "evil.zip"
    with ZipFile(traversal_zip, "w") as zf:
        zf.writestr("../escape.txt", b"bad")
    with pytest.raises(ArchiveVerificationError, match="Unsafe traversal path"):
        validate_desktop_archive(traversal_zip, mac_target)

    legacy_zip = tmp_path / "legacy-mac.zip"
    _make_legacy_macos_zip(legacy_zip)
    with pytest.raises(
        ArchiveVerificationError, match="Conflua.app/Contents/Resources/backend/conflua-cli"
    ):
        validate_desktop_archive(legacy_zip, mac_target)

    missing_internal = tmp_path / "missing-internal.zip"
    with ZipFile(missing_internal, "w") as zf:
        zf.writestr("Conflua.app/Contents/MacOS/conflua", b"macho-shell")
        zf.writestr("Conflua.app/Contents/Info.plist", b"<plist/>")
        zf.writestr("Conflua.app/Contents/Resources/backend/conflua-cli", b"macho-cli")
    with pytest.raises(
        ArchiveVerificationError, match="Conflua.app/Contents/Resources/backend/_internal/"
    ):
        validate_desktop_archive(missing_internal, mac_target)

    dir_sidecar_zip = tmp_path / "dir-sidecar.zip"
    with ZipFile(dir_sidecar_zip, "w") as zf:
        zf.writestr("Conflua.app/Contents/MacOS/conflua", b"macho-shell")
        zf.writestr("Conflua.app/Contents/Info.plist", b"<plist/>")
        zf.writestr("Conflua.app/Contents/Resources/backend/conflua-cli/", b"")
        zf.writestr("Conflua.app/Contents/Resources/backend/_internal/config.yaml", b"ok\n")
    _stub_macos_ditto_if_needed(monkeypatch)
    with pytest.raises(ArchiveVerificationError, match="missing sidecar"):
        extract_desktop_archive(dir_sidecar_zip, tmp_path / "stage", mac_target)


def test_validate_and_extract_windows_tauri_archive(tmp_path: Path) -> None:
    win_target = DesktopPlatformTarget(system="windows", architecture="x64")

    valid_zip = tmp_path / "valid-windows-tauri.zip"
    _make_windows_tauri_zip(valid_zip)
    validate_desktop_archive(valid_zip, win_target)
    extracted = extract_desktop_archive(valid_zip, tmp_path / "stage-valid", win_target)
    assert extracted == tmp_path / "stage-valid" / "conflua"
    assert (extracted / "conflua.exe").is_file()
    assert (extracted / "conflua-cli.exe").is_file()
    assert (extracted / "_internal").is_dir()

    abs_zip = tmp_path / "abs-windows.zip"
    with ZipFile(abs_zip, "w") as zf:
        zf.writestr("C:/evil/conflua.exe", b"bad")
    with pytest.raises(ArchiveVerificationError, match="Unsafe absolute path"):
        validate_desktop_archive(abs_zip, win_target)

    legacy_zip = tmp_path / "legacy-win.zip"
    _make_legacy_windows_zip(legacy_zip)
    with pytest.raises(ArchiveVerificationError, match="conflua/conflua-cli.exe"):
        validate_desktop_archive(legacy_zip, win_target)

    missing_internal = tmp_path / "missing-internal-win.zip"
    with ZipFile(missing_internal, "w") as zf:
        zf.writestr("conflua/conflua.exe", b"pe-shell")
        zf.writestr("conflua/conflua-cli.exe", b"pe-cli")
    with pytest.raises(ArchiveVerificationError, match="conflua/_internal/"):
        validate_desktop_archive(missing_internal, win_target)

    dir_sidecar_zip = tmp_path / "dir-sidecar-win.zip"
    with ZipFile(dir_sidecar_zip, "w") as zf:
        zf.writestr("conflua/conflua.exe", b"pe-shell")
        zf.writestr("conflua/conflua-cli.exe/", b"")
        zf.writestr("conflua/_internal/config.yaml", b"ok\n")
    with pytest.raises(ArchiveVerificationError, match="missing sidecar"):
        extract_desktop_archive(dir_sidecar_zip, tmp_path / "stage-dir", win_target)


def test_detect_install_capability_windows_and_macos(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    cap_not_frozen = detect_install_capability(frozen=False, executable=tmp_path / "python")
    assert cap_not_frozen.can_apply_in_place is False
    assert cap_not_frozen.reason == "not_frozen"

    # Windows unexpected layout (missing conflua.exe / _internal)
    win_bad_dir = tmp_path / "win-incomplete"
    win_bad_exe = win_bad_dir / "conflua-cli.exe"
    win_bad_dir.mkdir(parents=True)
    win_bad_exe.write_bytes(b"exe")
    win_bad_cap = detect_install_capability(
        frozen=True, executable=win_bad_exe, platform_name="win32"
    )
    assert win_bad_cap.can_apply_in_place is False
    assert win_bad_cap.reason == "unexpected_layout"

    # Windows portable Tauri layout (writable, no uninstall.exe)
    win_portable_dir = tmp_path / "win-portable" / "conflua"
    (win_portable_dir / "_internal").mkdir(parents=True)
    (win_portable_dir / "conflua.exe").write_bytes(b"shell")
    win_portable_cli = win_portable_dir / "conflua-cli.exe"
    win_portable_cli.write_bytes(b"cli")
    win_cap = detect_install_capability(
        frozen=True, executable=win_portable_cli, platform_name="win32"
    )
    assert win_cap.can_apply_in_place is True
    assert win_cap.install_root == win_portable_dir.resolve()

    # Windows unwritable install dir or parent dir blocks in-place replacement
    monkeypatch.setattr(
        installer_mod,
        "_is_directory_writable",
        lambda path: path != win_portable_dir.resolve(),
    )
    win_ro_cap = detect_install_capability(
        frozen=True, executable=win_portable_cli, platform_name="win32"
    )
    assert win_ro_cap.can_apply_in_place is False
    assert win_ro_cap.reason == "install_dir_not_writable"

    monkeypatch.setattr(
        installer_mod,
        "_is_directory_writable",
        lambda path: path != win_portable_dir.resolve().parent,
    )
    win_parent_ro_cap = detect_install_capability(
        frozen=True, executable=win_portable_cli, platform_name="win32"
    )
    assert win_parent_ro_cap.can_apply_in_place is False
    assert win_parent_ro_cap.reason == "install_dir_not_writable"
    monkeypatch.undo()

    # Windows NSIS install layout (uninstall.exe / Uninstall.exe in dir or parent) refuses bridge
    (win_portable_dir / "uninstall.exe").write_bytes(b"uninstaller")
    win_nsis_cap = detect_install_capability(
        frozen=True, executable=win_portable_cli, platform_name="win32"
    )
    assert win_nsis_cap.can_apply_in_place is False
    assert win_nsis_cap.reason == "nsis_managed"
    (win_portable_dir / "uninstall.exe").unlink()

    (win_portable_dir.parent / "Uninstall.exe").write_bytes(b"uninstaller")
    win_parent_nsis_cap = detect_install_capability(
        frozen=True, executable=win_portable_cli, platform_name="win32"
    )
    assert win_parent_nsis_cap.can_apply_in_place is False
    assert win_parent_nsis_cap.reason == "nsis_managed"

    apps_dir = tmp_path / "Applications"
    tauri_cli = apps_dir / "Conflua.app" / "Contents" / "Resources" / "backend" / "conflua-cli"
    tauri_cli.parent.mkdir(parents=True)
    tauri_cli.write_bytes(b"macho-cli")
    mac_cap = detect_install_capability(frozen=True, executable=tauri_cli, platform_name="darwin")
    assert mac_cap.can_apply_in_place is True
    assert mac_cap.install_root == (apps_dir / "Conflua.app").resolve()

    translocated_cli = (
        tmp_path
        / "AppTranslocation"
        / "XYZ"
        / "d"
        / "Conflua.app"
        / "Contents"
        / "Resources"
        / "backend"
        / "conflua-cli"
    )
    translocated_cli.parent.mkdir(parents=True)
    translocated_cli.write_bytes(b"macho-cli")
    trans_cap = detect_install_capability(
        frozen=True, executable=translocated_cli, platform_name="darwin"
    )
    assert trans_cap.can_apply_in_place is False
    assert trans_cap.reason == "macos_app_translocation"
    assert trans_cap.install_root == translocated_cli.parents[3].resolve()

    linux_cap = detect_install_capability(
        frozen=True, executable=tmp_path / "conflua", platform_name="linux"
    )
    assert linux_cap.can_apply_in_place is False
    assert linux_cap.reason == "unsupported_platform"


def test_desktop_update_manager_macos_tauri_check_download_verify_and_install(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    user_root = tmp_path / "user"
    apps_dir = tmp_path / "Applications"
    install_app = apps_dir / "Conflua.app"
    (install_app / "Contents" / "MacOS").mkdir(parents=True)
    (install_app / "Contents" / "MacOS" / "conflua").write_bytes(b"old")

    archive_bytes = _make_macos_tauri_zip(tmp_path / "release.zip")
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    asset_name = "conflua-0.238.0-macos-arm64-tauri.zip"

    release_payload = {
        "tag_name": "v0.238.0",
        "name": "Conflua v0.238.0",
        "draft": False,
        "prerelease": False,
        "html_url": "https://github.com/leoninew/conflua/releases/tag/v0.238.0",
        "body": "- Pure Tauri macOS release",
        "published_at": "2026-12-24T08:30:00Z",
        "assets": [
            {
                "name": asset_name,
                "browser_download_url": (
                    f"https://github.com/leoninew/conflua/releases/download/v0.238.0/{asset_name}"
                ),
                "size": len(archive_bytes),
            },
            {
                "name": f"{asset_name}.sha256",
                "browser_download_url": (
                    "https://github.com/leoninew/conflua/releases/download/"
                    f"v0.238.0/{asset_name}.sha256"
                ),
                "size": 90,
            },
        ],
    }

    def fake_opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        del timeout
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        if request.full_url.endswith(".sha256"):
            return _FakeHttpResponse(f"{archive_sha}  {asset_name}\n".encode())
        if request.full_url.endswith(".zip"):
            return _FakeHttpResponse(archive_bytes)
        raise AssertionError(f"Unexpected URL: {request.full_url}")

    exit_called = threading.Event()
    opened_paths: list[Path] = []
    launched: list[dict[str, Any]] = []
    _stub_macos_ditto_if_needed(monkeypatch)
    monkeypatch.setattr(
        update_manager_mod,
        "launch_external_updater",
        lambda **kwargs: launched.append(kwargs),
    )

    target = DesktopPlatformTarget(system="macos", architecture="arm64")
    manager = DesktopUpdateManager(
        user_root=user_root,
        current_version="0.237.1",
        target=target,
        install_capability=InstallCapability(True, install_app),
        url_opener=fake_opener,
        open_location=opened_paths.append,
        on_trigger_exit=exit_called.set,
        shell_pid=54321,
    )
    event_sink = Mock()
    manager.attach_event_sink(event_sink)

    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "available")
    state = manager.get_state()
    assert state["latestVersion"] == "0.238.0"
    assert state["assetName"] == asset_name
    assert state["canApplyInPlace"] is True

    manager.download_update()
    _wait_until(lambda: manager.get_state()["status"] == "ready_to_install")
    ready = manager.get_state()
    assert ready["progress"] == 100
    assert ready["downloadedPath"] is not None
    assert Path(ready["downloadedPath"]).is_file()

    opened = manager.open_download_location()
    assert opened["ok"] is True
    assert len(opened_paths) == 1

    install_state = manager.install_update()
    assert install_state["status"] == "installing"
    assert exit_called.wait(timeout=2.0)
    assert len(launched) == 1
    assert launched[0]["install_root"] == install_app
    assert launched[0]["extra_wait_pids"] == (54321,)
    assert launched[0]["stage_parent_dir"].parent == install_app.parent
    assert launched[0]["stage_parent_dir"].name.startswith(".conflua-update-stage-0.238.0-")
    staged_app = launched[0]["staged_root"]
    assert (staged_app / "Contents" / "MacOS" / "conflua").is_file()
    assert (staged_app / "Contents" / "Resources" / "backend" / "conflua-cli").is_file()

    manager.cleanup_stale_downloads()
    assert not launched[0]["stage_parent_dir"].exists()


def test_desktop_update_manager_windows_zip_check_download_verify_and_install(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    user_root = tmp_path / "user"
    install_dir = tmp_path / "portable" / "conflua"
    (install_dir / "_internal").mkdir(parents=True)
    (install_dir / "conflua.exe").write_bytes(b"old-shell")
    (install_dir / "conflua-cli.exe").write_bytes(b"old-cli")

    archive_bytes = _make_windows_tauri_zip(tmp_path / "release-win.zip")
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    asset_name = "conflua-0.239.0-windows-x64-tauri.zip"

    release_payload = {
        "tag_name": "v0.239.0",
        "name": "Conflua v0.239.0",
        "draft": False,
        "prerelease": False,
        "html_url": "https://github.com/leoninew/conflua/releases/tag/v0.239.0",
        "body": "- Windows portable ZIP release",
        "published_at": "2026-12-25T08:30:00Z",
        "assets": [
            {
                "name": asset_name,
                "browser_download_url": (
                    f"https://github.com/leoninew/conflua/releases/download/v0.239.0/{asset_name}"
                ),
                "size": len(archive_bytes),
            },
            {
                "name": f"{asset_name}.sha256",
                "browser_download_url": (
                    "https://github.com/leoninew/conflua/releases/download/"
                    f"v0.239.0/{asset_name}.sha256"
                ),
                "size": 96,
            },
        ],
    }

    def fake_opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        del timeout
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        if request.full_url.endswith(".sha256"):
            return _FakeHttpResponse(f"{archive_sha}  {asset_name}\n".encode())
        if request.full_url.endswith(".zip"):
            return _FakeHttpResponse(archive_bytes)
        raise AssertionError(f"Unexpected URL: {request.full_url}")

    exit_called = threading.Event()
    launched: list[dict[str, Any]] = []
    monkeypatch.setattr(
        update_manager_mod,
        "launch_external_updater",
        lambda **kwargs: launched.append(kwargs),
    )

    target = DesktopPlatformTarget(system="windows", architecture="x64")
    manager = DesktopUpdateManager(
        user_root=user_root,
        current_version="0.238.2",
        target=target,
        install_capability=InstallCapability(True, install_dir),
        url_opener=fake_opener,
        on_trigger_exit=exit_called.set,
        shell_pid=65432,
    )

    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "available")
    state = manager.get_state()
    assert state["latestVersion"] == "0.239.0"
    assert state["assetName"] == asset_name
    assert state["canApplyInPlace"] is True

    manager.download_update()
    _wait_until(lambda: manager.get_state()["status"] == "ready_to_install")
    install_state = manager.install_update()
    assert install_state["status"] == "installing"
    assert exit_called.wait(timeout=2.0)
    assert len(launched) == 1
    assert launched[0]["target"] == target
    assert launched[0]["install_root"] == install_dir
    assert launched[0]["extra_wait_pids"] == (65432,)
    staged_dir = launched[0]["staged_root"]
    assert (staged_dir / "conflua.exe").is_file()
    assert (staged_dir / "conflua-cli.exe").is_file()
    assert (staged_dir / "_internal").is_dir()

    manager.cleanup_stale_downloads()
    assert not launched[0]["stage_parent_dir"].exists()


def test_desktop_update_verification_failures_and_cache_revalidation(tmp_path: Path) -> None:
    target = DesktopPlatformTarget(system="macos", architecture="arm64")
    asset_name = "conflua-0.238.0-macos-arm64-tauri.zip"
    install_app = tmp_path / "Applications" / "Conflua.app"
    install_app.mkdir(parents=True)

    # 1. SHA-256 mismatch
    archive_bytes = _make_macos_tauri_zip(tmp_path / "release.zip")
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    bad_digest_payload = {
        "tag_name": "v0.238.0",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": asset_name,
                "browser_download_url": (
                    f"https://github.com/leoninew/conflua/releases/download/v0.238.0/{asset_name}"
                ),
                "size": len(archive_bytes),
                "digest": f"sha256:{'0' * 64}",
            }
        ],
    }

    def bad_digest_opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        del timeout
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(bad_digest_payload).encode("utf-8"))
        return _FakeHttpResponse(archive_bytes)

    bad_mgr = DesktopUpdateManager(
        user_root=tmp_path / "user-bad-digest",
        current_version="0.237.1",
        target=target,
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=bad_digest_opener,
    )
    bad_mgr.check_for_update(manual=True)
    _wait_until(lambda: bad_mgr.get_state()["status"] == "available")
    bad_mgr.download_update()
    _wait_until(lambda: bad_mgr.get_state()["status"] == "error")
    assert bad_mgr.get_state()["errorCode"] == "verification_failed"
    assert bad_mgr.get_state()["downloadedPath"] is None

    # 2. .sha256 fetch failure never skips verification
    sha_url_payload = {
        "tag_name": "v0.238.0",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": asset_name,
                "browser_download_url": (
                    f"https://github.com/leoninew/conflua/releases/download/v0.238.0/{asset_name}"
                ),
                "size": len(archive_bytes),
            },
            {
                "name": f"{asset_name}.sha256",
                "browser_download_url": (
                    "https://github.com/leoninew/conflua/releases/download/"
                    f"v0.238.0/{asset_name}.sha256"
                ),
                "size": 90,
            },
        ],
    }

    def failing_sha_opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        del timeout
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(sha_url_payload).encode("utf-8"))
        if request.full_url.endswith(".sha256"):
            raise urllib.error.HTTPError(request.full_url, 500, "Server Error", None, None)  # type: ignore[arg-type]
        return _FakeHttpResponse(archive_bytes)

    sha_fail_mgr = DesktopUpdateManager(
        user_root=tmp_path / "user-sha-fail",
        current_version="0.237.1",
        target=target,
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=failing_sha_opener,
    )
    sha_fail_mgr.check_for_update(manual=True)
    _wait_until(lambda: sha_fail_mgr.get_state()["status"] == "available")
    sha_fail_mgr.download_update()
    _wait_until(lambda: sha_fail_mgr.get_state()["status"] == "error")
    assert sha_fail_mgr.get_state()["errorCode"] == "http_error"

    def corrupt_sha_opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        del timeout
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(sha_url_payload).encode("utf-8"))
        if request.full_url.endswith(".sha256"):
            return _FakeHttpResponse(b"not-a-valid-sha256")
        return _FakeHttpResponse(archive_bytes)

    corrupt_mgr = DesktopUpdateManager(
        user_root=tmp_path / "user-sha-corrupt",
        current_version="0.237.1",
        target=target,
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=corrupt_sha_opener,
    )
    corrupt_mgr.check_for_update(manual=True)
    _wait_until(lambda: corrupt_mgr.get_state()["status"] == "available")
    corrupt_mgr.download_update()
    _wait_until(lambda: corrupt_mgr.get_state()["status"] == "error")
    assert corrupt_mgr.get_state()["errorCode"] == "verification_failed"

    # 3. Tampered cached archive triggers re-download and blocks install
    valid_payload = {
        "tag_name": "v0.238.0",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": asset_name,
                "browser_download_url": (
                    f"https://github.com/leoninew/conflua/releases/download/v0.238.0/{asset_name}"
                ),
                "size": len(archive_bytes),
                "digest": f"sha256:{archive_sha}",
            }
        ],
    }
    zip_fetches = 0

    def valid_opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        nonlocal zip_fetches
        del timeout
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(valid_payload).encode("utf-8"))
        zip_fetches += 1
        return _FakeHttpResponse(archive_bytes)

    cache_mgr = DesktopUpdateManager(
        user_root=tmp_path / "user-cache",
        current_version="0.237.1",
        target=target,
        install_capability=InstallCapability(True, install_app),
        url_opener=valid_opener,
    )
    cache_mgr.check_for_update(manual=True)
    _wait_until(lambda: cache_mgr.get_state()["status"] == "available")
    cache_mgr.download_update()
    _wait_until(lambda: cache_mgr.get_state()["status"] == "ready_to_install")
    assert zip_fetches == 1

    downloaded = Path(cache_mgr.get_state()["downloadedPath"])
    downloaded.write_bytes(b"X" * len(archive_bytes))
    assert cache_mgr.download_update()["status"] == "downloading"
    _wait_until(lambda: cache_mgr.get_state()["status"] == "ready_to_install")
    assert zip_fetches == 2

    downloaded.write_bytes(b"Y" * len(archive_bytes))
    launched: list[dict[str, Any]] = []
    cache_mgr._launch_external_updater = lambda **kwargs: launched.append(kwargs)  # type: ignore[method-assign]
    failed = cache_mgr.install_update()
    assert failed["status"] == "error"
    assert failed["errorCode"] == "verification_failed"
    assert failed["downloadedPath"] is None
    assert launched == []


def test_desktop_update_rate_limit_cleanup_retry_and_timeout(tmp_path: Path) -> None:
    target = DesktopPlatformTarget(system="macos", architecture="arm64")
    user_root = tmp_path / "user"
    stale_dir = user_root / "updates" / "0.236.0"
    stale_dir.mkdir(parents=True)
    (stale_dir / "old.zip").write_bytes(b"old")
    stale_script = user_root / "updates" / "apply-update-0.236.0.sh"
    stale_script.write_text("#!/bin/sh\n", encoding="utf-8")
    future_dir = user_root / "updates" / "0.239.0"
    future_dir.mkdir(parents=True)
    (future_dir / "future.zip").write_bytes(b"new")

    def rate_limited_opener(request: urllib.request.Request, timeout: float) -> Any:
        del timeout
        raise urllib.error.HTTPError(request.full_url, 403, "Forbidden", None, None)  # type: ignore[arg-type]

    manager = DesktopUpdateManager(
        user_root=user_root,
        current_version="0.237.1",
        target=target,
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=rate_limited_opener,
    )
    manager.cleanup_stale_downloads()
    assert not stale_dir.exists()
    assert not stale_script.exists()
    assert future_dir.exists()

    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "error")
    assert manager.get_state()["errorCode"] == "rate_limited"

    attempts = 0
    release_payload = {
        "tag_name": "v0.237.1",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": "conflua-0.237.1-macos-arm64-tauri.zip",
                "browser_download_url": (
                    "https://github.com/leoninew/conflua/releases/download/"
                    "v0.237.1/conflua-0.237.1-macos-arm64-tauri.zip"
                ),
                "size": 100,
            }
        ],
    }

    def flaky_eof_opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        nonlocal attempts
        del request, timeout
        attempts += 1
        if attempts == 1:
            raise urllib.error.URLError(
                ssl.SSLEOFError(8, "EOF occurred in violation of protocol (_ssl.c:1010)")
            )
        return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))

    retry_mgr = DesktopUpdateManager(
        user_root=tmp_path / "user-retry",
        current_version="0.237.1",
        target=target,
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=flaky_eof_opener,
    )
    retry_mgr.check_for_update(manual=True)
    _wait_until(lambda: retry_mgr.get_state()["status"] == "up_to_date")
    assert attempts == 2

    def timeout_opener(request: urllib.request.Request, timeout: float) -> Any:
        del request, timeout
        raise urllib.error.URLError(TimeoutError("timed out"))

    timeout_mgr = DesktopUpdateManager(
        user_root=tmp_path / "user-timeout",
        current_version="0.237.1",
        target=target,
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=timeout_opener,
    )
    timeout_mgr.check_for_update(manual=True)
    _wait_until(lambda: timeout_mgr.get_state()["status"] == "error")
    assert timeout_mgr.get_state()["errorCode"] == "timeout"


def test_macos_updater_script_and_launch_external_updater(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    stage_parent = tmp_path / ".conflua-update-stage-0.238.0-99"
    script = build_macos_updater_script(
        old_pid=2100,
        install_app=tmp_path / "Conflua.app",
        staged_app=stage_parent / "Conflua.app",
        updates_dir=tmp_path / "updates" / "0.238.0",
        log_file=tmp_path / "logs" / "updater.log",
        stage_parent_dir=stage_parent,
        extra_wait_pids=(2200,),
    )
    assert "OLD_PID=2100" in script
    assert 'WAIT_PIDS="2100 2200"' in script
    assert "STAGE_PARENT_DIR=" in script
    assert "com.apple.quarantine" in script
    assert "rolling back" in script
    assert '/usr/bin/open -n "$INSTALL_APP"' in script

    recorded: dict[str, Any] = {}

    def fake_popen(cmd: list[str], **kwargs: Any) -> Mock:
        recorded["cmd"] = cmd
        recorded["kwargs"] = kwargs
        return Mock()

    monkeypatch.setattr(subprocess, "Popen", fake_popen)
    monkeypatch.setenv("_MEIPASS2", "/tmp/old-bundle")
    monkeypatch.setenv("PYTHONPATH", "/tmp/old-bundle/_internal")
    monkeypatch.setenv("ORCA_PANE_KEY", "pane-mac")
    monkeypatch.setenv("TERM_PROGRAM", "Orca")
    monkeypatch.setenv("TERM_PROGRAM_VERSION", "1.0.0")
    monkeypatch.setenv("CONFLUA_TEST_KEEP", "keep-value")

    updates_root = tmp_path / "updates"
    installer_mod.launch_external_updater(
        updates_root=updates_root,
        log_file=tmp_path / "logs" / "updater.log",
        version="0.238.0",
        target=DesktopPlatformTarget(system="macos", architecture="arm64"),
        install_root=tmp_path / "Conflua.app",
        staged_root=stage_parent / "Conflua.app",
        version_dir=updates_root / "0.238.0",
        stage_parent_dir=stage_parent,
        extra_wait_pids=(2200,),
    )

    cmd = recorded["cmd"]
    kwargs = recorded["kwargs"]
    assert cmd[0] == "/bin/sh"
    script_path = Path(cmd[1])
    assert script_path.name == "apply-update-0.238.0.sh"
    assert script_path.is_file()
    assert kwargs["start_new_session"] is True
    assert kwargs["close_fds"] is True
    assert "_MEIPASS2" not in kwargs["env"]
    assert "PYTHONPATH" not in kwargs["env"]
    assert not any(key.upper().startswith("ORCA_") for key in kwargs["env"])
    assert not any(key.upper() in {"TERM_PROGRAM", "TERM_PROGRAM_VERSION"} for key in kwargs["env"])
    assert kwargs["env"]["CONFLUA_TEST_KEEP"] == "keep-value"


def test_windows_updater_script_and_launch_external_updater(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    stage_parent = tmp_path / ".conflua-update-stage-0.239.0-99"
    script = build_windows_updater_script(
        old_pid=2100,
        install_dir=tmp_path / "conflua",
        staged_dir=stage_parent / "conflua",
        updates_dir=tmp_path / "updates" / "0.239.0",
        log_file=tmp_path / "logs" / "updater.log",
        stage_parent_dir=stage_parent,
        extra_wait_pids=(2200,),
    )
    assert "$OldPid = 2100" in script
    assert "$WaitPids = @(2100, 2200)" in script
    assert "Join-Path $InstallDir 'conflua-cli.exe'" in script
    assert "conflua.com" not in script
    assert "_internal\\conflua-cli.exe" not in script
    assert "function Move-DirectoryWithRetry(" in script
    assert "[System.IO.Directory]::Move($FromDir, $ToDir)" in script
    assert "Restore-Backup" in script
    assert "Move-DirectoryWithRetry $FromDir $ToDir 25 400" in script
    assert "Move-DirectoryWithRetry $InstallDir $BackupDir 25 400" in script
    assert "Move-DirectoryWithRetry $preparedDir $InstallDir 30 500" in script
    assert "Move-Item" not in script
    assert "Start-ConfluaExe" in script
    assert "Start-ConfluaExe $newExe $LaunchWorkDir" in script
    assert "Start-ConfluaExe (Join-Path $InstallDir 'conflua.exe') $LaunchWorkDir" in script
    assert "Start-ConfluaExe $newExe $InstallDir" not in script
    assert "Write-UpdateError 'install_dir_locked'" in script
    assert "Write-UpdateError 'install_failed'" in script
    assert "Clear-UpdateError" in script
    assert "Copying staged package across volumes" in script

    recorded: dict[str, Any] = {}

    def fake_popen(cmd: list[str], **kwargs: Any) -> Mock:
        recorded["cmd"] = cmd
        recorded["kwargs"] = kwargs
        return Mock()

    monkeypatch.setattr(subprocess, "Popen", fake_popen)
    monkeypatch.setenv("_MEIPASS2", r"C:\tmp\old-bundle")
    monkeypatch.setenv("PYTHONPATH", r"C:\tmp\old-bundle\_internal")
    monkeypatch.setenv("ORCA_PANE_KEY", "pane-win")
    monkeypatch.setenv("TERM_PROGRAM", "Orca")
    monkeypatch.setenv("TERM_PROGRAM_VERSION", "1.0.0")
    monkeypatch.setenv("CONFLUA_TEST_KEEP", "keep-value")

    updates_root = tmp_path / "updates"
    installer_mod.launch_external_updater(
        updates_root=updates_root,
        log_file=tmp_path / "logs" / "updater.log",
        version="0.239.0",
        target=DesktopPlatformTarget(system="windows", architecture="x64"),
        install_root=tmp_path / "conflua",
        staged_root=stage_parent / "conflua",
        version_dir=updates_root / "0.239.0",
        stage_parent_dir=stage_parent,
        extra_wait_pids=(2200,),
    )

    cmd = recorded["cmd"]
    kwargs = recorded["kwargs"]
    assert cmd[0].lower().endswith("powershell.exe")
    assert "-File" in cmd
    script_path = Path(cmd[cmd.index("-File") + 1])
    assert script_path.name == "apply-update-0.239.0.ps1"
    assert script_path.is_file()
    assert script_path.read_bytes().startswith(b"\xef\xbb\xbf")
    assert kwargs["close_fds"] is True
    assert "_MEIPASS2" not in kwargs["env"]
    assert "PYTHONPATH" not in kwargs["env"]
    assert not any(key.upper().startswith("ORCA_") for key in kwargs["env"])
    assert not any(key.upper() in {"TERM_PROGRAM", "TERM_PROGRAM_VERSION"} for key in kwargs["env"])
    assert kwargs["env"]["CONFLUA_TEST_KEEP"] == "keep-value"

    sanitized_non_orca = installer_mod._sanitized_updater_env(
        {
            "PATH": r"C:\Windows\System32",
            "_MEIPASS2": r"C:\old",
            "orca_tab_id": "tab-1",
            "TERM_PROGRAM": "WezTerm",
            "TERM_PROGRAM_VERSION": "2026",
        }
    )
    assert sanitized_non_orca == {
        "PATH": r"C:\Windows\System32",
        "TERM_PROGRAM": "WezTerm",
        "TERM_PROGRAM_VERSION": "2026",
    }


def test_desktop_update_early_return_branches_do_not_deadlock_and_emit_outside_lock(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    emitted: list[dict[str, Any]] = []

    def make_sink(manager: DesktopUpdateManager) -> Any:
        class _Sink:
            def publish(self, event_name: str, detail: Any) -> None:
                del event_name
                assert manager._lock.acquire(blocking=False), "_lock must not be held during emit"
                manager._lock.release()
                emitted.append(dict(detail))

        return _Sink()

    monkeypatch.setattr(update_manager_mod, "detect_desktop_target", lambda: None)
    unsupported_mgr = DesktopUpdateManager(
        user_root=tmp_path / "unsupported",
        current_version="0.237.1",
        target=None,
        install_capability=InstallCapability(False, None, "unsupported_platform"),
    )
    unsupported_mgr.attach_event_sink(make_sink(unsupported_mgr))
    res = unsupported_mgr.check_for_update(manual=True)
    assert res["status"] == "error"
    assert res["errorCode"] == "unsupported_platform"
    assert emitted[-1]["errorCode"] == "unsupported_platform"

    target = DesktopPlatformTarget(system="macos", architecture="arm64")
    no_cand_mgr = DesktopUpdateManager(
        user_root=tmp_path / "no-cand",
        current_version="0.237.1",
        target=target,
        install_capability=InstallCapability(False, None, "not_frozen"),
    )
    no_cand_mgr.attach_event_sink(make_sink(no_cand_mgr))
    assert no_cand_mgr.download_update()["errorCode"] == "no_update_available"
    assert no_cand_mgr.install_update()["errorCode"] == "download_missing"

    archive_bytes = _make_macos_tauri_zip(tmp_path / "release.zip")
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    asset_name = "conflua-0.238.0-macos-arm64-tauri.zip"
    release_payload = {
        "tag_name": "v0.238.0",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": asset_name,
                "browser_download_url": (
                    f"https://github.com/leoninew/conflua/releases/download/v0.238.0/{asset_name}"
                ),
                "size": len(archive_bytes),
                "digest": f"sha256:{archive_sha}",
            }
        ],
    }
    download_calls = 0

    def opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        nonlocal download_calls
        del timeout
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        download_calls += 1
        return _FakeHttpResponse(archive_bytes)

    non_writable_mgr = DesktopUpdateManager(
        user_root=tmp_path / "cached",
        current_version="0.237.1",
        target=target,
        install_capability=InstallCapability(False, tmp_path / "ro", "install_dir_not_writable"),
        url_opener=opener,
    )
    non_writable_mgr.attach_event_sink(make_sink(non_writable_mgr))
    non_writable_mgr.check_for_update(manual=True)
    _wait_until(lambda: non_writable_mgr.get_state()["status"] == "available")
    non_writable_mgr.download_update()
    _wait_until(lambda: non_writable_mgr.get_state()["status"] == "ready_to_install")
    assert download_calls == 1
    assert non_writable_mgr.download_update()["status"] == "ready_to_install"
    assert download_calls == 1
    assert non_writable_mgr.install_update()["errorCode"] == "install_dir_not_writable"


def test_desktop_update_install_aborts_if_closed_during_extraction(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    install_app = tmp_path / "Applications" / "Conflua.app"
    install_app.mkdir(parents=True)
    archive_bytes = _make_macos_tauri_zip(tmp_path / "release.zip")
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    asset_name = "conflua-0.238.0-macos-arm64-tauri.zip"
    release_payload = {
        "tag_name": "v0.238.0",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": asset_name,
                "browser_download_url": (
                    f"https://github.com/leoninew/conflua/releases/download/v0.238.0/{asset_name}"
                ),
                "size": len(archive_bytes),
                "digest": f"sha256:{archive_sha}",
            }
        ],
    }

    def opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        del timeout
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        return _FakeHttpResponse(archive_bytes)

    exit_called = threading.Event()
    manager = DesktopUpdateManager(
        user_root=tmp_path / "user-closed-install",
        current_version="0.237.1",
        target=DesktopPlatformTarget(system="macos", architecture="arm64"),
        install_capability=InstallCapability(True, install_app),
        url_opener=opener,
        on_trigger_exit=exit_called.set,
    )
    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "available")
    manager.download_update()
    _wait_until(lambda: manager.get_state()["status"] == "ready_to_install")

    from conflua.bootstrap.desktop.host.update.archive import (
        extract_desktop_archive as real_extract,
    )

    _stub_macos_ditto_if_needed(monkeypatch)
    extracted = False

    def extract_then_close(
        archive_path: Path, stage_dir: Path, target: DesktopPlatformTarget
    ) -> Path:
        nonlocal extracted
        staged = real_extract(archive_path, stage_dir, target)
        extracted = True
        manager.close()
        return staged

    monkeypatch.setattr(update_manager_mod, "extract_desktop_archive", extract_then_close)
    launched: list[dict[str, Any]] = []
    manager._launch_external_updater = lambda **kwargs: launched.append(kwargs)  # type: ignore[method-assign]

    manager.install_update()
    assert extracted is True
    assert launched == []
    assert not exit_called.wait(timeout=0.1)


def test_desktop_update_transport_caches_shared_opener_and_ssl_context(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(transport_mod, "_shared_ssl_context", None)
    monkeypatch.setattr(transport_mod, "_shared_url_opener", None)
    build_calls = 0

    def fake_build_ssl_context() -> ssl.SSLContext:
        nonlocal build_calls
        build_calls += 1
        return ssl.create_default_context()

    monkeypatch.setattr(transport_mod, "_build_ssl_context", fake_build_ssl_context)

    first = transport_mod._get_shared_opener()
    second = transport_mod._get_shared_opener()
    assert first is second
    assert build_calls == 1


def test_portable_migration_marker_read_and_dismiss(tmp_path: Path) -> None:
    assert detect_current_install_dir(frozen=False, executable=tmp_path / "python") is None
    fake_exe = tmp_path / "installed" / "conflua-cli.exe"
    assert detect_current_install_dir(frozen=True, executable=fake_exe) == fake_exe.parent.resolve()

    user_root = tmp_path / "user"
    user_root.mkdir(parents=True)
    portable_dir = tmp_path / "portable-conflua"
    installed_dir = tmp_path / "installed-conflua"
    portable_dir.mkdir(parents=True)
    installed_dir.mkdir(parents=True)

    # Missing or corrupt marker returns None safely
    assert read_portable_migration_marker(user_root, current_install_dir=installed_dir) is None
    assert dismiss_portable_migration_marker(user_root) is False

    marker_path = user_root / PORTABLE_MIGRATION_FILENAME
    marker_path.write_text("{bad json", encoding="utf-8")
    assert read_portable_migration_marker(user_root, current_install_dir=installed_dir) is None

    marker_path.write_text(json.dumps({"portableInstallDir": "   "}), encoding="utf-8")
    assert read_portable_migration_marker(user_root, current_install_dir=installed_dir) is None

    # Valid marker hidden when running from same portable dir, visible from NSIS dir
    marker_path.write_text(
        json.dumps(
            {
                "portableInstallDir": str(portable_dir.resolve()),
                "targetVersion": "0.237.1",
                "createdAt": "2026-12-23T08:30:00Z",
            }
        ),
        encoding="utf-8",
    )
    assert read_portable_migration_marker(user_root, current_install_dir=portable_dir) is None
    hint = read_portable_migration_marker(user_root, current_install_dir=installed_dir)
    assert hint == {
        "portableInstallDir": str(portable_dir.resolve()),
        "targetVersion": "0.237.1",
        "createdAt": "2026-12-23T08:30:00Z",
        "exists": True,
    }

    # Missing old portable directory reports exists=False
    portable_dir.rmdir()
    missing_hint = read_portable_migration_marker(user_root, current_install_dir=installed_dir)
    assert missing_hint is not None
    assert missing_hint["exists"] is False

    # Dismiss removes only the marker file
    portable_dir.mkdir()
    assert dismiss_portable_migration_marker(user_root) is True
    assert not marker_path.exists()
    assert portable_dir.is_dir()


def test_download_archive_stream_resumes_after_premature_eof_with_range(tmp_path: Path) -> None:
    archive_src = tmp_path / "release.zip"
    archive_bytes = _make_macos_tauri_zip(archive_src)
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    split_at = len(archive_bytes) // 2
    seen_ranges: list[str | None] = []

    def opener(req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        range_header = req.get_header("Range")
        seen_ranges.append(range_header)
        if range_header is None:
            return _FakeHttpResponse(
                archive_bytes[:split_at],
                headers={"Content-Length": str(len(archive_bytes))},
                status=200,
            )
        assert range_header == f"bytes={split_at}-"
        tail = archive_bytes[split_at:]
        return _FakeHttpResponse(
            tail,
            headers={
                "Content-Length": str(len(tail)),
                "Content-Range": f"bytes {split_at}-{len(archive_bytes) - 1}/{len(archive_bytes)}",
            },
            status=206,
        )

    dest = tmp_path / "archive.zip.part"
    result = download_archive_stream(
        "https://github.com/leoninew/conflua/releases/download/v0.238.1/conflua-0.238.1-macos-arm64-tauri.zip",
        dest_path=dest,
        url_opener=opener,
        current_version="0.237.1",
        expected_size=len(archive_bytes),
        cancel_check=lambda: False,
        on_progress=lambda _dl, _tot: None,
        progress_interval=10.0,
        retry_delay=0.0,
    )
    assert result == (len(archive_bytes), archive_sha, len(archive_bytes))
    assert dest.read_bytes() == archive_bytes
    assert seen_ranges == [None, f"bytes={split_at}-"]


def test_download_archive_stream_falls_back_to_full_download_when_range_ignored(
    tmp_path: Path,
) -> None:
    archive_src = tmp_path / "release.zip"
    archive_bytes = _make_macos_tauri_zip(archive_src)
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    split_at = len(archive_bytes) // 2
    calls = 0

    class _MidStreamEofResponse:
        def __init__(self) -> None:
            self.headers = {"Content-Length": str(len(archive_bytes))}
            self.status = 200
            self._sent_first = False

        def read(self, _size: int = -1) -> bytes:
            if not self._sent_first:
                self._sent_first = True
                return archive_bytes[:split_at]
            raise ssl.SSLEOFError(8, "EOF occurred in violation of protocol (_ssl.c:1010)")

        def __enter__(self) -> _MidStreamEofResponse:
            return self

        def __exit__(self, *_: object) -> None:
            return None

    def opener(req: urllib.request.Request, _timeout: float) -> Any:
        nonlocal calls
        calls += 1
        if calls == 1:
            return _MidStreamEofResponse()
        assert req.get_header("Range") == f"bytes={split_at}-"
        return _FakeHttpResponse(archive_bytes, status=200)

    dest = tmp_path / "archive.zip.part"
    result = download_archive_stream(
        "https://github.com/leoninew/conflua/releases/download/v0.238.1/conflua-0.238.1-macos-arm64-tauri.zip",
        dest_path=dest,
        url_opener=opener,
        current_version="0.237.1",
        expected_size=len(archive_bytes),
        cancel_check=lambda: False,
        on_progress=lambda _dl, _tot: None,
        progress_interval=10.0,
        retry_delay=0.0,
    )
    assert calls == 2
    assert result == (len(archive_bytes), archive_sha, len(archive_bytes))
    assert dest.read_bytes() == archive_bytes


def test_download_archive_stream_raises_incomplete_download_error_after_exhausting_retries(
    tmp_path: Path,
) -> None:
    payload = b"a" * 2048
    truncated = payload[:512]
    attempts = 0

    def opener(_req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        nonlocal attempts
        attempts += 1
        return _FakeHttpResponse(
            truncated,
            headers={"Content-Length": str(len(payload))},
            status=200,
        )

    dest = tmp_path / "truncated.zip.part"
    with pytest.raises(IncompleteDownloadError) as exc_info:
        download_archive_stream(
            "https://github.com/leoninew/conflua/releases/download/v0.238.1/conflua-0.238.1-macos-arm64-tauri.zip",
            dest_path=dest,
            url_opener=opener,
            current_version="0.237.1",
            expected_size=len(payload),
            cancel_check=lambda: False,
            on_progress=lambda _dl, _tot: None,
            progress_interval=10.0,
            max_attempts=3,
            retry_delay=0.0,
        )
    assert attempts == 3
    assert exc_info.value.downloaded == len(truncated)
    assert exc_info.value.expected == len(payload)


def test_desktop_update_truncated_download_classifies_as_download_interrupted_and_logs(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> None:
    monkeypatch.setattr(transport_mod, "DOWNLOAD_RETRY_DELAY_SECONDS", 0.0)
    monkeypatch.setattr(transport_mod, "DOWNLOAD_STREAM_MAX_ATTEMPTS", 2)

    archive_src = tmp_path / "release.zip"
    archive_bytes = _make_macos_tauri_zip(archive_src)
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    truncated = archive_bytes[: len(archive_bytes) // 2]

    release_payload = {
        "tag_name": "v0.238.1",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": "conflua-0.238.1-macos-arm64-tauri.zip",
                "browser_download_url": (
                    "https://github.com/leoninew/conflua/releases/download/"
                    "v0.238.1/conflua-0.238.1-macos-arm64-tauri.zip"
                ),
                "size": len(archive_bytes),
                "digest": f"sha256:{archive_sha}",
            }
        ],
    }

    def truncated_opener(req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        if req.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        return _FakeHttpResponse(
            truncated,
            headers={"Content-Length": str(len(archive_bytes))},
            status=200,
        )

    manager = DesktopUpdateManager(
        user_root=tmp_path / "truncated-user",
        current_version="0.237.1",
        target=DesktopPlatformTarget(system="macos", architecture="arm64"),
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=truncated_opener,
    )
    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "available")

    with caplog.at_level(logging.WARNING, logger="conflua.desktop.update"):
        manager.download_update()
        _wait_until(lambda: manager.get_state()["status"] == "error")

    snap = manager.get_state()
    assert snap["errorCode"] == "download_interrupted"
    assert snap["downloadedPath"] is None
    part_file = (
        tmp_path
        / "truncated-user"
        / "updates"
        / "0.238.1"
        / "conflua-0.238.1-macos-arm64-tauri.zip.part"
    )
    assert not part_file.exists()
    assert any(
        "error_code=download_interrupted" in record.getMessage() for record in caplog.records
    )

    # Full HTTP response whose declared Content-Length disagrees with release metadata
    # must still fail integrity verification rather than download_interrupted.
    caplog.clear()

    def mismatched_size_opener(req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        if req.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        return _FakeHttpResponse(
            truncated,
            headers={"Content-Length": str(len(truncated))},
            status=200,
        )

    mismatch_mgr = DesktopUpdateManager(
        user_root=tmp_path / "mismatch-user",
        current_version="0.237.1",
        target=DesktopPlatformTarget(system="macos", architecture="arm64"),
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=mismatched_size_opener,
    )
    mismatch_mgr.check_for_update(manual=True)
    _wait_until(lambda: mismatch_mgr.get_state()["status"] == "available")

    with caplog.at_level(logging.WARNING, logger="conflua.desktop.update"):
        mismatch_mgr.download_update()
        _wait_until(lambda: mismatch_mgr.get_state()["status"] == "error")

    assert mismatch_mgr.get_state()["errorCode"] == "verification_failed"
    assert any("error_code=verification_failed" in record.getMessage() for record in caplog.records)


def test_persisted_apply_error_roundtrip_and_manager_recovery(tmp_path: Path) -> None:
    user_root = tmp_path / "user-apply-err"
    updates_root = user_root / "updates"
    updates_root.mkdir(parents=True)
    marker_path = updates_root / installer_mod.LAST_UPDATE_ERROR_FILENAME

    # Corrupt JSON and already-upgraded versions are auto-cleaned
    marker_path.write_text("{broken", encoding="utf-8")
    assert installer_mod.read_last_update_error(updates_root, current_version="0.238.2") is None
    assert not marker_path.exists()

    marker_path.write_text(
        json.dumps(
            {
                "version": "0.238.2",
                "errorCode": "install_dir_locked",
                "message": "Access denied",
                "failedAt": 1766645698000,
            }
        ),
        encoding="utf-8",
    )
    assert installer_mod.read_last_update_error(updates_root, current_version="0.238.2") is None
    assert not marker_path.exists()

    # Valid marker for a newer version is loaded on startup and kept by auto check(manual=False)
    archive_bytes = _make_windows_tauri_zip(tmp_path / "win-cached.zip")
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    asset_name = "conflua-0.239.2-windows-x64.zip"
    cached_dir = updates_root / "0.239.2"
    cached_dir.mkdir(parents=True)
    (cached_dir / asset_name).write_bytes(archive_bytes)

    marker_path.write_text(
        json.dumps(
            {
                "version": "0.239.2",
                "errorCode": "install_dir_locked",
                "message": "Access to the path is denied.",
                "installDir": str(tmp_path / "conflua"),
                "logPath": str(user_root / "logs" / "updater.log"),
                "failedAt": 1766645698000,
            }
        ),
        encoding="utf-8-sig",
    )
    release_payload = {
        "tag_name": "v0.239.2",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": asset_name,
                "browser_download_url": (
                    f"https://github.com/leoninew/conflua/releases/download/v0.239.2/{asset_name}"
                ),
                "size": len(archive_bytes),
                "digest": f"sha256:{archive_sha}",
            }
        ],
    }
    github_calls = 0

    def opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        nonlocal github_calls
        del timeout
        github_calls += 1
        assert request.full_url.endswith("/releases/latest")
        return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))

    manager = DesktopUpdateManager(
        user_root=user_root,
        current_version="0.238.2",
        target=DesktopPlatformTarget(system="windows", architecture="x64"),
        install_capability=InstallCapability(True, tmp_path / "conflua"),
        url_opener=opener,
    )
    initial = manager.get_state()
    assert initial["status"] == "error"
    assert initial["errorCode"] == "install_dir_locked"
    assert initial["errorMessage"] == "Access to the path is denied."

    # Startup silent check must NOT swallow the persisted failure
    silent = manager.check_for_update(manual=False)
    assert silent["status"] == "error"
    assert silent["errorCode"] == "install_dir_locked"
    assert github_calls == 0
    assert marker_path.is_file()

    # Manual check clears the persisted marker and reuses cached archive -> ready_to_install
    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "ready_to_install")
    assert github_calls == 1
    assert not marker_path.exists()
    assert manager.get_state()["latestVersion"] == "0.239.2"
