from collections.abc import Sequence

from pydantic import ConfigDict, Field, field_validator

from conflua.domain.rooms.models import RoomModel
from conflua.domain.rooms.text import NulFreeText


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
    current_model_display_name: str | None = None
    current_reasoning_effort: str | None = None
    current_model_reasoning_efforts: list[str] = Field(default_factory=list)
    models: list[SessionModelOption]


def filter_allowed_models(
    options: Sequence[SessionModelOption], allowed: Sequence[str]
) -> list[SessionModelOption]:
    if not allowed:
        return list(options)
    options_by_model = {option.model: option for option in options}
    return [options_by_model[model] for model in allowed if model in options_by_model]


def apply_allowed_models_to_catalog(
    catalog: SessionModelCatalog, allowed: Sequence[str]
) -> SessionModelCatalog:
    current_option = next(
        (option for option in catalog.models if option.model == catalog.current_model), None
    )
    return catalog.model_copy(
        update={
            "current_model_display_name": (
                current_option.display_name
                if current_option
                else catalog.current_model_display_name
            ),
            "current_model_reasoning_efforts": list(
                current_option.supported_reasoning_efforts
                if current_option
                else catalog.current_model_reasoning_efforts
            ),
            "models": filter_allowed_models(catalog.models, allowed),
        }
    )


class UpdateSessionModel(RoomModel):
    model_config = ConfigDict(extra="forbid")

    session_id: NulFreeText = Field(min_length=1, max_length=128)
    model: NulFreeText = Field(min_length=1, max_length=256)
    reasoning_effort: NulFreeText | None = Field(default=None, max_length=64)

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
