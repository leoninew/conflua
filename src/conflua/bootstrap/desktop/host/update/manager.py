from __future__ import annotations

import logging
import threading
import time
import urllib.error
from collections.abc import Callable
from pathlib import Path
from typing import Any

from conflua import __version__
from conflua.bootstrap.desktop.host.events import (
    APP_UPDATE_EVENT_NAME,
    DesktopUiEventSink,
    wrap_window_event_sink,
)
from conflua.bootstrap.desktop.host.update import operations as _ops
from conflua.bootstrap.desktop.host.update.archive import (
    ArchiveVerificationError,
    extract_desktop_archive,
)
from conflua.bootstrap.desktop.host.update.bridge import launch_windows_nsis_bridge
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
)
from conflua.bootstrap.desktop.host.update.state import (
    DesktopUpdateState,
    UpdateStatus,
    _classify_check_error,
    _classify_download_error,
)
from conflua.bootstrap.desktop.host.update.transport import UrlOpener, _default_url_opener

logger = logging.getLogger("conflua.desktop.update")

UPDATE_EVENT_NAME = APP_UPDATE_EVENT_NAME
CHECK_COOLDOWN_SECONDS = 6 * 3600
PROGRESS_EMIT_INTERVAL_SECONDS = 0.25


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
        self._state = DesktopUpdateState()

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
        _ops.cleanup_stale_update_files(
            updates_root=self._updates_root,
            current_version=self._current_version,
            install_root=self._capability.install_root,
        )

    def get_state(self) -> dict[str, Any]:
        with self._lock:
            return self._snapshot_locked()

    def check_for_update(self, manual: bool = True) -> dict[str, Any]:
        worker: threading.Thread | None = None
        with self._lock:
            if self._closed or self._state.is_busy():
                return self._snapshot_locked()
            if self._target is None:
                snapshot = self._set_error_locked(
                    "unsupported_platform",
                    "Current desktop platform is not supported for updates.",
                )
            elif not manual and self._state.within_cooldown(
                now_ms=self._now_ms(), cooldown_seconds=CHECK_COOLDOWN_SECONDS
            ):
                return self._snapshot_locked()
            else:
                generation = self._state.begin_check()
                snapshot = self._snapshot_locked()
                worker = self._new_daemon(
                    "conflua-desktop-update-check", self._run_check, generation, self._target
                )
        self._emit_snapshot_async(snapshot)
        if worker is not None:
            worker.start()
        return snapshot

    def download_update(self) -> dict[str, Any]:
        cached: tuple[Path, ReleaseAssetCandidate, DesktopPlatformTarget, str | None] | None = None
        worker: threading.Thread | None = None
        emit = True
        with self._lock:
            if self._closed or self._state.is_download_busy():
                return self._snapshot_locked()
            if self._target is None or self._state.candidate is None:
                snapshot = self._set_error_locked(
                    "no_update_available", "No available update to download."
                )
            elif self._state.downloaded_path is not None:
                cand = self._state.candidate
                cached = (
                    self._state.downloaded_path,
                    cand,
                    self._target,
                    cand.expected_sha256 or self._state.downloaded_sha256,
                )
                snapshot = {}
            else:
                snapshot, worker = self._start_download_locked()
        if cached is not None:
            snapshot, emit, worker = self._resolve_cached_download(*cached)
        if emit:
            self._emit_snapshot_async(snapshot)
        if worker is not None:
            worker.start()
        return snapshot

    def _resolve_cached_download(
        self,
        cached_path: Path,
        cached_candidate: ReleaseAssetCandidate,
        cached_target: DesktopPlatformTarget,
        expected_sha256: str | None,
    ) -> tuple[dict[str, Any], bool, threading.Thread | None]:
        is_valid = _ops.revalidate_or_discard_cached_archive(
            cached_path,
            cached_candidate,
            cached_target,
            shell_edition=self._shell_edition,
            expected_sha256=expected_sha256,
        )
        with self._lock:
            if self._closed or self._state.is_download_busy():
                return self._snapshot_locked(), False, None
            if self._target is None or self._state.candidate is None:
                return (
                    self._set_error_locked(
                        "no_update_available", "No available update to download."
                    ),
                    True,
                    None,
                )
            if self._state.try_use_cached_download(
                cached_path=cached_path, cached_candidate=cached_candidate, is_valid=is_valid
            ):
                return self._snapshot_locked(), True, None
            snapshot, worker = self._start_download_locked()
            return snapshot, True, worker

    def _start_download_locked(self) -> tuple[dict[str, Any], threading.Thread]:
        assert self._state.candidate is not None and self._target is not None
        candidate, target = self._state.candidate, self._target
        generation = self._state.begin_download(candidate)
        self._cancel_event = threading.Event()
        worker = self._new_daemon(
            "conflua-desktop-update-download",
            self._run_download,
            generation,
            candidate,
            target,
            self._cancel_event,
        )
        return self._snapshot_locked(), worker

    def cancel_download(self) -> dict[str, Any]:
        with self._lock:
            if self._state.status not in {"downloading", "verifying"}:
                return self._snapshot_locked()
            self._cancel_event.set()
            self._state.cancel_download()
            snapshot = self._snapshot_locked()
        self._emit_snapshot_async(snapshot)
        return snapshot

    def open_download_location(self) -> dict[str, Any]:
        with self._lock:
            target = self._state.downloaded_path
            if target is None or not target.exists():
                return {"ok": False, "error": "download_missing"}
        try:
            self._open_location(target)
        except Exception as exc:
            logger.warning("Failed to open update download location: %s", exc)
            return {"ok": False, "error": "open_location_failed", "message": str(exc)}
        return {"ok": True, "path": str(target)}

    def install_update(self) -> dict[str, Any]:
        with self._lock:
            if self._closed or self._state.status == "installing":
                return self._snapshot_locked()
            candidate, target = self._state.candidate, self._target
            archive_path, downloaded_sha256 = (
                self._state.downloaded_path,
                self._state.downloaded_sha256,
            )
            capability, exit_trigger = self._capability, self._on_trigger_exit
            early_error = self._state.begin_install(target=target, capability=capability)
            snapshot = self._snapshot_locked()
        self._emit_snapshot_async(snapshot)
        if early_error is not None:
            return snapshot
        assert candidate is not None and target is not None and archive_path is not None
        try:
            if candidate.asset_kind == "nsis":
                launched = _ops.verify_and_launch_nsis_bridge(
                    installer_path=archive_path,
                    candidate=candidate,
                    downloaded_sha256=downloaded_sha256,
                    user_root=self._user_root,
                    portable_install_dir=capability.install_root,
                    launch_bridge_fn=self._launch_nsis_bridge,
                    is_closed=self._is_closed,
                )
            else:
                assert capability.install_root is not None
                launched = _ops.stage_and_launch_update(
                    archive_path=archive_path,
                    candidate=candidate,
                    downloaded_sha256=downloaded_sha256,
                    target=target,
                    shell_edition=self._shell_edition,
                    install_root=capability.install_root,
                    extract_fn=extract_desktop_archive,
                    launch_fn=self._launch_external_updater,
                    is_closed=self._is_closed,
                )
        except Exception as exc:
            return self._handle_install_failure(exc)

        if not launched or self._is_closed():
            return self.get_state()
        if exit_trigger is not None:
            self._new_daemon("conflua-desktop-update-exit", exit_trigger).start()
        return snapshot

    def _handle_install_failure(self, exc: Exception) -> dict[str, Any]:
        if isinstance(exc, ArchiveVerificationError):
            logger.warning("Desktop update archive verification failed before install: %s", exc)
        else:
            logger.exception("Failed to prepare desktop update installation")
        with self._lock:
            self._state.fail_install(exc)
            failed_snapshot = self._snapshot_locked()
        self._emit_snapshot_async(failed_snapshot)
        return failed_snapshot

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
        launch_external_updater(
            updates_root=self._updates_root,
            log_file=self._user_root / "logs" / "updater.log",
            version=version,
            target=target,
            install_root=install_root,
            staged_root=staged_root,
            version_dir=version_dir,
            stage_parent_dir=stage_parent_dir,
            extra_wait_pids=(self._shell_pid,) if self._shell_pid is not None else (),
        )

    def _launch_nsis_bridge(self, *, version: str, installer_exe: Path) -> None:
        launch_windows_nsis_bridge(
            updates_root=self._updates_root,
            log_file=self._user_root / "logs" / "updater.log",
            version=version,
            installer_exe=installer_exe,
            extra_wait_pids=(self._shell_pid,) if self._shell_pid is not None else (),
        )

    def _run_check(self, generation: int, target: DesktopPlatformTarget) -> None:
        try:
            candidate, is_newer, cached_ready = _ops.fetch_and_probe_latest(
                target=target,
                url_opener=self._url_opener,
                current_version=self._current_version,
                shell_edition=self._shell_edition,
                updates_root=self._updates_root,
            )
        except Exception as exc:
            error_code, error_message = _classify_check_error(exc)
            if isinstance(exc, urllib.error.HTTPError):
                logger.warning("GitHub Releases check returned HTTP %s", exc.code)
            else:
                logger.warning("Failed to check GitHub Releases: %s", exc)
            now = self._now_ms()
            self._commit_generation(
                generation,
                lambda: self._state.mark_check_error(
                    now_ms=now, error_code=error_code, error_message=error_message
                ),
            )
            return

        now = self._now_ms()
        self._commit_generation(
            generation,
            lambda: self._state.apply_check_result(
                now_ms=now, candidate=candidate, is_newer=is_newer, cached_ready=cached_ready
            ),
        )

    def _run_download(
        self,
        generation: int,
        candidate: ReleaseAssetCandidate,
        target: DesktopPlatformTarget,
        cancel_event: threading.Event,
    ) -> None:
        try:
            result = _ops.download_and_verify_archive(
                updates_root=self._updates_root,
                candidate=candidate,
                target=target,
                shell_edition=self._shell_edition,
                url_opener=self._url_opener,
                current_version=self._current_version,
                cancel_check=lambda: cancel_event.is_set() or self._closed,
                on_progress=lambda dl, tot: self._commit_generation(
                    generation, lambda: self._state.apply_progress(dl, tot)
                ),
                on_verifying=lambda dl, tot: self._commit_generation(
                    generation, lambda: self._state.apply_verifying(dl, tot)
                ),
                progress_interval=PROGRESS_EMIT_INTERVAL_SECONDS,
            )
            if result is None:
                return
            self._commit_generation(
                generation,
                lambda: self._state.apply_download_ready(
                    candidate=candidate,
                    path=result.path,
                    size=result.size,
                    actual_sha256=result.actual_sha256,
                    resolved_expected_sha256=result.resolved_expected_sha256,
                ),
                cancel_event=cancel_event,
            )
        except Exception as exc:
            error_code, error_message = _classify_download_error(exc)
            self._commit_generation(
                generation,
                lambda: self._state.set_error(error_code, error_message),
                cancel_event=cancel_event,
            )

    def _commit_generation(
        self,
        generation: int,
        apply: Callable[[], Any],
        *,
        cancel_event: threading.Event | None = None,
    ) -> None:
        with self._lock:
            if (
                self._closed
                or generation != self._state.generation
                or (cancel_event is not None and cancel_event.is_set())
            ):
                return
            apply()
            snapshot = self._snapshot_locked()
        self._emit_snapshot_async(snapshot)

    def _is_closed(self) -> bool:
        with self._lock:
            return self._closed

    @staticmethod
    def _new_daemon(name: str, target: Callable[..., Any], *args: Any) -> threading.Thread:
        return threading.Thread(target=target, args=args, name=name, daemon=True)

    def _set_error_locked(self, error_code: str, error_message: str) -> dict[str, Any]:
        self._state.set_error(error_code, error_message)
        return self._snapshot_locked()

    def _snapshot_locked(self) -> dict[str, Any]:
        return self._state.snapshot(
            current_version=self._current_version,
            can_apply_in_place=self._capability.can_apply_in_place,
        )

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


__all__ = [
    "CHECK_COOLDOWN_SECONDS",
    "DesktopUpdateManager",
    "PROGRESS_EMIT_INTERVAL_SECONDS",
    "UPDATE_EVENT_NAME",
    "UpdateStatus",
    "_classify_download_error",
]
