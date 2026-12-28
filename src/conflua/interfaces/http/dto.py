from collections.abc import Callable, Sequence
from dataclasses import dataclass

from pydantic import BaseModel, Field

from conflua.application.agent_setup.service import AgentSetupService
from conflua.application.capabilities.ports import CapabilityDriver
from conflua.application.channels.service import ChannelService
from conflua.application.config import LoggingConfig
from conflua.application.delivery.ports import QueueDriver
from conflua.application.images.ports import ImageStore
from conflua.application.members.sessions import SessionDriver
from conflua.application.persistence import Repositories
from conflua.application.preferences.service import PreferencesService
from conflua.application.read_cursors.service import ReadCursorsService
from conflua.application.rooms.ports import RepositoryKeyResolver
from conflua.application.terminal.service import SessionTerminalService
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.application.ui_order.service import UiOrderService
from conflua.domain.rooms.models import AgentRuntime
from conflua.domain.rooms.names import DEFAULT_SESSION_NAME_MAX_LENGTH
from conflua.interfaces.http.transactions import RequestTransaction

HttpLogging = LoggingConfig


@dataclass(frozen=True)
class HttpDependencies:
    request_scope: Callable[[RequestTransaction], RepositoryScope[Repositories]]
    request_channel_service: Callable[[RequestTransaction], ChannelService]
    independent_channel_service: Callable[[], ChannelService]
    scope: RepositoryScope[Repositories]
    guard: OperationGuard
    session_driver: SessionDriver
    queue_driver: QueueDriver
    capability_driver: CapabilityDriver
    logging: HttpLogging
    image_store: ImageStore | None = None
    preferences: PreferencesService | None = None
    ui_order: UiOrderService | None = None
    read_cursors: ReadCursorsService | None = None
    agent_setup: AgentSetupService | None = None
    allowed_models_provider: Callable[[AgentRuntime], Sequence[str]] | None = None
    terminal_service: SessionTerminalService | None = None
    session_name_max_length: int = DEFAULT_SESSION_NAME_MAX_LENGTH
    repository_resolver: RepositoryKeyResolver | None = None


class AppInfo(BaseModel):
    version: str
    session_name_max_length: int = Field(
        default=DEFAULT_SESSION_NAME_MAX_LENGTH, serialization_alias="sessionNameMaxLength"
    )
    remote_access_visible: bool = Field(default=False, serialization_alias="remoteAccessVisible")
