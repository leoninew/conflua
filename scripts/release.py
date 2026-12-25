#!/usr/bin/env python3
"""Release management utilities for Conflua.

Subcommands:
  * ``github draft``: Derive/apply the next version via ``scripts/version_calc.py``,
    create the ``chore(release): bump version to vX.Y.Z`` commit (and annotated
    ``vX.Y.Z`` tag by default), and print push commands without pushing.
  * ``github release``: Verify a GitHub Draft Release (all expected platform
    assets and notes length) and publish it (``--draft=false``).
  * ``gitee``: Sync published GitHub Releases to Gitee (binaries on the latest
    release only). Safe to run repeatedly to overwrite Gitee with GitHub's
    latest titles, notes, tags, and assets.

Usage:
    # GitHub step 1: preview / create release bump commit & tag (push manually)
    uv run --locked --no-sync python scripts/release.py github draft
    uv run --locked --no-sync python scripts/release.py github draft --no-dry-run

    # GitHub step 2: preview / publish GitHub Draft Release once CI assets are ready
    uv run --locked --no-sync python scripts/release.py github release
    uv run --locked --no-sync python scripts/release.py github release --no-dry-run

    # Gitee mirror: preview / sync all published GitHub Releases to Gitee
    uv run --locked --no-sync python scripts/release.py gitee
    uv run --locked --no-sync python scripts/release.py gitee --no-dry-run
"""

from __future__ import annotations

import hashlib
import http.client
import json
import mimetypes
import os
import re
import shutil
import ssl
import subprocess
import sys
import time
import urllib.parse
import uuid
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import click

REPO_ROOT = Path(__file__).resolve().parent.parent
VERSION_CALC_SCRIPT = REPO_ROOT / "scripts" / "version_calc.py"
PACKAGE_INIT_FILE = REPO_ROOT / "src" / "conflua" / "__init__.py"
PACKAGE_VERSION_RE = re.compile(r'^\s*__version__\s*=\s*"([^"]+)"', re.MULTILINE)
SEMVER_RE = re.compile(r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
SEMVER_TAG_RE = re.compile(r"^v(?P<major>\d+)\.(?P<minor>\d+)\.(?P<patch>\d+)$")
VERSION_LINE_RE = re.compile(r"^version:\s*(\S+)\s*$", re.MULTILINE)
REMOTE_SLUG_RE = re.compile(
    r"^(?:(?:https?|ssh)://[^/]+/|[^@:]+@[^:]+:)(?P<slug>[^/]+/[^/]+?)(?:\.git)?/?$"
)
GITEE_HOST = "gitee.com"
GITEE_API_PREFIX = "/api/v5"
DEFAULT_GITEE_REMOTE = "gitee"
DEFAULT_GITHUB_REMOTE = "github"
DEFAULT_ENV_FILE = REPO_ROOT / ".env.release"
DEFAULT_CACHE_ROOT = REPO_ROOT / "build" / "gitee-release"
OLDER_NOTICE_MARKER = "历史版本制品仅保留在 GitHub Release"
CHUNK_SIZE = 256 * 1024
IN_APP_NOTES_LIMIT = 2000

VERSION_BUMP_FILES: tuple[str, ...] = (
    "src/conflua/__init__.py",
    "agent.json",
    "plugins/conflua/.antigravity-plugin/plugin.json",
    "plugins/conflua/.codex-plugin/plugin.json",
    "plugins/conflua/.claude-plugin/plugin.json",
    "mobile/android/app/build.gradle",
    "desktop/tauri.conf.json",
    "desktop/Cargo.toml",
    "desktop/Cargo.lock",
)
OPTIONAL_RELEASE_NOTE_FILES: tuple[str, ...] = (
    "RELEASE.md",
    "RELEASE.en.md",
)
ALLOWED_DRAFT_DIRTY_FILES: frozenset[str] = frozenset(
    (*VERSION_BUMP_FILES, *OPTIONAL_RELEASE_NOTE_FILES)
)


@dataclass(frozen=True)
class GitHubAsset:
    name: str
    size: int


@dataclass(frozen=True)
class GitHubRelease:
    tag_name: str
    name: str
    body: str
    prerelease: bool
    target_commitish: str
    html_url: str
    published_at: str
    assets: tuple[GitHubAsset, ...]


def parse_semver_key(tag: str) -> tuple[int, int, int, int, str]:
    match = SEMVER_TAG_RE.match(tag)
    if match:
        return (
            1,
            int(match.group("major")),
            int(match.group("minor")),
            int(match.group("patch")),
            tag,
        )
    return (0, 0, 0, 0, tag)


def normalize_markdown(text: str) -> str:
    return text.replace("\r\n", "\n").replace("\r", "\n").strip()


def parse_remote_slug(remote_url: str) -> str:
    match = REMOTE_SLUG_RE.match(remote_url.strip())
    if not match:
        raise RuntimeError(f"Cannot parse owner/repo from git remote URL: {remote_url!r}")
    return match.group("slug")


def load_dotenv_value(env_file: Path, key: str) -> str | None:
    """Read one key from a .env file without mutating process environment."""
    if not env_file.is_file():
        return None
    for raw_line in env_file.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("export "):
            line = line.removeprefix("export ").strip()
        if "=" not in line:
            continue
        name, raw_val = line.split("=", 1)
        if name.strip() != key:
            continue
        val = raw_val.strip()
        if len(val) >= 2 and val[0] == val[-1] and val[0] in {"'", '"'}:
            val = val[1:-1]
        return val or None
    return None


def resolve_token(
    *,
    token_env: str,
    env_file: Path | None,
    environ: Mapping[str, str] | None = None,
) -> str | None:
    source = os.environ if environ is None else environ
    direct = source.get(token_env, "").strip()
    if direct:
        return direct
    if env_file is not None:
        return load_dotenv_value(env_file, token_env)
    return None


def run_cmd(
    args: Sequence[str],
    *,
    cwd: Path = REPO_ROOT,
    check: bool = True,
) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(
        list(args),
        cwd=cwd,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    if check and result.returncode != 0:
        cmd_str = " ".join(args)
        detail = (result.stderr or result.stdout).strip()
        raise RuntimeError(f"Command failed ({result.returncode}): {cmd_str}\n{detail}")
    return result


def resolve_repo_slug(
    explicit: str | None,
    remote: str,
    *,
    cwd: Path = REPO_ROOT,
) -> str:
    if explicit:
        return explicit.strip().strip("/")
    proc = run_cmd(["git", "remote", "get-url", remote], cwd=cwd)
    return parse_remote_slug(proc.stdout)


def read_package_version(repo_root: Path = REPO_ROOT) -> str:
    init_file = repo_root / "src" / "conflua" / "__init__.py"
    text = init_file.read_text(encoding="utf-8")
    match = PACKAGE_VERSION_RE.search(text)
    if not match:
        raise RuntimeError(f"Cannot locate __version__ in {init_file}")
    return match.group(1)


def expected_release_asset_names(version: str) -> tuple[str, ...]:
    clean = version.removeprefix("v")
    return (
        f"conflua-{clean}-windows-x64-tauri-setup.exe",
        f"conflua-{clean}-windows-x64-tauri-setup.exe.sha256",
        f"conflua-{clean}-windows-x64-tauri-setup.exe.sig",
        "latest.json",
        "latest.json.sha256",
        f"conflua-{clean}-windows-x64-tauri.zip",
        f"conflua-{clean}-windows-x64-tauri.zip.sha256",
        f"conflua-{clean}-macos-amd64-tauri.zip",
        f"conflua-{clean}-macos-amd64-tauri.zip.sha256",
        f"conflua-{clean}-macos-arm64-tauri.zip",
        f"conflua-{clean}-macos-arm64-tauri.zip.sha256",
        f"conflua-{clean}-android.apk",
        f"conflua-{clean}-android.apk.sha256",
    )


def parse_git_status_paths(porcelain_output: str) -> list[str]:
    paths: list[str] = []
    for raw_line in porcelain_output.splitlines():
        if len(raw_line) < 4:
            continue
        entry = raw_line[3:].strip()
        if " -> " in entry:
            entry = entry.split(" -> ", 1)[1].strip()
        if len(entry) >= 2 and entry[0] == '"' and entry[-1] == '"':
            entry = entry[1:-1]
        paths.append(entry.replace("\\", "/"))
    return paths


def parse_version_calc_output(output: str) -> str:
    match = VERSION_LINE_RE.search(output)
    if not match:
        raise RuntimeError(f"Cannot parse derived version from version_calc.py output:\n{output}")
    version = match.group(1)
    if not SEMVER_RE.fullmatch(version):
        raise RuntimeError(f"Unexpected version from version_calc.py: {version!r}")
    return version


def run_version_calc(
    *,
    repo_root: Path,
    explicit_version: str | None,
    dry_run: bool,
) -> str:
    cmd = [sys.executable, str(repo_root / "scripts" / "version_calc.py"), str(repo_root)]
    if explicit_version is not None:
        cmd.extend(["--version", explicit_version])
    cmd.append("--dry-run" if dry_run else "--no-dry-run")
    proc = run_cmd(cmd, cwd=repo_root)
    return parse_version_calc_output(proc.stdout)


def current_branch_name(repo_root: Path = REPO_ROOT) -> str:
    proc = run_cmd(["git", "rev-parse", "--abbrev-ref", "HEAD"], cwd=repo_root)
    return proc.stdout.strip()


def run_github_draft(
    *,
    repo_root: Path,
    explicit_version: str | None,
    dry_run: bool,
    create_tag: bool,
    github_remote: str,
    gitee_remote: str,
) -> int:
    if explicit_version is not None:
        normalized = explicit_version.strip().removeprefix("v")
        if not SEMVER_RE.fullmatch(normalized):
            click.echo(
                f"Error: invalid version {explicit_version!r}; expected MAJOR.MINOR.PATCH.",
                err=True,
            )
            return 2
        explicit_version = normalized

    status_proc = run_cmd(["git", "status", "--porcelain"], cwd=repo_root)
    dirty_paths = parse_git_status_paths(status_proc.stdout)
    disallowed = [p for p in dirty_paths if p not in ALLOWED_DRAFT_DIRTY_FILES]
    if disallowed:
        click.echo(
            "Error: working tree has unrelated uncommitted changes; commit or stash them first:\n"
            + "\n".join(f"  - {p}" for p in disallowed),
            err=True,
        )
        return 2

    target_version = run_version_calc(
        repo_root=repo_root,
        explicit_version=explicit_version,
        dry_run=True,
    )
    tag = f"v{target_version}"
    commit_message = f"chore(release): bump version to {tag}"
    branch = current_branch_name(repo_root)

    if create_tag and tag in list_local_tags(cwd=repo_root):
        click.echo(f"Error: local git tag {tag} already exists.", err=True)
        return 2

    note_files_to_stage = [p for p in OPTIONAL_RELEASE_NOTE_FILES if p in dirty_paths]
    files_to_stage = [
        p for p in (*VERSION_BUMP_FILES, *note_files_to_stage) if (repo_root / p).is_file()
    ]

    click.echo(f"Branch         : {branch}")
    click.echo(f"Target version : {target_version} (tag: {tag})")
    click.echo(f"Commit message : {commit_message}")
    click.echo(f"Files to stage : {', '.join(files_to_stage)}")
    click.echo(f"Create tag     : {'yes (annotated)' if create_tag else 'no (--no-tag)'}")

    if dry_run:
        click.echo("-" * 72)
        click.echo("Dry run complete. Re-run with --no-dry-run to apply version and commit.")
        return 0

    applied_version = run_version_calc(
        repo_root=repo_root,
        explicit_version=explicit_version,
        dry_run=False,
    )
    if applied_version != target_version:
        raise RuntimeError(
            f"Version mismatch between preview ({target_version}) and apply ({applied_version})"
        )

    run_cmd(["git", "add", "--", *files_to_stage], cwd=repo_root)
    staged_diff = run_cmd(["git", "diff", "--cached", "--name-only"], cwd=repo_root)
    if not staged_diff.stdout.strip():
        click.echo(
            "Error: nothing changed after running version_calc.py; aborting commit.", err=True
        )
        return 2

    run_cmd(["git", "commit", "-m", commit_message], cwd=repo_root)
    if create_tag:
        run_cmd(["git", "tag", "-a", tag, "-m", f"Release {tag}"], cwd=repo_root)

    click.echo("-" * 72)
    click.echo(f"Created commit: {commit_message}")
    if create_tag:
        click.echo(f"Created tag   : {tag}")
    click.echo("Push manually when ready:")
    if create_tag:
        click.echo(f"  git push {github_remote} {branch} {tag}")
        click.echo(f"  git push {gitee_remote} {branch} {tag}")
    else:
        click.echo(f"  git push {github_remote} {branch}")
        click.echo(f"  git push {gitee_remote} {branch}")
    return 0


def run_github_release(
    *,
    gh_repo: str,
    tag: str | None,
    notes: str | None,
    notes_file: Path | None,
    title: str | None,
    dry_run: bool,
    skip_asset_check: bool,
    repo_root: Path = REPO_ROOT,
) -> int:
    if notes is not None and notes_file is not None:
        click.echo("Error: --notes and --notes-file cannot be used together.", err=True)
        return 2

    resolved_tag = tag.strip() if tag else f"v{read_package_version(repo_root)}"
    if not resolved_tag.startswith("v"):
        resolved_tag = f"v{resolved_tag}"
    if not SEMVER_TAG_RE.fullmatch(resolved_tag):
        click.echo(
            f"Error: invalid release tag {resolved_tag!r}; expected vMAJOR.MINOR.PATCH.", err=True
        )
        return 2

    proc = run_cmd(
        [
            "gh",
            "release",
            "view",
            resolved_tag,
            "--repo",
            gh_repo,
            "--json",
            "tagName,name,body,isDraft,isPrerelease,url,assets",
        ],
        cwd=repo_root,
    )
    meta = json.loads(proc.stdout)
    is_draft = bool(meta.get("isDraft"))
    existing_title = str(meta.get("name") or f"Conflua {resolved_tag}")
    existing_body = str(meta.get("body") or "")
    release_url = str(
        meta.get("url") or f"https://github.com/{gh_repo}/releases/tag/{resolved_tag}"
    )

    assets_by_name = {
        str(item["name"]): int(item.get("size") or 0) for item in (meta.get("assets") or ())
    }
    expected_assets = expected_release_asset_names(resolved_tag)
    missing_assets = [
        name for name in expected_assets if name not in assets_by_name or assets_by_name[name] <= 0
    ]

    if notes_file is not None:
        if not notes_file.is_file():
            click.echo(f"Error: notes file does not exist: {notes_file}", err=True)
            return 2
        effective_body = notes_file.read_text(encoding="utf-8")
    elif notes is not None:
        effective_body = notes
    else:
        effective_body = existing_body

    effective_title = title or existing_title
    notes_len = len(effective_body.strip())

    click.echo(f"GitHub repo    : {gh_repo}")
    click.echo(f"Release tag    : {resolved_tag}")
    click.echo(f"Title          : {effective_title}")
    click.echo(f"Current state  : {'Draft' if is_draft else 'Published'}")
    ready_count = len(expected_assets) - len(missing_assets)
    click.echo(f"Expected assets: {ready_count}/{len(expected_assets)} ready")
    click.echo(f"Notes length   : {notes_len} chars (recommended <= {IN_APP_NOTES_LIMIT})")

    if missing_assets:
        level = "Warning" if skip_asset_check else "Error"
        click.echo(
            f"{level}: missing or empty release asset(s):\n"
            + "\n".join(f"  - {name}" for name in missing_assets),
            err=not skip_asset_check,
        )
        if not skip_asset_check:
            return 2

    if notes_len == 0:
        click.echo("Warning: release notes are empty.", err=True)
    elif notes_len > IN_APP_NOTES_LIMIT:
        click.echo(
            f"Warning: release notes exceed {IN_APP_NOTES_LIMIT} chars "
            f"({notes_len}); in-app updater dialogs may truncate them.",
            err=True,
        )

    if not is_draft and notes is None and notes_file is None and title is None:
        click.echo(f"Release {resolved_tag} is already published: {release_url}")
        return 0

    edit_cmd = ["gh", "release", "edit", resolved_tag, "--repo", gh_repo, "--draft=false"]
    if title is not None:
        edit_cmd.extend(["--title", title])
    if notes_file is not None:
        edit_cmd.extend(["--notes-file", str(notes_file)])
    elif notes is not None:
        edit_cmd.extend(["--notes", notes])

    if dry_run:
        click.echo("-" * 72)
        click.echo(f"Planned command: {' '.join(edit_cmd)}")
        click.echo("Dry run complete. Re-run with --no-dry-run to publish the GitHub Release.")
        return 0

    run_cmd(edit_cmd, cwd=repo_root)
    click.echo("-" * 72)
    click.echo(f"Published GitHub Release: {release_url}")
    click.echo("Next (optional): sync to Gitee with:")
    click.echo("  uv run --locked --no-sync python scripts/release.py gitee --no-dry-run")
    return 0


def fetch_github_releases(gh_repo: str) -> list[GitHubRelease]:
    proc = run_cmd(
        [
            "gh",
            "api",
            "--paginate",
            "--slurp",
            f"repos/{gh_repo}/releases?per_page=100",
        ]
    )
    pages = json.loads(proc.stdout)
    releases: list[GitHubRelease] = []
    for page in pages:
        for item in page:
            if item.get("draft"):
                continue
            tag = str(item["tag_name"])
            assets = tuple(
                GitHubAsset(name=str(a["name"]), size=int(a["size"]))
                for a in item.get("assets", [])
            )
            releases.append(
                GitHubRelease(
                    tag_name=tag,
                    name=str(item.get("name") or tag),
                    body=normalize_markdown(str(item.get("body") or "")),
                    prerelease=bool(item.get("prerelease", False)),
                    target_commitish=str(item.get("target_commitish") or "develop"),
                    html_url=str(
                        item.get("html_url") or f"https://github.com/{gh_repo}/releases/tag/{tag}"
                    ),
                    published_at=str(item.get("published_at") or ""),
                    assets=assets,
                )
            )
    releases.sort(key=lambda r: parse_semver_key(r.tag_name))
    return releases


def list_remote_tags(remote: str, *, cwd: Path = REPO_ROOT) -> set[str]:
    proc = run_cmd(["git", "ls-remote", "--tags", remote], cwd=cwd)
    tags: set[str] = set()
    for line in proc.stdout.splitlines():
        parts = line.split("\t", 1)
        if len(parts) != 2:
            continue
        ref = parts[1].strip()
        if ref.endswith("^{}"):
            continue
        if ref.startswith("refs/tags/"):
            tags.add(ref.removeprefix("refs/tags/"))
    return tags


def list_local_tags(*, cwd: Path = REPO_ROOT) -> set[str]:
    proc = run_cmd(["git", "tag", "-l"], cwd=cwd)
    return {line.strip() for line in proc.stdout.splitlines() if line.strip()}


def ensure_gitee_tags(
    tags: Sequence[str],
    *,
    gitee_remote: str,
    github_remote: str,
    apply: bool,
    cwd: Path = REPO_ROOT,
) -> list[str]:
    remote_tags = list_remote_tags(gitee_remote, cwd=cwd)
    missing = [tag for tag in tags if tag not in remote_tags]
    if not missing or not apply:
        return missing

    local_tags = list_local_tags(cwd=cwd)
    need_fetch = [tag for tag in missing if tag not in local_tags]
    if need_fetch:
        click.echo(f"Fetching {len(need_fetch)} missing tag(s) from {github_remote}...")
        refspecs = [f"refs/tags/{tag}:refs/tags/{tag}" for tag in need_fetch]
        run_cmd(["git", "fetch", github_remote, "--no-tags", *refspecs], cwd=cwd)

    click.echo(f"Pushing {len(missing)} missing tag(s) to {gitee_remote}: {', '.join(missing)}")
    refspecs = [f"refs/tags/{tag}:refs/tags/{tag}" for tag in missing]
    run_cmd(["git", "push", gitee_remote, *refspecs], cwd=cwd)
    return missing


def build_gitee_body(release: GitHubRelease, *, is_latest: bool) -> str:
    base_body = normalize_markdown(release.body) or f"Release {release.tag_name}"
    if is_latest:
        return base_body

    link = f"[{release.html_url}]({release.html_url})"
    notice = (
        f"> {OLDER_NOTICE_MARKER}，请前往下载：{link}\n"
        f">\n"
        f"> Historical release binaries are hosted on GitHub Releases: {link}"
    )
    if release.html_url in base_body and OLDER_NOTICE_MARKER in base_body:
        return base_body
    return f"{notice}\n\n{base_body}"


def uploaded_asset_names(gitee_release: Mapping[str, Any]) -> list[str]:
    """Return uploaded attachment names from a Gitee release payload (excluding source archives)."""
    names: list[str] = []
    for asset in gitee_release.get("assets") or ():
        url = str(asset.get("browser_download_url") or "")
        if "/releases/download/" in url:
            name = str(asset.get("name") or "")
            if name:
                names.append(name)
    return names


def release_metadata_matches(
    existing: Mapping[str, Any],
    *,
    name: str,
    body: str,
    prerelease: bool,
) -> bool:
    return (
        str(existing.get("name") or "") == name
        and normalize_markdown(str(existing.get("body") or "")) == normalize_markdown(body)
        and bool(existing.get("prerelease", False)) == prerelease
    )


def verify_sha256_files(asset_dir: Path) -> None:
    for sha_file in sorted(asset_dir.glob("*.sha256")):
        raw = sha_file.read_text(encoding="utf-8").strip()
        parts = raw.split()
        if len(parts) < 2:
            raise RuntimeError(f"Invalid sha256 file format: {sha_file}")
        expected_hash = parts[0].lower()
        target_name = parts[1].lstrip("*")
        target_path = asset_dir / target_name
        if not target_path.is_file():
            raise RuntimeError(f"Missing target file for {sha_file.name}: {target_path}")
        digest = hashlib.sha256()
        with target_path.open("rb") as fh:
            for chunk in iter(lambda: fh.read(CHUNK_SIZE), b""):
                digest.update(chunk)
        actual_hash = digest.hexdigest().lower()
        if actual_hash != expected_hash:
            raise RuntimeError(
                f"SHA-256 mismatch for {target_name}: expected {expected_hash}, got {actual_hash}"
            )


def prepare_latest_assets(
    release: GitHubRelease,
    *,
    gh_repo: str,
    cache_root: Path,
) -> list[Path]:
    asset_dir = cache_root / release.tag_name
    asset_dir.mkdir(parents=True, exist_ok=True)

    missing_or_mismatched = [
        asset.name
        for asset in release.assets
        if not (asset_dir / asset.name).is_file()
        or (asset_dir / asset.name).stat().st_size != asset.size
    ]
    if missing_or_mismatched:
        click.echo(
            f"Downloading {len(missing_or_mismatched)} asset(s) for {release.tag_name} "
            f"to {asset_dir.as_posix()}..."
        )
        run_cmd(
            [
                "gh",
                "release",
                "download",
                release.tag_name,
                "--repo",
                gh_repo,
                "--dir",
                str(asset_dir),
                "--clobber",
            ]
        )
    else:
        click.echo(
            f"Reusing {len(release.assets)} verified local asset(s) in {asset_dir.as_posix()}"
        )

    paths: list[Path] = []
    for asset in release.assets:
        path = asset_dir / asset.name
        if not path.is_file() or path.stat().st_size != asset.size:
            raise RuntimeError(f"Asset size mismatch or missing: {path}")
        paths.append(path)
    verify_sha256_files(asset_dir)
    return paths


def _safe_int(value: Any, default: int = -1) -> int:
    try:
        return int(value)
    except (TypeError, ValueError):
        return default


class GiteeClient:
    def __init__(self, repo: str, token: str | None) -> None:
        self.repo = repo
        self._token = token
        self._ssl_ctx = ssl.create_default_context()

    def sanitize(self, text: str) -> str:
        if self._token:
            return text.replace(self._token, "***")
        return text

    def _request_json(
        self,
        method: str,
        path: str,
        *,
        query: dict[str, str] | None = None,
        json_body: dict[str, Any] | None = None,
        allow_404: bool = False,
        timeout: int = 60,
    ) -> Any:
        params = dict(query or {})
        payload_bytes: bytes | None = None
        headers = {
            "Accept": "application/json",
            "User-Agent": "conflua-gitee-sync/1.0",
        }
        if json_body is not None:
            body_copy = dict(json_body)
            if self._token:
                body_copy["access_token"] = self._token
            payload_bytes = json.dumps(body_copy).encode("utf-8")
            headers["Content-Type"] = "application/json; charset=utf-8"
        elif self._token:
            params["access_token"] = self._token

        full_path = f"{GITEE_API_PREFIX}{path}"
        if params:
            full_path = f"{full_path}?{urllib.parse.urlencode(params)}"

        last_err: Exception | None = None
        for attempt in range(1, 4):
            conn = http.client.HTTPSConnection(GITEE_HOST, timeout=timeout, context=self._ssl_ctx)
            try:
                conn.request(method, full_path, body=payload_bytes, headers=headers)
                resp = conn.getresponse()
                raw = resp.read()
                text = raw.decode("utf-8", errors="replace")
                if allow_404 and resp.status == 404:
                    return None
                if 200 <= resp.status < 300:
                    return json.loads(text) if text.strip() else None
                if resp.status >= 500 or resp.status == 429:
                    last_err = RuntimeError(
                        f"Gitee API {method} {path} returned HTTP {resp.status}: "
                        f"{self.sanitize(text[:400])}"
                    )
                    time.sleep(attempt * 1.5)
                    continue
                raise RuntimeError(
                    f"Gitee API {method} {path} failed with HTTP {resp.status}: "
                    f"{self.sanitize(text[:600])}"
                )
            except (OSError, http.client.HTTPException) as exc:
                last_err = RuntimeError(
                    f"Gitee API {method} {path} transport error: {self.sanitize(str(exc))}"
                )
                time.sleep(attempt * 1.5)
            finally:
                conn.close()
        assert last_err is not None
        raise last_err

    def list_releases(self) -> dict[str, dict[str, Any]]:
        result: dict[str, dict[str, Any]] = {}
        page = 1
        while True:
            items = self._request_json(
                "GET",
                f"/repos/{self.repo}/releases",
                query={"page": str(page), "per_page": "100"},
            )
            if not items:
                break
            for item in items:
                tag = str(item.get("tag_name") or "")
                if tag:
                    result[tag] = item
            if len(items) < 100:
                break
            page += 1
        return result

    def create_release(
        self,
        *,
        tag_name: str,
        name: str,
        body: str,
        prerelease: bool,
        target_commitish: str,
    ) -> dict[str, Any]:
        return dict(
            self._request_json(
                "POST",
                f"/repos/{self.repo}/releases",
                json_body={
                    "tag_name": tag_name,
                    "name": name,
                    "body": body,
                    "prerelease": prerelease,
                    "target_commitish": target_commitish,
                },
            )
        )

    def update_release(
        self,
        release_id: int,
        *,
        tag_name: str,
        name: str,
        body: str,
        prerelease: bool,
    ) -> dict[str, Any]:
        return dict(
            self._request_json(
                "PATCH",
                f"/repos/{self.repo}/releases/{release_id}",
                json_body={
                    "tag_name": tag_name,
                    "name": name,
                    "body": body,
                    "prerelease": prerelease,
                },
            )
        )

    def list_attach_files(self, release_id: int) -> list[dict[str, Any]]:
        items = self._request_json(
            "GET",
            f"/repos/{self.repo}/releases/{release_id}/attach_files",
            query={"per_page": "100"},
        )
        return list(items or [])

    def delete_attach_file(self, release_id: int, attach_file_id: int) -> None:
        self._request_json(
            "DELETE",
            f"/repos/{self.repo}/releases/{release_id}/attach_files/{attach_file_id}",
        )

    def upload_attach_file(self, release_id: int, file_path: Path) -> dict[str, Any]:
        if not self._token:
            raise RuntimeError("GITEE_TOKEN is required to upload attach files.")

        boundary = f"----ConfluaBoundary{uuid.uuid4().hex}"
        content_type = mimetypes.guess_type(file_path.name)[0] or "application/octet-stream"
        file_size = file_path.stat().st_size

        token_part = (
            f"--{boundary}\r\n"
            f'Content-Disposition: form-data; name="access_token"\r\n\r\n'
            f"{self._token}\r\n"
        ).encode()
        file_header = (
            f"--{boundary}\r\n"
            f'Content-Disposition: form-data; name="file"; filename="{file_path.name}"\r\n'
            f"Content-Type: {content_type}\r\n\r\n"
        ).encode()
        closing = f"\r\n--{boundary}--\r\n".encode()
        total_length = len(token_part) + len(file_header) + file_size + len(closing)

        path = f"{GITEE_API_PREFIX}/repos/{self.repo}/releases/{release_id}/attach_files"
        headers = {
            "Accept": "application/json",
            "User-Agent": "conflua-gitee-sync/1.0",
            "Content-Type": f"multipart/form-data; boundary={boundary}",
            "Content-Length": str(total_length),
        }

        last_err: Exception | None = None
        for attempt in range(1, 4):
            conn = http.client.HTTPSConnection(GITEE_HOST, timeout=300, context=self._ssl_ctx)
            try:
                conn.putrequest("POST", path)
                for key, value in headers.items():
                    conn.putheader(key, value)
                conn.endheaders()
                conn.send(token_part)
                conn.send(file_header)
                with file_path.open("rb") as fh:
                    for chunk in iter(lambda: fh.read(CHUNK_SIZE), b""):
                        conn.send(chunk)
                conn.send(closing)

                resp = conn.getresponse()
                raw = resp.read()
                text = raw.decode("utf-8", errors="replace")
                if 200 <= resp.status < 300:
                    return dict(json.loads(text))
                if resp.status >= 500 or resp.status == 429:
                    last_err = RuntimeError(
                        f"Upload {file_path.name} returned HTTP {resp.status}: "
                        f"{self.sanitize(text[:400])}"
                    )
                    time.sleep(attempt * 2.0)
                    continue
                raise RuntimeError(
                    f"Upload {file_path.name} failed with HTTP {resp.status}: "
                    f"{self.sanitize(text[:600])}"
                )
            except (OSError, http.client.HTTPException) as exc:
                last_err = RuntimeError(
                    f"Upload {file_path.name} transport error: {self.sanitize(str(exc))}"
                )
                time.sleep(attempt * 2.0)
            finally:
                conn.close()
        assert last_err is not None
        raise last_err


def _describe_planned_action(
    rel: GitHubRelease,
    existing: Mapping[str, Any] | None,
    *,
    is_latest: bool,
    clobber: bool,
) -> tuple[str, str]:
    body = build_gitee_body(rel, is_latest=is_latest)
    if existing is None:
        if is_latest:
            return ("CREATE", f"LATEST + upload {len(rel.assets)} asset(s)")
        return ("CREATE", "OLDER (notes + GitHub link)")

    meta_changed = not release_metadata_matches(
        existing,
        name=rel.name,
        body=body,
        prerelease=rel.prerelease,
    )
    current_uploads = uploaded_asset_names(existing)

    if not is_latest:
        if meta_changed and current_uploads:
            return ("UPDATE", f"OLDER (notes + GitHub link, strip {len(current_uploads)} asset(s))")
        if current_uploads:
            return ("STRIP", f"OLDER (strip {len(current_uploads)} asset(s))")
        if meta_changed:
            return ("UPDATE", "OLDER (overwrite title/body)")
        return ("KEEP", "OLDER (up to date)")

    expected_names = sorted(a.name for a in rel.assets)
    current_sorted = sorted(current_uploads)
    if clobber:
        return (
            "SYNC",
            f"LATEST (overwrite metadata={meta_changed}, clobber {len(rel.assets)} asset(s))",
        )
    assets_differ = current_sorted != expected_names
    if meta_changed and assets_differ:
        return ("UPDATE", f"LATEST (overwrite title/body + reconcile {len(rel.assets)} asset(s))")
    if meta_changed:
        return ("UPDATE", "LATEST (overwrite title/body)")
    if assets_differ:
        return (
            "ASSETS",
            f"LATEST (reconcile assets: {len(current_uploads)} -> {len(rel.assets)})",
        )
    return ("KEEP", f"LATEST (up to date, {len(rel.assets)} asset(s))")


def sync_gitee_releases(
    *,
    gh_repo: str,
    gitee_repo: str,
    gitee_remote: str,
    github_remote: str,
    cache_root: Path,
    token: str | None,
    dry_run: bool,
    clobber: bool,
    keep_cache: bool,
    verbose: bool,
    create_delay: float,
    client: GiteeClient | None = None,
) -> int:
    gh_releases = fetch_github_releases(gh_repo)
    if not gh_releases:
        click.echo("No published GitHub releases found.")
        return 0

    latest_tag = gh_releases[-1].tag_name
    api = GiteeClient(gitee_repo, token) if client is None else client
    existing_gitee = api.list_releases()
    apply = not dry_run
    missing_tags = ensure_gitee_tags(
        [r.tag_name for r in gh_releases],
        gitee_remote=gitee_remote,
        github_remote=github_remote,
        apply=apply,
    )

    click.echo(f"GitHub ({gh_repo}) published releases : {len(gh_releases)}")
    click.echo(f"Gitee  ({gitee_repo}) existing releases: {len(existing_gitee)}")
    click.echo(
        f"Latest release (with binaries)        : {latest_tag} ({len(gh_releases[-1].assets)})"
    )
    click.echo(f"Older releases (notes + GitHub link)  : {len(gh_releases) - 1}")
    if missing_tags:
        verb = "Pushed" if apply else "Missing on gitee (will push on --no-dry-run)"
        click.echo(f"{verb} tags ({len(missing_tags)}): {', '.join(missing_tags)}")
    else:
        click.echo("All release tags already exist on gitee.")
    click.echo("-" * 72)

    if dry_run:
        kept = 0
        changed = 0
        for idx, rel in enumerate(gh_releases, start=1):
            is_latest = rel.tag_name == latest_tag
            action, detail = _describe_planned_action(
                rel,
                existing_gitee.get(rel.tag_name),
                is_latest=is_latest,
                clobber=clobber,
            )
            if action == "KEEP":
                kept += 1
                if not verbose:
                    continue
            else:
                changed += 1
            click.echo(
                f"[{idx:02d}/{len(gh_releases):02d}] {action:6s} {rel.tag_name:10s} "
                f"| {rel.name:22s} | {detail}"
            )
        if not verbose and kept:
            click.echo(f"Unchanged releases (KEEP): {kept} (use --verbose to list all)")
        click.echo("-" * 72)
        if changed == 0 and not missing_tags:
            click.echo(
                "Already in sync. Re-run with --no-dry-run --clobber to force asset overwrite."
            )
        else:
            click.echo("Dry run complete. Re-run with --no-dry-run to apply changes.")
        return 0

    if not token:
        click.echo(
            "Error: GITEE_TOKEN is required with --no-dry-run "
            "(set env var or configure .env.release).",
            err=True,
        )
        return 2

    kept = 0
    for idx, rel in enumerate(gh_releases, start=1):
        is_latest = rel.tag_name == latest_tag
        body = build_gitee_body(rel, is_latest=is_latest)
        existing = existing_gitee.get(rel.tag_name)
        created_new = existing is None

        if existing is None:
            click.echo(f"[{idx:02d}/{len(gh_releases):02d}] CREATE {rel.tag_name} ({rel.name})")
            created = api.create_release(
                tag_name=rel.tag_name,
                name=rel.name,
                body=body,
                prerelease=rel.prerelease,
                target_commitish=rel.target_commitish,
            )
            release_id = int(created["id"])
            current_uploads: list[str] = []
        else:
            release_id = int(existing["id"])
            current_uploads = uploaded_asset_names(existing)
            if not release_metadata_matches(
                existing,
                name=rel.name,
                body=body,
                prerelease=rel.prerelease,
            ):
                click.echo(
                    f"[{idx:02d}/{len(gh_releases):02d}] UPDATE {rel.tag_name} (id={release_id})"
                )
                api.update_release(
                    release_id,
                    tag_name=rel.tag_name,
                    name=rel.name,
                    body=body,
                    prerelease=rel.prerelease,
                )
            elif not is_latest and not current_uploads:
                kept += 1
                if verbose:
                    click.echo(
                        f"[{idx:02d}/{len(gh_releases):02d}] "
                        f"KEEP   {rel.tag_name} (id={release_id})"
                    )
                continue
            else:
                click.echo(
                    f"[{idx:02d}/{len(gh_releases):02d}] CHECK  {rel.tag_name} (id={release_id})"
                )

        if not is_latest:
            if current_uploads:
                for item in api.list_attach_files(release_id):
                    file_id = int(item["id"])
                    click.echo(f"    DELETE old attachment {item.get('name')} (id={file_id})")
                    api.delete_attach_file(release_id, file_id)
            if created_new and create_delay > 0:
                time.sleep(create_delay)
            continue

        # Latest release: reconcile attachments against GitHub (supports full clobber overwrite).
        existing_files = api.list_attach_files(release_id)
        expected_sizes = {a.name: a.size for a in rel.assets}
        by_name: dict[str, list[dict[str, Any]]] = {}
        for item in existing_files:
            name = str(item.get("name") or "")
            if name not in expected_sizes:
                file_id = int(item["id"])
                click.echo(f"    DELETE unexpected attachment {name} (id={file_id})")
                api.delete_attach_file(release_id, file_id)
            else:
                by_name.setdefault(name, []).append(item)

        already_valid: set[str] = set()
        for name, items in by_name.items():
            if (
                not clobber
                and len(items) == 1
                and _safe_int(items[0].get("size")) == expected_sizes[name]
            ):
                already_valid.add(name)
                continue
            for item in items:
                file_id = int(item["id"])
                reason = "clobber" if clobber else "stale/duplicate"
                click.echo(f"    DELETE {reason} attachment {name} (id={file_id})")
                api.delete_attach_file(release_id, file_id)

        need_upload = [a for a in rel.assets if a.name not in already_valid]
        if need_upload:
            latest_asset_paths = prepare_latest_assets(
                rel,
                gh_repo=gh_repo,
                cache_root=cache_root,
            )
            for file_path in latest_asset_paths:
                if file_path.name in already_valid:
                    if verbose:
                        click.echo(f"    SKIP   {file_path.name} (already uploaded, size matches)")
                    continue
                size_mb = file_path.stat().st_size / (1024 * 1024)
                click.echo(f"    UPLOAD {file_path.name} ({size_mb:.2f} MB)...")
                api.upload_attach_file(release_id, file_path)
                if create_delay > 0:
                    time.sleep(min(create_delay, 0.25))
        elif verbose:
            click.echo(f"    SKIP   all {len(rel.assets)} latest asset(s) already match")

    if not keep_cache and cache_root.exists():
        shutil.rmtree(cache_root, ignore_errors=True)

    if not verbose and kept:
        click.echo(f"Unchanged releases (KEEP): {kept}")
    click.echo("-" * 72)
    click.echo(
        f"Done! Synced {len(gh_releases)} releases to https://gitee.com/{gitee_repo}/releases"
    )
    return 0


@click.group(help="Release management utilities for Conflua.")
def cli() -> None:
    pass


@cli.group("github", help="GitHub release workflow commands (draft bump and publish).")
def github_group() -> None:
    pass


@github_group.command(
    "draft",
    help=(
        "Generate version via scripts/version_calc.py and commit "
        "'chore(release): bump version to vX.Y.Z' (user pushes manually)."
    ),
)
@click.option(
    "--dry-run/--no-dry-run",
    default=True,
    show_default=True,
    help="Preview derived version, files, commit, and tag without modifying git state.",
)
@click.option(
    "--version",
    "explicit_version",
    default=None,
    help="Explicit MAJOR.MINOR.PATCH version to pass to version_calc.py.",
)
@click.option(
    "--tag/--no-tag",
    "create_tag",
    default=True,
    show_default=True,
    help="Also create local annotated tag vX.Y.Z on the bump commit.",
)
@click.option(
    "--github-remote",
    default=DEFAULT_GITHUB_REMOTE,
    show_default=True,
    help="Git remote name shown in manual push instructions.",
)
@click.option(
    "--gitee-remote",
    default=DEFAULT_GITEE_REMOTE,
    show_default=True,
    help="Gitee remote name shown in manual push instructions.",
)
def github_draft_command(
    *,
    dry_run: bool,
    explicit_version: str | None,
    create_tag: bool,
    github_remote: str,
    gitee_remote: str,
) -> None:
    exit_code = run_github_draft(
        repo_root=REPO_ROOT,
        explicit_version=explicit_version,
        dry_run=dry_run,
        create_tag=create_tag,
        github_remote=github_remote,
        gitee_remote=gitee_remote,
    )
    if exit_code != 0:
        raise SystemExit(exit_code)


@github_group.command(
    "release",
    help="Verify and publish a GitHub Draft Release (--draft=false).",
)
@click.option(
    "--dry-run/--no-dry-run",
    default=True,
    show_default=True,
    help="Preview asset checks and gh release edit command without publishing.",
)
@click.option(
    "--tag",
    default=None,
    help="Release tag vX.Y.Z to publish (default: current __version__ in src/conflua/__init__.py).",
)
@click.option("--title", default=None, help="Optional release title override.")
@click.option("--notes", default=None, help="Optional inline release notes.")
@click.option(
    "--notes-file",
    type=click.Path(path_type=Path),
    default=None,
    help="Optional Markdown file containing release notes.",
)
@click.option(
    "--skip-asset-check",
    is_flag=True,
    default=False,
    help="Publish even if some expected platform/checksum assets are missing.",
)
@click.option("--gh-repo", default=None, help="GitHub owner/repo (default: git remote).")
@click.option(
    "--github-remote",
    default=DEFAULT_GITHUB_REMOTE,
    show_default=True,
    help="Git remote for GitHub.",
)
def github_release_command(
    *,
    dry_run: bool,
    tag: str | None,
    title: str | None,
    notes: str | None,
    notes_file: Path | None,
    skip_asset_check: bool,
    gh_repo: str | None,
    github_remote: str,
) -> None:
    resolved_gh_repo = resolve_repo_slug(gh_repo, github_remote)
    exit_code = run_github_release(
        gh_repo=resolved_gh_repo,
        tag=tag,
        notes=notes,
        notes_file=notes_file,
        title=title,
        dry_run=dry_run,
        skip_asset_check=skip_asset_check,
        repo_root=REPO_ROOT,
    )
    if exit_code != 0:
        raise SystemExit(exit_code)


@cli.command(
    "gitee",
    help="Sync all published GitHub Releases to Gitee (binaries on latest release only).",
)
@click.option(
    "--dry-run/--no-dry-run",
    default=True,
    show_default=True,
    help="Preview planned changes without modifying Gitee.",
)
@click.option(
    "--clobber",
    is_flag=True,
    default=False,
    help="Force delete and re-upload all latest release attachments on Gitee.",
)
@click.option(
    "--keep-cache",
    is_flag=True,
    default=False,
    help="Keep downloaded release assets under cache-root after sync.",
)
@click.option(
    "-v",
    "--verbose",
    is_flag=True,
    default=False,
    help="Also print unchanged KEEP releases and skipped assets.",
)
@click.option("--gh-repo", default=None, help="GitHub owner/repo (default: git remote).")
@click.option("--gitee-repo", default=None, help="Gitee owner/repo (default: git remote).")
@click.option(
    "--gitee-remote",
    default=DEFAULT_GITEE_REMOTE,
    show_default=True,
    help="Git remote for Gitee.",
)
@click.option(
    "--github-remote",
    default=DEFAULT_GITHUB_REMOTE,
    show_default=True,
    help="Git remote for GitHub.",
)
@click.option(
    "--cache-root",
    type=click.Path(path_type=Path),
    default=DEFAULT_CACHE_ROOT,
    show_default=True,
    help="Local asset cache directory.",
)
@click.option(
    "--env-file",
    type=click.Path(path_type=Path),
    default=DEFAULT_ENV_FILE,
    show_default=True,
    help="Fallback dotenv file for GITEE_TOKEN.",
)
@click.option(
    "--token-env",
    default="GITEE_TOKEN",
    show_default=True,
    help="Environment variable name holding the Gitee personal access token.",
)
@click.option(
    "--create-delay",
    type=float,
    default=1.0,
    show_default=True,
    help="Seconds to pause after creating each release for strictly ordered timestamps.",
)
def gitee_command(
    *,
    dry_run: bool,
    clobber: bool,
    keep_cache: bool,
    verbose: bool,
    gh_repo: str | None,
    gitee_repo: str | None,
    gitee_remote: str,
    github_remote: str,
    cache_root: Path,
    env_file: Path,
    token_env: str,
    create_delay: float,
) -> None:
    resolved_gh_repo = resolve_repo_slug(gh_repo, github_remote)
    resolved_gitee_repo = resolve_repo_slug(gitee_repo, gitee_remote)
    token = resolve_token(token_env=token_env, env_file=env_file)
    exit_code = sync_gitee_releases(
        gh_repo=resolved_gh_repo,
        gitee_repo=resolved_gitee_repo,
        gitee_remote=gitee_remote,
        github_remote=github_remote,
        cache_root=cache_root,
        token=token,
        dry_run=dry_run,
        clobber=clobber,
        keep_cache=keep_cache,
        verbose=verbose,
        create_delay=create_delay,
    )
    if exit_code != 0:
        raise SystemExit(exit_code)


if __name__ == "__main__":
    cli()
