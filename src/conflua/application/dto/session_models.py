from pydantic import ConfigDict, Field, field_validator

from conflua.domain.rooms.models import RoomModel


class SessionModelOption(RoomModel):
    id: str
    model: str
    display_name: str
    description: str
    default_reasoning_effort: str | None = None
    supported_reasoning_efforts: list[str] = Field(default_factory=list)


class SessionModelCatalog(RoomModel):
    session_id: str
    provider: str
    current_model: str | None
    current_reasoning_effort: str | None = None
    models: list[SessionModelOption]


class UpdateSessionModel(RoomModel):
    model_config = ConfigDict(extra="forbid")

    session_id: str = Field(min_length=1, max_length=128)
    model: str = Field(min_length=1, max_length=256)
    reasoning_effort: str | None = Field(default=None, max_length=64)

    @field_validator("session_id", "model")
    @classmethod
    def strip_required(cls, value: str) -> str:
        value = value.strip()
        if not value:
            raise ValueError("Field cannot be blank")
        return value

    @field_validator("reasoning_effort")
    @classmethod
    def strip_optional_effort(cls, value: str | None) -> str | None:
        if value is None:
            return None
        value = value.strip()
        if not value:
            raise ValueError("Reasoning effort cannot be blank")
        return value
