from dataclasses import dataclass
from typing import Annotated, Literal

from pydantic import ConfigDict, Field, field_validator

from conflua.application.dto.rooms import RoomMetadata
from conflua.application.dto.rooms import SessionChannel as SessionChannel
from conflua.domain.rooms.models import AgentRuntime, Member, RoomModel, Session
from conflua.domain.rooms.names import validate_member_name
from conflua.domain.rooms.text import NulFreeText

type SessionStatus = Literal["unavailable", "offline", "idle", "active", "error"]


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
    runtime: AgentRuntime = "codex"

    @property
    def can_rename(self) -> bool:
        return self.runtime == "codex"

    @property
    def usable(self) -> bool:
        return not self.archived and self.status in {"idle", "active", "offline"}

    @property
    def unavailable_reason(self) -> str | None:
        if self.archived:
            return "会话已归档；请在原会话客户端恢复后刷新"
        if self.status == "error":
            return "会话状态异常；请检查原会话后刷新"
        if not self.usable:
            return (
                "未接入当前消息通道，可能未运行或在独立实例中运行；"
                "请使用共享 daemon 打开此会话后刷新"
                if self.runtime == "codex"
                else "托管会话当前不可用，请检查 Antigravity CLI 配置后刷新"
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
        if self.status == "offline":
            return "offline"
        return "available" if self.status == "idle" else "busy"


class SessionBinding(RoomModel):
    room_id: str
    channel_id: str
    member_id: str
    member_name: str


class ClosedSession(RoomModel):
    session_id: str
    status: Literal["closed", "not_found"]


class CreatedSession(RoomModel):
    id: str
    provider: str
    runtime: AgentRuntime = "codex"
    name: str
    status: SessionStatus
    archived: bool = False
    model: str | None = None
    reasoning_effort: str | None = None
    cwd: str | None = None
    requested_model: str
    usable: bool | None = None
    can_rename: bool = Field(default_factory=lambda data: data["runtime"] == "codex")


class SessionSnapshot(RoomModel):
    id: str
    provider: str
    runtime: AgentRuntime = "codex"
    name: str
    status: SessionStatus
    archived: bool
    model: str | None = None
    reasoning_effort: str | None = None
    cwd: str | None
    usable: bool
    can_rename: bool = Field(default_factory=lambda data: data["runtime"] == "codex")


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
    channel_id: str | None = None
    metadata: RoomMetadata


class MemberRemovalResult(ChangedMember):
    session_close: ClosedSession | None = None


class RemoveMemberRequest(RoomModel):
    model_config = ConfigDict(extra="forbid")

    close_session: bool = True
    expected_session_id: NulFreeText | None = Field(default=None, max_length=128)

    @field_validator("expected_session_id")
    @classmethod
    def strip_expected_session_id(cls, value: str | None) -> str | None:
        if value is None:
            return None
        value = value.strip()
        if not value:
            raise ValueError("Session ID cannot be blank")
        return value


class MemberGroupInput(RoomModel):
    model_config = ConfigDict(extra="forbid")

    group_id: NulFreeText | None = Field(default=None, min_length=1, max_length=128)


class CreateMember(MemberGroupInput):
    name: str = Field(min_length=1, max_length=80)

    @field_validator("name", mode="before")
    @classmethod
    def validate_name(cls, value: object) -> object:
        return validate_member_name(value) if isinstance(value, str) else value


class UpdateMember(MemberGroupInput):
    name: str | None = Field(default=None, min_length=1, max_length=80)
    session_name: NulFreeText | None = None
    target_channel_id: NulFreeText | None = Field(default=None, min_length=1, max_length=128)

    @field_validator("name", mode="before")
    @classmethod
    def validate_name(cls, value: object) -> object:
        if value is None:
            raise ValueError("Member name cannot be null")
        return CreateMember.validate_name(value)

    @field_validator("target_channel_id")
    @classmethod
    def strip_target_channel_id(cls, value: str | None) -> str | None:
        if value is None:
            return None
        value = value.strip()
        if not value:
            raise ValueError("Target channel ID cannot be blank")
        return value


class RenameSessionRequest(RoomModel):
    model_config = ConfigDict(extra="forbid")

    name: NulFreeText


class ExistingMemberSession(RoomModel):
    model_config = ConfigDict(extra="forbid")

    kind: Literal["existing"]
    id: NulFreeText = Field(min_length=1, max_length=128)
    runtime: AgentRuntime = "codex"

    @field_validator("id")
    @classmethod
    def strip_id(cls, value: str) -> str:
        value = value.strip()
        if not value:
            raise ValueError("Session ID cannot be blank")
        return value


class NewMemberSession(RoomModel):
    model_config = ConfigDict(extra="forbid")

    kind: Literal["new"]
    model: NulFreeText = Field(min_length=1, max_length=200)
    runtime: AgentRuntime = "codex"
    reasoning_effort: NulFreeText | None = Field(default=None, max_length=64)

    @field_validator("model")
    @classmethod
    def strip_model(cls, value: str) -> str:
        value = value.strip()
        if not value:
            raise ValueError("Model cannot be blank")
        return value

    @field_validator("reasoning_effort")
    @classmethod
    def strip_reasoning_effort(cls, value: str | None) -> str | None:
        if value is None:
            return None
        value = value.strip()
        if not value:
            raise ValueError("Reasoning effort cannot be blank")
        return value


class AddMember(CreateMember):
    model_config = ConfigDict(extra="forbid")

    session: Annotated[
        ExistingMemberSession | NewMemberSession,
        Field(discriminator="kind"),
    ]


class BindMember(RoomModel):
    model_config = ConfigDict(extra="forbid")

    session_id: NulFreeText = Field(min_length=1, max_length=128)
    runtime: AgentRuntime = "codex"

    @field_validator("session_id")
    @classmethod
    def strip_session_id(cls, value: str) -> str:
        value = value.strip()
        if not value:
            raise ValueError("Session ID cannot be blank")
        return value


class CreateSessionRequest(RoomModel):
    model_config = ConfigDict(extra="forbid")

    model: NulFreeText = Field(min_length=1, max_length=200)
    cwd: NulFreeText = Field(min_length=1, max_length=500)
    runtime: AgentRuntime = "codex"
    reasoning_effort: NulFreeText | None = Field(default=None, max_length=64)

    @field_validator("model", "cwd", "reasoning_effort")
    @classmethod
    def strip_optional_text(cls, value: str | None) -> str | None:
        if value is None:
            return None
        value = value.strip()
        if not value:
            raise ValueError("Field cannot be blank")
        return value
