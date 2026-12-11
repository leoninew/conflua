from __future__ import annotations

import hashlib
import io
import json
import ssl
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any
from unittest.mock import Mock
from zipfile import ZipFile

import pytest

from conflua.bootstrap.desktop import DesktopExitBridge, DesktopPathBridge, DesktopWindowBridge
from conflua.bootstrap.desktop_update import (
    DesktopPlatformTarget,
    DesktopUpdateManager,
    InstallCapability,
    build_macos_updater_script,
    build_windows_updater_script,
    detect_install_capability,
    extract_desktop_release_candidate,
    is_newer_version,
    is_trusted_github_url,
    parse_asset_digest,
    parse_semver,
    parse_sha256_text,
    select_desktop_release_from_list,
    validate_desktop_archive,
)


class _FakeHttpResponse:
    def __init__(self, body: bytes, *, headers: dict[str, str] | None = None) -> None:
        self._stream = io.BytesIO(body)
        self.headers = headers or {"Content-Length": str(len(body))}

    def read(self, size: int = -1) -> bytes:
        return self._stream.read(size)

    def __enter__(self) -> _FakeHttpResponse:
        return self

    def __exit__(self, *_: object) -> None:
        self._stream.close()


def _make_windows_zip(path: Path) -> bytes:
    with ZipFile(path, "w") as zf:
        zf.writestr("conflua/conflua.exe", b"MZ-new-desktop")
        zf.writestr("conflua/_internal/conflua-cli.exe", b"MZ-new-cli")
    return path.read_bytes()


def _make_macos_zip(path: Path) -> bytes:
    with ZipFile(path, "w") as zf:
        zf.writestr("Conflua.app/Contents/MacOS/conflua", b"macho-binary")
        zf.writestr("Conflua.app/Contents/Info.plist", b"<plist/>")
    return path.read_bytes()


def _wait_until(predicate: Any, timeout: float = 3.0) -> None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(0.02)
    raise AssertionError("Condition was not met before timeout")


def test_semver_and_sha256_helpers() -> None:
    assert parse_semver("v0.140.0") == (0, 140, 0)
    assert parse_semver("1.2.3") == (1, 2, 3)
    assert parse_semver("v0.140.0-rc1") is None
    assert parse_semver("bad") is None

    assert is_newer_version("0.140.0", "0.139.0") is True
    assert is_newer_version("0.139.0", "0.139.0") is False
    assert is_newer_version("0.138.9", "0.139.0") is False

    digest = "a" * 64
    assert parse_sha256_text(f"{digest}  conflua-0.140.0-windows-x64.zip\n") == digest
    assert parse_asset_digest(f"sha256:{digest.upper()}") == digest
    assert parse_asset_digest("md5:1234") is None


def test_trusted_github_url_validation() -> None:
    assert is_trusted_github_url("https://api.github.com/repos/leoninew/conflua/releases/latest")
    assert is_trusted_github_url(
        "https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua.zip"
    )
    assert is_trusted_github_url("https://objects.githubusercontent.com/github-production/foo.zip")
    assert not is_trusted_github_url("http://github.com/leoninew/conflua/releases/download/a.zip")
    assert not is_trusted_github_url("https://evil-github.com/foo.zip")
    assert not is_trusted_github_url("https://example.com/conflua.zip")


def test_extract_and_select_desktop_release_skips_draft_prerelease_and_wrong_arch() -> None:
    target = DesktopPlatformTarget(system="windows", architecture="x64")
    digest = "b" * 64
    releases = [
        {
            "tag_name": "v0.142.0",
            "draft": True,
            "prerelease": False,
            "assets": [
                {
                    "name": "conflua-0.142.0-windows-x64.zip",
                    "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.142.0/conflua-0.142.0-windows-x64.zip",
                    "size": 100,
                }
            ],
        },
        {
            "tag_name": "v0.141.0",
            "draft": False,
            "prerelease": True,
            "assets": [
                {
                    "name": "conflua-0.141.0-windows-x64.zip",
                    "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.141.0/conflua-0.141.0-windows-x64.zip",
                    "size": 100,
                }
            ],
        },
        {
            "tag_name": "v0.140.0",
            "name": "Conflua v0.140.0",
            "draft": False,
            "prerelease": False,
            "html_url": "https://github.com/leoninew/conflua/releases/tag/v0.140.0",
            "body": "Desktop update notes",
            "published_at": "2026-12-10T10:00:00Z",
            "assets": [
                {
                    "name": "conflua-0.140.0-macos-arm64.zip",
                    "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua-0.140.0-macos-arm64.zip",
                    "size": 200,
                },
                {
                    "name": "conflua-0.140.0-windows-x64.zip",
                    "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua-0.140.0-windows-x64.zip",
                    "size": 300,
                    "digest": f"sha256:{digest}",
                },
                {
                    "name": "conflua-0.140.0-windows-x64.zip.sha256",
                    "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua-0.140.0-windows-x64.zip.sha256",
                    "size": 96,
                },
            ],
        },
    ]

    candidate = select_desktop_release_from_list(releases, target)
    assert candidate is not None
    assert candidate.version == "0.140.0"
    assert candidate.expected_sha256 == digest
    assert candidate.sha256_url is not None
    assert extract_desktop_release_candidate(releases[0], target) is None


def test_validate_desktop_archive_rejects_zip_slip_and_missing_entries(tmp_path: Path) -> None:
    win_target = DesktopPlatformTarget(system="windows", architecture="x64")
    mac_target = DesktopPlatformTarget(system="macos", architecture="arm64")

    valid_win = tmp_path / "valid-win.zip"
    _make_windows_zip(valid_win)
    validate_desktop_archive(valid_win, win_target)

    valid_mac = tmp_path / "valid-mac.zip"
    _make_macos_zip(valid_mac)
    validate_desktop_archive(valid_mac, mac_target)

    traversal_zip = tmp_path / "evil.zip"
    with ZipFile(traversal_zip, "w") as zf:
        zf.writestr("../escape.txt", b"bad")
    with pytest.raises(ValueError, match="Unsafe traversal path"):
        validate_desktop_archive(traversal_zip, win_target)

    incomplete_zip = tmp_path / "incomplete.zip"
    with ZipFile(incomplete_zip, "w") as zf:
        zf.writestr("conflua/README.txt", b"nope")
    with pytest.raises(ValueError, match="missing expected entries"):
        validate_desktop_archive(incomplete_zip, win_target)


def test_detect_install_capability_handles_frozen_and_translocation(tmp_path: Path) -> None:
    cap_not_frozen = detect_install_capability(frozen=False, executable=tmp_path / "python.exe")
    assert cap_not_frozen.can_apply_in_place is False

    win_dir = tmp_path / "conflua"
    (win_dir / "_internal").mkdir(parents=True)
    win_exe = win_dir / "conflua.exe"
    win_exe.write_bytes(b"exe")
    win_cap = detect_install_capability(frozen=True, executable=win_exe, platform_name="win32")
    assert win_cap.can_apply_in_place is True
    assert win_cap.install_root == win_dir.resolve()

    translocated = (
        tmp_path / "AppTranslocation" / "ABC" / "d" / "Conflua.app" / "Contents" / "MacOS"
    )
    translocated.mkdir(parents=True)
    mac_exe = translocated / "conflua"
    mac_exe.write_bytes(b"bin")
    mac_cap = detect_install_capability(frozen=True, executable=mac_exe, platform_name="darwin")
    assert mac_cap.can_apply_in_place is False
    assert mac_cap.reason == "macos_app_translocation"


def test_desktop_update_manager_check_download_verify_and_install(tmp_path: Path) -> None:
    user_root = tmp_path / "user"
    install_dir = tmp_path / "install" / "conflua"
    (install_dir / "_internal").mkdir(parents=True)
    (install_dir / "conflua.exe").write_bytes(b"old")

    archive_src = tmp_path / "release.zip"
    archive_bytes = _make_windows_zip(archive_src)
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()

    release_payload = {
        "tag_name": "v0.140.0",
        "name": "Conflua v0.140.0",
        "draft": False,
        "prerelease": False,
        "html_url": "https://github.com/leoninew/conflua/releases/tag/v0.140.0",
        "body": "- Added auto update",
        "published_at": "2026-12-10T10:30:00Z",
        "assets": [
            {
                "name": "conflua-0.140.0-windows-x64.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua-0.140.0-windows-x64.zip",
                "size": len(archive_bytes),
            },
            {
                "name": "conflua-0.140.0-windows-x64.zip.sha256",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua-0.140.0-windows-x64.zip.sha256",
                "size": 90,
            },
        ],
    }

    def fake_opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        if request.full_url.endswith(".sha256"):
            return _FakeHttpResponse(f"{archive_sha}  conflua-0.140.0-windows-x64.zip\n".encode())
        if request.full_url.endswith(".zip"):
            return _FakeHttpResponse(archive_bytes)
        raise AssertionError(f"Unexpected URL: {request.full_url}")

    exit_called = threading.Event()
    opened_paths: list[Path] = []
    target = DesktopPlatformTarget(system="windows", architecture="x64")
    manager = DesktopUpdateManager(
        user_root=user_root,
        current_version="0.139.0",
        target=target,
        install_capability=InstallCapability(True, install_dir),
        url_opener=fake_opener,
        open_location=opened_paths.append,
        on_trigger_exit=exit_called.set,
    )
    window = Mock()
    manager.attach_window(window)

    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "available")
    state = manager.get_state()
    assert state["latestVersion"] == "0.140.0"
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

    launched: list[dict[str, Any]] = []
    manager._launch_external_updater = lambda **kwargs: launched.append(kwargs)  # type: ignore[method-assign]
    install_state = manager.install_update()
    assert install_state["status"] == "installing"
    assert len(launched) == 1
    assert launched[0]["install_root"] == install_dir
    assert (launched[0]["staged_root"] / "conflua.exe").is_file()
    assert exit_called.wait(timeout=2.0)


def test_desktop_update_manager_reports_sha256_mismatch(tmp_path: Path) -> None:
    archive_src = tmp_path / "release.zip"
    archive_bytes = _make_windows_zip(archive_src)
    bad_sha = "0" * 64

    release_payload = {
        "tag_name": "v0.140.0",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": "conflua-0.140.0-windows-x64.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua-0.140.0-windows-x64.zip",
                "size": len(archive_bytes),
                "digest": f"sha256:{bad_sha}",
            }
        ],
    }

    def fake_opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        return _FakeHttpResponse(archive_bytes)

    manager = DesktopUpdateManager(
        user_root=tmp_path / "user",
        current_version="0.139.0",
        target=DesktopPlatformTarget(system="windows", architecture="x64"),
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=fake_opener,
    )
    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "available")

    manager.download_update()
    _wait_until(lambda: manager.get_state()["status"] == "error")
    assert manager.get_state()["errorCode"] == "verification_failed"
    assert manager.get_state()["downloadedPath"] is None


def test_desktop_update_manager_handles_rate_limit_and_cleanup(tmp_path: Path) -> None:
    user_root = tmp_path / "user"
    stale_dir = user_root / "updates" / "0.138.0"
    stale_dir.mkdir(parents=True)
    (stale_dir / "old.zip").write_bytes(b"old")
    future_dir = user_root / "updates" / "0.140.0"
    future_dir.mkdir(parents=True)
    (future_dir / "future.zip").write_bytes(b"new")

    def rate_limited_opener(request: urllib.request.Request, timeout: float) -> Any:
        raise urllib.error.HTTPError(request.full_url, 403, "Forbidden", None, None)  # type: ignore[arg-type]

    manager = DesktopUpdateManager(
        user_root=user_root,
        current_version="0.139.0",
        target=DesktopPlatformTarget(system="windows", architecture="x64"),
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=rate_limited_opener,
    )
    manager.cleanup_stale_downloads()
    assert not stale_dir.exists()
    assert future_dir.exists()

    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "error")
    assert manager.get_state()["errorCode"] == "rate_limited"


def test_desktop_update_retries_transient_ssl_eof_and_classifies_url_timeout(
    tmp_path: Path,
) -> None:
    attempts = 0
    release_payload = {
        "tag_name": "v0.139.0",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": "conflua-0.139.0-windows-x64.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.139.0/conflua-0.139.0-windows-x64.zip",
                "size": 100,
            }
        ],
    }

    def flaky_eof_opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        nonlocal attempts
        attempts += 1
        if attempts == 1:
            raise urllib.error.URLError(
                ssl.SSLEOFError(8, "EOF occurred in violation of protocol (_ssl.c:1010)")
            )
        return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))

    manager = DesktopUpdateManager(
        user_root=tmp_path / "user-retry",
        current_version="0.139.0",
        target=DesktopPlatformTarget(system="windows", architecture="x64"),
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=flaky_eof_opener,
    )
    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "up_to_date")
    assert attempts == 2

    def timeout_opener(request: urllib.request.Request, timeout: float) -> Any:
        raise urllib.error.URLError(TimeoutError("timed out"))

    timeout_manager = DesktopUpdateManager(
        user_root=tmp_path / "user-timeout",
        current_version="0.139.0",
        target=DesktopPlatformTarget(system="windows", architecture="x64"),
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=timeout_opener,
    )
    timeout_manager.check_for_update(manual=True)
    _wait_until(lambda: timeout_manager.get_state()["status"] == "error")
    assert timeout_manager.get_state()["errorCode"] == "timeout"


def test_updater_scripts_include_rollback_and_relaunch(tmp_path: Path) -> None:
    win_script = build_windows_updater_script(
        old_pid=4321,
        install_dir=tmp_path / "conflua",
        staged_dir=tmp_path / "staged" / "conflua",
        updates_dir=tmp_path / "updates" / "0.140.0",
        log_file=tmp_path / "logs" / "updater.log",
    )
    assert "$OldPid = 4321" in win_script
    assert "conflua-cli.exe" in win_script
    assert "rolling back" in win_script

    mac_script = build_macos_updater_script(
        old_pid=4321,
        install_app=tmp_path / "Conflua.app",
        staged_app=tmp_path / "staged" / "Conflua.app",
        updates_dir=tmp_path / "updates" / "0.140.0",
        log_file=tmp_path / "logs" / "updater.log",
    )
    assert "OLD_PID=4321" in mac_script
    assert "com.apple.quarantine" in mac_script
    assert "rolling back" in mac_script


def test_desktop_window_bridge_forwards_update_calls(tmp_path: Path) -> None:
    manager = Mock(spec=DesktopUpdateManager)
    manager.get_state.return_value = {"status": "idle"}
    manager.check_for_update.return_value = {"status": "checking"}
    manager.download_update.return_value = {"status": "downloading"}
    manager.cancel_download.return_value = {"status": "available"}
    manager.install_update.return_value = {"status": "installing"}
    manager.open_download_location.return_value = {"ok": True}

    bridge = DesktopWindowBridge(
        Mock(spec=DesktopExitBridge),
        Mock(spec=DesktopPathBridge),
        None,
        manager,
    )
    assert bridge.app_update_get_state() == {"status": "idle"}
    assert bridge.app_update_check(False) == {"status": "checking"}
    manager.check_for_update.assert_called_once_with(False)
    assert bridge.app_update_download() == {"status": "downloading"}
    assert bridge.app_update_cancel() == {"status": "available"}
    assert bridge.app_update_install() == {"status": "installing"}
    assert bridge.app_update_open_download() == {"ok": True}
