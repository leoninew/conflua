from __future__ import annotations

import http.client
import urllib.error
from dataclasses import dataclass, replace
from pathlib import Path
from typing import Any, Literal

from conflua.bootstrap.desktop.host.update.archive import ArchiveVerificationError
from conflua.bootstrap.desktop.host.update.installer import InstallCapability
from conflua.bootstrap.desktop.host.update.release import (
    DesktopPlatformTarget,
    ReleaseAssetCandidate,
)
from conflua.bootstrap.desktop.host.update.transport import (
    IncompleteDownloadError,
    _is_timeout_error,
    _is_transient_network_error,
)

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


@dataclass
class DesktopUpdateState:
    """Mutable state machine record guarded by ``DesktopUpdateManager._lock``."""

    candidate: ReleaseAssetCandidate | None = None
    downloaded_path: Path | None = None
    downloaded_sha256: str | None = None
    status: UpdateStatus = "idle"
    downloaded_bytes: int = 0
    total_bytes: int | None = None
    progress: int | None = None
    error_code: str | None = None
    error_message: str | None = None
    checked_at: int | None = None
    generation: int = 0
    persisted_apply_error: bool = False

    def snapshot(self, *, current_version: str, can_apply_in_place: bool) -> dict[str, Any]:
        candidate = self.candidate
        return {
            "platform": "desktop",
            "status": self.status,
            "currentVersion": current_version,
            "latestVersion": candidate.version if candidate else None,
            "releaseTag": candidate.release_tag if candidate else None,
            "releaseName": candidate.release_name if candidate else None,
            "releaseUrl": candidate.release_url if candidate else None,
            "releaseNotes": candidate.release_notes if candidate else None,
            "publishedAt": candidate.published_at if candidate else None,
            "assetName": candidate.asset_name if candidate else None,
            "assetSize": candidate.asset_size if candidate else None,
            "downloadedBytes": self.downloaded_bytes,
            "totalBytes": self.total_bytes,
            "progress": self.progress,
            "downloadedPath": str(self.downloaded_path) if self.downloaded_path else None,
            "canApplyInPlace": can_apply_in_place,
            "errorCode": self.error_code,
            "errorMessage": self.error_message,
            "checkedAt": self.checked_at,
        }

    def mark_ready_to_install(self, *, path: Path, size: int, sha256: str | None) -> None:
        self.downloaded_path = path
        self.downloaded_sha256 = sha256
        self.downloaded_bytes = size
        self.total_bytes = size
        self.progress = 100
        self.status = "ready_to_install"
        self.error_code = None
        self.error_message = None

    def set_error(self, error_code: str, error_message: str) -> None:
        self.status = "error"
        self.error_code = error_code
        self.error_message = error_message

    def apply_persisted_error(
        self,
        *,
        error_code: str,
        error_message: str,
        failed_at: int | None = None,
    ) -> None:
        self.status = "error"
        self.error_code = error_code
        self.error_message = error_message
        self.checked_at = failed_at
        self.persisted_apply_error = True

    def begin_check(self) -> int:
        self.generation += 1
        self.status = "checking"
        self.error_code = None
        self.error_message = None
        self.persisted_apply_error = False
        return self.generation

    def begin_download(self, candidate: ReleaseAssetCandidate) -> int:
        self.generation += 1
        self.status = "downloading"
        self.downloaded_bytes = 0
        self.total_bytes = candidate.asset_size
        self.progress = 0 if candidate.asset_size else None
        self.error_code = None
        self.error_message = None
        self.persisted_apply_error = False
        return self.generation

    def cancel_download(self) -> None:
        self.generation += 1
        self.status = "available" if self.candidate is not None else "idle"
        self.downloaded_bytes = 0
        self.total_bytes = self.candidate.asset_size if self.candidate else None
        self.progress = None
        self.error_code = None
        self.error_message = None

    def apply_check_result(
        self,
        *,
        now_ms: int,
        candidate: ReleaseAssetCandidate | None,
        is_newer: bool,
        cached_ready: tuple[Path, int, str | None] | None,
    ) -> None:
        self.checked_at = now_ms
        self.error_code = None
        self.error_message = None
        self.candidate = candidate
        if candidate is None or not is_newer:
            self.downloaded_path = None
            self.downloaded_sha256 = None
            self.downloaded_bytes = 0
            self.total_bytes = None
            self.progress = None
            self.status = "up_to_date"
            return
        if cached_ready is not None:
            cached_path, size, cached_sha256 = cached_ready
            self.mark_ready_to_install(path=cached_path, size=size, sha256=cached_sha256)
            return
        self.downloaded_path = None
        self.downloaded_sha256 = None
        self.downloaded_bytes = 0
        self.total_bytes = candidate.asset_size
        self.progress = None
        self.status = "available"

    def apply_download_ready(
        self,
        *,
        candidate: ReleaseAssetCandidate,
        path: Path,
        size: int,
        actual_sha256: str,
        resolved_expected_sha256: str | None,
    ) -> None:
        if (
            self.candidate == candidate
            and resolved_expected_sha256 is not None
            and candidate.expected_sha256 is None
        ):
            self.candidate = replace(candidate, expected_sha256=resolved_expected_sha256)
        self.mark_ready_to_install(path=path, size=size, sha256=actual_sha256)

    def apply_progress(self, downloaded: int, total: int | None) -> None:
        self.downloaded_bytes = downloaded
        self.total_bytes = total
        self.progress = min(100, int((downloaded * 100) / total)) if total and total > 0 else None

    def is_busy(self) -> bool:
        return self.status in {"checking", "downloading", "verifying", "installing"}

    def is_download_busy(self) -> bool:
        return self.status in {"downloading", "verifying", "installing"}

    def within_cooldown(self, *, now_ms: int, cooldown_seconds: int) -> bool:
        return (
            self.checked_at is not None
            and self.status in {"up_to_date", "available", "ready_to_install"}
            and (now_ms - self.checked_at) < cooldown_seconds * 1000
        )

    def apply_verifying(self, downloaded: int, total: int | None) -> None:
        self.status = "verifying"
        self.downloaded_bytes = downloaded
        self.total_bytes = total or downloaded
        self.progress = 100

    def begin_install(
        self,
        *,
        target: DesktopPlatformTarget | None,
        capability: InstallCapability,
    ) -> tuple[str, str] | None:
        if (
            self.candidate is None
            or target is None
            or self.downloaded_path is None
            or not self.downloaded_path.is_file()
        ):
            error = ("download_missing", "Update package is missing. Please download again.")
            self.set_error(*error)
            return error
        if not capability.can_apply_in_place or capability.install_root is None:
            error = (
                capability.reason or "manual_install_required",
                "Automatic replacement is unavailable for this installation directory. "
                "Open the downloaded package to update manually.",
            )
            self.set_error(*error)
            return error
        self.status = "installing"
        self.error_code = None
        self.error_message = None
        self.persisted_apply_error = False
        return None

    def clear_downloaded_if(self, path: Path) -> None:
        if self.downloaded_path == path:
            self.downloaded_path = None
            self.downloaded_sha256 = None

    def try_use_cached_download(
        self,
        *,
        cached_path: Path,
        cached_candidate: ReleaseAssetCandidate,
        is_valid: bool,
    ) -> bool:
        if is_valid and self.downloaded_path == cached_path and self.candidate == cached_candidate:
            self.mark_ready_to_install(
                path=cached_path,
                size=cached_path.stat().st_size,
                sha256=self.downloaded_sha256,
            )
            return True
        self.clear_downloaded_if(cached_path)
        return False

    def mark_check_error(self, *, now_ms: int, error_code: str, error_message: str) -> None:
        self.checked_at = now_ms
        self.set_error(error_code, error_message)

    def fail_install(self, exc: Exception) -> None:
        if isinstance(exc, ArchiveVerificationError):
            self.downloaded_path = None
            self.downloaded_sha256 = None
        error_code, error_message = _classify_install_error(exc)
        self.set_error(error_code, error_message)


def _classify_check_error(exc: Exception) -> tuple[str, str]:
    if isinstance(exc, urllib.error.HTTPError):
        error_code = "rate_limited" if exc.code in {403, 429} else "http_error"
        return error_code, f"GitHub API returned HTTP {exc.code}"
    if _is_timeout_error(exc):
        return "timeout", "Timed out checking GitHub Releases."
    return "network_error", str(exc) or "Failed to check for updates."


def _classify_download_error(exc: Exception) -> tuple[str, str]:
    if isinstance(exc, urllib.error.HTTPError):
        error_code = "rate_limited" if exc.code in {403, 429} else "http_error"
        return error_code, f"Download failed with HTTP {exc.code}"
    if _is_timeout_error(exc):
        return "timeout", "Timed out downloading update package."
    if isinstance(exc, (IncompleteDownloadError, http.client.IncompleteRead)):
        return "download_interrupted", str(exc) or "Update download was interrupted."
    if _is_transient_network_error(exc) or isinstance(exc, urllib.error.URLError):
        return "network_error", str(exc) or "Network error while downloading update package."
    if isinstance(exc, ArchiveVerificationError):
        return "verification_failed", str(exc)
    return "download_failed", str(exc) or "Failed to download update package."


def _classify_install_error(exc: Exception) -> tuple[str, str]:
    if isinstance(exc, ArchiveVerificationError):
        return "verification_failed", str(exc) or "Update archive verification failed."
    return "install_failed", str(exc) or "Failed to launch desktop updater."
