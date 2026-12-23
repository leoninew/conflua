from __future__ import annotations

import platform
import re
import sys
import urllib.parse
from dataclasses import dataclass
from typing import Any, Literal

GITHUB_REPO = "leoninew/conflua"
GITHUB_API_LATEST_URL = f"https://api.github.com/repos/{GITHUB_REPO}/releases/latest"
GITHUB_API_RELEASES_URL = f"https://api.github.com/repos/{GITHUB_REPO}/releases?per_page=10"
MAX_RELEASE_NOTES_LENGTH = 2000

_SEMVER_RE = re.compile(r"^v?(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
_SHA256_RE = re.compile(r"\b([0-9a-fA-F]{64})\b")


ShellEdition = Literal["pywebview", "tauri"]
AssetKind = Literal["zip", "nsis"]


@dataclass(frozen=True)
class DesktopPlatformTarget:
    system: Literal["windows", "macos"]
    architecture: Literal["x64", "amd64", "arm64"]

    @property
    def suffix(self) -> str:
        return f"{self.system}-{self.architecture}"


def expected_desktop_asset_name(
    version: str,
    target: DesktopPlatformTarget,
    *,
    shell_edition: ShellEdition = "pywebview",
) -> str:
    edition_suffix = "-tauri" if shell_edition == "tauri" else ""
    return f"conflua-{version}-{target.suffix}{edition_suffix}.zip"


def expected_desktop_nsis_asset_name(
    version: str,
    target: DesktopPlatformTarget,
) -> str:
    return f"conflua-{version}-{target.suffix}-tauri-setup.exe"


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
    asset_kind: AssetKind = "zip"
    target_shell_edition: ShellEdition = "pywebview"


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
    release: object,
    target: DesktopPlatformTarget,
    *,
    shell_edition: ShellEdition = "pywebview",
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
    raw_assets = release.get("assets")
    if not isinstance(raw_assets, list):
        return None

    assets_by_name: dict[str, dict[str, Any]] = {}
    for item in raw_assets:
        if isinstance(item, dict) and isinstance(item.get("name"), str):
            assets_by_name[item["name"]] = item

    candidate_specs: list[tuple[str, AssetKind, ShellEdition]] = []
    if shell_edition == "pywebview":
        candidate_specs.append(
            (
                expected_desktop_asset_name(version, target, shell_edition="pywebview"),
                "zip",
                "pywebview",
            )
        )
    if target.system == "windows":
        candidate_specs.append((expected_desktop_nsis_asset_name(version, target), "nsis", "tauri"))
    candidate_specs.append(
        (expected_desktop_asset_name(version, target, shell_edition="tauri"), "zip", "tauri")
    )

    matched_asset: dict[str, Any] | None = None
    matched_name: str | None = None
    matched_kind: AssetKind = "zip"
    matched_target_edition: ShellEdition = shell_edition
    sha_url: str | None = None
    for expected_name, kind, target_edition in candidate_specs:
        candidate_asset = assets_by_name.get(expected_name)
        if candidate_asset is None:
            continue
        candidate_url = candidate_asset.get("browser_download_url")
        if not isinstance(candidate_url, str) or not is_trusted_github_url(candidate_url):
            continue
        matched_asset = candidate_asset
        matched_name = expected_name
        matched_kind = kind
        matched_target_edition = target_edition
        sha_item = assets_by_name.get(f"{expected_name}.sha256")
        if sha_item is not None:
            candidate_sha_url = sha_item.get("browser_download_url")
            if isinstance(candidate_sha_url, str) and is_trusted_github_url(candidate_sha_url):
                sha_url = candidate_sha_url.strip()
        break

    if matched_asset is None or matched_name is None:
        return None
    download_url = str(matched_asset["browser_download_url"])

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
        asset_name=matched_name,
        download_url=download_url.strip(),
        asset_size=asset_size,
        expected_sha256=parse_asset_digest(matched_asset.get("digest")),
        sha256_url=sha_url,
        asset_kind=matched_kind,
        target_shell_edition=matched_target_edition,
    )


def select_desktop_release_from_list(
    releases: object,
    target: DesktopPlatformTarget,
    *,
    shell_edition: ShellEdition = "pywebview",
) -> ReleaseAssetCandidate | None:
    if not isinstance(releases, list):
        return None
    best: ReleaseAssetCandidate | None = None
    best_semver: tuple[int, int, int] | None = None
    for item in releases:
        candidate = extract_desktop_release_candidate(item, target, shell_edition=shell_edition)
        if candidate is None:
            continue
        semver = parse_semver(candidate.version)
        if semver is None:
            continue
        if best_semver is None or semver > best_semver:
            best = candidate
            best_semver = semver
    return best
