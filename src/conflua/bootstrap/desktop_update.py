from __future__ import annotations

import hashlib
import json
import logging
import os
import platform
import re
import shutil
import ssl
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from contextlib import suppress
from dataclasses import dataclass
from http.client import HTTPMessage
from pathlib import Path
from typing import Any, Literal
from zipfile import BadZipFile, ZipFile

from conflua import __version__

logger = logging.getLogger("conflua.desktop.update")

GITHUB_REPO = "leoninew/conflua"
GITHUB_API_LATEST_URL = f"https://api.github.com/repos/{GITHUB_REPO}/releases/latest"
GITHUB_API_RELEASES_URL = f"https://api.github.com/repos/{GITHUB_REPO}/releases?per_page=10"
UPDATE_EVENT_NAME = "conflua-app-update-state"

CHECK_COOLDOWN_SECONDS = 6 * 3600
REQUEST_TIMEOUT_SECONDS = 15.0
DOWNLOAD_TIMEOUT_SECONDS = 30.0
DOWNLOAD_CHUNK_BYTES = 64 * 1024
PROGRESS_EMIT_INTERVAL_SECONDS = 0.25
MAX_RELEASE_NOTES_LENGTH = 2000
MAX_JSON_RESPONSE_BYTES = 2 * 1024 * 1024
MAX_SHA256_RESPONSE_BYTES = 8 * 1024

_SEMVER_RE = re.compile(r"^v?(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
_SHA256_RE = re.compile(r"\b([0-9a-fA-F]{64})\b")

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


@dataclass(frozen=True)
class DesktopPlatformTarget:
    system: Literal["windows", "macos"]
    architecture: Literal["x64", "amd64", "arm64"]

    @property
    def suffix(self) -> str:
        return f"{self.system}-{self.architecture}"


@dataclass(frozen=True)
class ReleaseAssetCandidate:
    version: str
    release_tag: str
    release_name: str
    release_url: str
    release_notes: str | None
    published_at: str | None
    asset_name: str
    download_url: str
    asset_size: int | None
    expected_sha256: str | None
    sha256_url: str | None


@dataclass(frozen=True)
class InstallCapability:
    can_apply_in_place: bool
    install_root: Path | None
    reason: str | None = None


def parse_semver(raw: str | None) -> tuple[int, int, int] | None:
    if not raw:
        return None
    match = _SEMVER_RE.fullmatch(raw.strip())
    if match is None:
        return None
    return (int(match.group(1)), int(match.group(2)), int(match.group(3)))


def is_newer_version(latest: str | None, current: str | None) -> bool:
    latest_tuple = parse_semver(latest)
    current_tuple = parse_semver(current)
    if latest_tuple is None or current_tuple is None:
        return False
    return latest_tuple > current_tuple


def parse_sha256_text(text: str | None) -> str | None:
    if not text:
        return None
    match = _SHA256_RE.search(text.strip())
    return match.group(1).lower() if match is not None else None


def parse_asset_digest(digest: object) -> str | None:
    if not isinstance(digest, str):
        return None
    trimmed = digest.strip()
    if trimmed.lower().startswith("sha256:"):
        return parse_sha256_text(trimmed[7:])
    return None


def is_trusted_github_url(url: str | None) -> bool:
    if not url:
        return False
    parsed = urllib.parse.urlsplit(url.strip())
    if parsed.scheme.lower() != "https" or not parsed.hostname:
        return False
    host = parsed.hostname.lower().rstrip(".")
    return (
        host == "api.github.com"
        or host == "github.com"
        or host == "githubusercontent.com"
        or host.endswith(".githubusercontent.com")
    )


def detect_desktop_target(
    *,
    platform_name: str | None = None,
    machine_name: str | None = None,
) -> DesktopPlatformTarget | None:
    plat = (platform_name or sys.platform).lower()
    machine = (machine_name or platform.machine()).lower()
    if plat == "win32" and machine in {"amd64", "x86_64"}:
        return DesktopPlatformTarget(system="windows", architecture="x64")
    if plat == "darwin" and machine in {"x86_64", "amd64"}:
        return DesktopPlatformTarget(system="macos", architecture="amd64")
    if plat == "darwin" and machine in {"arm64", "aarch64"}:
        return DesktopPlatformTarget(system="macos", architecture="arm64")
    return None


def _trim_release_notes(raw: object) -> str | None:
    if not isinstance(raw, str):
        return None
    cleaned = raw.strip()
    if not cleaned:
        return None
    if len(cleaned) > MAX_RELEASE_NOTES_LENGTH:
        return cleaned[: MAX_RELEASE_NOTES_LENGTH - 1].rstrip() + "…"
    return cleaned


def extract_desktop_release_candidate(
    release: object, target: DesktopPlatformTarget
) -> ReleaseAssetCandidate | None:
    if not isinstance(release, dict):
        return None
    if release.get("draft") is True or release.get("prerelease") is True:
        return None
    raw_tag = release.get("tag_name")
    if not isinstance(raw_tag, str):
        return None
    parsed = parse_semver(raw_tag)
    if parsed is None:
        return None
    version = f"{parsed[0]}.{parsed[1]}.{parsed[2]}"
    expected_name = f"conflua-{version}-{target.suffix}.zip"
    sha_name = f"{expected_name}.sha256"

    raw_assets = release.get("assets")
    if not isinstance(raw_assets, list):
        return None

    matched_asset: dict[str, Any] | None = None
    sha_url: str | None = None
    for item in raw_assets:
        if not isinstance(item, dict):
            continue
        name = item.get("name")
        if name == expected_name:
            matched_asset = item
        elif name == sha_name:
            candidate_sha_url = item.get("browser_download_url")
            if isinstance(candidate_sha_url, str) and is_trusted_github_url(candidate_sha_url):
                sha_url = candidate_sha_url.strip()

    if matched_asset is None:
        return None
    download_url = matched_asset.get("browser_download_url")
    if not isinstance(download_url, str) or not is_trusted_github_url(download_url):
        return None

    raw_size = matched_asset.get("size")
    asset_size = raw_size if isinstance(raw_size, int) and raw_size > 0 else None
    raw_html_url = release.get("html_url")
    release_url = (
        raw_html_url.strip()
        if isinstance(raw_html_url, str) and is_trusted_github_url(raw_html_url)
        else f"https://github.com/{GITHUB_REPO}/releases/tag/{raw_tag.strip()}"
    )
    raw_name = release.get("name")
    release_name = (
        raw_name.strip() if isinstance(raw_name, str) and raw_name.strip() else raw_tag.strip()
    )
    raw_published = release.get("published_at")
    published_at = (
        raw_published.strip() if isinstance(raw_published, str) and raw_published.strip() else None
    )
    return ReleaseAssetCandidate(
        version=version,
        release_tag=raw_tag.strip(),
        release_name=release_name,
        release_url=release_url,
        release_notes=_trim_release_notes(release.get("body")),
        published_at=published_at,
        asset_name=expected_name,
        download_url=download_url.strip(),
        asset_size=asset_size,
        expected_sha256=parse_asset_digest(matched_asset.get("digest")),
        sha256_url=sha_url,
    )


def select_desktop_release_from_list(
    releases: object, target: DesktopPlatformTarget
) -> ReleaseAssetCandidate | None:
    if not isinstance(releases, list):
        return None
    best: ReleaseAssetCandidate | None = None
    best_semver: tuple[int, int, int] | None = None
    for item in releases:
        candidate = extract_desktop_release_candidate(item, target)
        if candidate is None:
            continue
        semver = parse_semver(candidate.version)
        if semver is None:
            continue
        if best_semver is None or semver > best_semver:
            best = candidate
            best_semver = semver
    return best


def _is_directory_writable(directory: Path) -> bool:
    try:
        if not directory.is_dir():
            return False
        probe = directory / f".conflua-write-probe-{os.getpid()}-{threading.get_ident()}"
        probe.write_bytes(b"")
        probe.unlink(missing_ok=True)
        return True
    except OSError:
        return False


def detect_install_capability(
    *,
    frozen: bool | None = None,
    executable: Path | None = None,
    platform_name: str | None = None,
) -> InstallCapability:
    is_frozen = getattr(sys, "frozen", False) if frozen is None else frozen
    if not is_frozen:
        return InstallCapability(False, None, "not_frozen")

    plat = (platform_name or sys.platform).lower()
    exe_path = (executable or Path(sys.executable)).resolve()

    if plat == "win32":
        install_root = exe_path.parent
        if not (install_root / "_internal").is_dir():
            return InstallCapability(False, install_root, "unexpected_layout")
        if not _is_directory_writable(install_root) or not _is_directory_writable(
            install_root.parent
        ):
            return InstallCapability(False, install_root, "install_dir_not_writable")
        return InstallCapability(True, install_root)

    if plat == "darwin":
        app_bundle: Path | None = None
        for parent in (exe_path, *exe_path.parents):
            if parent.suffix == ".app":
                app_bundle = parent
                break
        if app_bundle is None:
            return InstallCapability(False, None, "unexpected_layout")
        if "/AppTranslocation/" in app_bundle.as_posix():
            return InstallCapability(False, app_bundle, "macos_app_translocation")
        if not _is_directory_writable(app_bundle.parent):
            return InstallCapability(False, app_bundle, "install_dir_not_writable")
        return InstallCapability(True, app_bundle)

    return InstallCapability(False, None, "unsupported_platform")


def compute_file_sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        while chunk := handle.read(DOWNLOAD_CHUNK_BYTES):
            digest.update(chunk)
    return digest.hexdigest().lower()


def validate_desktop_archive(archive_path: Path, target: DesktopPlatformTarget) -> None:
    if not archive_path.is_file():
        raise ValueError("Downloaded archive does not exist")
    try:
        with ZipFile(archive_path, "r") as zf:
            names = zf.namelist()
    except BadZipFile as exc:
        raise ValueError("Downloaded file is not a valid ZIP archive") from exc

    if not names:
        raise ValueError("Downloaded ZIP archive is empty")

    normalized_names: set[str] = set()
    for raw_name in names:
        normalized = raw_name.replace("\\", "/")
        if normalized.startswith("/") or re.match(r"^[A-Za-z]:", normalized):
            raise ValueError(f"Unsafe absolute path in ZIP archive: {raw_name}")
        parts = [part for part in normalized.split("/") if part]
        if any(part == ".." for part in parts):
            raise ValueError(f"Unsafe traversal path in ZIP archive: {raw_name}")
        normalized_names.add("/".join(parts))

    if target.system == "windows":
        required = {"conflua/conflua.exe", "conflua/_internal/conflua-cli.exe"}
    else:
        required = {"Conflua.app/Contents/MacOS/conflua", "Conflua.app/Contents/Info.plist"}

    missing = [item for item in required if item not in normalized_names]
    if missing:
        raise ValueError(f"Desktop archive is missing expected entries: {', '.join(missing)}")


def extract_desktop_archive(
    archive_path: Path, stage_dir: Path, target: DesktopPlatformTarget
) -> Path:
    validate_desktop_archive(archive_path, target)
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
            raise ValueError("Extracted macOS app bundle is incomplete")
        return extracted_app

    with ZipFile(archive_path, "r") as zf:
        zf.extractall(stage_dir)
    extracted_dir = stage_dir / "conflua"
    if not (extracted_dir / "conflua.exe").is_file():
        raise ValueError("Extracted Windows package is incomplete")
    return extracted_dir


def _ps_quote(value: str) -> str:
    return "'" + value.replace("'", "''") + "'"


def _sh_quote(value: str) -> str:
    return "'" + value.replace("'", "'\"'\"'") + "'"


def build_windows_updater_script(
    *,
    old_pid: int,
    install_dir: Path,
    staged_dir: Path,
    updates_dir: Path,
    log_file: Path,
) -> str:
    install_str = _ps_quote(str(install_dir.resolve()))
    staged_str = _ps_quote(str(staged_dir.resolve()))
    updates_str = _ps_quote(str(updates_dir.resolve()))
    log_str = _ps_quote(str(log_file.resolve()))
    return "\n".join(
        [
            "$ErrorActionPreference = 'Stop'",
            f"$OldPid = {old_pid}",
            f"$InstallDir = {install_str}",
            f"$StagedDir = {staged_str}",
            f"$UpdatesDir = {updates_str}",
            f"$LogFile = {log_str}",
            "$BackupDir = \"$InstallDir.bak-$(Get-Date -Format 'yyyyMMddHHmmss')\"",
            "function Write-Log([string]$Message) {",
            "  try {",
            "    $dir = Split-Path -Parent $LogFile",
            "    if ($dir -and !(Test-Path $dir)) {",
            "      New-Item -ItemType Directory -Path $dir -Force | Out-Null",
            "    }",
            "    $ts = Get-Date -Format 'yyyy-MM-dd HH:mm:ss'",
            '    Add-Content -Path $LogFile -Value "[$ts] $Message" -Encoding UTF8',
            "  } catch {}",
            "}",
            'Write-Log "Updater started for PID=$OldPid install=$InstallDir"',
            "$deadline = (Get-Date).AddSeconds(30)",
            "while ((Get-Date) -lt $deadline) {",
            "  if (-not (Get-Process -Id $OldPid -ErrorAction SilentlyContinue)) { break }",
            "  Start-Sleep -Milliseconds 250",
            "}",
            "$cliPath = Join-Path $InstallDir '_internal\\conflua-cli.exe'",
            "try {",
            "  Get-CimInstance Win32_Process -Filter \"Name='conflua-cli.exe'\" | Where-Object {",
            "    $_.ExecutablePath -and $_.ExecutablePath.Equals(",
            "      $cliPath, [System.StringComparison]::OrdinalIgnoreCase)",
            "  } | ForEach-Object {",
            '    Write-Log "Stopping lingering conflua-cli.exe PID=$($_.ProcessId)"',
            "    Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue",
            "  }",
            "} catch {}",
            "$movedBackup = $false",
            "for ($i = 0; $i -lt 20; $i++) {",
            "  try {",
            "    Move-Item -LiteralPath $InstallDir -Destination $BackupDir -Force",
            "    $movedBackup = $true",
            "    break",
            "  } catch {",
            "    Start-Sleep -Milliseconds 400",
            "  }",
            "}",
            "if (-not $movedBackup) {",
            '  Write-Log "Failed to move existing install directory; relaunching current version"',
            "  $existingExe = Join-Path $InstallDir 'conflua.exe'",
            "  if (Test-Path $existingExe) { Start-Process -FilePath $existingExe }",
            "  exit 1",
            "}",
            "try {",
            "  Move-Item -LiteralPath $StagedDir -Destination $InstallDir -Force",
            "} catch {",
            '  Write-Log "Failed to place new version: $($_.Exception.Message); rolling back"',
            "  try { Move-Item -LiteralPath $BackupDir -Destination $InstallDir -Force } catch {}",
            "  $rollbackExe = Join-Path $InstallDir 'conflua.exe'",
            "  if (Test-Path $rollbackExe) { Start-Process -FilePath $rollbackExe }",
            "  exit 1",
            "}",
            "$newExe = Join-Path $InstallDir 'conflua.exe'",
            'Write-Log "Launching updated Conflua: $newExe"',
            "if (Test-Path $newExe) { Start-Process -FilePath $newExe }",
            "Start-Sleep -Seconds 2",
            "try {",
            "  Remove-Item -LiteralPath $BackupDir -Recurse -Force -ErrorAction SilentlyContinue",
            "} catch {}",
            "try {",
            "  Remove-Item -LiteralPath $UpdatesDir -Recurse -Force -ErrorAction SilentlyContinue",
            "} catch {}",
            'Write-Log "Updater finished successfully"',
            "",
        ]
    )


def build_macos_updater_script(
    *,
    old_pid: int,
    install_app: Path,
    staged_app: Path,
    updates_dir: Path,
    log_file: Path,
) -> str:
    return "\n".join(
        [
            "#!/bin/sh",
            "set -eu",
            f"OLD_PID={old_pid}",
            f"INSTALL_APP={_sh_quote(str(install_app.resolve()))}",
            f"STAGED_APP={_sh_quote(str(staged_app.resolve()))}",
            f"UPDATES_DIR={_sh_quote(str(updates_dir.resolve()))}",
            f"LOG_FILE={_sh_quote(str(log_file.resolve()))}",
            'BACKUP_APP="${INSTALL_APP}.bak-$(date +%Y%m%d%H%M%S)"',
            'mkdir -p "$(dirname "$LOG_FILE")"',
            'log() { printf "[%s] %s\\n" "$(date "+%Y-%m-%d %H:%M:%S")" "$1" >> "$LOG_FILE"; }',
            'log "Updater started for PID=$OLD_PID app=$INSTALL_APP"',
            "i=0",
            'while [ "$i" -lt 120 ]; do',
            '  if ! kill -0 "$OLD_PID" 2>/dev/null; then break; fi',
            "  sleep 0.25",
            "  i=$((i + 1))",
            "done",
            'if ! mv "$INSTALL_APP" "$BACKUP_APP"; then',
            '  log "Failed to backup existing app; relaunching current app"',
            '  /usr/bin/open -n "$INSTALL_APP" || true',
            "  exit 1",
            "fi",
            'if ! mv "$STAGED_APP" "$INSTALL_APP"; then',
            '  log "Failed to place new app; rolling back"',
            '  mv "$BACKUP_APP" "$INSTALL_APP" || true',
            '  /usr/bin/open -n "$INSTALL_APP" || true',
            "  exit 1",
            "fi",
            '/usr/bin/xattr -dr com.apple.quarantine "$INSTALL_APP" 2>/dev/null || true',
            'log "Launching updated app: $INSTALL_APP"',
            '/usr/bin/open -n "$INSTALL_APP" || true',
            "sleep 2",
            'rm -rf "$BACKUP_APP" "$UPDATES_DIR" 2>/dev/null || true',
            'log "Updater finished successfully"',
            "",
        ]
    )


class _TrustedGitHubRedirectHandler(urllib.request.HTTPRedirectHandler):
    def redirect_request(
        self,
        req: urllib.request.Request,
        fp: Any,
        code: int,
        msg: str,
        headers: HTTPMessage,
        newurl: str,
    ) -> urllib.request.Request | None:
        resolved = urllib.parse.urljoin(req.full_url, newurl)
        if not is_trusted_github_url(resolved):
            raise ValueError(f"Refused redirect to untrusted host: {resolved}")
        return super().redirect_request(req, fp, code, msg, headers, resolved)


UrlOpener = Callable[[urllib.request.Request, float], Any]


def _build_ssl_context() -> ssl.SSLContext:
    context = ssl.create_default_context()
    ignore_eof = getattr(ssl, "OP_IGNORE_UNEXPECTED_EOF", 0)
    if ignore_eof:
        context.options |= ignore_eof
    return context


def _is_timeout_error(exc: BaseException) -> bool:
    return isinstance(exc, TimeoutError) or (
        isinstance(exc, urllib.error.URLError) and isinstance(exc.reason, TimeoutError)
    )


def _is_transient_network_error(exc: BaseException) -> bool:
    reason: BaseException = (
        exc.reason
        if isinstance(exc, urllib.error.URLError) and isinstance(exc.reason, BaseException)
        else exc
    )
    if isinstance(reason, (ssl.SSLEOFError, ConnectionResetError, BrokenPipeError)):
        return True
    text = str(reason)
    return "UNEXPECTED_EOF_WHILE_READING" in text or "EOF occurred in violation of protocol" in text


def _default_url_opener(request: urllib.request.Request, timeout: float) -> Any:
    opener = urllib.request.build_opener(
        urllib.request.HTTPSHandler(context=_build_ssl_context()),
        _TrustedGitHubRedirectHandler(),
    )
    return opener.open(request, timeout=timeout)


def _open_file_location(path: Path) -> None:
    target = path.resolve()
    if sys.platform == "win32":
        if target.is_file():
            subprocess.Popen(
                ["explorer.exe", f"/select,{target}"],
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
        else:
            os.startfile(str(target))
        return
    if sys.platform == "darwin":
        args = (
            ["/usr/bin/open", "-R", str(target)]
            if target.is_file()
            else ["/usr/bin/open", str(target)]
        )
        subprocess.Popen(args)
        return
    folder = target.parent if target.is_file() else target
    subprocess.Popen(["xdg-open", str(folder)])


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

        self._lock = threading.Lock()
        self._window: Any = None
        self._closed = False
        self._cancel_event = threading.Event()
        self._active_worker: threading.Thread | None = None
        self._candidate: ReleaseAssetCandidate | None = None
        self._downloaded_path: Path | None = None
        self._status: UpdateStatus = "idle"
        self._downloaded_bytes = 0
        self._total_bytes: int | None = None
        self._progress: int | None = None
        self._error_code: str | None = None
        self._error_message: str | None = None
        self._checked_at: int | None = None
        self._generation = 0

    def attach_window(self, window: Any) -> None:
        with self._lock:
            self._window = window

    def set_exit_trigger(self, callback: Callable[[], Any] | None) -> None:
        with self._lock:
            self._on_trigger_exit = callback

    def close(self) -> None:
        with self._lock:
            self._closed = True
            self._window = None
            self._cancel_event.set()

    def cleanup_stale_downloads(self) -> None:
        if not self._updates_root.is_dir():
            return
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

    def get_state(self) -> dict[str, Any]:
        with self._lock:
            return self._snapshot_locked()

    def check_for_update(self, manual: bool = True) -> dict[str, Any]:
        with self._lock:
            if self._closed:
                return self._snapshot_locked()
            if self._target is None:
                self._status = "error"
                self._error_code = "unsupported_platform"
                self._error_message = "Current desktop platform is not supported for updates."
                snapshot = self._snapshot_locked()
                self._emit_snapshot_async(snapshot)
                return snapshot

            if self._status in {"checking", "downloading", "verifying", "installing"}:
                return self._snapshot_locked()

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
            worker = threading.Thread(
                target=self._run_check,
                args=(generation, self._target),
                name="conflua-desktop-update-check",
                daemon=True,
            )
            self._active_worker = worker
        self._emit_snapshot_async(snapshot)
        worker.start()
        return snapshot

    def download_update(self) -> dict[str, Any]:
        with self._lock:
            if self._closed:
                return self._snapshot_locked()
            if self._target is None or self._candidate is None:
                self._status = "error"
                self._error_code = "no_update_available"
                self._error_message = "No available update to download."
                snapshot = self._snapshot_locked()
                self._emit_snapshot_async(snapshot)
                return snapshot

            if self._status in {"downloading", "verifying", "installing"}:
                return self._snapshot_locked()

            if self._downloaded_path is not None and self._downloaded_path.is_file():
                self._status = "ready_to_install"
                self._error_code = None
                self._error_message = None
                snapshot = self._snapshot_locked()
                self._emit_snapshot_async(snapshot)
                return snapshot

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
            self._active_worker = worker
        self._emit_snapshot_async(snapshot)
        worker.start()
        return snapshot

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
        with self._lock:
            if self._closed:
                return self._snapshot_locked()
            if self._status == "installing":
                return self._snapshot_locked()
            candidate = self._candidate
            target = self._target
            archive_path = self._downloaded_path
            capability = self._capability
            exit_trigger = self._on_trigger_exit
            if (
                candidate is None
                or target is None
                or archive_path is None
                or not archive_path.is_file()
            ):
                self._status = "error"
                self._error_code = "download_missing"
                self._error_message = "Update package is missing. Please download again."
                snapshot = self._snapshot_locked()
                self._emit_snapshot_async(snapshot)
                return snapshot
            if not capability.can_apply_in_place or capability.install_root is None:
                self._status = "error"
                self._error_code = capability.reason or "manual_install_required"
                self._error_message = (
                    "Automatic replacement is unavailable for this installation directory. "
                    "Open the downloaded package to update manually."
                )
                snapshot = self._snapshot_locked()
                self._emit_snapshot_async(snapshot)
                return snapshot
            self._status = "installing"
            self._error_code = None
            self._error_message = None
            snapshot = self._snapshot_locked()
        self._emit_snapshot_async(snapshot)

        try:
            version_dir = archive_path.parent
            stage_dir = version_dir / "staged"
            staged_root = extract_desktop_archive(archive_path, stage_dir, target)
            self._launch_external_updater(
                version=candidate.version,
                target=target,
                install_root=capability.install_root,
                staged_root=staged_root,
                version_dir=version_dir,
            )
        except Exception as exc:
            logger.exception("Failed to prepare desktop update installation")
            with self._lock:
                self._status = "error"
                self._error_code = "install_failed"
                self._error_message = str(exc) or "Failed to launch desktop updater."
                failed_snapshot = self._snapshot_locked()
            self._emit_snapshot_async(failed_snapshot)
            return failed_snapshot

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
    ) -> None:
        self._updates_root.mkdir(parents=True, exist_ok=True)
        log_file = self._user_root / "logs" / "updater.log"
        old_pid = os.getpid()

        if target.system == "windows":
            script_path = self._updates_root / f"apply-update-{version}.ps1"
            script_text = build_windows_updater_script(
                old_pid=old_pid,
                install_dir=install_root,
                staged_dir=staged_root,
                updates_dir=version_dir,
                log_file=log_file,
            )
            script_path.write_text(script_text, encoding="utf-8-sig")
            flags = getattr(subprocess, "CREATE_NO_WINDOW", 0) | getattr(
                subprocess, "DETACHED_PROCESS", 0
            )
            subprocess.Popen(
                [
                    "powershell.exe",
                    "-NoProfile",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-WindowStyle",
                    "Hidden",
                    "-File",
                    str(script_path),
                ],
                cwd=str(self._updates_root),
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                creationflags=flags,
                close_fds=True,
            )
            return

        script_path = self._updates_root / f"apply-update-{version}.sh"
        script_text = build_macos_updater_script(
            old_pid=old_pid,
            install_app=install_root,
            staged_app=staged_root,
            updates_dir=version_dir,
            log_file=log_file,
        )
        script_path.write_text(script_text, encoding="utf-8")
        os.chmod(script_path, 0o700)
        subprocess.Popen(
            ["/bin/sh", str(script_path)],
            cwd=str(self._updates_root),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
            close_fds=True,
        )

    def _run_check(self, generation: int, target: DesktopPlatformTarget) -> None:
        try:
            candidate = self._fetch_latest_candidate(target)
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
        with self._lock:
            if self._closed or generation != self._generation:
                return
            self._checked_at = now
            self._error_code = None
            self._error_message = None
            if candidate is None or not is_newer_version(candidate.version, self._current_version):
                self._candidate = candidate
                self._downloaded_path = None
                self._downloaded_bytes = 0
                self._total_bytes = None
                self._progress = None
                self._status = "up_to_date"
            else:
                self._candidate = candidate
                cached = self._updates_root / candidate.version / candidate.asset_name
                if cached.is_file() and self._is_cached_archive_valid(cached, candidate, target):
                    self._downloaded_path = cached
                    size = cached.stat().st_size
                    self._downloaded_bytes = size
                    self._total_bytes = size
                    self._progress = 100
                    self._status = "ready_to_install"
                else:
                    self._downloaded_path = None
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
    ) -> bool:
        try:
            if (
                candidate.asset_size is not None
                and archive_path.stat().st_size != candidate.asset_size
            ):
                return False
            if (
                candidate.expected_sha256 is not None
                and compute_file_sha256(archive_path) != candidate.expected_sha256
            ):
                return False
            validate_desktop_archive(archive_path, target)
            return True
        except Exception:
            return False

    def _finish_check_error(self, generation: int, error_code: str, message: str) -> None:
        now = self._now_ms()
        with self._lock:
            if self._closed or generation != self._generation:
                return
            self._checked_at = now
            self._status = "error"
            self._error_code = error_code
            self._error_message = message
            snapshot = self._snapshot_locked()
        self._emit_snapshot_async(snapshot)

    def _fetch_latest_candidate(
        self, target: DesktopPlatformTarget
    ) -> ReleaseAssetCandidate | None:
        try:
            latest_payload = self._fetch_json(GITHUB_API_LATEST_URL)
            candidate = extract_desktop_release_candidate(latest_payload, target)
            if candidate is not None:
                return candidate
        except urllib.error.HTTPError as exc:
            if exc.code != 404:
                raise

        releases_payload = self._fetch_json(GITHUB_API_RELEASES_URL)
        return select_desktop_release_from_list(releases_payload, target)

    def _fetch_json(self, url: str) -> Any:
        if not is_trusted_github_url(url):
            raise ValueError(f"Untrusted GitHub URL: {url}")
        request = urllib.request.Request(
            url,
            headers={
                "Accept": "application/vnd.github+json",
                "User-Agent": f"Conflua-Desktop/{self._current_version}",
                "Connection": "close",
            },
            method="GET",
        )
        for attempt in range(2):
            try:
                with self._url_opener(request, REQUEST_TIMEOUT_SECONDS) as response:
                    raw = response.read(MAX_JSON_RESPONSE_BYTES + 1)
                break
            except Exception as exc:
                if attempt == 0 and _is_transient_network_error(exc):
                    logger.debug("Retrying GitHub API request after transient EOF/reset: %s", exc)
                    time.sleep(0.25)
                    continue
                raise
        if len(raw) > MAX_JSON_RESPONSE_BYTES:
            raise ValueError("GitHub API response exceeded size limit")
        return json.loads(raw.decode("utf-8"))

    def _fetch_sha256(self, url: str) -> str | None:
        if not is_trusted_github_url(url):
            return None
        request = urllib.request.Request(
            url,
            headers={"User-Agent": f"Conflua-Desktop/{self._current_version}"},
            method="GET",
        )
        try:
            with self._url_opener(request, REQUEST_TIMEOUT_SECONDS) as response:
                raw = response.read(MAX_SHA256_RESPONSE_BYTES + 1)
            if len(raw) > MAX_SHA256_RESPONSE_BYTES:
                return None
            return parse_sha256_text(raw.decode("utf-8", errors="replace"))
        except Exception:
            logger.warning("Failed to fetch optional SHA-256 asset from %s", url, exc_info=True)
            return None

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
                expected_sha256 = self._fetch_sha256(candidate.sha256_url)

            request = urllib.request.Request(
                candidate.download_url,
                headers={"User-Agent": f"Conflua-Desktop/{self._current_version}"},
                method="GET",
            )
            hasher = hashlib.sha256()
            downloaded = 0
            last_emit = time.monotonic()

            with self._url_opener(request, DOWNLOAD_TIMEOUT_SECONDS) as response:
                content_length = getattr(response, "headers", None)
                total = candidate.asset_size
                if content_length is not None:
                    raw_len = content_length.get("Content-Length")
                    if isinstance(raw_len, str) and raw_len.isdigit():
                        total = int(raw_len)
                with part_path.open("wb") as output:
                    while True:
                        if cancel_event.is_set() or self._closed:
                            part_path.unlink(missing_ok=True)
                            return
                        chunk = response.read(DOWNLOAD_CHUNK_BYTES)
                        if not chunk:
                            break
                        output.write(chunk)
                        hasher.update(chunk)
                        downloaded += len(chunk)
                        now_mono = time.monotonic()
                        if now_mono - last_emit >= PROGRESS_EMIT_INTERVAL_SECONDS:
                            last_emit = now_mono
                            self._emit_progress(generation, downloaded, total)

            if cancel_event.is_set() or self._closed:
                part_path.unlink(missing_ok=True)
                return

            self._set_verifying(generation, downloaded, total)

            if candidate.asset_size is not None and downloaded != candidate.asset_size:
                raise ValueError("Downloaded archive size does not match release metadata")

            actual_sha256 = hasher.hexdigest().lower()
            if expected_sha256 is not None and actual_sha256 != expected_sha256:
                raise ValueError("Downloaded archive SHA-256 verification failed")

            validate_desktop_archive(part_path, target)
            os.replace(part_path, final_path)

            with self._lock:
                if self._closed or generation != self._generation or cancel_event.is_set():
                    return
                self._downloaded_path = final_path
                self._downloaded_bytes = downloaded
                self._total_bytes = downloaded
                self._progress = 100
                self._status = "ready_to_install"
                self._error_code = None
                self._error_message = None
                snapshot = self._snapshot_locked()
            self._emit_snapshot_async(snapshot)
        except Exception as exc:
            with suppress(OSError):
                part_path.unlink(missing_ok=True)
            with self._lock:
                if self._closed or generation != self._generation or cancel_event.is_set():
                    return
                self._status = "error"
                if isinstance(exc, urllib.error.HTTPError):
                    self._error_code = "rate_limited" if exc.code in {403, 429} else "http_error"
                    self._error_message = f"Download failed with HTTP {exc.code}"
                elif _is_timeout_error(exc):
                    self._error_code = "timeout"
                    self._error_message = "Timed out downloading update package."
                elif "SHA-256" in str(exc) or "ZIP" in str(exc) or "size" in str(exc):
                    self._error_code = "verification_failed"
                    self._error_message = str(exc)
                else:
                    self._error_code = "download_failed"
                    self._error_message = str(exc) or "Failed to download update package."
                snapshot = self._snapshot_locked()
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
            window = self._window
            closed = self._closed
        if closed or window is None:
            return
        payload = json.dumps(snapshot, ensure_ascii=False)
        event_name = json.dumps(UPDATE_EVENT_NAME)
        script = f"window.dispatchEvent(new CustomEvent({event_name}, {{detail: {payload}}}))"
        try:
            window.evaluate_js(script)
        except Exception:
            logger.debug("Unable to push desktop update state to window", exc_info=True)
