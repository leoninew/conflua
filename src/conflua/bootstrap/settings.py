from pathlib import Path

from pydantic import BaseModel, ConfigDict, Field, field_validator

from conflua.application.dto.preferences import (
    DEFAULT_ANTIGRAVITY_PERMISSION,
    DEFAULT_CODEX_PERMISSION,
    DEFAULT_GROK_PATH,
    DEFAULT_GROK_PERMISSION,
    GROK_COMMAND_ARGS,
    AntigravityPermission,
    CodexPermission,
    GrokPermission,
    LanguagePreference,
    ThemePreference,
)
from conflua.domain.rooms.names import DEFAULT_SESSION_NAME_MAX_LENGTH


class PreferencesSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    language: LanguagePreference = "system"
    theme: ThemePreference = "system"
    codex_permission: CodexPermission = DEFAULT_CODEX_PERMISSION
    antigravity_permission: AntigravityPermission = DEFAULT_ANTIGRAVITY_PERMISSION
    grok_permission: GrokPermission = DEFAULT_GROK_PERMISSION


class RequestLogMessages(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")

    begin: str
    body: str
    end: str
    failed: str


class ResponseLogMessages(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    body: str


class StaticSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    directory: Path


class DatabaseSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    path: Path


class CodexSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    command: list[str] = Field(min_length=1)
    rpc_timeout: float = Field(gt=0, le=300)
    queue_concurrency: int = Field(default=4, ge=1, le=32)

    @field_validator("command")
    @classmethod
    def validate_command(cls, value: list[str]) -> list[str]:
        if any(not item.strip() for item in value):
            raise ValueError("Codex command arguments cannot be blank")
        return value


class AntigravitySettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    command: list[str] = Field(default_factory=lambda: ["agy", "acp", "--stdio"], min_length=1)
    rpc_timeout: float = Field(default=30.0, gt=0, le=300)

    @field_validator("command")
    @classmethod
    def validate_command(cls, value: list[str]) -> list[str]:
        if any(not item.strip() for item in value):
            raise ValueError("Antigravity command arguments cannot be blank")
        return value


class GrokSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    command: list[str] = Field(
        default_factory=lambda: [DEFAULT_GROK_PATH, *GROK_COMMAND_ARGS], min_length=1
    )
    rpc_timeout: float = Field(default=30.0, gt=0, le=300)

    @field_validator("command")
    @classmethod
    def validate_command(cls, value: list[str]) -> list[str]:
        if any(not item.strip() for item in value):
            raise ValueError("Grok command arguments cannot be blank")
        return value


class BodyLoggingSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    limit: int = Field(ge=0)


class SessionSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    name_max_length: int = Field(default=DEFAULT_SESSION_NAME_MAX_LENGTH, ge=1, le=500)


class ServerSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    host: str = Field(min_length=1)
    port: int = Field(ge=0, le=65535)
    reload: bool
    reload_paths: list[str] = Field(min_length=1)

    @field_validator("reload_paths")
    @classmethod
    def validate_reload_paths(cls, value: list[str]) -> list[str]:
        if any(not path.strip() for path in value):
            raise ValueError("Reload paths cannot be blank")
        return value


class LoggingSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    body: BodyLoggingSettings
    request: RequestLogMessages
    response: ResponseLogMessages


class Settings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    profile: str
    server: ServerSettings
    static: StaticSettings
    database: DatabaseSettings
    codex: CodexSettings
    antigravity: AntigravitySettings = Field(default_factory=AntigravitySettings)
    grok: GrokSettings = Field(default_factory=GrokSettings)
    session: SessionSettings = Field(default_factory=SessionSettings)
    logging: LoggingSettings
    preferences: PreferencesSettings = Field(default_factory=PreferencesSettings)
