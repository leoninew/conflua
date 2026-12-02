from pathlib import Path
from typing import Literal, Self

from pydantic import BaseModel, ConfigDict, Field, SecretStr, field_validator, model_validator
from sqlalchemy.engine import URL, make_url
from sqlalchemy.exc import ArgumentError

from conflua.application.dto.preferences import (
    DEFAULT_ANTIGRAVITY_PERMISSION,
    DEFAULT_CLAUDE_PATH,
    DEFAULT_CLAUDE_PERMISSION,
    DEFAULT_CODEX_PERMISSION,
    DEFAULT_GROK_PATH,
    DEFAULT_GROK_PERMISSION,
    GROK_COMMAND_ARGS,
    AntigravityPermission,
    ClaudePermission,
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
    claude_permission: ClaudePermission = DEFAULT_CLAUDE_PERMISSION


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
    model_config = ConfigDict(frozen=True, extra="forbid", hide_input_in_errors=True)
    backend: Literal["sqlite", "postgresql"] = "sqlite"
    path: Path = Path("data/conflua.db")
    dsn: SecretStr | None = None

    def postgresql_url(self) -> URL:
        if self.backend != "postgresql" or self.dsn is None:
            raise ValueError("PostgreSQL requires database.dsn")
        try:
            url = make_url(self.dsn.get_secret_value())
        except (ArgumentError, ValueError):
            raise ValueError("Invalid PostgreSQL database.dsn") from None
        if url.drivername not in {"postgresql", "postgresql+psycopg"} or not url.database:
            raise ValueError("database.dsn must be a PostgreSQL URL with a database name")
        if url.port is not None and not 0 < url.port < 65536:
            raise ValueError("Invalid port in database.dsn")
        return url.set(drivername="postgresql+psycopg")

    @model_validator(mode="after")
    def validate_backend(self) -> Self:
        if self.backend == "postgresql":
            self.postgresql_url()
        elif self.dsn is not None:
            raise ValueError("database.dsn requires the postgresql backend")
        return self


class DataSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    directory: Path = Path("data")

    @field_validator("directory", mode="before")
    @classmethod
    def validate_directory(cls, value: object) -> object:
        if isinstance(value, str) and not value.strip():
            raise ValueError("data.directory cannot be blank")
        return value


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


class ClaudeSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    command: list[str] = Field(default_factory=lambda: [DEFAULT_CLAUDE_PATH], min_length=1)
    rpc_timeout: float = Field(default=30.0, gt=0, le=300)

    @field_validator("command")
    @classmethod
    def validate_command(cls, value: list[str]) -> list[str]:
        if any(not item.strip() for item in value):
            raise ValueError("Claude command arguments cannot be blank")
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
    model_config = ConfigDict(frozen=True, extra="forbid", hide_input_in_errors=True)
    profile: str
    server: ServerSettings
    static: StaticSettings
    database: DatabaseSettings
    data: DataSettings = Field(default_factory=DataSettings)
    codex: CodexSettings
    antigravity: AntigravitySettings = Field(default_factory=AntigravitySettings)
    grok: GrokSettings = Field(default_factory=GrokSettings)
    claude: ClaudeSettings = Field(default_factory=ClaudeSettings)
    session: SessionSettings = Field(default_factory=SessionSettings)
    logging: LoggingSettings
    preferences: PreferencesSettings = Field(default_factory=PreferencesSettings)
