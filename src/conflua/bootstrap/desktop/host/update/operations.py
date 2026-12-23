from __future__ import annotations

import logging
import os
import shutil
from collections.abc import Callable
from contextlib import suppress
from dataclasses import dataclass
from pathlib import Path

from conflua.bootstrap.desktop.host.update.archive import (
    ArchiveVerificationError,
    compute_file_sha256,
    extract_desktop_archive,
    validate_desktop_archive,
)
from conflua.bootstrap.desktop.host.update.bridge import (
    validate_nsis_installer,
    write_portable_migration_marker,
)
from conflua.bootstrap.desktop.host.update.release import (
    DesktopPlatformTarget,
    ReleaseAssetCandidate,
    ShellEdition,
    is_newer_version,
    is_trusted_github_url,
    parse_semver,
)
from conflua.bootstrap.desktop.host.update.transport import (
    UrlOpener,
    download_archive_stream,
    fetch_latest_candidate,
    fetch_sha256,
)

logger = logging.getLogger("conflua.desktop.update")


@dataclass(frozen=True)
class DownloadedArchive:
    path: Path
    size: int
    actual_sha256: str
    resolved_expected_sha256: str | None


def validate_edition_archive(
    archive_path: Path,
    target: DesktopPlatformTarget,
    *,
    shell_edition: ShellEdition,
) -> None:
    if shell_edition == "pywebview":
        validate_desktop_archive(archive_path, target)
    else:
        validate_desktop_archive(archive_path, target, shell_edition=shell_edition)


def cleanup_stale_update_files(
    *,
    updates_root: Path,
    current_version: str,
    install_root: Path | None,
) -> None:
    if updates_root.is_dir():
        for entry in list(updates_root.iterdir()):
            try:
                if entry.is_file() and (
                    entry.name.startswith("apply-update-")
                    or entry.name.startswith("bridge-install-")
                ):
                    entry.unlink(missing_ok=True)
                    continue
                if entry.is_dir():
                    semver = parse_semver(entry.name)
                    if semver is not None and not is_newer_version(entry.name, current_version):
                        shutil.rmtree(entry, ignore_errors=True)
            except OSError:
                logger.debug("Ignoring update cache cleanup error for %s", entry, exc_info=True)
    if install_root is not None and install_root.parent.is_dir():
        for entry in list(install_root.parent.iterdir()):
            if entry.is_dir() and entry.name.startswith(".conflua-update-stage-"):
                with suppress(OSError):
                    shutil.rmtree(entry, ignore_errors=True)


def is_cached_archive_valid(
    archive_path: Path,
    candidate: ReleaseAssetCandidate,
    target: DesktopPlatformTarget,
    *,
    shell_edition: ShellEdition,
    expected_sha256: str | None = None,
) -> bool:
    try:
        resolved_sha256 = (
            expected_sha256 if expected_sha256 is not None else candidate.expected_sha256
        )
        if candidate.asset_kind == "nsis" and resolved_sha256 is None:
            return False
        if resolved_sha256 is None and candidate.sha256_url is not None:
            return False
        if candidate.asset_size is not None and archive_path.stat().st_size != candidate.asset_size:
            return False
        if resolved_sha256 is not None and compute_file_sha256(archive_path) != resolved_sha256:
            return False
        if candidate.asset_kind == "nsis":
            validate_nsis_installer(archive_path, candidate)
        else:
            validate_edition_archive(archive_path, target, shell_edition=shell_edition)
        return True
    except Exception:
        return False


def download_and_verify_archive(
    *,
    updates_root: Path,
    candidate: ReleaseAssetCandidate,
    target: DesktopPlatformTarget,
    shell_edition: ShellEdition,
    url_opener: UrlOpener,
    current_version: str,
    cancel_check: Callable[[], bool],
    on_progress: Callable[[int, int | None], None],
    on_verifying: Callable[[int, int | None], None],
    progress_interval: float,
) -> DownloadedArchive | None:
    version_dir = updates_root / candidate.version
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
                url_opener=url_opener,
                current_version=current_version,
            )
        if candidate.asset_kind == "nsis" and expected_sha256 is None:
            raise ArchiveVerificationError("Missing expected SHA-256 checksum for NSIS installer")

        stream_result = download_archive_stream(
            candidate.download_url,
            dest_path=part_path,
            url_opener=url_opener,
            current_version=current_version,
            expected_size=candidate.asset_size,
            cancel_check=cancel_check,
            on_progress=on_progress,
            progress_interval=progress_interval,
        )
        if stream_result is None:
            return None
        downloaded, actual_sha256, total = stream_result

        on_verifying(downloaded, total)

        if candidate.asset_size is not None and downloaded != candidate.asset_size:
            raise ArchiveVerificationError(
                "Downloaded archive size does not match release metadata"
            )
        if expected_sha256 is not None and actual_sha256 != expected_sha256:
            raise ArchiveVerificationError("Downloaded archive SHA-256 verification failed")

        if candidate.asset_kind == "nsis":
            validate_nsis_installer(part_path, candidate)
        else:
            validate_edition_archive(part_path, target, shell_edition=shell_edition)
        os.replace(part_path, final_path)
        return DownloadedArchive(
            path=final_path,
            size=downloaded,
            actual_sha256=actual_sha256,
            resolved_expected_sha256=expected_sha256,
        )
    except Exception:
        with suppress(OSError):
            part_path.unlink(missing_ok=True)
        raise


def probe_cached_candidate(
    *,
    updates_root: Path,
    candidate: ReleaseAssetCandidate | None,
    current_version: str,
    target: DesktopPlatformTarget,
    shell_edition: ShellEdition,
) -> tuple[bool, tuple[Path, int, str | None] | None]:
    is_newer = candidate is not None and is_newer_version(candidate.version, current_version)
    if candidate is None or not is_newer:
        return is_newer, None
    cached = updates_root / candidate.version / candidate.asset_name
    if cached.is_file() and is_cached_archive_valid(
        cached, candidate, target, shell_edition=shell_edition
    ):
        with suppress(OSError):
            return True, (cached, cached.stat().st_size, candidate.expected_sha256)
    return True, None


def fetch_and_probe_latest(
    *,
    target: DesktopPlatformTarget,
    url_opener: UrlOpener,
    current_version: str,
    shell_edition: ShellEdition,
    updates_root: Path,
) -> tuple[ReleaseAssetCandidate | None, bool, tuple[Path, int, str | None] | None]:
    candidate = fetch_latest_candidate(
        target,
        url_opener=url_opener,
        current_version=current_version,
        shell_edition=shell_edition,
    )
    is_newer, cached_ready = probe_cached_candidate(
        updates_root=updates_root,
        candidate=candidate,
        current_version=current_version,
        target=target,
        shell_edition=shell_edition,
    )
    return candidate, is_newer, cached_ready


def revalidate_or_discard_cached_archive(
    cached_path: Path,
    candidate: ReleaseAssetCandidate,
    target: DesktopPlatformTarget,
    *,
    shell_edition: ShellEdition,
    expected_sha256: str | None,
) -> bool:
    is_valid = cached_path.is_file() and is_cached_archive_valid(
        cached_path,
        candidate,
        target,
        shell_edition=shell_edition,
        expected_sha256=expected_sha256,
    )
    if not is_valid:
        with suppress(OSError):
            cached_path.unlink(missing_ok=True)
    return is_valid


def verify_and_stage_archive(
    *,
    archive_path: Path,
    candidate: ReleaseAssetCandidate,
    downloaded_sha256: str | None,
    target: DesktopPlatformTarget,
    shell_edition: ShellEdition,
    install_root: Path,
    extract_fn: Callable[..., Path] = extract_desktop_archive,
) -> tuple[Path, Path]:
    expected_sha256 = candidate.expected_sha256 or downloaded_sha256
    if expected_sha256 is None and candidate.sha256_url is not None:
        raise ArchiveVerificationError("Missing expected SHA-256 checksum for update package")
    if expected_sha256 is not None and compute_file_sha256(archive_path) != expected_sha256:
        raise ArchiveVerificationError("Downloaded archive SHA-256 verification failed")
    stage_dir = install_root.parent / f".conflua-update-stage-{candidate.version}-{os.getpid()}"
    try:
        staged_root = (
            extract_fn(archive_path, stage_dir, target)
            if shell_edition == "pywebview"
            else extract_fn(archive_path, stage_dir, target, shell_edition=shell_edition)
        )
    except Exception:
        shutil.rmtree(stage_dir, ignore_errors=True)
        raise
    return stage_dir, staged_root


def stage_and_launch_update(
    *,
    archive_path: Path,
    candidate: ReleaseAssetCandidate,
    downloaded_sha256: str | None,
    target: DesktopPlatformTarget,
    shell_edition: ShellEdition,
    install_root: Path,
    extract_fn: Callable[..., Path],
    launch_fn: Callable[..., None],
    is_closed: Callable[[], bool],
) -> bool:
    stage_dir: Path | None = None
    try:
        stage_dir, staged_root = verify_and_stage_archive(
            archive_path=archive_path,
            candidate=candidate,
            downloaded_sha256=downloaded_sha256,
            target=target,
            shell_edition=shell_edition,
            install_root=install_root,
            extract_fn=extract_fn,
        )
        if is_closed():
            shutil.rmtree(stage_dir, ignore_errors=True)
            return False
        launch_fn(
            version=candidate.version,
            target=target,
            install_root=install_root,
            staged_root=staged_root,
            version_dir=archive_path.parent,
            stage_parent_dir=stage_dir,
        )
        return True
    except Exception:
        if stage_dir is not None:
            shutil.rmtree(stage_dir, ignore_errors=True)
        raise


def verify_and_launch_nsis_bridge(
    *,
    installer_path: Path,
    candidate: ReleaseAssetCandidate,
    downloaded_sha256: str | None,
    user_root: Path,
    portable_install_dir: Path | None,
    launch_bridge_fn: Callable[..., None],
    is_closed: Callable[[], bool],
) -> bool:
    expected_sha256 = candidate.expected_sha256 or downloaded_sha256
    if expected_sha256 is None:
        raise ArchiveVerificationError("Missing expected SHA-256 checksum for NSIS installer")
    if compute_file_sha256(installer_path) != expected_sha256:
        raise ArchiveVerificationError("Downloaded NSIS installer SHA-256 verification failed")
    validate_nsis_installer(installer_path, candidate)
    if is_closed():
        return False
    if portable_install_dir is not None:
        write_portable_migration_marker(
            user_root,
            portable_install_dir=portable_install_dir,
            target_version=candidate.version,
        )
    launch_bridge_fn(version=candidate.version, installer_exe=installer_path)
    return True
