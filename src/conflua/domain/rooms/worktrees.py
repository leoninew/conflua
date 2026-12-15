import re
from collections.abc import Iterator
from datetime import UTC, datetime
from pathlib import PurePosixPath, PureWindowsPath

from conflua.domain.rooms.errors import RoomInputError
from conflua.domain.rooms.rules import normalize_workspace_path

WORKTREE_NAME_MAX_LENGTH = 48
_WORKTREE_NAME_PATTERN = re.compile(r"^[a-z0-9](?:[a-z0-9_-]{0,46}[a-z0-9])?$")
_ASCII_TOKEN_PATTERN = re.compile(r"[a-z0-9]+")
_FALLBACK_SUFFIX_PATTERN = re.compile(r"^(wt-[0-9]{4})-1$")
_BRANCH_FORBIDDEN_CHARS = re.compile(r"[\x00-\x1f\x7f ~^:?*\[\\]")
_WINDOWS_RESERVED_NAMES = frozenset(
    {
        "con",
        "prn",
        "aux",
        "nul",
        *(f"com{i}" for i in range(1, 10)),
        *(f"lpt{i}" for i in range(1, 10)),
    }
)


def normalize_worktree_name(value: str) -> str:
    normalized = value.strip().lower()
    if normalized in _WINDOWS_RESERVED_NAMES:
        raise RoomInputError(
            "Worktree 短名不能使用 Windows 保留设备名（如 CON、NUL、AUX、PRN）",
            code="worktree_name_invalid",
        )
    if (
        not normalized
        or len(normalized) > WORKTREE_NAME_MAX_LENGTH
        or not _WORKTREE_NAME_PATTERN.fullmatch(normalized)
    ):
        raise RoomInputError(
            "Worktree 短名仅支持 1–48 位英文字母、数字、连字符和下划线，且须以字母或数字开头和结尾",
            code="worktree_name_invalid",
        )
    return normalized


def _normalize_git_ref_name(value: str, *, message: str, code: str) -> str:
    ref = value.strip()
    if (
        not ref
        or ref == "@"
        or ref.startswith(("/", ".", "-"))
        or ref.endswith(("/", "."))
        or "//" in ref
        or ".." in ref
        or "@{" in ref
        or _BRANCH_FORBIDDEN_CHARS.search(ref) is not None
        or any(char.isspace() for char in ref)
    ):
        raise RoomInputError(message, code=code)
    for component in ref.split("/"):
        if not component or component.startswith(".") or component.endswith((".", ".lock")):
            raise RoomInputError(message, code=code)
    return ref


def normalize_worktree_branch_name(value: str) -> str:
    return _normalize_git_ref_name(
        value,
        message="Worktree 分支名不符合 Git 分支命名规范",
        code="worktree_branch_invalid",
    )


def normalize_worktree_base_branch(value: str) -> str:
    return _normalize_git_ref_name(
        value,
        message="基准分支或引用不符合 Git 命名规范",
        code="worktree_base_branch_invalid",
    )


def derive_worktree_slug(channel_name: str, *, now: datetime | None = None) -> str:
    tokens = _ASCII_TOKEN_PATTERN.findall(channel_name.lower())
    joined = "-".join(tokens)[:WORKTREE_NAME_MAX_LENGTH].rstrip("-_")
    if (
        joined
        and joined not in _WINDOWS_RESERVED_NAMES
        and _WORKTREE_NAME_PATTERN.fullmatch(joined)
    ):
        return joined
    timestamp = now or datetime.now(UTC)
    return f"wt-{timestamp.strftime('%m%d')}-1"


def candidate_worktree_slugs(base_slug: str, *, max_attempts: int = 99) -> Iterator[str]:
    yield base_slug
    fallback_match = _FALLBACK_SUFFIX_PATTERN.fullmatch(base_slug)
    prefix = fallback_match.group(1) if fallback_match else base_slug
    for index in range(2, max_attempts + 1):
        suffix = f"-{index}"
        head = prefix[: WORKTREE_NAME_MAX_LENGTH - len(suffix)].rstrip("-_")
        if not head:
            head = "wt"
        yield f"{head}{suffix}"


def sibling_worktree_path(source_workspace_path: str, slug: str) -> str:
    normalized_source = normalize_workspace_path(source_workspace_path)
    windows_path = PureWindowsPath(normalized_source)
    parsed: PureWindowsPath | PurePosixPath = (
        windows_path if windows_path.drive else PurePosixPath(normalized_source)
    )
    parent = parsed.parent
    repo_name = parsed.name
    if not repo_name or parent == parsed:
        raise RoomInputError(
            "仓库位于根目录，无法在同级目录创建 worktree",
            code="worktree_parent_required",
        )
    return normalize_workspace_path(str(parent / f"{repo_name}-{slug}"))


def worktree_branch_name(slug: str) -> str:
    return f"conflua/{slug}"
