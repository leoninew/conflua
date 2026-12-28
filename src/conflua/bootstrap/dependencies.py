from collections.abc import Callable, Mapping, Sequence

from conflua.application.agent_setup.service import AgentSetupService
from conflua.application.capabilities.ports import CapabilityDriver
from conflua.application.channels.service import ChannelService
from conflua.application.config import AppConfig, TerminalConfig
from conflua.application.delivery.ports import QueueDriver
from conflua.application.members.sessions import SessionDriver
from conflua.application.persistence import Repositories
from conflua.application.preferences.service import PreferencesService
from conflua.application.read_cursors.service import ReadCursorsService
from conflua.application.runtimes.ports import TerminalEventSupport
from conflua.application.terminal.service import SessionTerminalService
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.application.ui_order.service import UiOrderService
from conflua.bootstrap.paths import LocalStoragePaths
from conflua.bootstrap.settings import LoggingSettings
from conflua.domain.rooms.models import AgentRuntime
from conflua.domain.rooms.names import DEFAULT_SESSION_NAME_MAX_LENGTH
from conflua.infrastructure.acp.dependencies import create_acp_terminal_normalizer
from conflua.infrastructure.agent_setup.runner import (
    LocalAgentEnvironmentInspector,
    LocalAgentInstaller,
)
from conflua.infrastructure.claude.dependencies import create_claude_terminal_normalizer
from conflua.infrastructure.codex.dependencies import CodexDriver, create_codex_terminal_bridge
from conflua.infrastructure.git.dependencies import (
    create_git_repository_resolver,
    create_git_worktrees,
)
from conflua.infrastructure.images.dependencies import create_image_store
from conflua.infrastructure.persistence.dependencies import (
    Database,
    create_repository_scope,
    create_request_repository_scope,
)
from conflua.infrastructure.terminal.dependencies import create_terminal_hub
from conflua.interfaces.http.dto import HttpDependencies, HttpLogging
from conflua.interfaces.http.transactions import RequestTransaction


def create_terminal_service(
    scope: RepositoryScope[Repositories],
    codex_driver: CodexDriver,
    adapters: Mapping[AgentRuntime, TerminalEventSupport],
    *,
    terminal: TerminalConfig | None = None,
) -> SessionTerminalService:
    active_terminal = terminal or TerminalConfig()
    hub = create_terminal_hub(
        max_session_bytes=active_terminal.max_session_bytes,
        max_sessions=active_terminal.max_sessions,
        subscriber_queue_size=active_terminal.subscriber_queue_size,
    )
    codex_bridge = create_codex_terminal_bridge(
        codex_driver,
        hub,
        max_sessions=active_terminal.max_sessions,
        max_session_bytes=active_terminal.max_session_bytes,
    )
    codex_driver.set_notification_callback(codex_bridge)
    for runtime, adapter in adapters.items():
        adapter.set_terminal_event_callback(
            create_claude_terminal_normalizer(hub, max_sessions=active_terminal.max_sessions)
            if runtime == "claude"
            else create_acp_terminal_normalizer(hub, max_sessions=active_terminal.max_sessions)
        )
    return SessionTerminalService(
        scope,
        hub,
        prepares={"codex": codex_bridge.prepare},
        max_subscriptions=active_terminal.max_subscriptions,
    )


def create_agent_setup_service(
    preferences: PreferencesService,
    *,
    on_install_succeeded: Callable[[AgentRuntime], bool] | None = None,
) -> AgentSetupService:
    return AgentSetupService(
        preferences,
        LocalAgentEnvironmentInspector(),
        LocalAgentInstaller(),
        on_install_succeeded=on_install_succeeded,
    )


def create_http_dependencies(
    database: Database,
    sessions: SessionDriver,
    queue: QueueDriver,
    capabilities: CapabilityDriver,
    logging: LoggingSettings,
    *,
    paths: LocalStoragePaths,
    guard: OperationGuard,
    allowed_models_provider: Callable[[AgentRuntime], Sequence[str]],
    preferences: PreferencesService | None = None,
    ui_order: UiOrderService | None = None,
    read_cursors: ReadCursorsService | None = None,
    agent_setup: AgentSetupService | None = None,
    terminal_service: SessionTerminalService | None = None,
    session_name_max_length: int = DEFAULT_SESSION_NAME_MAX_LENGTH,
    config: AppConfig | None = None,
) -> HttpDependencies:
    scope = create_repository_scope(database)
    git_timeout = config.git.worktree_timeout_seconds if config is not None else 30.0
    git = create_git_worktrees(timeout_seconds=git_timeout)
    repository_resolver = create_git_repository_resolver()
    image_store = create_image_store(
        paths.rooms,
        config=config.images if config is not None else None,
        max_bytes=config.limits.image_max_bytes if config is not None else None,
    )

    def request_scope(transaction: RequestTransaction) -> RepositoryScope[Repositories]:
        return create_request_repository_scope(database, transaction)

    def request_channel_service(transaction: RequestTransaction) -> ChannelService:
        return ChannelService(request_scope(transaction), guard, git, paths.worktrees)

    def independent_channel_service() -> ChannelService:
        return ChannelService(scope, guard, git, paths.worktrees)

    return HttpDependencies(
        request_scope=request_scope,
        request_channel_service=request_channel_service,
        independent_channel_service=independent_channel_service,
        scope=scope,
        guard=guard,
        session_driver=sessions,
        queue_driver=queue,
        capability_driver=capabilities,
        image_store=image_store,
        preferences=preferences,
        ui_order=ui_order,
        read_cursors=read_cursors,
        agent_setup=agent_setup,
        allowed_models_provider=allowed_models_provider,
        terminal_service=terminal_service,
        session_name_max_length=(
            config.session.name_max_length if config is not None else session_name_max_length
        ),
        repository_resolver=repository_resolver,
        logging=(
            config.logging
            if config is not None
            else HttpLogging(
                body_limit=logging.body.limit,
                request_begin=logging.request.begin,
                request_body=logging.request.body,
                request_end=logging.request.end,
                request_failed=logging.request.failed,
                response_body=logging.response.body,
            )
        ),
    )
