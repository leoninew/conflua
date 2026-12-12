from __future__ import annotations

import logging
from collections.abc import Callable, Iterator, Sequence
from contextlib import contextmanager
from threading import Lock
from time import monotonic, sleep
from typing import Any

from conflua.application.dto.capabilities import McpCatalog, SkillCatalog
from conflua.application.dto.delivery import (
    InputPage,
    QueueEntry,
    QueueHead,
    QueuePage,
    QueueReceipt,
    QueueRequest,
    SteerReceipt,
)
from conflua.application.dto.members import ClosedSession, MemberInterruptResult, SessionInfo
from conflua.application.dto.preferences import CodexPermission
from conflua.application.dto.session_models import (
    SessionModelCatalog,
    SessionModelOption,
    UpdateSessionModel,
)
from conflua.application.runtimes.ports import CodexRuntimeConfig, ExternalQueueSupport
from conflua.domain.rooms.models import AgentRuntime
from conflua.domain.rooms.names import DEFAULT_SESSION_NAME_MAX_LENGTH
from conflua.infrastructure.codex import delivery as _delivery
from conflua.infrastructure.codex import resume as _resume
from conflua.infrastructure.codex import sessions as _sessions
from conflua.infrastructure.codex.errors import CodexDaemonNotRunningError
from conflua.infrastructure.codex.models import SkillBinding, SkillDiscovery
from conflua.infrastructure.codex.parsing import SOURCE_KINDS, parse_session, remaining_timeout
from conflua.infrastructure.codex.rpc import (
    CodexRpc,
    PersistentProxyRpc,
    ProxyRpc,
    start_codex_daemon,
)
from conflua.infrastructure.runtimes.network import https_proxy_overrides

logger = logging.getLogger(__name__)
__all__ = ["CodexDriver", "SOURCE_KINDS"]

_DAEMON_START_FAILURE_COOLDOWN_SECONDS = 60.0
_DAEMON_START_CONCURRENT_GRACE_SECONDS = 1.0


class CodexDriver:
    runtime: AgentRuntime = "codex"

    def __init__(
        self,
        command: list[str],
        timeout: float,
        *,
        permission: CodexPermission = "full-access",
        config_provider: Callable[[], CodexRuntimeConfig] | None = None,
        persistent: bool = False,
        persistent_rpc_factory: Callable[..., PersistentProxyRpc] = PersistentProxyRpc,
        daemon_starter: Callable[[CodexRuntimeConfig], bool] = start_codex_daemon,
        on_activity_change: Callable[[str], None] | None = None,
        session_name_max_length: int = DEFAULT_SESSION_NAME_MAX_LENGTH,
    ) -> None:
        self.command = command
        self.timeout = timeout
        self.permission = permission
        self._config_provider = config_provider
        self._persistent = persistent
        self._persistent_rpc_factory = persistent_rpc_factory
        self._daemon_starter = daemon_starter
        self._on_activity_change = on_activity_change
        self._session_name_max_length = session_name_max_length
        self._on_notification: Callable[[str, dict[str, Any]], None] | None = None
        self._persistent_lock = Lock()
        self._persistent_client: PersistentProxyRpc | None = None
        self._has_connected_once = False
        self._on_reconnect: Callable[[], None] | None = None
        self._persistent_command: tuple[str, ...] | None = None
        self._subscribed_threads: set[str] = set()
        self._daemon_start_lock = Lock()
        self._daemon_start_cooldown_until: dict[tuple[tuple[str, ...], str], float] = {}
        self._daemon_started_at: dict[tuple[tuple[str, ...], str], float] = {}
        self._resume_ctx = _resume.ResumeContext(
            runtime=self.runtime,
            persistent=self._persistent,
            max_name_length=self._session_name_max_length,
            is_subscribed=self._is_subscribed,
            mark_subscribed=self._mark_subscribed,
            clear_subscribed=self._clear_subscribed,
        )

    def set_reconnect_callback(self, callback: Callable[[], None] | None) -> None:
        with self._persistent_lock:
            self._on_reconnect = callback
            client = self._persistent_client
            if client is not None and hasattr(client, "set_disconnect_callback"):
                client.set_disconnect_callback(callback)

    def set_activity_callback(self, callback: Callable[[str], None] | None) -> None:
        self._on_activity_change = callback
        with self._persistent_lock:
            client = self._persistent_client
        if client is not None:
            client.set_activity_callback(callback)

    def set_notification_callback(
        self, callback: Callable[[str, dict[str, Any]], None] | None
    ) -> None:
        with self._persistent_lock:
            self._on_notification = callback
            if self._persistent_client is not None:
                self._persistent_client.set_notification_callback(callback)

    def _active_config(self) -> CodexRuntimeConfig:
        if self._config_provider is not None:
            return self._config_provider()
        return CodexRuntimeConfig(
            command=tuple(self.command), timeout=self.timeout, permission=self.permission
        )

    def _try_start_daemon(
        self, config: CodexRuntimeConfig, *, deadline: float | None = None
    ) -> bool:
        if tuple(config.command[1:]) != ("app-server", "proxy"):
            return False
        key = (tuple(config.command), config.https_proxy)
        failed_at = monotonic()
        with self._daemon_start_lock:
            if deadline is not None:
                remaining_timeout(deadline, "daemon_start", clock=monotonic)
            started_at = self._daemon_started_at.get(key)
            if (
                started_at is not None
                and started_at > failed_at - _DAEMON_START_CONCURRENT_GRACE_SECONDS
            ):
                return True
            cooldown_until = self._daemon_start_cooldown_until.get(key)
            if cooldown_until is not None and monotonic() < cooldown_until:
                return False
            if deadline is not None and self._daemon_starter is start_codex_daemon:
                started = start_codex_daemon(
                    config, timeout=remaining_timeout(deadline, "daemon_start", clock=monotonic)
                )
            else:
                started = self._daemon_starter(config)
            if started:
                self._daemon_started_at[key] = monotonic()
                self._daemon_start_cooldown_until.pop(key, None)
                return True
            self._daemon_start_cooldown_until[key] = (
                monotonic() + _DAEMON_START_FAILURE_COOLDOWN_SECONDS
            )
            return False

    def _reuse_persistent_locked(
        self,
        desired_command: tuple[str, ...],
        config: CodexRuntimeConfig,
        deadline: float | None,
    ) -> PersistentProxyRpc | None:
        current = self._persistent_client
        if current is not None and current.is_alive and self._persistent_command == desired_command:
            if deadline is None:
                current.timeout = config.timeout
            return current
        return None

    def _ensure_persistent(
        self, config: CodexRuntimeConfig, *, deadline: float | None = None
    ) -> PersistentProxyRpc:
        desired_command = tuple(config.command)
        stale: PersistentProxyRpc | None = None
        with self._persistent_lock:
            if (
                reused := self._reuse_persistent_locked(desired_command, config, deadline)
            ) is not None:
                return reused
            if self._persistent_client is not None:
                stale = self._persistent_client
                self._persistent_client = None
                self._persistent_command = None
        if stale is not None:
            stale.close()
        with self._persistent_lock:
            if (
                reused := self._reuse_persistent_locked(desired_command, config, deadline)
            ) is not None:
                return reused
            env = https_proxy_overrides(config.https_proxy)
            client_kwargs: dict[str, Any] = {"on_activity_change": self._on_activity_change}
            if env:
                client_kwargs["env"] = env
            client: PersistentProxyRpc | None = None
            for attempt in range(2):
                candidate = self._persistent_rpc_factory(
                    desired_command, config.timeout, **client_kwargs
                )
                if self._on_notification is not None:
                    candidate.set_notification_callback(self._on_notification)
                if hasattr(candidate, "set_disconnect_callback"):
                    candidate.set_disconnect_callback(self._on_reconnect)
                try:
                    if deadline is not None:
                        candidate.start(
                            timeout=remaining_timeout(deadline, "initialize", clock=monotonic)
                        )
                    else:
                        candidate.start()
                    client = candidate
                    break
                except CodexDaemonNotRunningError:
                    if attempt == 0 and self._try_start_daemon(config, deadline=deadline):
                        continue
                    raise
            assert client is not None
            self._persistent_client = client
            self._persistent_command = desired_command
            self._subscribed_threads.clear()
            callback = self._on_reconnect if self._has_connected_once else None
            self._has_connected_once = True
        if callback is not None:
            try:
                callback()
            except Exception:
                logger.exception("Codex reconnect callback failed")
        return client

    @contextmanager
    def _rpc(
        self, config: CodexRuntimeConfig | None = None, *, deadline: float | None = None
    ) -> Iterator[CodexRpc]:
        active = config if config is not None else self._active_config()
        if not self._persistent:
            env = https_proxy_overrides(active.https_proxy)
            rpc_kwargs: dict[str, Any] = {"env": env} if env else {}
            for attempt in range(2):
                timeout = (
                    remaining_timeout(deadline, "connect", clock=monotonic)
                    if deadline is not None
                    else active.timeout
                )
                context = ProxyRpc(list(active.command), timeout, **rpc_kwargs)
                try:
                    entered = context.__enter__()
                except CodexDaemonNotRunningError:
                    if attempt == 0 and self._try_start_daemon(active, deadline=deadline):
                        continue
                    raise
                try:
                    yield entered
                except BaseException as exc:
                    context.__exit__(type(exc), exc, exc.__traceback__)
                    raise
                else:
                    context.__exit__(None, None, None)
                return
            return
        yield self._ensure_persistent(active, deadline=deadline)

    def external_queue(self, session_id: str) -> ExternalQueueSupport | None:
        del session_id
        return self

    def close(self) -> None:
        with self._persistent_lock:
            client = self._persistent_client
            self._persistent_client = None
            self._persistent_command = None
            self._subscribed_threads.clear()
        if client is not None:
            client.close()

    def _mark_subscribed(self, thread_id: str) -> None:
        with self._persistent_lock:
            self._subscribed_threads.add(thread_id)

    def _clear_subscribed(self, thread_id: str) -> None:
        with self._persistent_lock:
            self._subscribed_threads.discard(thread_id)

    def _is_subscribed(self, thread_id: str) -> bool:
        with self._persistent_lock:
            return thread_id in self._subscribed_threads

    def _ensure_subscribed(
        self, rpc: CodexRpc, thread_id: str, session: SessionInfo, resume_unloaded: bool
    ) -> SessionInfo:
        return _resume.ensure_subscribed(
            rpc, thread_id, session, ctx=self._resume_ctx, resume_unloaded=resume_unloaded
        )

    def _session(self, thread: Any, *, archived: bool = False) -> SessionInfo:
        return parse_session(
            thread, max_name_length=self._session_name_max_length, archived=archived
        )

    def _target_session(self, rpc: CodexRpc, thread_id: str) -> SessionInfo:
        return _delivery.target_session(
            rpc,
            thread_id,
            max_name_length=self._session_name_max_length,
            ensure_subscribed=self._ensure_subscribed,
        )

    def list_sessions(
        self, working_path: str | None = None, *, runtime: AgentRuntime | None = None
    ) -> list[SessionInfo]:
        del runtime
        return _sessions.list_sessions(
            self._rpc, working_path, max_name_length=self._session_name_max_length
        )

    def create_session(
        self,
        working_path: str,
        model: str,
        *,
        runtime: AgentRuntime | None = None,
        reasoning_effort: str | None = None,
    ) -> SessionInfo:
        del runtime
        return _sessions.create_session(
            self._rpc,
            self._active_config(),
            working_path,
            model,
            reasoning_effort=reasoning_effort,
            max_name_length=self._session_name_max_length,
            persistent=self._persistent,
            mark_subscribed=self._mark_subscribed,
        )

    def rename_session(self, session_id: str, name: str) -> SessionInfo:
        return _sessions.rename_session(
            self._rpc, session_id, name, max_name_length=self._session_name_max_length
        )

    def close_session(self, thread_id: str) -> ClosedSession:
        return _sessions.close_session(
            self._rpc,
            thread_id,
            max_name_length=self._session_name_max_length,
            clear_subscribed=self._clear_subscribed,
        )

    def find_session(
        self, thread_id: str, *, runtime: AgentRuntime | None = None
    ) -> SessionInfo | None:
        del runtime
        return _sessions.find_session(
            self._rpc, thread_id, max_name_length=self._session_name_max_length
        )

    def connected_sessions(self, session_ids: frozenset[str]) -> list[SessionInfo]:
        return _sessions.connected_sessions(
            self._rpc, session_ids, max_name_length=self._session_name_max_length
        )

    def ensure_stream_ready(
        self, session_id: str, *, backfill_turns: int = 3
    ) -> list[dict[str, Any]]:
        with self._persistent_lock:
            rpc = self._persistent_client
            if rpc is None or not rpc.is_alive:
                return []
            subscribed = session_id in self._subscribed_threads
        return _sessions.read_stream_backfill(
            rpc,
            session_id,
            subscribed=subscribed,
            backfill_turns=backfill_turns,
            max_name_length=self._session_name_max_length,
            ensure_subscribed=self._ensure_subscribed,
        )

    def inspect(
        self,
        thread_id: str,
        *,
        check_archived: bool = False,
        runtime: AgentRuntime | None = None,
    ) -> SessionInfo:
        del runtime
        return _sessions.inspect_session(
            self._rpc,
            thread_id,
            check_archived=check_archived,
            max_name_length=self._session_name_max_length,
            ensure_subscribed=self._ensure_subscribed,
        )

    def inspect_sessions(
        self,
        thread_ids: Sequence[str],
        *,
        cancelled: Callable[[], bool] | None = None,
        include_offline: bool = True,
    ) -> dict[str, SessionInfo | Exception]:
        del include_offline
        return _sessions.inspect_sessions(
            self._rpc,
            thread_ids,
            cancelled=cancelled,
            max_name_length=self._session_name_max_length,
            ensure_subscribed=self._ensure_subscribed,
        )

    def model_catalog(self, thread_id: str) -> SessionModelCatalog:
        return _sessions.model_catalog(self._rpc, thread_id, target_session=self._target_session)

    def list_models(self, *, runtime: AgentRuntime | None = None) -> list[SessionModelOption]:
        del runtime
        return _sessions.list_models(self._rpc, runtime=self.runtime)

    def update_model(self, thread_id: str, request: UpdateSessionModel) -> SessionModelCatalog:
        return _sessions.update_model(
            self._rpc, thread_id, request, target_session=self._target_session
        )

    def interrupt(self, thread_id: str) -> MemberInterruptResult:
        return _sessions.interrupt_session(
            self._rpc,
            thread_id,
            timeout=self.timeout,
            target_session=self._target_session,
            clock=monotonic,
            sleeper=sleep,
        )

    def resume_session(self, thread_id: str, *, cwd: str | None = None) -> SessionInfo:
        del cwd
        return _resume.resume_session(
            self._rpc, self._active_config(), thread_id, ctx=self._resume_ctx, clock=monotonic
        )

    def discover_skills(self, workspace_path: str, *, force_reload: bool = False) -> SkillDiscovery:
        return _delivery.discover_skills(self._rpc, workspace_path, force_reload=force_reload)

    def list_skills(
        self, workspace_path: str, *, force_reload: bool = False, runtime: object = None
    ) -> SkillCatalog:
        del runtime
        return self.discover_skills(workspace_path, force_reload=force_reload).public_catalog()

    def resolve_skill(self, workspace_path: str, skill_id: str) -> SkillBinding:
        return _delivery.resolve_skill(self._rpc, workspace_path, skill_id)

    def list_mcp_servers(self, thread_id: str) -> McpCatalog:
        return _delivery.list_mcp_servers(self._rpc, thread_id)

    def enqueue(
        self, thread_id: str, client_message_id: str, request: QueueRequest
    ) -> QueueReceipt:
        return _delivery.enqueue_delivery(
            self._rpc,
            thread_id,
            client_message_id,
            request,
            resolve_target_session=self._target_session,
        )

    def submit(
        self, thread_id: str, client_message_id: str, request: QueueRequest
    ) -> QueueReceipt | SteerReceipt:
        return _delivery.submit_delivery(
            self._rpc,
            thread_id,
            client_message_id,
            request,
            resolve_target_session=self._target_session,
        )

    def read_queue_page(self, thread_id: str, cursor: str | None = None) -> QueuePage:
        return _delivery.read_queue_page(self._rpc, thread_id, cursor)

    def list_queue_entries(self, thread_id: str) -> list[QueueEntry]:
        return _delivery.list_queue_entries(self._rpc, thread_id)

    def delete(self, thread_id: str, queued_submission_id: str) -> bool:
        return _delivery.delete_queued_submission(self._rpc, thread_id, queued_submission_id)

    def activation_candidate(self, thread_id: str) -> QueueHead | None:
        return _delivery.activation_candidate(
            self._rpc, thread_id, max_name_length=self._session_name_max_length
        )

    def activate(self, thread_id: str, queued_submission_id: str) -> str:
        return _delivery.activate_queued_submission(self._rpc, thread_id, queued_submission_id)

    def read_input_page(self, thread_id: str, cursor: str | None = None) -> InputPage:
        return _delivery.read_input_page(self._rpc, thread_id, cursor)
