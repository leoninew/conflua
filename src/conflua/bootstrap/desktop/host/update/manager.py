from __future__ import annotations

import logging
import os
import shutil
import threading
import time
import urllib.error
from collections.abc import Callable
from contextlib import suppress
from dataclasses import replace
from pathlib import Path
from typing import Any, Literal

from conflua import __version__
from conflua.bootstrap.desktop.host.events import (
    APP_UPDATE_EVENT_NAME,
    DesktopUiEventSink,
    wrap_window_event_sink,
)
from conflua.bootstrap.desktop.host.update.archive import (
    ArchiveVerificationError,
    compute_file_sha256,
    extract_desktop_archive,
    validate_desktop_archive,
)
from conflua.bootstrap.desktop.host.update.installer import (
    InstallCapability,
    _open_file_location,
    detect_install_capability,
    launch_external_updater,
)
from conflua.bootstrap.desktop.host.update.release import (
    DesktopPlatformTarget,
    ReleaseAssetCandidate,
    ShellEdition,
    detect_desktop_target,
    is_newer_version,
    is_trusted_github_url,
    parse_semver,
)
from conflua.bootstrap.desktop.host.update.transport import (
    UrlOpener,
    _default_url_opener,
    _is_timeout_error,
    download_archive_stream,
    fetch_latest_candidate,
    fetch_sha256,
)

logger = logging.getLogger("conflua.desktop.update")

UPDATE_EVENT_NAME = APP_UPDATE_EVENT_NAME
CHECK_COOLDOWN_SECONDS = 6 * 3600
PROGRESS_EMIT_INTERVAL_SECONDS = 0.25

UpdateStatus = Literal[
    "idle",
    "checking",
    "up_to_date",
    "available",
    "downloading",
    "verifying",
    "ready_to_install",
    "installing",
    "error",
]


class DesktopUpdateManager:
    """Manages GitHub Release discovery, manual download, verification, and apply on desktop."""

    def __init__(
        self,
        *,
        user_root: Path,
        current_version: str = __version__,
        target: DesktopPlatformTarget | None = None,
        install_capability: InstallCapability | None = None,
        url_opener: UrlOpener = _default_url_opener,
        now_ms: Callable[[], int] | None = None,
        open_location: Callable[[Path], None] = _open_file_location,
        on_trigger_exit: Callable[[], Any] | None = None,
        shell_edition: ShellEdition = "pywebview",
        shell_pid: int | None = None,
    ) -> None:
        self._user_root = user_root.resolve()
        self._updates_root = self._user_root / "updates"
        self._current_version = current_version.strip() or __version__
        self._target = target if target is not None else detect_desktop_target()
        self._capability = (
            install_capability if install_capability is not None else detect_install_capability()
        )
        self._url_opener = url_opener
        self._now_ms = now_ms or (lambda: int(time.time() * 1000))
        self._open_location = open_location
        self._on_trigger_exit = on_trigger_exit
        self._shell_edition: ShellEdition = shell_edition
        self._shell_pid = (
            shell_pid
            if isinstance(shell_pid, int) and not isinstance(shell_pid, bool) and shell_pid > 0
            else None
        )

        self._lock = threading.Lock()
        self._event_sink: DesktopUiEventSink | None = None
        self._closed = False
        self._cancel_event = threading.Event()
        self._candidate: ReleaseAssetCandidate | None = None
        self._downloaded_path: Path | None = None
        self._downloaded_sha256: str | None = None
        self._status: UpdateStatus = "idle"
        self._downloaded_bytes = 0
        self._total_bytes: int | None = None
        self._progress: int | None = None
        self._error_code: str | None = None
        self._error_message: str | None = None
        self._checked_at: int | None = None
        self._generation = 0

    def attach_event_sink(self, sink: DesktopUiEventSink | None) -> None:
        with self._lock:
            self._event_sink = sink

    def attach_window(self, window: Any) -> None:
        self.attach_event_sink(wrap_window_event_sink(window))

    def set_exit_trigger(self, callback: Callable[[], Any] | None) -> None:
        with self._lock:
            self._on_trigger_exit = callback

    def close(self) -> None:
        with self._lock:
            self._closed = True
            self._event_sink = None
            self._cancel_event.set()

    def cleanup_stale_downloads(self) -> None:
        if self._updates_root.is_dir():
            for entry in list(self._updates_root.iterdir()):
                try:
                    if entry.is_file() and entry.name.startswith("apply-update-"):
                        entry.unlink(missing_ok=True)
                        continue
                    if entry.is_dir():
                        semver = parse_semver(entry.name)
                        if semver is not None and not is_newer_version(
                            entry.name, self._current_version
                        ):
                            shutil.rmtree(entry, ignore_errors=True)
                except OSError:
                    logger.debug("Ignoring update cache cleanup error for %s", entry, exc_info=True)
        install_root = self._capability.install_root
        if install_root is not None and install_root.parent.is_dir():
            for entry in list(install_root.parent.iterdir()):
                if entry.is_dir() and entry.name.startswith(".conflua-update-stage-"):
                    with suppress(OSError):
                        shutil.rmtree(entry, ignore_errors=True)

    def get_state(self) -> dict[str, Any]:
        with self._lock:
            return self._snapshot_locked()

    def _mark_ready_to_install_locked(
        self,
        *,
        path: Path,
        size: int,
        sha256: str | None,
    ) -> dict[str, Any]:
        self._downloaded_path = path
        self._downloaded_sha256 = sha256
        self._downloaded_bytes = size
        self._total_bytes = size
        self._progress = 100
        self._status = "ready_to_install"
        self._error_code = None
        self._error_message = None
        return self._snapshot_locked()

    def _set_error_locked(self, error_code: str, error_message: str) -> dict[str, Any]:
        self._status = "error"
        self._error_code = error_code
        self._error_message = error_message
        return self._snapshot_locked()

    def check_for_update(self, manual: bool = True) -> dict[str, Any]:
        worker: threading.Thread | None = None
        emit = False
        with self._lock:
            if self._closed:
                return self._snapshot_locked()
            if self._target is None:
                snapshot = self._set_error_locked(
                    "unsupported_platform",
                    "Current desktop platform is not supported for updates.",
                )
                emit = True
            elif self._status in {"checking", "downloading", "verifying", "installing"}:
                return self._snapshot_locked()
            else:
                now = self._now_ms()
                if (
                    not manual
                    and self._checked_at is not None
                    and self._status in {"up_to_date", "available", "ready_to_install"}
                    and (now - self._checked_at) < CHECK_COOLDOWN_SECONDS * 1000
                ):
                    return self._snapshot_locked()

                self._generation += 1
                generation = self._generation
                self._status = "checking"
                self._error_code = None
                self._error_message = None
                snapshot = self._snapshot_locked()
                emit = True
                worker = threading.Thread(
                    target=self._run_check,
                    args=(generation, self._target),
                    name="conflua-desktop-update-check",
                    daemon=True,
                )
        if emit:
            self._emit_snapshot_async(snapshot)
        if worker is not None:
            worker.start()
        return snapshot

    def download_update(self) -> dict[str, Any]:
        cached_check: (
            tuple[Path, ReleaseAssetCandidate, DesktopPlatformTarget, str | None] | None
        ) = None
        with self._lock:
            if self._closed:
                return self._snapshot_locked()
            if self._target is None or self._candidate is None:
                snapshot = self._set_error_locked(
                    "no_update_available",
                    "No available update to download.",
                )
                emit = True
                worker: threading.Thread | None = None
            elif self._status in {"downloading", "verifying", "installing"}:
                return self._snapshot_locked()
            elif self._downloaded_path is not None:
                cached_check = (
                    self._downloaded_path,
                    self._candidate,
                    self._target,
                    self._candidate.expected_sha256 or self._downloaded_sha256,
                )
                snapshot = {}
                emit = False
                worker = None
            else:
                snapshot, worker = self._start_download_locked()
                emit = True

        if cached_check is not None:
            cached_path, cached_candidate, cached_target, expected_sha256 = cached_check
            is_valid = cached_path.is_file() and self._is_cached_archive_valid(
                cached_path,
                cached_candidate,
                cached_target,
                expected_sha256=expected_sha256,
            )
            if not is_valid:
                with suppress(OSError):
                    cached_path.unlink(missing_ok=True)
            with self._lock:
                if self._closed:
                    return self._snapshot_locked()
                if self._status in {"downloading", "verifying", "installing"}:
                    return self._snapshot_locked()
                if self._target is None or self._candidate is None:
                    snapshot = self._set_error_locked(
                        "no_update_available",
                        "No available update to download.",
                    )
                    emit = True
                elif (
                    is_valid
                    and self._downloaded_path == cached_path
                    and self._candidate == cached_candidate
                ):
                    snapshot = self._mark_ready_to_install_locked(
                        path=cached_path,
                        size=cached_path.stat().st_size,
                        sha256=self._downloaded_sha256,
                    )
                    emit = True
                else:
                    if self._downloaded_path == cached_path:
                        self._downloaded_path = None
                        self._downloaded_sha256 = None
                    snapshot, worker = self._start_download_locked()
                    emit = True

        if emit:
            self._emit_snapshot_async(snapshot)
        if worker is not None:
            worker.start()
        return snapshot

    def _start_download_locked(self) -> tuple[dict[str, Any], threading.Thread]:
        assert self._candidate is not None
        assert self._target is not None
        self._generation += 1
        generation = self._generation
        self._cancel_event = threading.Event()
        cancel_event = self._cancel_event
        candidate = self._candidate
        target = self._target
        self._status = "downloading"
        self._downloaded_bytes = 0
        self._total_bytes = candidate.asset_size
        self._progress = 0 if candidate.asset_size else None
        self._error_code = None
        self._error_message = None
        snapshot = self._snapshot_locked()
        worker = threading.Thread(
            target=self._run_download,
            args=(generation, candidate, target, cancel_event),
            name="conflua-desktop-update-download",
            daemon=True,
        )
        return snapshot, worker

    def cancel_download(self) -> dict[str, Any]:
        with self._lock:
            if self._status not in {"downloading", "verifying"}:
                return self._snapshot_locked()
            self._generation += 1
            self._cancel_event.set()
            self._status = "available" if self._candidate is not None else "idle"
            self._downloaded_bytes = 0
            self._total_bytes = self._candidate.asset_size if self._candidate else None
            self._progress = None
            self._error_code = None
            self._error_message = None
            snapshot = self._snapshot_locked()
        self._emit_snapshot_async(snapshot)
        return snapshot

    def open_download_location(self) -> dict[str, Any]:
        with self._lock:
            target = self._downloaded_path
            if target is None or not target.exists():
                return {"ok": False, "error": "download_missing"}
        try:
            self._open_location(target)
        except Exception as exc:
            logger.warning("Failed to open update download location: %s", exc)
            return {"ok": False, "error": "open_location_failed", "message": str(exc)}
        return {"ok": True, "path": str(target)}

    def install_update(self) -> dict[str, Any]:
        early_error_snapshot: dict[str, Any] | None = None
        with self._lock:
            if self._closed:
                return self._snapshot_locked()
            if self._status == "installing":
                return self._snapshot_locked()
            candidate = self._candidate
            target = self._target
            archive_path = self._downloaded_path
            downloaded_sha256 = self._downloaded_sha256
            capability = self._capability
            exit_trigger = self._on_trigger_exit
            if (
                candidate is None
                or target is None
                or archive_path is None
                or not archive_path.is_file()
            ):
                early_error_snapshot = self._set_error_locked(
                    "download_missing",
                    "Update package is missing. Please download again.",
                )
            elif not capability.can_apply_in_place or capability.install_root is None:
                early_error_snapshot = self._set_error_locked(
                    capability.reason or "manual_install_required",
                    "Automatic replacement is unavailable for this installation directory. "
                    "Open the downloaded package to update manually.",
                )
            else:
                self._status = "installing"
                self._error_code = None
                self._error_message = None
                snapshot = self._snapshot_locked()
        if early_error_snapshot is not None:
            self._emit_snapshot_async(early_error_snapshot)
            return early_error_snapshot
        assert candidate is not None
        assert target is not None
        assert archive_path is not None
        assert capability.install_root is not None
        self._emit_snapshot_async(snapshot)

        stage_dir: Path | None = None
        try:
            expected_sha256 = candidate.expected_sha256 or downloaded_sha256
            if expected_sha256 is None and candidate.sha256_url is not None:
                raise ArchiveVerificationError(
                    "Missing expected SHA-256 checksum for update package"
                )
            if expected_sha256 is not None and compute_file_sha256(archive_path) != expected_sha256:
                raise ArchiveVerificationError("Downloaded archive SHA-256 verification failed")
            version_dir = archive_path.parent
            stage_dir = capability.install_root.parent / (
                f".conflua-update-stage-{candidate.version}-{os.getpid()}"
            )
            staged_root = (
                extract_desktop_archive(archive_path, stage_dir, target)
                if self._shell_edition == "pywebview"
                else extract_desktop_archive(
                    archive_path, stage_dir, target, shell_edition=self._shell_edition
                )
            )
            with self._lock:
                if self._closed:
                    shutil.rmtree(stage_dir, ignore_errors=True)
                    return self._snapshot_locked()
            self._launch_external_updater(
                version=candidate.version,
                target=target,
                install_root=capability.install_root,
                staged_root=staged_root,
                version_dir=version_dir,
                stage_parent_dir=stage_dir,
            )
        except ArchiveVerificationError as exc:
            if stage_dir is not None:
                shutil.rmtree(stage_dir, ignore_errors=True)
            logger.warning("Desktop update archive verification failed before install: %s", exc)
            with self._lock:
                self._downloaded_path = None
                self._downloaded_sha256 = None
                failed_snapshot = self._set_error_locked(
                    "verification_failed",
                    str(exc) or "Update archive verification failed.",
                )
            self._emit_snapshot_async(failed_snapshot)
            return failed_snapshot
        except Exception as exc:
            if stage_dir is not None:
                shutil.rmtree(stage_dir, ignore_errors=True)
            logger.exception("Failed to prepare desktop update installation")
            with self._lock:
                failed_snapshot = self._set_error_locked(
                    "install_failed",
                    str(exc) or "Failed to launch desktop updater.",
                )
            self._emit_snapshot_async(failed_snapshot)
            return failed_snapshot

        with self._lock:
            if self._closed:
                return self._snapshot_locked()
        if exit_trigger is not None:
            threading.Thread(
                target=exit_trigger,
                name="conflua-desktop-update-exit",
                daemon=True,
            ).start()
        return snapshot

    def _launch_external_updater(
        self,
        *,
        version: str,
        target: DesktopPlatformTarget,
        install_root: Path,
        staged_root: Path,
        version_dir: Path,
        stage_parent_dir: Path | None = None,
    ) -> None:
        extra_wait_pids = (self._shell_pid,) if self._shell_pid is not None else ()
        launch_external_updater(
            updates_root=self._updates_root,
            log_file=self._user_root / "logs" / "updater.log",
            version=version,
            target=target,
            install_root=install_root,
            staged_root=staged_root,
            version_dir=version_dir,
            stage_parent_dir=stage_parent_dir,
            extra_wait_pids=extra_wait_pids,
        )

    def _run_check(self, generation: int, target: DesktopPlatformTarget) -> None:
        try:
            candidate = fetch_latest_candidate(
                target,
                url_opener=self._url_opener,
                current_version=self._current_version,
                shell_edition=self._shell_edition,
            )
        except urllib.error.HTTPError as exc:
            error_code = "rate_limited" if exc.code in {403, 429} else "http_error"
            logger.warning("GitHub Releases check returned HTTP %s", exc.code)
            self._finish_check_error(generation, error_code, f"GitHub API returned HTTP {exc.code}")
            return
        except Exception as exc:
            if _is_timeout_error(exc):
                logger.warning("Timed out checking GitHub Releases: %s", exc)
                self._finish_check_error(
                    generation, "timeout", "Timed out checking GitHub Releases."
                )
                return
            logger.warning("Failed to check GitHub Releases: %s", exc)
            self._finish_check_error(
                generation, "network_error", str(exc) or "Failed to check for updates."
            )
            return

        now = self._now_ms()
        cached_ready: tuple[Path, int, str | None] | None = None
        if candidate is not None and is_newer_version(candidate.version, self._current_version):
            cached = self._updates_root / candidate.version / candidate.asset_name
            if cached.is_file() and self._is_cached_archive_valid(cached, candidate, target):
                with suppress(OSError):
                    cached_ready = (cached, cached.stat().st_size, candidate.expected_sha256)

        with self._lock:
            if self._closed or generation != self._generation:
                return
            self._checked_at = now
            self._error_code = None
            self._error_message = None
            if candidate is None or not is_newer_version(candidate.version, self._current_version):
                self._candidate = candidate
                self._downloaded_path = None
                self._downloaded_sha256 = None
                self._downloaded_bytes = 0
                self._total_bytes = None
                self._progress = None
                self._status = "up_to_date"
            else:
                self._candidate = candidate
                if cached_ready is not None:
                    cached_path, size, cached_sha256 = cached_ready
                    self._mark_ready_to_install_locked(
                        path=cached_path,
                        size=size,
                        sha256=cached_sha256,
                    )
                else:
                    self._downloaded_path = None
                    self._downloaded_sha256 = None
                    self._downloaded_bytes = 0
                    self._total_bytes = candidate.asset_size
                    self._progress = None
                    self._status = "available"
            snapshot = self._snapshot_locked()
        self._emit_snapshot_async(snapshot)

    def _is_cached_archive_valid(
        self,
        archive_path: Path,
        candidate: ReleaseAssetCandidate,
        target: DesktopPlatformTarget,
        *,
        expected_sha256: str | None = None,
    ) -> bool:
        try:
            resolved_sha256 = (
                expected_sha256 if expected_sha256 is not None else candidate.expected_sha256
            )
            if resolved_sha256 is None and candidate.sha256_url is not None:
                return False
            if (
                candidate.asset_size is not None
                and archive_path.stat().st_size != candidate.asset_size
            ):
                return False
            if resolved_sha256 is not None and compute_file_sha256(archive_path) != resolved_sha256:
                return False
            if self._shell_edition == "pywebview":
                validate_desktop_archive(archive_path, target)
            else:
                validate_desktop_archive(archive_path, target, shell_edition=self._shell_edition)
            return True
        except Exception:
            return False

    def _finish_check_error(self, generation: int, error_code: str, message: str) -> None:
        now = self._now_ms()
        with self._lock:
            if self._closed or generation != self._generation:
                return
            self._checked_at = now
            snapshot = self._set_error_locked(error_code, message)
        self._emit_snapshot_async(snapshot)

    def _run_download(
        self,
        generation: int,
        candidate: ReleaseAssetCandidate,
        target: DesktopPlatformTarget,
        cancel_event: threading.Event,
    ) -> None:
        version_dir = self._updates_root / candidate.version
        part_path = version_dir / f"{candidate.asset_name}.part"
        final_path = version_dir / candidate.asset_name
        try:
            if not is_trusted_github_url(candidate.download_url):
                raise ValueError("Refused untrusted download URL")
            version_dir.mkdir(parents=True, exist_ok=True)
            part_path.unlink(missing_ok=True)

            expected_sha256 = candidate.expected_sha256
            if expected_sha256 is None and candidate.sha256_url is not None:
                expected_sha256 = fetch_sha256(
                    candidate.sha256_url,
                    url_opener=self._url_opener,
                    current_version=self._current_version,
                )

            stream_result = download_archive_stream(
                candidate.download_url,
                dest_path=part_path,
                url_opener=self._url_opener,
                current_version=self._current_version,
                expected_size=candidate.asset_size,
                cancel_check=lambda: cancel_event.is_set() or self._closed,
                on_progress=lambda dl, tot: self._emit_progress(generation, dl, tot),
                progress_interval=PROGRESS_EMIT_INTERVAL_SECONDS,
            )
            if stream_result is None:
                return
            downloaded, actual_sha256, total = stream_result

            self._set_verifying(generation, downloaded, total)

            if candidate.asset_size is not None and downloaded != candidate.asset_size:
                raise ArchiveVerificationError(
                    "Downloaded archive size does not match release metadata"
                )

            if expected_sha256 is not None and actual_sha256 != expected_sha256:
                raise ArchiveVerificationError("Downloaded archive SHA-256 verification failed")

            if self._shell_edition == "pywebview":
                validate_desktop_archive(part_path, target)
            else:
                validate_desktop_archive(part_path, target, shell_edition=self._shell_edition)
            os.replace(part_path, final_path)

            with self._lock:
                if self._closed or generation != self._generation or cancel_event.is_set():
                    return
                if (
                    self._candidate == candidate
                    and expected_sha256 is not None
                    and candidate.expected_sha256 is None
                ):
                    self._candidate = replace(candidate, expected_sha256=expected_sha256)
                snapshot = self._mark_ready_to_install_locked(
                    path=final_path,
                    size=downloaded,
                    sha256=actual_sha256,
                )
            self._emit_snapshot_async(snapshot)
        except Exception as exc:
            with suppress(OSError):
                part_path.unlink(missing_ok=True)
            with self._lock:
                if self._closed or generation != self._generation or cancel_event.is_set():
                    return
                error_code, error_message = _classify_download_error(exc)
                snapshot = self._set_error_locked(error_code, error_message)
            self._emit_snapshot_async(snapshot)

    def _emit_progress(self, generation: int, downloaded: int, total: int | None) -> None:
        with self._lock:
            if self._closed or generation != self._generation:
                return
            self._downloaded_bytes = downloaded
            self._total_bytes = total
            self._progress = (
                min(100, int((downloaded * 100) / total)) if total and total > 0 else None
            )
            snapshot = self._snapshot_locked()
        self._emit_snapshot_async(snapshot)

    def _set_verifying(self, generation: int, downloaded: int, total: int | None) -> None:
        with self._lock:
            if self._closed or generation != self._generation:
                return
            self._status = "verifying"
            self._downloaded_bytes = downloaded
            self._total_bytes = total or downloaded
            self._progress = 100
            snapshot = self._snapshot_locked()
        self._emit_snapshot_async(snapshot)

    def _snapshot_locked(self) -> dict[str, Any]:
        candidate = self._candidate
        return {
            "platform": "desktop",
            "status": self._status,
            "currentVersion": self._current_version,
            "latestVersion": candidate.version if candidate else None,
            "releaseTag": candidate.release_tag if candidate else None,
            "releaseName": candidate.release_name if candidate else None,
            "releaseUrl": candidate.release_url if candidate else None,
            "releaseNotes": candidate.release_notes if candidate else None,
            "publishedAt": candidate.published_at if candidate else None,
            "assetName": candidate.asset_name if candidate else None,
            "assetSize": candidate.asset_size if candidate else None,
            "downloadedBytes": self._downloaded_bytes,
            "totalBytes": self._total_bytes,
            "progress": self._progress,
            "downloadedPath": str(self._downloaded_path) if self._downloaded_path else None,
            "canApplyInPlace": self._capability.can_apply_in_place,
            "errorCode": self._error_code,
            "errorMessage": self._error_message,
            "checkedAt": self._checked_at,
        }

    def _emit_snapshot_async(self, snapshot: dict[str, Any]) -> None:
        with self._lock:
            sink = self._event_sink
            closed = self._closed
        if closed or sink is None:
            return
        try:
            sink.publish(UPDATE_EVENT_NAME, snapshot)
        except Exception:
            logger.debug("Unable to push desktop update state to window", exc_info=True)


def _classify_download_error(exc: Exception) -> tuple[str, str]:
    if isinstance(exc, urllib.error.HTTPError):
        error_code = "rate_limited" if exc.code in {403, 429} else "http_error"
        return error_code, f"Download failed with HTTP {exc.code}"
    if _is_timeout_error(exc):
        return "timeout", "Timed out downloading update package."
    if isinstance(exc, ArchiveVerificationError):
        return "verification_failed", str(exc)
    return "download_failed", str(exc) or "Failed to download update package."
