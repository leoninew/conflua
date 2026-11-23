from pydantic import ConfigDict

from conflua.application.dto.rooms import CreateTopic


class TopicTemplateInput(CreateTopic):
    model_config = ConfigDict(extra="forbid", str_strip_whitespace=True)
