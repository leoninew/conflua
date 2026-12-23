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

from conflua.bootstrap.desktop.host.update import (
    ArchiveVerificationError,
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
from conflua.bootstrap.desktop.pywebview.app import DesktopExitBridge
from conflua.bootstrap.desktop.pywebview.bridge import DesktopPathBridge, DesktopWindowBridge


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
    assert launched[0]["stage_parent_dir"].parent == install_dir.parent
    assert launched[0]["stage_parent_dir"].name.startswith(".conflua-update-stage-0.140.0-")
    assert (launched[0]["staged_root"] / "conflua.exe").is_file()
    assert exit_called.wait(timeout=2.0)

    manager.cleanup_stale_downloads()
    assert not launched[0]["stage_parent_dir"].exists()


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
    stage_parent = tmp_path / ".conflua-update-stage-0.140.0-99"
    win_script = build_windows_updater_script(
        old_pid=4321,
        install_dir=tmp_path / "conflua",
        staged_dir=stage_parent / "conflua",
        updates_dir=tmp_path / "updates" / "0.140.0",
        log_file=tmp_path / "logs" / "updater.log",
        stage_parent_dir=stage_parent,
    )
    assert "$OldPid = 4321" in win_script
    assert "conflua-cli.exe" in win_script
    assert "conflua.com" in win_script
    assert "GetPathRoot" in win_script
    assert "Copy-Item" in win_script
    assert "-WorkingDirectory" in win_script
    assert "$StageParentDir" in win_script
    assert "rolling back" in win_script

    mac_script = build_macos_updater_script(
        old_pid=4321,
        install_app=tmp_path / "Conflua.app",
        staged_app=stage_parent / "Conflua.app",
        updates_dir=tmp_path / "updates" / "0.140.0",
        log_file=tmp_path / "logs" / "updater.log",
        stage_parent_dir=stage_parent,
    )
    assert "OLD_PID=4321" in mac_script
    assert "STAGE_PARENT_DIR=" in mac_script
    assert "com.apple.quarantine" in mac_script
    assert "rolling back" in mac_script


def test_launch_external_updater_windows_uses_safe_flags_and_sanitized_env(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    import subprocess

    import conflua.bootstrap.desktop.host.update.installer as installer_mod

    recorded: dict[str, Any] = {}

    def fake_popen(cmd: list[str], **kwargs: Any) -> Mock:
        recorded["cmd"] = cmd
        recorded["kwargs"] = kwargs
        return Mock()

    monkeypatch.setattr(subprocess, "Popen", fake_popen)
    monkeypatch.setenv("_MEIPASS2", "C:\\old-bundle")
    monkeypatch.setenv("_PYI_APPLICATION_HOME_DIR", "D:\\ProgramFiles\\conflua")
    monkeypatch.setenv("PYTHONPATH", "D:\\ProgramFiles\\conflua\\_internal")
    monkeypatch.setenv("CONFLUA_TEST_KEEP", "keep-value")

    updates_root = tmp_path / "updates"
    stage_parent = tmp_path / ".conflua-update-stage-0.178.0-1"
    installer_mod.launch_external_updater(
        updates_root=updates_root,
        log_file=tmp_path / "logs" / "updater.log",
        version="0.178.0",
        target=DesktopPlatformTarget(system="windows", architecture="x64"),
        install_root=tmp_path / "conflua",
        staged_root=stage_parent / "conflua",
        version_dir=updates_root / "0.178.0",
        stage_parent_dir=stage_parent,
    )

    cmd = recorded["cmd"]
    kwargs = recorded["kwargs"]
    assert cmd[0].lower().endswith("powershell.exe")
    assert "-NoLogo" in cmd
    assert "-NonInteractive" in cmd
    assert "-File" in cmd
    script_path = Path(cmd[-1])
    assert script_path.is_file()

    flags = kwargs["creationflags"]
    expected_flags = getattr(subprocess, "CREATE_NO_WINDOW", 0) | getattr(
        subprocess, "CREATE_NEW_PROCESS_GROUP", 0
    )
    assert flags == expected_flags
    detached = getattr(subprocess, "DETACHED_PROCESS", 0)
    if detached:
        assert not (flags & detached)

    child_env = kwargs["env"]
    assert "_MEIPASS2" not in child_env
    assert "_PYI_APPLICATION_HOME_DIR" not in child_env
    assert "PYTHONPATH" not in child_env
    assert child_env["CONFLUA_TEST_KEEP"] == "keep-value"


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


def test_desktop_update_early_return_branches_do_not_deadlock_and_emit_outside_lock(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    import conflua.bootstrap.desktop.host.update.manager as update_manager_mod

    emitted: list[dict[str, Any]] = []

    def make_window(manager: DesktopUpdateManager) -> Mock:
        window = Mock()

        def evaluate_js(script: str) -> None:
            # Verify non-reentrant _lock is NOT held during emission (would have deadlocked).
            assert manager._lock.acquire(blocking=False), "_lock must not be held during emit"
            manager._lock.release()
            prefix = "detail: "
            idx = script.index(prefix) + len(prefix)
            payload_text = script[idx:].removesuffix("}))")
            emitted.append(json.loads(payload_text))

        window.evaluate_js.side_effect = evaluate_js
        return window

    # 1. check_for_update on unsupported platform (target=None)
    monkeypatch.setattr(update_manager_mod, "detect_desktop_target", lambda: None)
    unsupported_mgr = DesktopUpdateManager(
        user_root=tmp_path / "unsupported",
        current_version="0.139.0",
        target=None,
        install_capability=InstallCapability(False, None, "unsupported_platform"),
    )
    unsupported_mgr.attach_window(make_window(unsupported_mgr))
    res = unsupported_mgr.check_for_update(manual=True)
    assert res["status"] == "error"
    assert res["errorCode"] == "unsupported_platform"
    assert emitted[-1]["errorCode"] == "unsupported_platform"

    # 2. download_update with no candidate
    target = DesktopPlatformTarget(system="windows", architecture="x64")
    no_cand_mgr = DesktopUpdateManager(
        user_root=tmp_path / "no-cand",
        current_version="0.139.0",
        target=target,
        install_capability=InstallCapability(False, None, "not_frozen"),
    )
    no_cand_mgr.attach_window(make_window(no_cand_mgr))
    res = no_cand_mgr.download_update()
    assert res["status"] == "error"
    assert res["errorCode"] == "no_update_available"
    assert emitted[-1]["errorCode"] == "no_update_available"

    # 3. install_update with missing archive
    res = no_cand_mgr.install_update()
    assert res["status"] == "error"
    assert res["errorCode"] == "download_missing"
    assert emitted[-1]["errorCode"] == "download_missing"

    # 4. download_update with valid cached file & 5. install_update with non-writable dir
    archive_src = tmp_path / "release.zip"
    archive_bytes = _make_windows_zip(archive_src)
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    release_payload = {
        "tag_name": "v0.140.0",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": "conflua-0.140.0-windows-x64.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua-0.140.0-windows-x64.zip",
                "size": len(archive_bytes),
                "digest": f"sha256:{archive_sha}",
            }
        ],
    }
    download_calls = 0

    def opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        nonlocal download_calls
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        download_calls += 1
        return _FakeHttpResponse(archive_bytes)

    non_writable_mgr = DesktopUpdateManager(
        user_root=tmp_path / "cached",
        current_version="0.139.0",
        target=target,
        install_capability=InstallCapability(False, tmp_path / "ro", "install_dir_not_writable"),
        url_opener=opener,
    )
    non_writable_mgr.attach_window(make_window(non_writable_mgr))
    non_writable_mgr.check_for_update(manual=True)
    _wait_until(lambda: non_writable_mgr.get_state()["status"] == "available")

    non_writable_mgr.download_update()
    _wait_until(lambda: non_writable_mgr.get_state()["status"] == "ready_to_install")
    assert download_calls == 1

    # Re-calling download_update reuses verified cached archive without deadlock or re-download
    cached_res = non_writable_mgr.download_update()
    assert cached_res["status"] == "ready_to_install"
    assert download_calls == 1
    assert emitted[-1]["status"] == "ready_to_install"

    # Calling install_update on non-writable directory returns error without deadlock
    install_res = non_writable_mgr.install_update()
    assert install_res["status"] == "error"
    assert install_res["errorCode"] == "install_dir_not_writable"
    assert emitted[-1]["errorCode"] == "install_dir_not_writable"


def test_desktop_update_sha256_fetch_failure_never_skips_verification(tmp_path: Path) -> None:
    archive_src = tmp_path / "release.zip"
    archive_bytes = _make_windows_zip(archive_src)
    release_payload = {
        "tag_name": "v0.140.0",
        "draft": False,
        "prerelease": False,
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

    def failing_sha_opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        if request.full_url.endswith(".sha256"):
            raise urllib.error.HTTPError(request.full_url, 500, "Server Error", None, None)  # type: ignore[arg-type]
        return _FakeHttpResponse(archive_bytes)

    manager = DesktopUpdateManager(
        user_root=tmp_path / "sha-http-fail",
        current_version="0.139.0",
        target=DesktopPlatformTarget(system="windows", architecture="x64"),
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=failing_sha_opener,
    )
    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "available")
    manager.download_update()
    _wait_until(lambda: manager.get_state()["status"] == "error")
    assert manager.get_state()["errorCode"] == "http_error"
    assert manager.get_state()["downloadedPath"] is None

    def corrupt_sha_opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        if request.full_url.endswith(".sha256"):
            return _FakeHttpResponse(b"not-a-valid-sha256-file")
        return _FakeHttpResponse(archive_bytes)

    corrupt_mgr = DesktopUpdateManager(
        user_root=tmp_path / "sha-parse-fail",
        current_version="0.139.0",
        target=DesktopPlatformTarget(system="windows", architecture="x64"),
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=corrupt_sha_opener,
    )
    corrupt_mgr.check_for_update(manual=True)
    _wait_until(lambda: corrupt_mgr.get_state()["status"] == "available")
    corrupt_mgr.download_update()
    _wait_until(lambda: corrupt_mgr.get_state()["status"] == "error")
    assert corrupt_mgr.get_state()["errorCode"] == "verification_failed"
    assert corrupt_mgr.get_state()["downloadedPath"] is None


def test_desktop_update_re_verifies_cached_archive_on_download_and_install(
    tmp_path: Path,
) -> None:
    install_dir = tmp_path / "install" / "conflua"
    (install_dir / "_internal").mkdir(parents=True)
    (install_dir / "conflua.exe").write_bytes(b"old")

    archive_src = tmp_path / "release.zip"
    archive_bytes = _make_windows_zip(archive_src)
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    release_payload = {
        "tag_name": "v0.140.0",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": "conflua-0.140.0-windows-x64.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua-0.140.0-windows-x64.zip",
                "size": len(archive_bytes),
                "digest": f"sha256:{archive_sha}",
            }
        ],
    }
    zip_fetches = 0

    def opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        nonlocal zip_fetches
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        zip_fetches += 1
        return _FakeHttpResponse(archive_bytes)

    manager = DesktopUpdateManager(
        user_root=tmp_path / "user",
        current_version="0.139.0",
        target=DesktopPlatformTarget(system="windows", architecture="x64"),
        install_capability=InstallCapability(True, install_dir),
        url_opener=opener,
    )
    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "available")
    manager.download_update()
    _wait_until(lambda: manager.get_state()["status"] == "ready_to_install")
    assert zip_fetches == 1

    # Tamper with cached file on disk -> download_update must reject and re-download
    downloaded_path = Path(manager.get_state()["downloadedPath"])
    downloaded_path.write_bytes(b"X" * len(archive_bytes))
    res = manager.download_update()
    assert res["status"] == "downloading"
    _wait_until(lambda: manager.get_state()["status"] == "ready_to_install")
    assert zip_fetches == 2
    assert hashlib.sha256(downloaded_path.read_bytes()).hexdigest() == archive_sha

    # Tamper again before install_update -> install_update must fail verification before extraction
    downloaded_path.write_bytes(b"Y" * len(archive_bytes))
    launched: list[dict[str, Any]] = []
    manager._launch_external_updater = lambda **kwargs: launched.append(kwargs)  # type: ignore[method-assign]
    failed = manager.install_update()
    assert failed["status"] == "error"
    assert failed["errorCode"] == "verification_failed"
    assert failed["downloadedPath"] is None
    assert launched == []


def test_desktop_update_incomplete_archive_maps_to_verification_failed(tmp_path: Path) -> None:
    incomplete_path = tmp_path / "incomplete.zip"
    with ZipFile(incomplete_path, "w") as zf:
        zf.writestr("conflua/README.txt", b"missing binaries")
    incomplete_bytes = incomplete_path.read_bytes()
    incomplete_sha = hashlib.sha256(incomplete_bytes).hexdigest()

    target = DesktopPlatformTarget(system="windows", architecture="x64")
    with pytest.raises(ArchiveVerificationError, match="missing expected entries"):
        validate_desktop_archive(incomplete_path, target)

    release_payload = {
        "tag_name": "v0.140.0",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": "conflua-0.140.0-windows-x64.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua-0.140.0-windows-x64.zip",
                "size": len(incomplete_bytes),
                "digest": f"sha256:{incomplete_sha}",
            }
        ],
    }

    def opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        return _FakeHttpResponse(incomplete_bytes)

    manager = DesktopUpdateManager(
        user_root=tmp_path / "incomplete-user",
        current_version="0.139.0",
        target=target,
        install_capability=InstallCapability(False, None, "not_frozen"),
        url_opener=opener,
    )
    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "available")
    manager.download_update()
    _wait_until(lambda: manager.get_state()["status"] == "error")
    assert manager.get_state()["errorCode"] == "verification_failed"


def test_desktop_update_install_aborts_if_closed_during_extraction(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    import conflua.bootstrap.desktop.host.update.manager as update_manager_mod

    install_dir = tmp_path / "install" / "conflua"
    (install_dir / "_internal").mkdir(parents=True)
    (install_dir / "conflua.exe").write_bytes(b"old")

    archive_src = tmp_path / "release.zip"
    archive_bytes = _make_windows_zip(archive_src)
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    release_payload = {
        "tag_name": "v0.140.0",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": "conflua-0.140.0-windows-x64.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.140.0/conflua-0.140.0-windows-x64.zip",
                "size": len(archive_bytes),
                "digest": f"sha256:{archive_sha}",
            }
        ],
    }

    def opener(request: urllib.request.Request, timeout: float) -> _FakeHttpResponse:
        if request.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        return _FakeHttpResponse(archive_bytes)

    exit_called = threading.Event()
    manager = DesktopUpdateManager(
        user_root=tmp_path / "user-closed-install",
        current_version="0.139.0",
        target=DesktopPlatformTarget(system="windows", architecture="x64"),
        install_capability=InstallCapability(True, install_dir),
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

    def extract_then_close(
        archive_path: Path, stage_dir: Path, target: DesktopPlatformTarget
    ) -> Path:
        staged = real_extract(archive_path, stage_dir, target)
        manager.close()
        return staged

    monkeypatch.setattr(update_manager_mod, "extract_desktop_archive", extract_then_close)
    launched: list[dict[str, Any]] = []
    manager._launch_external_updater = lambda **kwargs: launched.append(kwargs)  # type: ignore[method-assign]

    manager.install_update()
    assert launched == []
    assert not exit_called.wait(timeout=0.1)


def test_desktop_update_transport_caches_shared_opener_and_ssl_context(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    import conflua.bootstrap.desktop.host.update.transport as transport_mod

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


def _make_tauri_windows_zip(path: Path) -> bytes:
    with ZipFile(path, "w") as zf:
        zf.writestr("conflua/conflua.exe", b"tauri-shell-binary")
        zf.writestr("conflua/conflua-cli.exe", b"python-sidecar-binary")
        zf.writestr("conflua/_internal/resources/config/conflua.yaml", b"profile: app\n")
    return path.read_bytes()


def test_desktop_update_shell_edition_isolates_assets_and_archives(tmp_path: Path) -> None:
    target = DesktopPlatformTarget(system="windows", architecture="x64")
    dual_release = {
        "tag_name": "v0.230.0",
        "draft": False,
        "prerelease": False,
        "html_url": "https://github.com/leoninew/conflua/releases/tag/v0.230.0",
        "assets": [
            {
                "name": "conflua-0.230.0-windows-x64.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.230.0/conflua-0.230.0-windows-x64.zip",
                "size": 100,
            },
            {
                "name": "conflua-0.230.0-windows-x64-tauri.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.230.0/conflua-0.230.0-windows-x64-tauri.zip",
                "size": 200,
            },
        ],
    }
    pyw_only_release = {
        **dual_release,
        "tag_name": "v0.231.0",
        "assets": [
            {
                "name": "conflua-0.231.0-windows-x64.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.231.0/conflua-0.231.0-windows-x64.zip",
                "size": 100,
            },
        ],
    }
    tauri_only_release = {
        **dual_release,
        "tag_name": "v0.232.0",
        "assets": [
            {
                "name": "conflua-0.232.0-windows-x64-tauri.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.232.0/conflua-0.232.0-windows-x64-tauri.zip",
                "size": 200,
            },
        ],
    }

    pyw_cand = extract_desktop_release_candidate(dual_release, target, shell_edition="pywebview")
    tauri_cand = extract_desktop_release_candidate(dual_release, target, shell_edition="tauri")
    assert pyw_cand is not None
    assert pyw_cand.asset_name == "conflua-0.230.0-windows-x64.zip"
    assert pyw_cand.target_shell_edition == "pywebview"
    assert tauri_cand is not None
    assert tauri_cand.asset_name == "conflua-0.230.0-windows-x64-tauri.zip"
    assert tauri_cand.target_shell_edition == "tauri"

    # Cross-edition fallback is one-way: PyWebView falls back to Tauri; Tauri never picks PyWebView
    cross_cand = extract_desktop_release_candidate(
        tauri_only_release, target, shell_edition="pywebview"
    )
    assert cross_cand is not None
    assert cross_cand.asset_name == "conflua-0.232.0-windows-x64-tauri.zip"
    assert cross_cand.asset_kind == "zip"
    assert cross_cand.target_shell_edition == "tauri"
    assert (
        extract_desktop_release_candidate(pyw_only_release, target, shell_edition="tauri") is None
    )
    selected_pyw = select_desktop_release_from_list(
        [tauri_only_release, pyw_only_release], target, shell_edition="pywebview"
    )
    selected_tauri = select_desktop_release_from_list(
        [pyw_only_release, tauri_only_release], target, shell_edition="tauri"
    )
    assert selected_pyw is not None
    assert selected_pyw.version == "0.232.0"
    assert selected_pyw.target_shell_edition == "tauri"
    assert selected_tauri is not None
    assert selected_tauri.version == "0.232.0"
    assert selected_tauri.target_shell_edition == "tauri"

    # Archive layout verification differs between pywebview and tauri
    tauri_zip = tmp_path / "tauri.zip"
    _make_tauri_windows_zip(tauri_zip)
    validate_desktop_archive(tauri_zip, target, shell_edition="tauri")
    with pytest.raises(ArchiveVerificationError, match="_internal/conflua-cli.exe"):
        validate_desktop_archive(tauri_zip, target, shell_edition="pywebview")

    pyw_zip = tmp_path / "pyw.zip"
    with ZipFile(pyw_zip, "w") as zf:
        zf.writestr("conflua/conflua.exe", b"pyw")
        zf.writestr("conflua/_internal/conflua-cli.exe", b"cli")
    with pytest.raises(ArchiveVerificationError, match="conflua/conflua-cli.exe"):
        validate_desktop_archive(pyw_zip, target, shell_edition="tauri")


def test_tauri_update_install_waits_for_shell_pid_and_detects_cli_layout(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    import conflua.bootstrap.desktop.host.update.manager as update_manager_mod

    install_dir = tmp_path / "install" / "conflua"
    (install_dir / "_internal").mkdir(parents=True)
    cli_exe = install_dir / "conflua-cli.exe"
    cli_exe.write_bytes(b"cli")
    (install_dir / "conflua.exe").write_bytes(b"shell")

    cap = detect_install_capability(frozen=True, executable=cli_exe, platform_name="win32")
    assert cap.can_apply_in_place is True
    assert cap.install_root == install_dir.resolve()

    script = build_windows_updater_script(
        old_pid=1111,
        install_dir=install_dir,
        staged_dir=tmp_path / "staged",
        updates_dir=tmp_path / "updates",
        log_file=tmp_path / "updater.log",
        extra_wait_pids=(2222,),
    )
    assert "$OldPid = 1111" in script
    assert "$WaitPids = @(1111, 2222)" in script
    assert "(Join-Path $InstallDir 'conflua-cli.exe')" in script

    archive_src = tmp_path / "tauri-release.zip"
    archive_bytes = _make_tauri_windows_zip(archive_src)
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    release_payload = {
        "tag_name": "v0.230.0",
        "draft": False,
        "prerelease": False,
        "html_url": "https://github.com/leoninew/conflua/releases/tag/v0.230.0",
        "assets": [
            {
                "name": "conflua-0.230.0-windows-x64-tauri.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.230.0/conflua-0.230.0-windows-x64-tauri.zip",
                "size": len(archive_bytes),
                "digest": f"sha256:{archive_sha}",
            },
        ],
    }

    def fake_opener(req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        if req.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        return _FakeHttpResponse(archive_bytes, headers={"Content-Length": str(len(archive_bytes))})

    exit_called = threading.Event()
    launched: list[dict[str, Any]] = []
    monkeypatch.setattr(
        update_manager_mod,
        "launch_external_updater",
        lambda **kwargs: launched.append(kwargs),
    )
    target = DesktopPlatformTarget(system="windows", architecture="x64")
    manager = DesktopUpdateManager(
        user_root=tmp_path / "user",
        current_version="0.228.0",
        target=target,
        install_capability=cap,
        url_opener=fake_opener,
        on_trigger_exit=exit_called.set,
        shell_edition="tauri",
        shell_pid=54321,
    )
    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "available")
    assert manager.get_state()["assetName"] == "conflua-0.230.0-windows-x64-tauri.zip"

    manager.download_update()
    _wait_until(lambda: manager.get_state()["status"] == "ready_to_install")

    result = manager.install_update()
    assert result["status"] == "installing"
    assert exit_called.wait(timeout=2.0)
    assert len(launched) == 1
    assert launched[0]["extra_wait_pids"] == (54321,)
    assert (launched[0]["staged_root"] / "conflua-cli.exe").is_file()


def test_tauri_release_prefers_nsis_setup_and_falls_back_to_zip() -> None:
    target = DesktopPlatformTarget(system="windows", architecture="x64")
    nsis_sha = "1" * 64
    zip_sha = "2" * 64
    release_with_nsis: dict[str, Any] = {
        "tag_name": "v0.235.0",
        "draft": False,
        "prerelease": False,
        "html_url": "https://github.com/leoninew/conflua/releases/tag/v0.235.0",
        "assets": [
            {
                "name": "conflua-0.235.0-windows-x64.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.235.0/conflua-0.235.0-windows-x64.zip",
                "size": 100,
            },
            {
                "name": "conflua-0.235.0-windows-x64-tauri.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.235.0/conflua-0.235.0-windows-x64-tauri.zip",
                "size": 200,
                "digest": f"sha256:{zip_sha}",
            },
            {
                "name": "conflua-0.235.0-windows-x64-tauri-setup.exe",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.235.0/conflua-0.235.0-windows-x64-tauri-setup.exe",
                "size": 300,
                "digest": f"sha256:{nsis_sha}",
            },
            {
                "name": "conflua-0.235.0-windows-x64-tauri-setup.exe.sha256",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.235.0/conflua-0.235.0-windows-x64-tauri-setup.exe.sha256",
                "size": 96,
            },
        ],
    }

    tauri_cand = extract_desktop_release_candidate(release_with_nsis, target, shell_edition="tauri")
    assert tauri_cand is not None
    assert tauri_cand.asset_kind == "nsis"
    assert tauri_cand.asset_name == "conflua-0.235.0-windows-x64-tauri-setup.exe"
    assert tauri_cand.expected_sha256 == nsis_sha
    assert tauri_cand.sha256_url is not None

    # PyWebView must stay completely unaffected even when Tauri NSIS is present
    pyw_cand = extract_desktop_release_candidate(
        release_with_nsis, target, shell_edition="pywebview"
    )
    assert pyw_cand is not None
    assert pyw_cand.asset_kind == "zip"
    assert pyw_cand.asset_name == "conflua-0.235.0-windows-x64.zip"

    # Without NSIS asset, Tauri seamlessly falls back to portable ZIP
    release_zip_only = {
        **release_with_nsis,
        "assets": [
            item
            for item in release_with_nsis["assets"]
            if not str(item["name"]).startswith("conflua-0.235.0-windows-x64-tauri-setup.exe")
        ],
    }
    fallback_cand = extract_desktop_release_candidate(
        release_zip_only, target, shell_edition="tauri"
    )
    assert fallback_cand is not None
    assert fallback_cand.asset_kind == "zip"
    assert fallback_cand.asset_name == "conflua-0.235.0-windows-x64-tauri.zip"
    assert fallback_cand.expected_sha256 == zip_sha


def test_nsis_bridge_upgrade_verifies_sha256_writes_marker_and_launches_script(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    import conflua.bootstrap.desktop.host.update.manager as update_manager_mod
    from conflua.bootstrap.desktop.host.update import (
        PORTABLE_MIGRATION_FILENAME,
        build_windows_nsis_bridge_script,
        dismiss_portable_migration_marker,
        read_portable_migration_marker,
    )

    install_dir = tmp_path / "portable" / "conflua"
    (install_dir / "_internal").mkdir(parents=True)
    (install_dir / "conflua.exe").write_bytes(b"old-shell")
    (install_dir / "conflua-cli.exe").write_bytes(b"old-cli")

    installer_bytes = b"MZ-not-a-zip-nsis-installer-payload" * 8
    installer_sha = hashlib.sha256(installer_bytes).hexdigest()
    sha_text = f"{installer_sha}  conflua-0.236.0-windows-x64-tauri-setup.exe\n".encode()

    release_payload = {
        "tag_name": "v0.236.0",
        "draft": False,
        "prerelease": False,
        "html_url": "https://github.com/leoninew/conflua/releases/tag/v0.236.0",
        "assets": [
            {
                "name": "conflua-0.236.0-windows-x64-tauri-setup.exe",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.236.0/conflua-0.236.0-windows-x64-tauri-setup.exe",
                "size": len(installer_bytes),
            },
            {
                "name": "conflua-0.236.0-windows-x64-tauri-setup.exe.sha256",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.236.0/conflua-0.236.0-windows-x64-tauri-setup.exe.sha256",
                "size": len(sha_text),
            },
        ],
    }

    def fake_opener(req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        if req.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        if req.full_url.endswith(".sha256"):
            return _FakeHttpResponse(sha_text)
        return _FakeHttpResponse(installer_bytes)

    target = DesktopPlatformTarget(system="windows", architecture="x64")
    user_root = tmp_path / "user"
    exit_called = threading.Event()
    bridge_calls: list[dict[str, Any]] = []
    monkeypatch.setattr(
        update_manager_mod,
        "launch_windows_nsis_bridge",
        lambda **kwargs: bridge_calls.append(kwargs),
    )

    manager = DesktopUpdateManager(
        user_root=user_root,
        current_version="0.235.0",
        target=target,
        install_capability=InstallCapability(True, install_dir),
        url_opener=fake_opener,
        on_trigger_exit=exit_called.set,
        shell_edition="tauri",
        shell_pid=65432,
    )
    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "available")
    assert manager.get_state()["assetName"] == "conflua-0.236.0-windows-x64-tauri-setup.exe"

    manager.download_update()
    _wait_until(lambda: manager.get_state()["status"] == "ready_to_install")
    downloaded_path = Path(manager.get_state()["downloadedPath"])
    assert downloaded_path.name == "conflua-0.236.0-windows-x64-tauri-setup.exe"

    # Tampering before install must reject without writing marker or launching bridge
    downloaded_path.write_bytes(b"TAMPERED" + installer_bytes[8:])
    failed = manager.install_update()
    assert failed["status"] == "error"
    assert failed["errorCode"] == "verification_failed"
    assert not (user_root / PORTABLE_MIGRATION_FILENAME).exists()
    assert bridge_calls == []
    assert not exit_called.is_set()
    assert install_dir.is_dir()

    # Re-download clean installer and perform bridge install
    manager.download_update()
    _wait_until(lambda: manager.get_state()["status"] == "ready_to_install")
    result = manager.install_update()
    assert result["status"] == "installing"
    assert exit_called.wait(timeout=2.0)
    assert len(bridge_calls) == 1
    assert bridge_calls[0]["version"] == "0.236.0"
    assert bridge_calls[0]["extra_wait_pids"] == (65432,)
    assert bridge_calls[0]["installer_exe"].name == "conflua-0.236.0-windows-x64-tauri-setup.exe"

    # Marker written accurately, old portable directory preserved untouched
    marker_file = user_root / PORTABLE_MIGRATION_FILENAME
    assert marker_file.is_file()
    marker_json = json.loads(marker_file.read_text(encoding="utf-8"))
    assert marker_json["portableInstallDir"] == str(install_dir.resolve())
    assert marker_json["targetVersion"] == "0.236.0"
    assert marker_json["createdAt"].endswith("Z")
    assert install_dir.is_dir() and (install_dir / "conflua.exe").is_file()

    # Marker hidden when running from same portable dir, shown from new install dir
    assert read_portable_migration_marker(user_root, current_install_dir=install_dir) is None
    hint = read_portable_migration_marker(
        user_root, current_install_dir=tmp_path / "LocalAppData" / "Conflua"
    )
    assert hint is not None
    assert hint["portableInstallDir"] == str(install_dir.resolve())
    assert hint["exists"] is True
    assert dismiss_portable_migration_marker(user_root) is True
    assert install_dir.is_dir()

    # Verify PowerShell bridge script waits for exact dual PIDs and invokes /S
    script = build_windows_nsis_bridge_script(
        old_pid=1111,
        installer_exe=downloaded_path,
        log_file=user_root / "logs" / "updater.log",
        extra_wait_pids=(65432,),
    )
    assert "$OldPid = 1111" in script
    assert "$WaitPids = @(1111, 65432)" in script
    assert "$InstallerArgs = @('/S')" in script
    assert "Start-Process -FilePath $InstallerExe -ArgumentList $InstallerArgs" in script
    assert "Stop-Process" not in script


def test_nsis_download_rejects_missing_or_mismatched_sha256(tmp_path: Path) -> None:
    target = DesktopPlatformTarget(system="windows", architecture="x64")
    installer_bytes = b"MZ-nsis-binary-data" * 4

    # 1. Missing both digest and .sha256 asset -> must refuse download
    no_sha_release = {
        "tag_name": "v0.237.0",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": "conflua-0.237.0-windows-x64-tauri-setup.exe",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.237.0/conflua-0.237.0-windows-x64-tauri-setup.exe",
                "size": len(installer_bytes),
            }
        ],
    }

    def no_sha_opener(req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        if req.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(no_sha_release).encode("utf-8"))
        return _FakeHttpResponse(installer_bytes)

    mgr1 = DesktopUpdateManager(
        user_root=tmp_path / "no-sha",
        current_version="0.235.0",
        target=target,
        install_capability=InstallCapability(True, tmp_path / "portable1"),
        url_opener=no_sha_opener,
        shell_edition="tauri",
    )
    mgr1.check_for_update(manual=True)
    _wait_until(lambda: mgr1.get_state()["status"] == "available")
    mgr1.download_update()
    _wait_until(lambda: mgr1.get_state()["status"] == "error")
    assert mgr1.get_state()["errorCode"] == "verification_failed"
    assert mgr1.get_state()["downloadedPath"] is None

    # 2. Mismatched .sha256 -> must reject download
    bad_sha_release = {
        "tag_name": "v0.237.0",
        "draft": False,
        "prerelease": False,
        "assets": [
            {
                "name": "conflua-0.237.0-windows-x64-tauri-setup.exe",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.237.0/conflua-0.237.0-windows-x64-tauri-setup.exe",
                "size": len(installer_bytes),
            },
            {
                "name": "conflua-0.237.0-windows-x64-tauri-setup.exe.sha256",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.237.0/conflua-0.237.0-windows-x64-tauri-setup.exe.sha256",
                "size": 120,
            },
        ],
    }

    def bad_sha_opener(req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        if req.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(bad_sha_release).encode("utf-8"))
        if req.full_url.endswith(".sha256"):
            return _FakeHttpResponse(
                f"{'0' * 64}  conflua-0.237.0-windows-x64-tauri-setup.exe\n".encode()
            )
        return _FakeHttpResponse(installer_bytes)

    mgr2 = DesktopUpdateManager(
        user_root=tmp_path / "bad-sha",
        current_version="0.235.0",
        target=target,
        install_capability=InstallCapability(True, tmp_path / "portable2"),
        url_opener=bad_sha_opener,
        shell_edition="tauri",
    )
    mgr2.check_for_update(manual=True)
    _wait_until(lambda: mgr2.get_state()["status"] == "available")
    mgr2.download_update()
    _wait_until(lambda: mgr2.get_state()["status"] == "error")
    assert mgr2.get_state()["errorCode"] == "verification_failed"
    assert mgr2.get_state()["downloadedPath"] is None


def test_macos_tauri_update_asset_isolation_archive_validation_and_app_detection(
    tmp_path: Path,
) -> None:
    release: dict[str, Any] = {
        "tag_name": "v0.238.0",
        "draft": False,
        "prerelease": False,
        "html_url": "https://github.com/leoninew/conflua/releases/tag/v0.238.0",
        "assets": [
            {
                "name": "conflua-0.238.0-macos-amd64.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.238.0/conflua-0.238.0-macos-amd64.zip",
                "size": 100,
            },
            {
                "name": "conflua-0.238.0-macos-arm64.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.238.0/conflua-0.238.0-macos-arm64.zip",
                "size": 100,
            },
            {
                "name": "conflua-0.238.0-macos-amd64-tauri.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.238.0/conflua-0.238.0-macos-amd64-tauri.zip",
                "size": 200,
            },
            {
                "name": "conflua-0.238.0-macos-arm64-tauri.zip",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.238.0/conflua-0.238.0-macos-arm64-tauri.zip",
                "size": 200,
            },
            {
                "name": "conflua-0.238.0-macos-arm64-tauri-setup.exe",
                "browser_download_url": "https://github.com/leoninew/conflua/releases/download/v0.238.0/conflua-0.238.0-macos-arm64-tauri-setup.exe",
                "size": 300,
            },
        ],
    }

    for arch in ("amd64", "arm64"):
        target = DesktopPlatformTarget(system="macos", architecture=arch)
        tauri_cand = extract_desktop_release_candidate(release, target, shell_edition="tauri")
        pyw_cand = extract_desktop_release_candidate(release, target, shell_edition="pywebview")
        assert tauri_cand is not None
        assert tauri_cand.asset_kind == "zip"
        assert tauri_cand.asset_name == f"conflua-0.238.0-macos-{arch}-tauri.zip"
        assert pyw_cand is not None
        assert pyw_cand.asset_kind == "zip"
        assert pyw_cand.asset_name == f"conflua-0.238.0-macos-{arch}.zip"

    # Cross-edition archive validation on macOS: Tauri requires Resources/backend/*
    mac_target = DesktopPlatformTarget(system="macos", architecture="arm64")
    macos_tauri_zip = tmp_path / "macos-tauri.zip"
    with ZipFile(macos_tauri_zip, "w") as zf:
        zf.writestr("Conflua.app/Contents/MacOS/conflua", b"macho-shell")
        zf.writestr("Conflua.app/Contents/Info.plist", b"<plist/>")
        zf.writestr("Conflua.app/Contents/Resources/backend/conflua-cli", b"macho-cli")
        zf.writestr(
            "Conflua.app/Contents/Resources/backend/_internal/resources/config/conflua.yaml",
            b"profile: app\n",
        )
    validate_desktop_archive(macos_tauri_zip, mac_target, shell_edition="tauri")

    # PyWebView must reject a macOS Tauri archive and vice versa
    with pytest.raises(ArchiveVerificationError, match="Unexpected Tauri backend layout"):
        validate_desktop_archive(macos_tauri_zip, mac_target, shell_edition="pywebview")

    macos_pyw_zip = tmp_path / "macos-pyw.zip"
    _make_macos_zip(macos_pyw_zip)
    validate_desktop_archive(macos_pyw_zip, mac_target, shell_edition="pywebview")
    with pytest.raises(
        ArchiveVerificationError, match="Conflua.app/Contents/Resources/backend/conflua-cli"
    ):
        validate_desktop_archive(macos_pyw_zip, mac_target, shell_edition="tauri")

    # detect_install_capability locates outer Conflua.app from backend/conflua-cli
    apps_dir = tmp_path / "Applications"
    tauri_cli = apps_dir / "Conflua.app" / "Contents" / "Resources" / "backend" / "conflua-cli"
    tauri_cli.parent.mkdir(parents=True)
    tauri_cli.write_bytes(b"macho-cli")
    cap = detect_install_capability(frozen=True, executable=tauri_cli, platform_name="darwin")
    assert cap.can_apply_in_place is True
    assert cap.install_root == (apps_dir / "Conflua.app").resolve()

    translocated_cli = (
        tmp_path
        / "private"
        / "var"
        / "folders"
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

    # macOS updater script waits for dual PIDs and replaces outer Conflua.app
    script = build_macos_updater_script(
        old_pid=2100,
        install_app=apps_dir / "Conflua.app",
        staged_app=tmp_path / "staged" / "Conflua.app",
        updates_dir=tmp_path / "updates" / "0.238.0",
        log_file=tmp_path / "updater.log",
        extra_wait_pids=(2200,),
    )
    assert 'WAIT_PIDS="2100 2200"' in script
    assert "Conflua.app" in script
    assert '/usr/bin/open -n "$INSTALL_APP"' in script


def _make_tauri_macos_zip(path: Path) -> bytes:
    with ZipFile(path, "w") as zf:
        zf.writestr("Conflua.app/Contents/MacOS/conflua", b"macho-shell")
        zf.writestr("Conflua.app/Contents/Info.plist", b"<plist/>")
        zf.writestr("Conflua.app/Contents/Resources/backend/conflua-cli", b"macho-cli")
        zf.writestr(
            "Conflua.app/Contents/Resources/backend/_internal/resources/config/conflua.yaml",
            b"profile: app\n",
        )
    return path.read_bytes()


def test_pywebview_cross_edition_release_selection_windows_and_macos() -> None:
    win_target = DesktopPlatformTarget(system="windows", architecture="x64")
    nsis_sha = "3" * 64
    zip_sha = "4" * 64
    base_url = "https://github.com/leoninew/conflua/releases/download/v0.240.0"

    dual_win: dict[str, Any] = {
        "tag_name": "v0.240.0",
        "draft": False,
        "prerelease": False,
        "html_url": "https://github.com/leoninew/conflua/releases/tag/v0.240.0",
        "assets": [
            {
                "name": "conflua-0.240.0-windows-x64.zip",
                "browser_download_url": f"{base_url}/conflua-0.240.0-windows-x64.zip",
                "size": 100,
            },
            {
                "name": "conflua-0.240.0-windows-x64-tauri.zip",
                "browser_download_url": f"{base_url}/conflua-0.240.0-windows-x64-tauri.zip",
                "size": 200,
                "digest": f"sha256:{zip_sha}",
            },
            {
                "name": "conflua-0.240.0-windows-x64-tauri-setup.exe",
                "browser_download_url": f"{base_url}/conflua-0.240.0-windows-x64-tauri-setup.exe",
                "size": 300,
                "digest": f"sha256:{nsis_sha}",
            },
            {
                "name": "conflua-0.240.0-windows-x64-tauri-setup.exe.sha256",
                "browser_download_url": (
                    f"{base_url}/conflua-0.240.0-windows-x64-tauri-setup.exe.sha256"
                ),
                "size": 96,
            },
        ],
    }

    # Dual release still keeps PyWebView users on PyWebView
    dual_pick = extract_desktop_release_candidate(dual_win, win_target, shell_edition="pywebview")
    assert dual_pick is not None
    assert dual_pick.asset_name == "conflua-0.240.0-windows-x64.zip"
    assert dual_pick.asset_kind == "zip"
    assert dual_pick.target_shell_edition == "pywebview"

    # Pure Tauri Windows release prefers NSIS setup over portable ZIP
    pure_tauri_win = {
        **dual_win,
        "assets": [
            item for item in dual_win["assets"] if item["name"] != "conflua-0.240.0-windows-x64.zip"
        ],
    }
    nsis_pick = extract_desktop_release_candidate(
        pure_tauri_win, win_target, shell_edition="pywebview"
    )
    assert nsis_pick is not None
    assert nsis_pick.asset_name == "conflua-0.240.0-windows-x64-tauri-setup.exe"
    assert nsis_pick.asset_kind == "nsis"
    assert nsis_pick.target_shell_edition == "tauri"
    assert nsis_pick.expected_sha256 == nsis_sha
    assert nsis_pick.sha256_url is not None

    # Pure Tauri Windows release without NSIS falls back to Tauri ZIP
    zip_only_tauri_win = {
        **pure_tauri_win,
        "assets": [
            item
            for item in pure_tauri_win["assets"]
            if not str(item["name"]).startswith("conflua-0.240.0-windows-x64-tauri-setup.exe")
        ],
    }
    zip_pick = extract_desktop_release_candidate(
        zip_only_tauri_win, win_target, shell_edition="pywebview"
    )
    assert zip_pick is not None
    assert zip_pick.asset_name == "conflua-0.240.0-windows-x64-tauri.zip"
    assert zip_pick.asset_kind == "zip"
    assert zip_pick.target_shell_edition == "tauri"
    assert zip_pick.expected_sha256 == zip_sha

    # Untrusted PyWebView / NSIS URLs are skipped, and untrusted-only release is rejected
    untrusted_pyw_and_nsis = {
        **dual_win,
        "assets": [
            {
                "name": "conflua-0.240.0-windows-x64.zip",
                "browser_download_url": "https://evil.example/conflua-0.240.0-windows-x64.zip",
                "size": 100,
            },
            {
                "name": "conflua-0.240.0-windows-x64-tauri-setup.exe",
                "browser_download_url": (
                    "https://evil.example/conflua-0.240.0-windows-x64-tauri-setup.exe"
                ),
                "size": 300,
            },
            {
                "name": "conflua-0.240.0-windows-x64-tauri.zip",
                "browser_download_url": f"{base_url}/conflua-0.240.0-windows-x64-tauri.zip",
                "size": 200,
            },
        ],
    }
    skipped = extract_desktop_release_candidate(
        untrusted_pyw_and_nsis, win_target, shell_edition="pywebview"
    )
    assert skipped is not None
    assert skipped.asset_name == "conflua-0.240.0-windows-x64-tauri.zip"
    assert skipped.target_shell_edition == "tauri"

    untrusted_only = {
        **dual_win,
        "assets": [
            {
                "name": "conflua-0.240.0-windows-x64-tauri.zip",
                "browser_download_url": "https://evil.example/tauri.zip",
                "size": 200,
            },
        ],
    }
    assert (
        extract_desktop_release_candidate(untrusted_only, win_target, shell_edition="pywebview")
        is None
    )

    # Newer dual release beats older pure Tauri release and keeps target_shell_edition=pywebview
    newer_dual = {
        **dual_win,
        "tag_name": "v0.241.0",
        "assets": [
            {
                "name": "conflua-0.241.0-windows-x64.zip",
                "browser_download_url": (
                    "https://github.com/leoninew/conflua/releases/download/"
                    "v0.241.0/conflua-0.241.0-windows-x64.zip"
                ),
                "size": 100,
            },
            {
                "name": "conflua-0.241.0-windows-x64-tauri.zip",
                "browser_download_url": (
                    "https://github.com/leoninew/conflua/releases/download/"
                    "v0.241.0/conflua-0.241.0-windows-x64-tauri.zip"
                ),
                "size": 200,
            },
        ],
    }
    picked_newer = select_desktop_release_from_list(
        [pure_tauri_win, newer_dual], win_target, shell_edition="pywebview"
    )
    assert picked_newer is not None
    assert picked_newer.version == "0.241.0"
    assert picked_newer.target_shell_edition == "pywebview"

    # macOS amd64 & arm64 cross-edition fallback matches -tauri.zip and ignores -tauri-setup.exe
    for arch in ("amd64", "arm64"):
        mac_target = DesktopPlatformTarget(system="macos", architecture=arch)
        dual_mac = {
            "tag_name": "v0.240.0",
            "draft": False,
            "prerelease": False,
            "assets": [
                {
                    "name": f"conflua-0.240.0-macos-{arch}.zip",
                    "browser_download_url": f"{base_url}/conflua-0.240.0-macos-{arch}.zip",
                    "size": 100,
                },
                {
                    "name": f"conflua-0.240.0-macos-{arch}-tauri.zip",
                    "browser_download_url": f"{base_url}/conflua-0.240.0-macos-{arch}-tauri.zip",
                    "size": 200,
                },
            ],
        }
        mac_dual_pick = extract_desktop_release_candidate(
            dual_mac, mac_target, shell_edition="pywebview"
        )
        assert mac_dual_pick is not None
        assert mac_dual_pick.asset_name == f"conflua-0.240.0-macos-{arch}.zip"
        assert mac_dual_pick.target_shell_edition == "pywebview"

        pure_tauri_mac = {
            "tag_name": "v0.240.0",
            "draft": False,
            "prerelease": False,
            "assets": [
                {
                    "name": f"conflua-0.240.0-macos-{arch}-tauri-setup.exe",
                    "browser_download_url": (
                        f"{base_url}/conflua-0.240.0-macos-{arch}-tauri-setup.exe"
                    ),
                    "size": 300,
                },
                {
                    "name": f"conflua-0.240.0-macos-{arch}-tauri.zip",
                    "browser_download_url": f"{base_url}/conflua-0.240.0-macos-{arch}-tauri.zip",
                    "size": 200,
                },
            ],
        }
        mac_cross = extract_desktop_release_candidate(
            pure_tauri_mac, mac_target, shell_edition="pywebview"
        )
        assert mac_cross is not None
        assert mac_cross.asset_name == f"conflua-0.240.0-macos-{arch}-tauri.zip"
        assert mac_cross.asset_kind == "zip"
        assert mac_cross.target_shell_edition == "tauri"

        pyw_only_mac = {
            "tag_name": "v0.240.0",
            "draft": False,
            "prerelease": False,
            "assets": [
                {
                    "name": f"conflua-0.240.0-macos-{arch}.zip",
                    "browser_download_url": f"{base_url}/conflua-0.240.0-macos-{arch}.zip",
                    "size": 100,
                },
            ],
        }
        assert (
            extract_desktop_release_candidate(pyw_only_mac, mac_target, shell_edition="tauri")
            is None
        )


def test_pywebview_cross_edition_windows_zip_upgrade_and_cache_revalidation(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    import conflua.bootstrap.desktop.host.update.manager as update_manager_mod
    from conflua.bootstrap.desktop.host.update import extract_desktop_archive

    user_root = tmp_path / "user"
    install_dir = tmp_path / "install" / "conflua"
    (install_dir / "_internal").mkdir(parents=True)
    (install_dir / "conflua.exe").write_bytes(b"pyw-shell")
    (install_dir / "_internal" / "conflua-cli.exe").write_bytes(b"pyw-cli")

    archive_bytes = _make_tauri_windows_zip(tmp_path / "win-tauri.zip")
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    release_payload: dict[str, Any] = {
        "tag_name": "v0.242.0",
        "draft": False,
        "prerelease": False,
        "html_url": "https://github.com/leoninew/conflua/releases/tag/v0.242.0",
        "assets": [
            {
                "name": "conflua-0.242.0-windows-x64-tauri.zip",
                "browser_download_url": (
                    "https://github.com/leoninew/conflua/releases/download/"
                    "v0.242.0/conflua-0.242.0-windows-x64-tauri.zip"
                ),
                "size": len(archive_bytes),
                "digest": f"sha256:{archive_sha}",
            },
        ],
    }
    zip_fetches = 0

    def opener(req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        nonlocal zip_fetches
        if req.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        zip_fetches += 1
        return _FakeHttpResponse(archive_bytes)

    target = DesktopPlatformTarget(system="windows", architecture="x64")
    exit_called = threading.Event()
    launched: list[dict[str, Any]] = []
    monkeypatch.setattr(
        update_manager_mod,
        "launch_external_updater",
        lambda **kwargs: launched.append(kwargs),
    )

    manager = DesktopUpdateManager(
        user_root=user_root,
        current_version="0.228.0",
        target=target,
        install_capability=InstallCapability(True, install_dir),
        url_opener=opener,
        on_trigger_exit=exit_called.set,
        shell_edition="pywebview",
    )
    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "available")
    assert manager.get_state()["assetName"] == "conflua-0.242.0-windows-x64-tauri.zip"

    manager.download_update()
    _wait_until(lambda: manager.get_state()["status"] == "ready_to_install")
    assert zip_fetches == 1

    # Re-calling download_update revalidates cache using target_shell_edition="tauri"
    cached_state = manager.download_update()
    assert cached_state["status"] == "ready_to_install"
    assert zip_fetches == 1

    # A second PyWebView manager probing disk cache recognizes the cached Tauri archive
    restarted = DesktopUpdateManager(
        user_root=user_root,
        current_version="0.228.0",
        target=target,
        install_capability=InstallCapability(True, install_dir),
        url_opener=opener,
        shell_edition="pywebview",
    )
    restarted.check_for_update(manual=True)
    _wait_until(lambda: restarted.get_state()["status"] == "ready_to_install")
    assert zip_fetches == 1

    install_state = manager.install_update()
    assert install_state["status"] == "installing"
    assert exit_called.wait(timeout=2.0)
    assert len(launched) == 1
    assert (launched[0]["staged_root"] / "conflua.exe").is_file()
    assert (launched[0]["staged_root"] / "conflua-cli.exe").is_file()
    assert (launched[0]["staged_root"] / "_internal").is_dir()

    # Incomplete Tauri ZIP (missing _internal/) is rejected even in cross-edition mode
    bad_win_zip = tmp_path / "win-tauri-bad.zip"
    with ZipFile(bad_win_zip, "w") as zf:
        zf.writestr("conflua/conflua.exe", b"shell")
        zf.writestr("conflua/conflua-cli.exe", b"cli")
    bad_bytes = bad_win_zip.read_bytes()
    bad_sha = hashlib.sha256(bad_bytes).hexdigest()
    bad_release = {
        **release_payload,
        "assets": [
            {
                **release_payload["assets"][0],
                "size": len(bad_bytes),
                "digest": f"sha256:{bad_sha}",
            }
        ],
    }

    def bad_opener(req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        if req.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(bad_release).encode("utf-8"))
        return _FakeHttpResponse(bad_bytes)

    bad_mgr = DesktopUpdateManager(
        user_root=tmp_path / "bad-win-user",
        current_version="0.228.0",
        target=target,
        install_capability=InstallCapability(True, install_dir),
        url_opener=bad_opener,
        shell_edition="pywebview",
    )
    bad_mgr.check_for_update(manual=True)
    _wait_until(lambda: bad_mgr.get_state()["status"] == "available")
    bad_mgr.download_update()
    _wait_until(lambda: bad_mgr.get_state()["status"] == "error")
    assert bad_mgr.get_state()["errorCode"] == "verification_failed"
    assert bad_mgr.get_state()["downloadedPath"] is None

    # Directory entry masquerading as conflua-cli.exe must fail extraction verification
    dir_cli_zip = tmp_path / "win-tauri-dir-cli.zip"
    with ZipFile(dir_cli_zip, "w") as zf:
        zf.writestr("conflua/conflua.exe", b"shell")
        zf.writestr("conflua/conflua-cli.exe/", b"")
        zf.writestr("conflua/_internal/config.yaml", b"ok\n")
    with pytest.raises(ArchiveVerificationError, match="missing sidecar"):
        extract_desktop_archive(
            dir_cli_zip, tmp_path / "stage-dir-cli", target, shell_edition="tauri"
        )


def test_pywebview_cross_edition_windows_nsis_upgrade_and_relaunch_script(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    import conflua.bootstrap.desktop.host.update.manager as update_manager_mod
    from conflua.bootstrap.desktop.host.update import (
        PORTABLE_MIGRATION_FILENAME,
        build_windows_nsis_bridge_script,
    )

    install_dir = tmp_path / "pyw-portable" / "conflua"
    (install_dir / "_internal").mkdir(parents=True)
    (install_dir / "conflua.exe").write_bytes(b"pyw-shell")
    (install_dir / "_internal" / "conflua-cli.exe").write_bytes(b"pyw-cli")

    installer_bytes = b"MZ-cross-edition-nsis-payload" * 8
    installer_sha = hashlib.sha256(installer_bytes).hexdigest()
    sha_text = f"{installer_sha}  conflua-0.243.0-windows-x64-tauri-setup.exe\n".encode()
    release_payload: dict[str, Any] = {
        "tag_name": "v0.243.0",
        "draft": False,
        "prerelease": False,
        "html_url": "https://github.com/leoninew/conflua/releases/tag/v0.243.0",
        "assets": [
            {
                "name": "conflua-0.243.0-windows-x64-tauri-setup.exe",
                "browser_download_url": (
                    "https://github.com/leoninew/conflua/releases/download/"
                    "v0.243.0/conflua-0.243.0-windows-x64-tauri-setup.exe"
                ),
                "size": len(installer_bytes),
            },
            {
                "name": "conflua-0.243.0-windows-x64-tauri-setup.exe.sha256",
                "browser_download_url": (
                    "https://github.com/leoninew/conflua/releases/download/"
                    "v0.243.0/conflua-0.243.0-windows-x64-tauri-setup.exe.sha256"
                ),
                "size": len(sha_text),
            },
        ],
    }

    def opener(req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        if req.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        if req.full_url.endswith(".sha256"):
            return _FakeHttpResponse(sha_text)
        return _FakeHttpResponse(installer_bytes)

    user_root = tmp_path / "user"
    exit_called = threading.Event()
    bridge_calls: list[dict[str, Any]] = []
    monkeypatch.setattr(
        update_manager_mod,
        "launch_windows_nsis_bridge",
        lambda **kwargs: bridge_calls.append(kwargs),
    )

    manager = DesktopUpdateManager(
        user_root=user_root,
        current_version="0.228.0",
        target=DesktopPlatformTarget(system="windows", architecture="x64"),
        install_capability=InstallCapability(True, install_dir),
        url_opener=opener,
        on_trigger_exit=exit_called.set,
        shell_edition="pywebview",
    )
    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "available")
    assert manager.get_state()["assetName"] == "conflua-0.243.0-windows-x64-tauri-setup.exe"

    manager.download_update()
    _wait_until(lambda: manager.get_state()["status"] == "ready_to_install")
    downloaded_path = Path(manager.get_state()["downloadedPath"])

    # Missing SHA-256 must still fail for cross-edition NSIS downloads
    no_sha_release = {
        **release_payload,
        "assets": [release_payload["assets"][0]],
    }

    def no_sha_opener(req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        if req.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(no_sha_release).encode("utf-8"))
        return _FakeHttpResponse(installer_bytes)

    no_sha_mgr = DesktopUpdateManager(
        user_root=tmp_path / "no-sha-cross",
        current_version="0.228.0",
        target=DesktopPlatformTarget(system="windows", architecture="x64"),
        install_capability=InstallCapability(True, install_dir),
        url_opener=no_sha_opener,
        shell_edition="pywebview",
    )
    no_sha_mgr.check_for_update(manual=True)
    _wait_until(lambda: no_sha_mgr.get_state()["status"] == "available")
    no_sha_mgr.download_update()
    _wait_until(lambda: no_sha_mgr.get_state()["status"] == "error")
    assert no_sha_mgr.get_state()["errorCode"] == "verification_failed"

    # Install writes migration marker and launches bridge script
    result = manager.install_update()
    assert result["status"] == "installing"
    assert exit_called.wait(timeout=2.0)
    assert len(bridge_calls) == 1
    assert bridge_calls[0]["extra_wait_pids"] == ()
    marker_path = user_root / PORTABLE_MIGRATION_FILENAME
    assert marker_path.is_file()
    assert json.loads(marker_path.read_text(encoding="utf-8"))["targetVersion"] == "0.243.0"

    script = build_windows_nsis_bridge_script(
        old_pid=4242,
        installer_exe=downloaded_path,
        log_file=user_root / "logs" / "updater.log",
    )
    assert "if ($proc.ExitCode -ne 0)" in script
    exit_guard_idx = script.index("if ($proc.ExitCode -ne 0)")
    relaunch_idx = script.index("Conflua\\conflua.exe")
    assert relaunch_idx > exit_guard_idx
    assert "$env:LOCALAPPDATA" in script
    assert "Get-CimInstance Win32_Process" in script
    assert "Launching installed Conflua: $installedExe" in script
    assert "Installed Conflua is already running: $installedExe" in script
    assert "Start-Process -FilePath $installedExe -WorkingDirectory $installedDir" in script
    assert "Stop-Process" not in script


def test_pywebview_cross_edition_macos_zip_upgrade_and_anti_mix(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    import sys

    import conflua.bootstrap.desktop.host.update.archive as archive_mod
    import conflua.bootstrap.desktop.host.update.manager as update_manager_mod

    user_root = tmp_path / "user"
    apps_dir = tmp_path / "Applications"
    install_app = apps_dir / "Conflua.app"
    (install_app / "Contents" / "MacOS").mkdir(parents=True)
    (install_app / "Contents" / "MacOS" / "conflua").write_bytes(b"pyw-app")

    archive_bytes = _make_tauri_macos_zip(tmp_path / "mac-tauri.zip")
    archive_sha = hashlib.sha256(archive_bytes).hexdigest()
    release_payload: dict[str, Any] = {
        "tag_name": "v0.244.0",
        "draft": False,
        "prerelease": False,
        "html_url": "https://github.com/leoninew/conflua/releases/tag/v0.244.0",
        "assets": [
            {
                "name": "conflua-0.244.0-macos-arm64-tauri.zip",
                "browser_download_url": (
                    "https://github.com/leoninew/conflua/releases/download/"
                    "v0.244.0/conflua-0.244.0-macos-arm64-tauri.zip"
                ),
                "size": len(archive_bytes),
                "digest": f"sha256:{archive_sha}",
            },
        ],
    }

    def opener(req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        if req.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(release_payload).encode("utf-8"))
        return _FakeHttpResponse(archive_bytes)

    if sys.platform != "darwin":

        def fake_ditto(cmd: list[str], **_kwargs: Any) -> Mock:
            with ZipFile(cmd[3], "r") as zf:
                zf.extractall(cmd[4])
            return Mock(returncode=0)

        monkeypatch.setattr(archive_mod.subprocess, "run", fake_ditto)

    launched: list[dict[str, Any]] = []
    exit_called = threading.Event()
    monkeypatch.setattr(
        update_manager_mod,
        "launch_external_updater",
        lambda **kwargs: launched.append(kwargs),
    )

    target = DesktopPlatformTarget(system="macos", architecture="arm64")
    manager = DesktopUpdateManager(
        user_root=user_root,
        current_version="0.228.0",
        target=target,
        install_capability=InstallCapability(True, install_app),
        url_opener=opener,
        on_trigger_exit=exit_called.set,
        shell_edition="pywebview",
    )
    manager.check_for_update(manual=True)
    _wait_until(lambda: manager.get_state()["status"] == "available")
    assert manager.get_state()["assetName"] == "conflua-0.244.0-macos-arm64-tauri.zip"

    manager.download_update()
    _wait_until(lambda: manager.get_state()["status"] == "ready_to_install")
    assert manager.download_update()["status"] == "ready_to_install"

    install_state = manager.install_update()
    assert install_state["status"] == "installing"
    assert exit_called.wait(timeout=2.0)
    assert len(launched) == 1
    staged_app = launched[0]["staged_root"]
    assert (staged_app / "Contents" / "MacOS" / "conflua").is_file()
    assert (staged_app / "Contents" / "Resources" / "backend" / "conflua-cli").is_file()

    # PyWebView-named archive containing Tauri macOS backend must still be rejected
    mixed_release = {
        **release_payload,
        "assets": [
            {
                "name": "conflua-0.244.0-macos-arm64.zip",
                "browser_download_url": (
                    "https://github.com/leoninew/conflua/releases/download/"
                    "v0.244.0/conflua-0.244.0-macos-arm64.zip"
                ),
                "size": len(archive_bytes),
                "digest": f"sha256:{archive_sha}",
            }
        ],
    }

    def mixed_opener(req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        if req.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(mixed_release).encode("utf-8"))
        return _FakeHttpResponse(archive_bytes)

    mixed_mgr = DesktopUpdateManager(
        user_root=tmp_path / "mixed-mac-user",
        current_version="0.228.0",
        target=target,
        install_capability=InstallCapability(True, install_app),
        url_opener=mixed_opener,
        shell_edition="pywebview",
    )
    mixed_mgr.check_for_update(manual=True)
    _wait_until(lambda: mixed_mgr.get_state()["status"] == "available")
    mixed_mgr.download_update()
    _wait_until(lambda: mixed_mgr.get_state()["status"] == "error")
    assert mixed_mgr.get_state()["errorCode"] == "verification_failed"
    assert mixed_mgr.get_state()["downloadedPath"] is None

    # Incomplete macOS Tauri archive (missing backend/_internal) must fail verification
    incomplete_mac = tmp_path / "mac-tauri-incomplete.zip"
    with ZipFile(incomplete_mac, "w") as zf:
        zf.writestr("Conflua.app/Contents/MacOS/conflua", b"macho-shell")
        zf.writestr("Conflua.app/Contents/Info.plist", b"<plist/>")
        zf.writestr("Conflua.app/Contents/Resources/backend/conflua-cli", b"macho-cli")
    inc_bytes = incomplete_mac.read_bytes()
    inc_sha = hashlib.sha256(inc_bytes).hexdigest()
    inc_release = {
        **release_payload,
        "assets": [
            {
                **release_payload["assets"][0],
                "size": len(inc_bytes),
                "digest": f"sha256:{inc_sha}",
            }
        ],
    }

    def inc_opener(req: urllib.request.Request, _timeout: float) -> _FakeHttpResponse:
        if req.full_url.endswith("/releases/latest"):
            return _FakeHttpResponse(json.dumps(inc_release).encode("utf-8"))
        return _FakeHttpResponse(inc_bytes)

    inc_mgr = DesktopUpdateManager(
        user_root=tmp_path / "inc-mac-user",
        current_version="0.228.0",
        target=target,
        install_capability=InstallCapability(True, install_app),
        url_opener=inc_opener,
        shell_edition="pywebview",
    )
    inc_mgr.check_for_update(manual=True)
    _wait_until(lambda: inc_mgr.get_state()["status"] == "available")
    inc_mgr.download_update()
    _wait_until(lambda: inc_mgr.get_state()["status"] == "error")
    assert inc_mgr.get_state()["errorCode"] == "verification_failed"
    assert inc_mgr.get_state()["downloadedPath"] is None
