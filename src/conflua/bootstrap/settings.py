import re
from pathlib import Path
from typing import Literal, Self

from pydantic import BaseModel, ConfigDict, Field, SecretStr, field_validator, model_validator
from sqlalchemy.engine import URL, make_url
from sqlalchemy.exc import ArgumentError

from conflua.application.config import (
    AgentRuntimeSettingsConfig,
    AppConfig,
    DesktopConfig,
    DispatchConfig,
    GitConfig,
    ImageStorageConfig,
    LimitsConfig,
    LoggingConfig,
    PluginSyncConfig,
    RemoteAccessConfig,
    SessionConfig,
    TerminalConfig,
)
from conflua.application.dto.preferences import (
    DEFAULT_ANTIGRAVITY_PERMISSION,
    DEFAULT_CLAUDE_PERMISSION,
    DEFAULT_CODEX_PERMISSION,
    DEFAULT_GROK_PERMISSION,
    AntigravityPermission,
    ClaudePermission,
    CodexPermission,
    GrokPermission,
    LanguagePreference,
    ThemePreference,
)
from conflua.application.dto.remote_access import validate_gate_url, validate_server_device_id
from conflua.application.errors.remote_access import InvalidRemoteConfigError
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


_POSTGRESQL_SCHEMA_PATTERN = re.compile(r"[a-z_][a-z0-9_]{0,62}")


class DatabaseSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", hide_input_in_errors=True)
    url: SecretStr = Field(
        default_factory=lambda: SecretStr("sqlite+pysqlite:///./data/conflua.db")
    )
    auto_migrate: bool = True
    connect_timeout: int = Field(default=5, ge=1, le=300)
    pool_recycle_seconds: int = Field(default=1800, ge=60, le=86400)
    sqlite_busy_timeout_ms: int = Field(default=30000, ge=1000, le=300000)
    postgresql_lock_timeout_seconds: int = Field(default=30, ge=1, le=300)
    postgresql_statement_timeout_seconds: int = Field(default=60, ge=1, le=600)
    postgresql_idle_in_transaction_timeout_seconds: int = Field(default=60, ge=5, le=600)
    postgresql_schema: str = "public"
    tsid_node: int = Field(default=0, ge=0, le=1023)

    @field_validator("postgresql_schema", mode="before")
    @classmethod
    def validate_postgresql_schema(cls, value: object) -> object:
        if not isinstance(value, str):
            return value
        normalized = value.strip()
        if not _POSTGRESQL_SCHEMA_PATTERN.fullmatch(normalized):
            raise ValueError("database.postgresql_schema must match ^[a-z_][a-z0-9_]{0,62}$")
        if normalized.startswith("pg_"):
            raise ValueError("database.postgresql_schema cannot use reserved 'pg_' prefix")
        return normalized

    def sqlalchemy_url(self) -> URL:
        try:
            return make_url(self.url.get_secret_value())
        except (ArgumentError, ValueError):
            raise ValueError("Invalid database.url") from None

    @model_validator(mode="after")
    def validate_url(self) -> Self:
        self.sqlalchemy_url()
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


class ImagesLocalSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    directory: Path | None = None

    @field_validator("directory", mode="before")
    @classmethod
    def validate_directory(cls, value: object) -> object:
        if isinstance(value, str) and not value.strip():
            return None
        return value


class ImagesSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    backend: Literal["local"] = "local"
    local: ImagesLocalSettings = Field(default_factory=ImagesLocalSettings)


class CodexSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    rpc_timeout: float = Field(default=30.0, gt=0, le=300)
    queue_concurrency: int = Field(default=4, ge=1, le=32)


class AntigravitySettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    rpc_timeout: float = Field(default=30.0, gt=0, le=300)
    model_cache_ttl_seconds: float = Field(default=300.0, ge=0, le=3600)


class GrokSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    rpc_timeout: float = Field(default=30.0, gt=0, le=300)
    model_cache_ttl_seconds: float = Field(default=300.0, ge=0, le=3600)


class ClaudeSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    rpc_timeout: float = Field(default=30.0, gt=0, le=300)
    cache_ttl_seconds: float = Field(default=30.0, ge=0, le=3600)
    config_dir: Path | None = None

    @field_validator("config_dir", mode="before")
    @classmethod
    def validate_config_dir(cls, value: object) -> object:
        if isinstance(value, str) and not value.strip():
            return None
        return value

    def resolved_config_dir(self) -> Path:
        return (self.config_dir or Path.home() / ".claude").expanduser()


class LimitsSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    message_max_length: int = Field(default=6000, ge=1, le=1_000_000)
    image_max_bytes: int = Field(default=10 * 1024 * 1024, ge=1024, le=100 * 1024 * 1024)


class TerminalSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    max_session_bytes: int = Field(default=512 * 1024, ge=4096, le=16 * 1024 * 1024)
    max_sessions: int = Field(default=64, ge=1, le=1024)
    subscriber_queue_size: int = Field(default=256, ge=16, le=8192)
    max_subscriptions: int = Field(default=16, ge=1, le=256)


class DispatchSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    presence_interval_seconds: float = Field(default=30.0, gt=0, le=300)
    observation_checkpoint_seconds: int = Field(default=30, ge=1, le=3600)
    retry_base_seconds: int = Field(default=1, ge=1, le=60)
    retry_max_seconds: int = Field(default=30, ge=1, le=600)

    @model_validator(mode="after")
    def validate_retry_bounds(self) -> Self:
        if self.retry_max_seconds < self.retry_base_seconds:
            raise ValueError("dispatch.retry_max_seconds must be >= dispatch.retry_base_seconds")
        return self


class GitSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    worktree_timeout_seconds: float = Field(default=30.0, gt=0, le=300)


class PluginSyncSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    host_timeout_seconds: float = Field(default=45.0, gt=0, le=300)
    command_timeout_seconds: float = Field(default=8.0, gt=0, le=120)


class DesktopSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")
    startup_timeout_seconds: float = Field(default=15.0, gt=0, le=120)
    port_fallback_span: int = Field(default=20, ge=0, le=1000)
    window_reveal_timeout_seconds: float = Field(default=3.0, gt=0, le=60)
    exit_notification_timeout_seconds: float = Field(default=5.0, gt=0, le=60)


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
    shutdown_grace_seconds: int = Field(default=30, gt=0)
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


class RemoteAccessSettings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", hide_input_in_errors=True)
    visible: bool = False
    enabled: bool = False
    gate_url: str = ""
    server_device_id: str = ""
    device_secret: SecretStr | None = None
    heartbeat_interval_seconds: int = Field(default=20, ge=1, le=300)
    heartbeat_timeout_seconds: int = Field(default=10, ge=1, le=120)
    reconnect_base_seconds: float = Field(default=1.0, gt=0, le=60)
    reconnect_max_seconds: float = Field(default=30.0, gt=0, le=600)
    last_seen_throttle_seconds: float = Field(default=60.0, ge=0, le=3600)
    max_concurrent_streams: int = Field(default=64, ge=1, le=1024)
    stream_window_bytes: int = Field(default=512 * 1024, ge=4096, le=8 * 1024 * 1024)
    max_chunk_bytes: int = Field(default=64 * 1024, ge=1024, le=1024 * 1024)

    @field_validator("gate_url")
    @classmethod
    def validate_optional_gate_url(cls, value: str) -> str:
        stripped = value.strip()
        if not stripped:
            return ""
        try:
            return validate_gate_url(stripped)
        except InvalidRemoteConfigError as exc:
            raise ValueError(str(exc)) from None

    @field_validator("server_device_id")
    @classmethod
    def validate_optional_server_device_id(cls, value: str) -> str:
        stripped = value.strip()
        if not stripped:
            return ""
        try:
            return validate_server_device_id(stripped)
        except InvalidRemoteConfigError as exc:
            raise ValueError(str(exc)) from None

    @model_validator(mode="after")
    def validate_timing_bounds(self) -> Self:
        if self.reconnect_max_seconds < self.reconnect_base_seconds:
            raise ValueError(
                "remote_access.reconnect_max_seconds must be >= "
                "remote_access.reconnect_base_seconds"
            )
        return self


class Settings(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", hide_input_in_errors=True)
    profile: str
    server: ServerSettings
    static: StaticSettings
    database: DatabaseSettings
    data: DataSettings = Field(default_factory=DataSettings)
    images: ImagesSettings = Field(default_factory=ImagesSettings)
    codex: CodexSettings = Field(default_factory=CodexSettings)
    antigravity: AntigravitySettings = Field(default_factory=AntigravitySettings)
    grok: GrokSettings = Field(default_factory=GrokSettings)
    claude: ClaudeSettings = Field(default_factory=ClaudeSettings)
    session: SessionSettings = Field(default_factory=SessionSettings)
    limits: LimitsSettings = Field(default_factory=LimitsSettings)
    terminal: TerminalSettings = Field(default_factory=TerminalSettings)
    dispatch: DispatchSettings = Field(default_factory=DispatchSettings)
    git: GitSettings = Field(default_factory=GitSettings)
    plugin_sync: PluginSyncSettings = Field(default_factory=PluginSyncSettings)
    desktop: DesktopSettings = Field(default_factory=DesktopSettings)
    logging: LoggingSettings
    preferences: PreferencesSettings = Field(default_factory=PreferencesSettings)
    remote_access: RemoteAccessSettings = Field(default_factory=RemoteAccessSettings)

    def to_app_config(self) -> AppConfig:
        return AppConfig(
            profile=self.profile,
            session=SessionConfig(name_max_length=self.session.name_max_length),
            limits=LimitsConfig(
                message_max_length=self.limits.message_max_length,
                image_max_bytes=self.limits.image_max_bytes,
            ),
            terminal=TerminalConfig(
                max_session_bytes=self.terminal.max_session_bytes,
                max_sessions=self.terminal.max_sessions,
                subscriber_queue_size=self.terminal.subscriber_queue_size,
                max_subscriptions=self.terminal.max_subscriptions,
            ),
            dispatch=DispatchConfig(
                presence_interval_seconds=self.dispatch.presence_interval_seconds,
                observation_checkpoint_seconds=self.dispatch.observation_checkpoint_seconds,
                retry_base_seconds=self.dispatch.retry_base_seconds,
                retry_max_seconds=self.dispatch.retry_max_seconds,
            ),
            git=GitConfig(worktree_timeout_seconds=self.git.worktree_timeout_seconds),
            plugin_sync=PluginSyncConfig(
                host_timeout_seconds=self.plugin_sync.host_timeout_seconds,
                command_timeout_seconds=self.plugin_sync.command_timeout_seconds,
            ),
            desktop=DesktopConfig(
                startup_timeout_seconds=self.desktop.startup_timeout_seconds,
                port_fallback_span=self.desktop.port_fallback_span,
                window_reveal_timeout_seconds=self.desktop.window_reveal_timeout_seconds,
                exit_notification_timeout_seconds=self.desktop.exit_notification_timeout_seconds,
            ),
            agents=AgentRuntimeSettingsConfig(
                codex_rpc_timeout=self.codex.rpc_timeout,
                codex_queue_concurrency=self.codex.queue_concurrency,
                antigravity_rpc_timeout=self.antigravity.rpc_timeout,
                antigravity_model_cache_ttl_seconds=self.antigravity.model_cache_ttl_seconds,
                grok_rpc_timeout=self.grok.rpc_timeout,
                grok_model_cache_ttl_seconds=self.grok.model_cache_ttl_seconds,
                claude_rpc_timeout=self.claude.rpc_timeout,
                claude_cache_ttl_seconds=self.claude.cache_ttl_seconds,
                claude_config_dir=self.claude.resolved_config_dir(),
            ),
            remote_access=RemoteAccessConfig(
                visible=self.remote_access.visible,
                enabled=self.remote_access.enabled,
                gate_url=self.remote_access.gate_url,
                server_device_id=self.remote_access.server_device_id,
                heartbeat_interval_seconds=self.remote_access.heartbeat_interval_seconds,
                heartbeat_timeout_seconds=self.remote_access.heartbeat_timeout_seconds,
                reconnect_base_seconds=self.remote_access.reconnect_base_seconds,
                reconnect_max_seconds=self.remote_access.reconnect_max_seconds,
                last_seen_throttle_seconds=self.remote_access.last_seen_throttle_seconds,
                max_concurrent_streams=self.remote_access.max_concurrent_streams,
                stream_window_bytes=self.remote_access.stream_window_bytes,
                max_chunk_bytes=self.remote_access.max_chunk_bytes,
            ),
            logging=LoggingConfig(
                body_limit=self.logging.body.limit,
                request_begin=self.logging.request.begin,
                request_body=self.logging.request.body,
                request_end=self.logging.request.end,
                request_failed=self.logging.request.failed,
                response_body=self.logging.response.body,
            ),
            images=ImageStorageConfig(
                backend=self.images.backend,
                local_directory=self.images.local.directory,
            ),
        )
