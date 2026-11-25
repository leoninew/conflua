from dataclasses import dataclass
from typing import Literal

from pydantic import ConfigDict, Field, field_validator

from conflua.application.dto.rooms import RoomMetadata
from conflua.domain.rooms.models import Member, RoomModel, Session

type SessionStatus = Literal["unavailable", "idle", "active", "error"]


@dataclass(frozen=True)
class SessionInfo:
    id: str
    provider: str
    name: str
    status: SessionStatus
    archived: bool = False
    model: str | None = None
    reasoning_effort: str | None = None
    cwd: str | None = None

    @property
    def usable(self) -> bool:
        return not self.archived and self.status in {"idle", "active"}

    @property
    def unavailable_reason(self) -> str | None:
        if self.archived:
            return "会话已归档；请在 Codex 中恢复并接入共享 daemon 后刷新"
        if self.status == "error":
            return "会话状态异常；请在原 Codex 会话处理后刷新"
        if not self.usable:
            return (
                "未接入当前消息通道，可能未运行或在独立实例中运行；"
                "请使用共享 daemon 打开此会话后刷新"
            )
        return None

    @property
    def unavailable_reason_code(self) -> str | None:
        if self.archived:
            return "session_archived"
        if self.status == "error":
            return "session_error"
        if not self.usable:
            return "session_not_connected"
        return None

    @property
    def presence(self) -> Literal["available", "busy", "offline", "unknown"]:
        if not self.usable:
            return "unknown"
        return "available" if self.status == "idle" else "busy"


class SessionChannel(RoomModel):
    id: str
    name: str


class SessionCandidate(Session):
    archived: bool
    member_id: str | None = None
    joined_channels: list[SessionChannel] = Field(default_factory=list)
    usable: bool
    unavailable_reason: str | None
    unavailable_reason_code: str | None = None


class MemberInterruptResult(RoomModel):
    status: Literal["interrupted", "not_running"]
    turn_id: str | None = None


class ChangedMember(Member):
    metadata: RoomMetadata


class CreatedMember(ChangedMember):
    session: Session


class UpdateMember(RoomModel):
    model_config = ConfigDict(extra="forbid")

    name: str = Field(min_length=1, max_length=80)
    topic_ids: list[str]

    @field_validator("name")
    @classmethod
    def strip_required(cls, value: str) -> str:
        value = value.strip()
        if not value:
            raise ValueError("Field cannot be blank")
        return value


class CreateMember(UpdateMember):
    session_id: str = Field(min_length=1, max_length=128)
    role_id: str | None = Field(default=None, min_length=1)

    @field_validator("session_id")
    @classmethod
    def strip_session_id(cls, value: str) -> str:
        value = value.strip()
        if not value:
            raise ValueError("Session ID cannot be blank")
        return value


class CreateSessionMember(UpdateMember):
    model: str = Field(min_length=1, max_length=200)
    cwd: str | None = Field(default=None, min_length=1, max_length=500)
    topic_ids: list[str] = Field(default_factory=list)
    role_id: str | None = Field(default=None, min_length=1)

    @field_validator("model", "cwd")
    @classmethod
    def strip_optional_text(cls, value: str | None) -> str | None:
        if value is None:
            return None
        value = value.strip()
        if not value:
            raise ValueError("Field cannot be blank")
        return value


class CreatedSessionMember(CreatedMember):
    channel_id: str
    requested_model: str
    provider: str
    model: str | None = None
    cwd: str | None = None
