from pydantic import ConfigDict, Field

from conflua.application.dto.rooms import CreateTopic


class TopicTemplateInput(CreateTopic):
    model_config = ConfigDict(extra="forbid", str_strip_whitespace=True)

    is_active: bool = Field(default=True, strict=True)
