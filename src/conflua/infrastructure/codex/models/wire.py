from typing import Any, Literal

from pydantic import BaseModel, ConfigDict, Field
from pydantic.alias_generators import to_camel


class WireModel(BaseModel):
    model_config = ConfigDict(alias_generator=to_camel, populate_by_name=True, strict=True)


class SkillInterface(WireModel):
    display_name: str | None = None
    short_description: str | None = None


class SkillMetadata(WireModel):
    name: str = Field(min_length=1)
    description: str
    path: str = Field(min_length=1)
    scope: Literal["user", "repo", "system", "admin"]
    plugin_id: str | None = None
    enabled: bool
    interface: SkillInterface | None = None
    short_description: str | None = None


class SkillErrorInfo(WireModel):
    path: str
    message: str


class SkillEntry(WireModel):
    cwd: str
    skills: list[SkillMetadata]
    errors: list[SkillErrorInfo]


class SkillsResponse(WireModel):
    data: list[SkillEntry]


class McpTool(WireModel):
    name: str = Field(min_length=1)
    description: str | None = None
    input_schema: Any


class McpServer(WireModel):
    name: str
    auth_status: Literal["unknown", "unsupported", "notLoggedIn", "bearerToken", "oAuth"]
    tools: dict[str, McpTool]
    resources: list[Any]
    resource_templates: list[Any]
    runtime_status: (
        Literal[
            "notStarted",
            "starting",
            "connected",
            "authenticationRequired",
            "failed",
            "cancelled",
            "disabled",
        ]
        | None
    ) = None
    tools_error: str | None = None


class McpPage(WireModel):
    data: list[McpServer]
    next_cursor: str | None


class ReasoningOption(WireModel):
    reasoning_effort: str = Field(min_length=1)


class CodexModel(WireModel):
    id: str = Field(min_length=1)
    model: str = Field(min_length=1)
    display_name: str = Field(min_length=1)
    description: str
    hidden: bool
    default_reasoning_effort: str = Field(min_length=1)
    supported_reasoning_efforts: list[ReasoningOption]


class ModelPage(WireModel):
    data: list[CodexModel]
    next_cursor: str | None = None
