from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from datetime import datetime
from typing import Literal, Protocol

from conflua.domain.rooms.models import Channel, ChannelListStatus

type WorktreeContextErrorCode = Literal[
    "worktree_git_unavailable",
    "worktree_repository_root_required",
    "worktree_git_failed",
]
type WorktreeBlockReason = Literal[
    "worktree_dirty",
    "worktree_identity_mismatch",
    "worktree_git_unavailable",
    "worktree_git_failed",
]
type BranchBlockReason = Literal[
    "worktree_branch_missing",
    "worktree_branch_switched",
    "worktree_branch_in_use",
    "worktree_git_unavailable",
    "worktree_git_failed",
]


@dataclass(frozen=True)
class WorktreeRepositoryContext:
    is_git_repo: bool
    is_repository_root: bool
    current_branch: str | None = None
    head_commit: str | None = None
    head_short_commit: str | None = None
    branches: tuple[str, ...] = ()
    error_code: WorktreeContextErrorCode | None = None


@dataclass(frozen=True)
class ResolvedWorktreeBase:
    base_branch: str | None
    base_commit: str


@dataclass(frozen=True)
class WorktreeRemovalState:
    directory_exists: bool
    is_valid_worktree: bool
    is_dirty: bool
    uncommitted_changes_count: int
    current_branch: str | None
    branch_matches_channel: bool
    branch_exists: bool
    branch_checked_out_elsewhere: bool
    unmerged_commit_count: int
    is_branch_merged_or_unchanged: bool
    can_remove_worktree: bool
    worktree_block_reason: WorktreeBlockReason | None
    can_delete_branch: bool
    requires_force_delete_branch: bool
    branch_block_reason: BranchBlockReason | None
    branch_tip: str | None = None


class ChannelRepository(Protocol):
    def lock(self, room_id: str, channel_id: str) -> None: ...
    def lock_many(self, targets: Sequence[tuple[str, str]]) -> None: ...
    def lock_room_channels(self, room_id: str) -> None: ...
    def default_channel_id(self, room_id: str) -> str: ...
    def room_id_for_channel(self, channel_id: str) -> str: ...
    def channel_exists(self, room_id: str, channel_id: str) -> bool: ...
    def find_channel(
        self, room_id: str, channel_id: str, *, workspace_path: str
    ) -> Channel | None: ...
    def channel(self, room_id: str, channel_id: str, *, workspace_path: str) -> Channel: ...
    def working_path(self, room_id: str, channel_id: str, *, workspace_path: str) -> str: ...
    def list_active(
        self,
        room_id: str,
        *,
        workspace_path: str,
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> list[Channel]: ...
    def list_archived(
        self,
        room_id: str,
        *,
        workspace_path: str,
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> list[Channel]: ...
    def count_archived(self, room_id: str, *, keyword: str | None = None) -> int: ...
    def count_by_status(
        self,
        room_id: str,
        *,
        status: ChannelListStatus = "active",
        keyword: str | None = None,
    ) -> int: ...
    def list_by_status(
        self,
        room_id: str,
        *,
        workspace_path: str,
        status: ChannelListStatus = "active",
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> list[Channel]: ...
    def list_active_for_rooms(self, room_workspaces: Mapping[str, str]) -> list[Channel]: ...
    def active_channel_ids(self, room_ids: Sequence[str] | None = None) -> set[tuple[str, str]]: ...
    def active_names(self, room_id: str, *, exclude_channel_id: str | None = None) -> list[str]: ...
    def worktree_paths(self) -> list[str]: ...
    def insert(self, channel: Channel) -> None: ...
    def save(self, channel: Channel) -> None: ...
    def mark_deleted(self, room_id: str, channel_id: str, deleted_at: datetime) -> None: ...
    def mark_room_deleted(self, room_id: str, deleted_at: datetime) -> None: ...


class ChannelQueries(Protocol):
    def channels(
        self,
        room_id: str,
        status: ChannelListStatus = "active",
        *,
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> list[Channel]: ...
    def channels_summary(
        self,
        room_id: str,
        status: ChannelListStatus = "active",
        *,
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> tuple[list[Channel], int]: ...
    def channel(self, room_id: str, channel_id: str) -> Channel: ...
    def resolve_room_id(self, channel_id: str) -> str: ...


class WorktreeDriver(Protocol):
    def inspect(self, source: str) -> str: ...
    def context(self, source: str) -> WorktreeRepositoryContext: ...
    def resolve_base(self, source: str, base_branch: str | None) -> ResolvedWorktreeBase: ...
    def available(self, source: str, path: str, branch: str) -> None: ...
    def create(self, source: str, path: str, branch: str, commit: str) -> None: ...
    def verify(self, source: str, path: str, branch: str, commit: str) -> None: ...
    def preview_removal(
        self,
        source: str,
        path: str,
        *,
        branch: str | None,
        base_branch: str | None,
        base_commit: str | None,
    ) -> WorktreeRemovalState: ...
    def remove_worktree(self, source: str, path: str) -> None: ...
    def delete_branch(
        self,
        source: str,
        branch: str,
        *,
        force: bool,
        safe_verified_tip: str | None = None,
    ) -> None: ...
