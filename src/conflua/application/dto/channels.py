from datetime import datetime
from typing import Annotated

from pydantic import AfterValidator, ConfigDict, Field, field_validator

from conflua.application.channels.ports import (
    BranchBlockReason,
    WorktreeBlockReason,
    WorktreeContextErrorCode,
)
from conflua.application.dto.messages import MessagePage
from conflua.application.dto.rooms import RoomMetadata
from conflua.domain.identifiers import TSID_BODY, require_tsid
from conflua.domain.rooms.models import Channel, ChannelStatus, RoomModel
from conflua.domain.rooms.text import NulFreeText


def _strip_channel_name(value: str) -> str:
    value = value.strip()
    if not value:
        raise ValueError("Channel name cannot be blank")
    return value


ChannelName = Annotated[
    NulFreeText, Field(min_length=1, max_length=40), AfterValidator(_strip_channel_name)
]
ChannelId = Annotated[
    str, Field(min_length=13, max_length=13, pattern=f"^{TSID_BODY}$"), AfterValidator(require_tsid)
]


class UpdateChannel(RoomModel):
    model_config = ConfigDict(extra="forbid")

    name: ChannelName
    description: NulFreeText = Field(default="", max_length=300)


class ArchiveChannel(RoomModel):
    model_config = ConfigDict(extra="forbid")

    name: ChannelName | None = None
    close_session: bool = True

    @field_validator("name", mode="before")
    @classmethod
    def _reject_explicit_null_name(cls, value: object) -> object:
        if value is None:
            raise ValueError("Channel name cannot be null")
        return value


class UnarchiveChannel(RoomModel):
    model_config = ConfigDict(extra="forbid")

    name: ChannelName | None = None

    @field_validator("name", mode="before")
    @classmethod
    def _reject_explicit_null_name(cls, value: object) -> object:
        if value is None:
            raise ValueError("Channel name cannot be null")
        return value


class CreateChannel(UpdateChannel):
    channel_id: ChannelId
    use_worktree: bool = False
    worktree_name: NulFreeText | None = None
    base_branch: NulFreeText | None = None


class RoomWorktreeContext(RoomModel):
    is_git_repo: bool
    is_repository_root: bool
    current_branch: str | None = None
    head_commit: str | None = None
    head_short_commit: str | None = None
    branches: list[str] = Field(default_factory=list)
    error_code: WorktreeContextErrorCode | None = None


class WorktreeRemovalPreview(RoomModel):
    channel_id: str
    working_path: str
    branch: str | None = None
    base_branch: str | None = None
    base_commit: str | None = None
    directory_exists: bool
    is_valid_worktree: bool
    is_dirty: bool
    uncommitted_changes_count: int
    current_branch: str | None = None
    branch_matches_channel: bool
    branch_exists: bool
    branch_checked_out_elsewhere: bool
    unmerged_commit_count: int
    is_branch_merged_or_unchanged: bool
    can_remove_worktree: bool
    worktree_block_reason: WorktreeBlockReason | None = None
    can_delete_branch: bool
    requires_force_delete_branch: bool
    branch_block_reason: BranchBlockReason | None = None


class IssuedChannelId(RoomModel):
    channel_id: ChannelId


class ChannelPage(RoomModel):
    channels: list[Channel]
    total: int


class ChannelSnapshot(RoomMetadata, MessagePage):
    channel_id: str
    working_path: str
    status: ChannelStatus = "active"
    archived_at: datetime | None = None


__all__ = [
    "ArchiveChannel",
    "Channel",
    "ChannelPage",
    "ChannelSnapshot",
    "CreateChannel",
    "IssuedChannelId",
    "RoomWorktreeContext",
    "UnarchiveChannel",
    "UpdateChannel",
    "WorktreeRemovalPreview",
]
