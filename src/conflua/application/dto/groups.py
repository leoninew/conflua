from pydantic import ConfigDict, Field, field_validator

from conflua.domain.rooms.models import Member, RoomModel
from conflua.domain.rooms.text import NulFreeText


class GroupParentInput(RoomModel):
    model_config = ConfigDict(extra="forbid")

    parent_group_id: NulFreeText | None = Field(default=None, min_length=1, max_length=128)


class CreateMemberGroup(GroupParentInput):
    name: NulFreeText = Field(min_length=1, max_length=80)

    @field_validator("name")
    @classmethod
    def strip_name(cls, value: str) -> str:
        value = value.strip()
        if not value:
            raise ValueError("Group name cannot be blank")
        return value


class UpdateMemberGroup(GroupParentInput):
    name: NulFreeText | None = Field(default=None, min_length=1, max_length=80)

    @field_validator("name")
    @classmethod
    def strip_name(cls, value: str | None) -> str:
        if value is None:
            raise ValueError("Group name cannot be null")
        return CreateMemberGroup.strip_name(value)


class MemberGroupNode(RoomModel):
    model_config = ConfigDict(from_attributes=True)

    id: str
    name: str
    parent_group_id: str | None


class MemberTree(RoomModel):
    groups: list[MemberGroupNode]
    members: list[Member]
