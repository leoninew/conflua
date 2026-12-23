from __future__ import annotations

import hashlib
import re
import shutil
import subprocess
from pathlib import Path
from zipfile import BadZipFile, ZipFile

from conflua.bootstrap.desktop.host.update.release import DesktopPlatformTarget, ShellEdition

DOWNLOAD_CHUNK_BYTES = 64 * 1024


class ArchiveVerificationError(ValueError):
    """Raised when a desktop update archive fails integrity or layout verification."""


def compute_file_sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        while chunk := handle.read(DOWNLOAD_CHUNK_BYTES):
            digest.update(chunk)
    return digest.hexdigest().lower()


def validate_desktop_archive(
    archive_path: Path,
    target: DesktopPlatformTarget,
    *,
    shell_edition: ShellEdition = "pywebview",
) -> None:
    if not archive_path.is_file():
        raise ArchiveVerificationError("Downloaded archive does not exist")
    try:
        with ZipFile(archive_path, "r") as zf:
            names = zf.namelist()
    except BadZipFile as exc:
        raise ArchiveVerificationError("Downloaded file is not a valid ZIP archive") from exc

    if not names:
        raise ArchiveVerificationError("Downloaded ZIP archive is empty")

    normalized_names: set[str] = set()
    for raw_name in names:
        normalized = raw_name.replace("\\", "/")
        if normalized.startswith("/") or re.match(r"^[A-Za-z]:", normalized):
            raise ArchiveVerificationError(f"Unsafe absolute path in ZIP archive: {raw_name}")
        parts = [part for part in normalized.split("/") if part]
        if any(part == ".." for part in parts):
            raise ArchiveVerificationError(f"Unsafe traversal path in ZIP archive: {raw_name}")
        normalized_names.add("/".join(parts))

    if target.system == "windows":
        if shell_edition == "tauri":
            required = {"conflua/conflua.exe", "conflua/conflua-cli.exe"}
        else:
            required = {"conflua/conflua.exe", "conflua/_internal/conflua-cli.exe"}
    elif shell_edition == "tauri":
        required = {
            "Conflua.app/Contents/MacOS/conflua",
            "Conflua.app/Contents/Info.plist",
            "Conflua.app/Contents/Resources/backend/conflua-cli",
        }
    else:
        required = {"Conflua.app/Contents/MacOS/conflua", "Conflua.app/Contents/Info.plist"}

    missing = [item for item in required if item not in normalized_names]
    if (
        target.system == "windows"
        and shell_edition == "tauri"
        and not any(name.startswith("conflua/_internal/") for name in normalized_names)
    ):
        missing.append("conflua/_internal/")
    if (
        target.system == "macos"
        and shell_edition == "tauri"
        and not any(
            name.startswith("Conflua.app/Contents/Resources/backend/_internal/")
            for name in normalized_names
        )
    ):
        missing.append("Conflua.app/Contents/Resources/backend/_internal/")
    if (
        target.system == "macos"
        and shell_edition == "pywebview"
        and "Conflua.app/Contents/Resources/backend/conflua-cli" in normalized_names
    ):
        raise ArchiveVerificationError("Unexpected Tauri backend layout in PyWebView archive")
    if missing:
        raise ArchiveVerificationError(
            f"Desktop archive is missing expected entries: {', '.join(missing)}"
        )


def extract_desktop_archive(
    archive_path: Path,
    stage_dir: Path,
    target: DesktopPlatformTarget,
    *,
    shell_edition: ShellEdition = "pywebview",
) -> Path:
    validate_desktop_archive(archive_path, target, shell_edition=shell_edition)
    if stage_dir.exists():
        shutil.rmtree(stage_dir)
    stage_dir.mkdir(parents=True, exist_ok=True)

    if target.system == "macos":
        subprocess.run(
            ["/usr/bin/ditto", "-x", "-k", str(archive_path), str(stage_dir)],
            check=True,
            capture_output=True,
            text=True,
            timeout=120,
        )
        extracted_app = stage_dir / "Conflua.app"
        if not (extracted_app / "Contents" / "MacOS" / "conflua").is_file():
            raise ArchiveVerificationError("Extracted macOS app bundle is incomplete")
        if (
            shell_edition == "tauri"
            and not (extracted_app / "Contents" / "Resources" / "backend" / "conflua-cli").is_file()
        ):
            raise ArchiveVerificationError("Extracted macOS Tauri app bundle is missing sidecar")
        return extracted_app

    with ZipFile(archive_path, "r") as zf:
        zf.extractall(stage_dir)
    extracted_dir = stage_dir / "conflua"
    if not (extracted_dir / "conflua.exe").is_file():
        raise ArchiveVerificationError("Extracted Windows package is incomplete")
    if shell_edition == "tauri" and not (extracted_dir / "conflua-cli.exe").is_file():
        raise ArchiveVerificationError("Extracted Windows Tauri package is missing sidecar")
    return extracted_dir
