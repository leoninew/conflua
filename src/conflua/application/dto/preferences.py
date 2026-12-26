from collections.abc import Sequence
from typing import Annotated, Literal, Self
from urllib.parse import urlsplit

from pydantic import AfterValidator, BaseModel, ConfigDict, Field, field_validator, model_validator

type LanguagePreference = Literal["system", "zh-CN", "en"]
type ResolvedLanguage = Literal["zh-CN", "en"]
type ThemePreference = Literal["system", "light", "dark"]
type ExternalEditorPreference = Literal["auto", "vscode", "cursor", "windsurf", "custom"]
type CodexPermission = Literal["full-access", "workspace-write", "read-only"]
type AntigravityPermission = Literal["full-access", "sandbox-auto", "accept-edits", "plan"]
type GrokPermission = Literal["default", "full-access"]
type ClaudePermission = Literal["full-access", "accept-edits", "default"]

DEFAULT_CODEX_PATH = "codex"
DEFAULT_CODEX_PERMISSION: CodexPermission = "full-access"
CODEX_COMMAND_ARGS = ("app-server", "proxy")
DEFAULT_ANTIGRAVITY_PATH = "agy"
DEFAULT_ANTIGRAVITY_PERMISSION: AntigravityPermission = "full-access"
ANTIGRAVITY_COMMAND_ARGS = ("acp", "--stdio")
DEFAULT_GROK_PATH = "grok"
DEFAULT_GROK_PERMISSION: GrokPermission = "full-access"
DEFAULT_CLAUDE_PATH = "claude"
DEFAULT_CLAUDE_PERMISSION: ClaudePermission = "full-access"
GROK_COMMAND_ARGS = ("--no-auto-update", "agent", "--no-leader", "stdio")
DEFAULT_EXTERNAL_EDITOR: ExternalEditorPreference = "auto"
DEFAULT_EXTERNAL_EDITOR_COMMAND = ""


def _validate_agent_path(value: str) -> str:
    stripped = value.strip()
    if not stripped:
        raise ValueError("Agent executable path cannot be blank")
    if len(stripped) > 500:
        raise ValueError("Agent executable path is too long")
    if any(char in stripped for char in ("\x00", "\r", "\n")):
        raise ValueError("Agent executable path contains invalid control characters")
    return stripped


def _validate_agent_models(values: Sequence[str]) -> list[str]:
    if len(values) > 200:
        raise ValueError("At most 200 agent models are allowed")
    models: list[str] = []
    for value in values:
        model = value.strip()
        if not model or len(model) > 256:
            raise ValueError("Agent model IDs must contain between 1 and 256 characters")
        if any(char in value for char in ("\x00", "\r", "\n")):
            raise ValueError("Agent model IDs contain invalid control characters")
        models.append(model)
    return list(dict.fromkeys(models))


_AgentModels = Annotated[list[str], AfterValidator(_validate_agent_models)]


def _validate_https_proxy(value: str) -> str:
    proxy = value.strip()
    if not proxy:
        return ""
    message = "HTTPS proxy must be an HTTP(S) URL containing only a host and optional port"
    if len(proxy) > 500 or any(char.isspace() or ord(char) < 32 for char in proxy):
        raise ValueError(message)
    if any(char in proxy for char in "@?#\\%"):
        raise ValueError(message)
    try:
        url = urlsplit(proxy)
        valid = (
            url.scheme in {"http", "https"}
            and url.hostname is not None
            and url.port != 0
            and url.path in {"", "/"}
        )
    except ValueError:
        valid = False
    if not valid:
        raise ValueError(message)
    return proxy


_HttpsProxy = Annotated[str, AfterValidator(_validate_https_proxy)]


def _validate_user_name(value: str) -> str:
    if any(ord(char) < 32 for char in value):
        raise ValueError("User name contains control characters")
    name = value.strip()
    if len(name) > 80:
        raise ValueError("User name cannot exceed 80 characters")
    return name


_UserName = Annotated[str, AfterValidator(_validate_user_name)]


def _validate_external_editor_command(value: str) -> str:
    if any(ord(char) < 32 for char in value):
        raise ValueError("External editor command contains invalid control characters")
    stripped = value.strip()
    if len(stripped) > 500:
        raise ValueError("External editor command is too long")
    return stripped


_ExternalEditorCommand = Annotated[str, AfterValidator(_validate_external_editor_command)]


class CodexAgentPreferences(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")

    path: str = DEFAULT_CODEX_PATH
    permission: CodexPermission = DEFAULT_CODEX_PERMISSION
    models: _AgentModels = Field(default_factory=list)
    https_proxy: _HttpsProxy = Field(default="", alias="HTTPS_PROXY")

    @field_validator("path")
    @classmethod
    def validate_path(cls, value: str) -> str:
        return _validate_agent_path(value)


class AntigravityAgentPreferences(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")

    path: str = DEFAULT_ANTIGRAVITY_PATH
    permission: AntigravityPermission = DEFAULT_ANTIGRAVITY_PERMISSION
    models: _AgentModels = Field(default_factory=list)
    https_proxy: _HttpsProxy = Field(default="", alias="HTTPS_PROXY")

    @field_validator("path")
    @classmethod
    def validate_path(cls, value: str) -> str:
        return _validate_agent_path(value)


class GrokAgentPreferences(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")

    path: str = DEFAULT_GROK_PATH
    permission: GrokPermission = DEFAULT_GROK_PERMISSION
    models: _AgentModels = Field(default_factory=list)
    https_proxy: _HttpsProxy = Field(default="", alias="HTTPS_PROXY")

    @field_validator("path")
    @classmethod
    def validate_path(cls, value: str) -> str:
        return _validate_agent_path(value)


class ClaudeAgentPreferences(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")

    path: Annotated[str, AfterValidator(_validate_agent_path)] = DEFAULT_CLAUDE_PATH
    permission: ClaudePermission = DEFAULT_CLAUDE_PERMISSION
    models: _AgentModels = Field(default_factory=list)
    https_proxy: _HttpsProxy = Field(default="", alias="HTTPS_PROXY")


class AgentPreferences(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")

    codex: CodexAgentPreferences = Field(default_factory=CodexAgentPreferences)
    antigravity: AntigravityAgentPreferences = Field(default_factory=AntigravityAgentPreferences)
    grok: GrokAgentPreferences = Field(default_factory=GrokAgentPreferences)
    claude: ClaudeAgentPreferences = Field(default_factory=ClaudeAgentPreferences)


class Preferences(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    language: LanguagePreference
    resolved_language: ResolvedLanguage = Field(alias="resolvedLanguage")
    theme: ThemePreference
    user_name: _UserName = Field(default="", alias="userName")
    agents: AgentPreferences = Field(default_factory=AgentPreferences)
    external_editor: ExternalEditorPreference = Field(
        default=DEFAULT_EXTERNAL_EDITOR, alias="externalEditor"
    )
    external_editor_command: _ExternalEditorCommand = Field(
        default=DEFAULT_EXTERNAL_EDITOR_COMMAND, alias="externalEditorCommand"
    )


class StoredCodexAgentPreferences(BaseModel):
    model_config = ConfigDict(extra="ignore")

    path: str | None = None
    permission: CodexPermission | None = None
    models: _AgentModels | None = None
    https_proxy: _HttpsProxy | None = Field(default=None, alias="HTTPS_PROXY")

    @field_validator("path")
    @classmethod
    def validate_path(cls, value: str | None) -> str | None:
        return _validate_agent_path(value) if value is not None else None


class StoredAntigravityAgentPreferences(BaseModel):
    model_config = ConfigDict(extra="ignore")

    path: str | None = None
    permission: AntigravityPermission | None = None
    models: _AgentModels | None = None
    https_proxy: _HttpsProxy | None = Field(default=None, alias="HTTPS_PROXY")

    @field_validator("path")
    @classmethod
    def validate_path(cls, value: str | None) -> str | None:
        return _validate_agent_path(value) if value is not None else None


class StoredGrokAgentPreferences(BaseModel):
    model_config = ConfigDict(extra="ignore")

    path: str | None = None
    permission: GrokPermission | None = None
    models: _AgentModels | None = None
    https_proxy: _HttpsProxy | None = Field(default=None, alias="HTTPS_PROXY")

    @field_validator("path")
    @classmethod
    def validate_path(cls, value: str | None) -> str | None:
        return _validate_agent_path(value) if value is not None else None


class StoredClaudeAgentPreferences(BaseModel):
    model_config = ConfigDict(extra="ignore")

    path: Annotated[str, AfterValidator(_validate_agent_path)] | None = None
    permission: ClaudePermission | None = None
    models: _AgentModels | None = None
    https_proxy: _HttpsProxy | None = Field(default=None, alias="HTTPS_PROXY")


class StoredAgentPreferences(BaseModel):
    model_config = ConfigDict(extra="ignore")

    codex: StoredCodexAgentPreferences | None = None
    antigravity: StoredAntigravityAgentPreferences | None = None
    grok: StoredGrokAgentPreferences | None = None
    claude: StoredClaudeAgentPreferences | None = None


class StoredRemoteGateway(BaseModel):
    model_config = ConfigDict(extra="ignore", populate_by_name=True)

    id: str
    label: str
    url: str
    enabled: bool | None = None


class StoredRemoteAccessPreferences(BaseModel):
    model_config = ConfigDict(extra="ignore", populate_by_name=True)

    enabled: bool | None = None
    gate_url: str | None = Field(default=None, alias="gateUrl")
    lan_enabled: bool | None = Field(default=None, alias="lanEnabled")
    lan_port: int = Field(default=9082, alias="lanPort", ge=1024, le=65535)
    lan_host: str = Field(default="", alias="lanHost")
    lan_interfaces: list[str] | None = Field(default=None, alias="lanInterfaces")
    gateways: list[StoredRemoteGateway] = Field(default_factory=list)


class StoredPreferences(BaseModel):
    model_config = ConfigDict(extra="ignore", populate_by_name=True)

    language: LanguagePreference | None = None
    theme: ThemePreference | None = None
    user_name: _UserName | None = Field(default=None, alias="userName")
    agents: StoredAgentPreferences | None = None
    external_editor: ExternalEditorPreference | None = Field(default=None, alias="externalEditor")
    external_editor_command: _ExternalEditorCommand | None = Field(
        default=None, alias="externalEditorCommand"
    )
    remote_access: StoredRemoteAccessPreferences | None = Field(default=None, alias="remoteAccess")


class UpdateCodexAgentPreferences(BaseModel):
    model_config = ConfigDict(extra="forbid")

    path: str | None = None
    permission: CodexPermission | None = None
    models: _AgentModels | None = None
    https_proxy: _HttpsProxy | None = Field(default=None, alias="HTTPS_PROXY")

    @field_validator("path")
    @classmethod
    def validate_path(cls, value: str | None) -> str | None:
        return _validate_agent_path(value) if value is not None else None

    @model_validator(mode="after")
    def require_update(self) -> Self:
        if any(getattr(self, field) is None for field in self.model_fields_set):
            raise ValueError("Codex preference values cannot be null")
        if not self.model_fields_set:
            raise ValueError("At least one Codex preference is required")
        return self


class UpdateAntigravityAgentPreferences(BaseModel):
    model_config = ConfigDict(extra="forbid")

    path: str | None = None
    permission: AntigravityPermission | None = None
    models: _AgentModels | None = None
    https_proxy: _HttpsProxy | None = Field(default=None, alias="HTTPS_PROXY")

    @field_validator("path")
    @classmethod
    def validate_path(cls, value: str | None) -> str | None:
        return _validate_agent_path(value) if value is not None else None

    @model_validator(mode="after")
    def require_update(self) -> Self:
        if any(getattr(self, field) is None for field in self.model_fields_set):
            raise ValueError("Antigravity preference values cannot be null")
        if not self.model_fields_set:
            raise ValueError("At least one Antigravity preference is required")
        return self


class UpdateGrokAgentPreferences(StoredGrokAgentPreferences):
    model_config = ConfigDict(extra="forbid")

    @model_validator(mode="after")
    def require_update(self) -> Self:
        if any(getattr(self, field) is None for field in self.model_fields_set):
            raise ValueError("Grok preference values cannot be null")
        if not self.model_fields_set:
            raise ValueError("At least one Grok preference is required")
        return self


class UpdateClaudeAgentPreferences(StoredClaudeAgentPreferences):
    model_config = ConfigDict(extra="forbid")

    @model_validator(mode="after")
    def require_update(self) -> Self:
        if not self.model_fields_set or any(
            getattr(self, field) is None for field in self.model_fields_set
        ):
            raise ValueError("At least one non-null Claude preference is required")
        return self


class UpdateAgentPreferences(BaseModel):
    model_config = ConfigDict(extra="forbid")

    codex: UpdateCodexAgentPreferences | None = None
    antigravity: UpdateAntigravityAgentPreferences | None = None
    grok: UpdateGrokAgentPreferences | None = None
    claude: UpdateClaudeAgentPreferences | None = None

    @model_validator(mode="after")
    def require_update(self) -> Self:
        if any(getattr(self, field) is None for field in self.model_fields_set):
            raise ValueError("Agent preference sections cannot be null")
        if not self.model_fields_set:
            raise ValueError("At least one agent preference section is required")
        return self


class UpdatePreferences(BaseModel):
    model_config = ConfigDict(extra="forbid", populate_by_name=True)

    language: LanguagePreference | None = None
    theme: ThemePreference | None = None
    user_name: _UserName | None = Field(default=None, alias="userName")
    agents: UpdateAgentPreferences | None = None
    external_editor: ExternalEditorPreference | None = Field(default=None, alias="externalEditor")
    external_editor_command: _ExternalEditorCommand | None = Field(
        default=None, alias="externalEditorCommand"
    )

    @model_validator(mode="after")
    def require_update(self) -> Self:
        if any(getattr(self, field) is None for field in self.model_fields_set):
            raise ValueError("Preference values cannot be null")
        if not self.model_fields_set:
            raise ValueError("At least one preference is required")
        return self
