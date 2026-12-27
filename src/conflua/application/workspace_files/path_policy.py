from __future__ import annotations

import os
import re
from pathlib import Path, PurePosixPath

from conflua.application.workspace_files.errors import WorkspaceFilesError
from conflua.application.workspace_files.models import WorkspaceLineEnding

DEFAULT_FILE_MAX_BYTES = 2 * 1024 * 1024
DEFAULT_RAW_IMAGE_MAX_BYTES = 10 * 1024 * 1024
DEFAULT_TREE_LIMIT = 500
MAX_TREE_LIMIT = 2000
DEFAULT_SEARCH_LIMIT = 100
MAX_SEARCH_LIMIT = 500
DEFAULT_SEARCH_TIMEOUT_SECONDS = 2.0
DEFAULT_SEARCH_MAX_NODES = 20_000
DEFAULT_GIT_TIMEOUT_SECONDS = 5.0
DEFAULT_GIT_MAX_FILES = 2000
DEFAULT_UNIFIED_DIFF_MAX_CHARS = 512 * 1024
BINARY_SNIFF_BYTES = 8192

IGNORED_DIR_NAMES: frozenset[str] = frozenset(
    {
        ".git",
        "node_modules",
        ".venv",
        "target",
        "dist",
        "__pycache__",
        ".mypy_cache",
        ".pytest_cache",
        ".ruff_cache",
    }
)

_WINDOWS_DRIVE_PREFIX = re.compile(r"^[A-Za-z]:")

_FILENAME_LANGUAGE_MAP: dict[str, str] = {
    "dockerfile": "dockerfile",
    "makefile": "makefile",
    "gnumakefile": "makefile",
    "cmakelists.txt": "cmake",
    "gemfile": "ruby",
    "rakefile": "ruby",
    "justfile": "makefile",
    ".gitignore": "ignore",
    ".gitattributes": "ignore",
    ".editorconfig": "ini",
    ".env": "dotenv",
}

_EXTENSION_LANGUAGE_MAP: dict[str, str] = {
    ".py": "python",
    ".pyi": "python",
    ".ts": "typescript",
    ".mts": "typescript",
    ".cts": "typescript",
    ".tsx": "typescript",
    ".js": "javascript",
    ".mjs": "javascript",
    ".cjs": "javascript",
    ".jsx": "javascript",
    ".vue": "html",
    ".html": "html",
    ".htm": "html",
    ".svg": "xml",
    ".xml": "xml",
    ".css": "css",
    ".scss": "scss",
    ".sass": "scss",
    ".less": "less",
    ".json": "json",
    ".jsonc": "json",
    ".json5": "json",
    ".md": "markdown",
    ".mdx": "markdown",
    ".markdown": "markdown",
    ".yaml": "yaml",
    ".yml": "yaml",
    ".toml": "toml",
    ".ini": "ini",
    ".cfg": "ini",
    ".conf": "ini",
    ".env": "dotenv",
    ".sh": "shell",
    ".bash": "shell",
    ".zsh": "shell",
    ".ps1": "powershell",
    ".psm1": "powershell",
    ".bat": "bat",
    ".cmd": "bat",
    ".sql": "sql",
    ".go": "go",
    ".rs": "rust",
    ".java": "java",
    ".kt": "kotlin",
    ".kts": "kotlin",
    ".cs": "csharp",
    ".fs": "fsharp",
    ".c": "c",
    ".h": "c",
    ".cc": "cpp",
    ".cpp": "cpp",
    ".cxx": "cpp",
    ".hpp": "cpp",
    ".hh": "cpp",
    ".rb": "ruby",
    ".php": "php",
    ".swift": "swift",
    ".lua": "lua",
    ".r": "r",
    ".diff": "diff",
    ".patch": "diff",
    ".graphql": "graphql",
    ".gql": "graphql",
    ".proto": "protobuf",
    ".dockerfile": "dockerfile",
    ".csv": "plaintext",
    ".log": "plaintext",
    ".txt": "plaintext",
}


RAW_IMAGE_MEDIA_TYPES: dict[str, str] = {
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".jpeg": "image/jpeg",
    ".gif": "image/gif",
    ".webp": "image/webp",
    ".svg": "image/svg+xml",
    ".ico": "image/x-icon",
    ".bmp": "image/bmp",
    ".avif": "image/avif",
}

DELIVERY_RASTER_IMAGE_MEDIA_TYPES: dict[str, str] = {
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".jpeg": "image/jpeg",
    ".webp": "image/webp",
    ".gif": "image/gif",
}


def raw_image_media_type(relative_path: str) -> str | None:
    """Return the whitelisted MIME type for a workspace raw image, or None if unsupported."""
    suffix = PurePosixPath(relative_path).suffix.casefold()
    return RAW_IMAGE_MEDIA_TYPES.get(suffix)


def delivery_raster_image_media_type(relative_path: str) -> str | None:
    """Return the whitelisted MIME type for a local multimodal raster image, or None."""
    suffix = PurePosixPath(relative_path).suffix.casefold()
    return DELIVERY_RASTER_IMAGE_MEDIA_TYPES.get(suffix)


def is_ignored_dir_name(name: str) -> bool:
    return name.casefold() in IGNORED_DIR_NAMES


def _contains_git_metadata_segment(parts: tuple[str, ...]) -> bool:
    return any(part.casefold() == ".git" for part in parts)


def normalize_relative_path(raw: str, *, allow_empty: bool = True) -> str:
    """Validate and normalize a client-supplied relative POSIX path."""
    if "\x00" in raw or any(ord(ch) < 32 for ch in raw):
        raise WorkspaceFilesError(
            "Invalid path characters",
            code="workspace_path_invalid",
            status_code=422,
        )

    replaced = raw.strip().replace("\\", "/")
    if not replaced:
        if allow_empty:
            return ""
        raise WorkspaceFilesError(
            "File path is required",
            code="workspace_path_invalid",
            status_code=422,
        )

    if replaced.startswith("/") or _WINDOWS_DRIVE_PREFIX.match(replaced):
        raise WorkspaceFilesError(
            "Absolute paths are not allowed",
            code="workspace_path_invalid",
            status_code=422,
        )

    segments: list[str] = []
    for segment in replaced.split("/"):
        if not segment or segment == ".":
            continue
        if segment == "..":
            raise WorkspaceFilesError(
                "Parent directory traversal is not allowed",
                code="workspace_path_invalid",
                status_code=422,
            )
        if segment.casefold() == ".git":
            raise WorkspaceFilesError(
                "Access to .git metadata is forbidden",
                code="workspace_path_forbidden",
                status_code=403,
            )
        segments.append(segment)

    if not segments:
        if allow_empty:
            return ""
        raise WorkspaceFilesError(
            "File path is required",
            code="workspace_path_invalid",
            status_code=422,
        )

    return "/".join(segments)


def _comparable_path(path: Path) -> Path:
    return Path(os.path.normcase(str(path)))


def is_within_root(target_resolved: Path, root_resolved: Path) -> bool:
    """Return True iff target_resolved is equal to or inside root_resolved."""
    return _comparable_path(target_resolved).is_relative_to(_comparable_path(root_resolved))


def resolve_sandboxed_path(
    root_path: str | Path,
    relative_path: str,
    *,
    allow_empty: bool = True,
    allow_missing: bool = False,
) -> tuple[Path, Path, str]:
    """Resolve relative_path inside root_path, blocking traversal, escapes, and .git access."""
    normalized = normalize_relative_path(relative_path, allow_empty=allow_empty)

    root_dir = Path(root_path)
    try:
        if not root_dir.exists() or not root_dir.is_dir():
            raise WorkspaceFilesError(
                "Workspace root directory is unavailable",
                code="workspace_root_unavailable",
                status_code=404,
            )
        root_resolved = root_dir.resolve(strict=True)
    except PermissionError as exc:
        raise WorkspaceFilesError(
            "Workspace root permission denied",
            code="workspace_permission_denied",
            status_code=403,
        ) from exc
    except OSError as exc:
        raise WorkspaceFilesError(
            "Workspace root directory is unavailable",
            code="workspace_root_unavailable",
            status_code=404,
        ) from exc

    candidate = root_resolved if not normalized else root_resolved / PurePosixPath(normalized)
    try:
        target_resolved = candidate.resolve(strict=False)
    except PermissionError as exc:
        raise WorkspaceFilesError(
            "Path permission denied",
            code="workspace_permission_denied",
            status_code=403,
        ) from exc
    except OSError as exc:
        raise WorkspaceFilesError(
            "Invalid path",
            code="workspace_path_invalid",
            status_code=422,
        ) from exc

    if not is_within_root(target_resolved, root_resolved):
        raise WorkspaceFilesError(
            "Path escapes workspace root",
            code="workspace_path_forbidden",
            status_code=403,
        )

    rel_resolved = _comparable_path(target_resolved).relative_to(_comparable_path(root_resolved))
    if _contains_git_metadata_segment(rel_resolved.parts):
        raise WorkspaceFilesError(
            "Access to .git metadata is forbidden",
            code="workspace_path_forbidden",
            status_code=403,
        )

    if not allow_missing:
        try:
            exists = target_resolved.exists()
        except PermissionError as exc:
            raise WorkspaceFilesError(
                "Path permission denied",
                code="workspace_permission_denied",
                status_code=403,
            ) from exc
        except OSError as exc:
            raise WorkspaceFilesError(
                "Path cannot be accessed",
                code="workspace_io_error",
                status_code=422,
            ) from exc
        if not exists:
            raise WorkspaceFilesError(
                "Path not found",
                code="workspace_file_not_found",
                status_code=404,
            )

    return root_resolved, target_resolved, normalized


def _trim_incomplete_utf8_tail(data: bytes) -> bytes:
    """Trim a trailing split UTF-8 sequence when inspecting a truncated prefix."""
    tail_len = min(len(data), 3)
    for drop in range(1, tail_len + 1):
        lead = data[-drop]
        if (lead & 0xC0) == 0x80:
            continue
        if (lead & 0xE0) == 0xC0 and drop < 2:
            return data[:-drop]
        if (lead & 0xF0) == 0xE0 and drop < 3:
            return data[:-drop]
        if (lead & 0xF8) == 0xF0 and drop < 4:
            return data[:-drop]
        break
    return data


def detect_binary(data: bytes, *, is_prefix: bool = False) -> bool:
    """Detect NUL bytes or non-UTF-8 binary content."""
    check_bytes = data[:BINARY_SNIFF_BYTES] if is_prefix else data
    if b"\x00" in check_bytes:
        return True
    if is_prefix:
        check_bytes = _trim_incomplete_utf8_tail(check_bytes)
    try:
        check_bytes.decode("utf-8")
    except UnicodeDecodeError:
        return True
    return False


def detect_line_ending(content: str) -> WorkspaceLineEnding:
    """Infer the dominant line ending convention of text content."""
    crlf = content.count("\r\n")
    without_crlf = content.replace("\r\n", "") if crlf else content
    lf = without_crlf.count("\n")
    cr = without_crlf.count("\r")
    kinds = sum(1 for count in (crlf, lf, cr) if count > 0)
    if kinds == 0:
        return "none"
    if kinds > 1:
        return "mixed"
    if crlf:
        return "crlf"
    if lf:
        return "lf"
    return "cr"


def infer_language_hint(relative_path: str) -> str:
    """Infer a Monaco-compatible language identifier from a relative path."""
    name = PurePosixPath(relative_path).name
    lower_name = name.casefold()
    if lower_name in _FILENAME_LANGUAGE_MAP:
        return _FILENAME_LANGUAGE_MAP[lower_name]
    if lower_name.startswith(".env."):
        return "dotenv"
    suffix = PurePosixPath(lower_name).suffix
    return _EXTENSION_LANGUAGE_MAP.get(suffix, "plaintext")
