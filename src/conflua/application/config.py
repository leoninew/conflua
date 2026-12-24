from dataclasses import dataclass
from pathlib import Path
from typing import Literal

from conflua.domain.rooms.names import DEFAULT_SESSION_NAME_MAX_LENGTH


@dataclass(frozen=True)
class SessionConfig:
    name_max_length: int = DEFAULT_SESSION_NAME_MAX_LENGTH


@dataclass(frozen=True)
class LimitsConfig:
    message_max_length: int = 6000
    image_max_bytes: int = 10 * 1024 * 1024


@dataclass(frozen=True)
class TerminalConfig:
    max_session_bytes: int = 512 * 1024
    max_sessions: int = 64
    subscriber_queue_size: int = 256
    max_subscriptions: int = 16


@dataclass(frozen=True)
class DispatchConfig:
    presence_interval_seconds: float = 30.0
    observation_checkpoint_seconds: int = 30
    retry_base_seconds: int = 1
    retry_max_seconds: int = 30


@dataclass(frozen=True)
class GitConfig:
    worktree_timeout_seconds: float = 30.0


@dataclass(frozen=True)
class PluginSyncConfig:
    host_timeout_seconds: float = 45.0
    command_timeout_seconds: float = 8.0


@dataclass(frozen=True)
class DesktopConfig:
    startup_timeout_seconds: float = 15.0
    port_fallback_span: int = 20
    window_reveal_timeout_seconds: float = 3.0
    exit_notification_timeout_seconds: float = 5.0


@dataclass(frozen=True)
class AgentRuntimeSettingsConfig:
    codex_rpc_timeout: float = 30.0
    codex_queue_concurrency: int = 4
    antigravity_rpc_timeout: float = 30.0
    antigravity_model_cache_ttl_seconds: float = 300.0
    grok_rpc_timeout: float = 30.0
    grok_model_cache_ttl_seconds: float = 300.0
    claude_rpc_timeout: float = 30.0
    claude_cache_ttl_seconds: float = 30.0
    claude_config_dir: Path | None = None


@dataclass(frozen=True)
class RemoteAccessConfig:
    visible: bool = False
    enabled: bool = False
    gate_url: str = ""
    server_device_id: str = ""
    heartbeat_interval_seconds: int = 20
    heartbeat_timeout_seconds: int = 10
    reconnect_base_seconds: float = 1.0
    reconnect_max_seconds: float = 30.0
    last_seen_throttle_seconds: float = 60.0
    max_concurrent_streams: int = 64
    stream_window_bytes: int = 512 * 1024
    max_chunk_bytes: int = 64 * 1024


@dataclass(frozen=True)
class ImageStorageConfig:
    backend: Literal["local"] = "local"
    local_directory: Path | None = None


@dataclass(frozen=True)
class LoggingConfig:
    body_limit: int = 4096
    request_begin: str = "Request begin request_id=%s method=%s path=%s"
    request_body: str = "Request body request_id=%s body=%s"
    request_end: str = "Request end request_id=%s method=%s path=%s status=%d duration_ms=%d"
    request_failed: str = "Request failed request_id=%s method=%s path=%s status=%d duration_ms=%d"
    response_body: str = "Response body request_id=%s body=%s"


@dataclass(frozen=True)
class AppConfig:
    profile: str = "release"
    session: SessionConfig = SessionConfig()
    limits: LimitsConfig = LimitsConfig()
    terminal: TerminalConfig = TerminalConfig()
    dispatch: DispatchConfig = DispatchConfig()
    git: GitConfig = GitConfig()
    plugin_sync: PluginSyncConfig = PluginSyncConfig()
    desktop: DesktopConfig = DesktopConfig()
    agents: AgentRuntimeSettingsConfig = AgentRuntimeSettingsConfig()
    remote_access: RemoteAccessConfig = RemoteAccessConfig()
    logging: LoggingConfig = LoggingConfig()
    images: ImageStorageConfig = ImageStorageConfig()
