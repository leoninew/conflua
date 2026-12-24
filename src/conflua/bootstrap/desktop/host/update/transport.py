from __future__ import annotations

import hashlib
import http.client
import json
import logging
import re
import ssl
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from http.client import HTTPMessage
from pathlib import Path
from typing import Any

from conflua.bootstrap.desktop.host.update.archive import (
    DOWNLOAD_CHUNK_BYTES,
    ArchiveVerificationError,
)
from conflua.bootstrap.desktop.host.update.release import (
    GITHUB_API_LATEST_URL,
    GITHUB_API_RELEASES_URL,
    DesktopPlatformTarget,
    ReleaseAssetCandidate,
    extract_desktop_release_candidate,
    is_trusted_github_url,
    parse_sha256_text,
    select_desktop_release_from_list,
)

logger = logging.getLogger("conflua.desktop.update")

REQUEST_TIMEOUT_SECONDS = 15.0
DOWNLOAD_TIMEOUT_SECONDS = 30.0
DOWNLOAD_STREAM_MAX_ATTEMPTS = 4
DOWNLOAD_RETRY_DELAY_SECONDS = 0.25
MAX_JSON_RESPONSE_BYTES = 2 * 1024 * 1024
MAX_SHA256_RESPONSE_BYTES = 8 * 1024

_CONTENT_RANGE_RE = re.compile(r"^bytes\s+(\d+)-(\d+)/(\d+|\*)$", re.IGNORECASE)

UrlOpener = Callable[[urllib.request.Request, float], Any]


class IncompleteDownloadError(OSError):
    """Raised when a download stream ends before all expected bytes are received."""

    def __init__(self, downloaded: int, expected: int) -> None:
        self.downloaded = downloaded
        self.expected = expected
        super().__init__(f"Download stream ended early ({downloaded} of {expected} bytes received)")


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


_opener_lock = threading.Lock()
_shared_ssl_context: ssl.SSLContext | None = None
_shared_url_opener: urllib.request.OpenerDirector | None = None


def _build_ssl_context() -> ssl.SSLContext:
    from conflua.infrastructure.tls import create_client_ssl_context

    return create_client_ssl_context(ignore_unexpected_eof=True)


def _get_shared_opener() -> urllib.request.OpenerDirector:
    global _shared_ssl_context, _shared_url_opener
    opener = _shared_url_opener
    if opener is not None:
        return opener
    with _opener_lock:
        if _shared_url_opener is None:
            if _shared_ssl_context is None:
                _shared_ssl_context = _build_ssl_context()
            _shared_url_opener = urllib.request.build_opener(
                urllib.request.HTTPSHandler(context=_shared_ssl_context),
                _TrustedGitHubRedirectHandler(),
            )
        return _shared_url_opener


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
    if isinstance(
        reason,
        (
            ssl.SSLEOFError,
            ConnectionResetError,
            ConnectionAbortedError,
            BrokenPipeError,
            http.client.IncompleteRead,
            http.client.RemoteDisconnected,
            IncompleteDownloadError,
        ),
    ):
        return True
    text = str(reason)
    return "UNEXPECTED_EOF_WHILE_READING" in text or "EOF occurred in violation of protocol" in text


def _parse_content_length(headers: Any) -> int | None:
    if headers is None:
        return None
    raw_len = headers.get("Content-Length")
    if isinstance(raw_len, str) and raw_len.strip().isdigit():
        return int(raw_len.strip())
    return None


def _parse_content_range(header: object) -> tuple[int, int, int | None] | None:
    if not isinstance(header, str):
        return None
    match = _CONTENT_RANGE_RE.fullmatch(header.strip())
    if match is None:
        return None
    start = int(match.group(1))
    end = int(match.group(2))
    raw_total = match.group(3)
    total = None if raw_total == "*" else int(raw_total)
    if start < 0 or end < start:
        return None
    if total is not None and end >= total:
        return None
    return start, end, total


def _response_status_code(response: Any) -> int | None:
    raw_status = getattr(response, "status", None)
    if isinstance(raw_status, int):
        return raw_status
    getcode = getattr(response, "getcode", None)
    if callable(getcode):
        code = getcode()
        if isinstance(code, int):
            return code
    return None


def _default_url_opener(request: urllib.request.Request, timeout: float) -> Any:
    return _get_shared_opener().open(request, timeout=timeout)


def _build_github_request(
    url: str,
    *,
    current_version: str,
    extra_headers: dict[str, str] | None = None,
    untrusted_error: Callable[[str], Exception] | None = None,
    untrusted_message: str | None = None,
) -> urllib.request.Request:
    if not is_trusted_github_url(url):
        message = untrusted_message or f"Untrusted GitHub URL: {url}"
        if untrusted_error is not None:
            raise untrusted_error(message)
        raise ValueError(message)
    headers = {"User-Agent": f"Conflua-Desktop/{current_version}"}
    if extra_headers:
        headers.update(extra_headers)
    return urllib.request.Request(url, headers=headers, method="GET")


def _open_github_with_retry(
    request: urllib.request.Request,
    *,
    url_opener: UrlOpener,
    timeout: float,
    operation: Callable[[Any], Any] | None = None,
) -> Any:
    for attempt in range(2):
        try:
            if operation is None:
                return url_opener(request, timeout)
            with url_opener(request, timeout) as response:
                return operation(response)
        except Exception as exc:
            if attempt == 0 and _is_transient_network_error(exc):
                logger.debug("Retrying GitHub request after transient EOF/reset: %s", exc)
                time.sleep(0.25)
                continue
            raise
    raise AssertionError("Unreachable retry loop exit")


def fetch_json(
    url: str,
    *,
    url_opener: UrlOpener,
    current_version: str,
) -> Any:
    request = _build_github_request(
        url,
        current_version=current_version,
        extra_headers={
            "Accept": "application/vnd.github+json",
            "Connection": "close",
        },
    )
    raw: bytes = _open_github_with_retry(
        request,
        url_opener=url_opener,
        timeout=REQUEST_TIMEOUT_SECONDS,
        operation=lambda response: response.read(MAX_JSON_RESPONSE_BYTES + 1),
    )
    if len(raw) > MAX_JSON_RESPONSE_BYTES:
        raise ValueError("GitHub API response exceeded size limit")
    return json.loads(raw.decode("utf-8"))


def fetch_sha256(
    url: str,
    *,
    url_opener: UrlOpener,
    current_version: str,
) -> str:
    request = _build_github_request(
        url,
        current_version=current_version,
        untrusted_error=ArchiveVerificationError,
        untrusted_message=f"Refused untrusted SHA-256 URL: {url}",
    )
    raw: bytes = _open_github_with_retry(
        request,
        url_opener=url_opener,
        timeout=REQUEST_TIMEOUT_SECONDS,
        operation=lambda response: response.read(MAX_SHA256_RESPONSE_BYTES + 1),
    )
    if len(raw) > MAX_SHA256_RESPONSE_BYTES:
        raise ArchiveVerificationError("SHA-256 checksum asset exceeded size limit")
    parsed = parse_sha256_text(raw.decode("utf-8", errors="replace"))
    if parsed is None:
        raise ArchiveVerificationError("SHA-256 checksum asset did not contain a valid digest")
    return parsed


def fetch_latest_candidate(
    target: DesktopPlatformTarget,
    *,
    url_opener: UrlOpener,
    current_version: str,
) -> ReleaseAssetCandidate | None:
    try:
        latest_payload = fetch_json(
            GITHUB_API_LATEST_URL,
            url_opener=url_opener,
            current_version=current_version,
        )
        candidate = extract_desktop_release_candidate(latest_payload, target)
        if candidate is not None:
            return candidate
    except urllib.error.HTTPError as exc:
        if exc.code != 404:
            raise

    releases_payload = fetch_json(
        GITHUB_API_RELEASES_URL,
        url_opener=url_opener,
        current_version=current_version,
    )
    return select_desktop_release_from_list(releases_payload, target)


def download_archive_stream(
    url: str,
    *,
    dest_path: Path,
    url_opener: UrlOpener,
    current_version: str,
    expected_size: int | None,
    cancel_check: Callable[[], bool],
    on_progress: Callable[[int, int | None], None],
    progress_interval: float,
    max_attempts: int = DOWNLOAD_STREAM_MAX_ATTEMPTS,
    retry_delay: float = DOWNLOAD_RETRY_DELAY_SECONDS,
) -> tuple[int, str, int | None] | None:
    attempts = max(1, max_attempts)
    hasher = hashlib.sha256()
    downloaded = 0
    total = expected_size
    last_emit = time.monotonic()

    for attempt in range(attempts):
        if cancel_check():
            dest_path.unlink(missing_ok=True)
            return None

        can_resume = (
            downloaded > 0
            and (expected_size is None or downloaded < expected_size)
            and dest_path.is_file()
            and dest_path.stat().st_size == downloaded
        )
        if not can_resume:
            downloaded = 0
            hasher = hashlib.sha256()

        resume_offset = downloaded if can_resume else 0
        extra_headers = {"Range": f"bytes={resume_offset}-"} if resume_offset > 0 else None
        request = _build_github_request(
            url,
            current_version=current_version,
            extra_headers=extra_headers,
            untrusted_message="Refused untrusted download URL",
        )

        try:
            with url_opener(request, DOWNLOAD_TIMEOUT_SECONDS) as response:
                headers = getattr(response, "headers", None)
                status_code = _response_status_code(response)
                content_len = _parse_content_length(headers)
                content_range = (
                    _parse_content_range(headers.get("Content-Range"))
                    if headers is not None
                    else None
                )

                resuming = False
                expected_attempt_bytes = content_len
                if resume_offset > 0:
                    if (
                        status_code == 206
                        and content_range is not None
                        and content_range[0] == resume_offset
                        and (
                            expected_size is None
                            or content_range[2] is None
                            or content_range[2] == expected_size
                        )
                    ):
                        range_start, range_end, range_total = content_range
                        range_len = range_end - range_start + 1
                        if content_len is None or content_len == range_len:
                            resuming = True
                            expected_attempt_bytes = range_len
                            if range_total is not None:
                                total = range_total
                            elif total is None:
                                total = range_end + 1
                    elif status_code == 206:
                        downloaded = 0
                        hasher = hashlib.sha256()
                        dest_path.unlink(missing_ok=True)
                        if attempt + 1 < attempts:
                            logger.warning(
                                "Download resume range mismatch (attempt %d/%d); "
                                "restarting full download",
                                attempt + 1,
                                attempts,
                            )
                            continue
                        raise IncompleteDownloadError(
                            0, expected_size if expected_size is not None else 0
                        )

                if not resuming:
                    downloaded = 0
                    hasher = hashlib.sha256()
                    if content_len is not None:
                        total = content_len
                    expected_attempt_bytes = content_len

                mode = "ab" if resuming else "wb"
                attempt_bytes = 0
                with dest_path.open(mode) as output:
                    while True:
                        if cancel_check():
                            dest_path.unlink(missing_ok=True)
                            return None
                        chunk = response.read(DOWNLOAD_CHUNK_BYTES)
                        if not chunk:
                            break
                        output.write(chunk)
                        hasher.update(chunk)
                        chunk_len = len(chunk)
                        attempt_bytes += chunk_len
                        downloaded += chunk_len
                        now_mono = time.monotonic()
                        if now_mono - last_emit >= progress_interval:
                            last_emit = now_mono
                            on_progress(downloaded, total)

            if cancel_check():
                dest_path.unlink(missing_ok=True)
                return None

            if expected_attempt_bytes is not None and attempt_bytes < expected_attempt_bytes:
                expected_total = (
                    total if total is not None else (resume_offset + expected_attempt_bytes)
                )
                raise IncompleteDownloadError(downloaded, expected_total)

            if (
                expected_attempt_bytes is None
                and expected_size is not None
                and downloaded < expected_size
            ):
                raise IncompleteDownloadError(downloaded, expected_size)

            return downloaded, hasher.hexdigest().lower(), total
        except urllib.error.HTTPError as exc:
            if exc.code == 416 and resume_offset > 0 and attempt + 1 < attempts:
                logger.warning(
                    "Download resume rejected with HTTP 416 at offset %d (attempt %d/%d); "
                    "restarting full download",
                    resume_offset,
                    attempt + 1,
                    attempts,
                )
                downloaded = 0
                hasher = hashlib.sha256()
                dest_path.unlink(missing_ok=True)
                continue
            raise
        except Exception as exc:
            if cancel_check():
                dest_path.unlink(missing_ok=True)
                return None
            if attempt + 1 < attempts and _is_transient_network_error(exc):
                logger.warning(
                    "Retrying archive download after interruption "
                    "(attempt %d/%d, downloaded=%d, total=%s): %s",
                    attempt + 1,
                    attempts,
                    downloaded,
                    total,
                    exc,
                )
                if retry_delay > 0 and not cancel_check():
                    time.sleep(retry_delay * (attempt + 1))
                continue
            raise

    raise AssertionError("Unreachable download retry loop exit")
