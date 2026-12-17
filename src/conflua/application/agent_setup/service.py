from __future__ import annotations

import logging
from collections import deque
from collections.abc import Callable
from dataclasses import dataclass
from datetime import UTC, datetime
from threading import Event, Lock, Thread
from time import monotonic
from uuid import uuid4

from conflua.application.agent_setup.ports import (
    AgentEnvironmentInspector,
    AgentInstallerRunner,
    AgentSetupPreferencesProvider,
    InstallCancellation,
    ProbeSnapshot,
)
from conflua.application.dto.agent_setup import (
    AgentInstallJob,
    AgentInstallJobResponse,
    AgentInstallJobStatus,
    AgentInstallStatusResponse,
    AgentSetupDetailResponse,
    AgentSetupItem,
    AgentsSetupSnapshot,
    OpenLoginTerminalResponse,
)
from conflua.application.dto.preferences import Preferences
from conflua.application.errors.agent_setup import (
    AgentInstallConflictError,
    AgentInstallNotFoundError,
    AgentNotInstalledError,
)
from conflua.domain.rooms.models import AgentRuntime

logger = logging.getLogger(__name__)

AGENT_RUNTIMES: tuple[AgentRuntime, ...] = ("codex", "antigravity", "grok", "claude")
DEFAULT_PROBE_CACHE_TTL_SECONDS = 15.0
DEFAULT_INSTALL_TIMEOUT_SECONDS = 600.0
DEFAULT_MAX_LOG_LINES = 400
DEFAULT_MAX_LOG_LINE_LENGTH = 500
CANCEL_WAIT_TIMEOUT_SECONDS = 1.5


@dataclass(frozen=True)
class _CachedProbe:
    configured_path: str
    snapshot: ProbeSnapshot
    recorded_at: float


class _InstallJobState:
    def __init__(
        self,
        *,
        job_id: str,
        runtime: AgentRuntime,
        using_proxy: bool,
        started_at: datetime,
        max_log_lines: int,
        max_log_line_length: int,
    ) -> None:
        self.job_id = job_id
        self.runtime = runtime
        self.status: AgentInstallJobStatus = "running"
        self.using_proxy = using_proxy
        self.started_at = started_at
        self.finished_at: datetime | None = None
        self.exit_code: int | None = None
        self.error_code: str | None = None
        self.error_message: str | None = None
        self.plugin_sync_triggered = False

        self.cancellation = InstallCancellation()
        self.done_event = Event()
        self.thread: Thread | None = None

        self._max_log_lines = max(1, max_log_lines)
        self._max_log_line_length = max(1, max_log_line_length)
        self._entries: deque[tuple[int, str]] = deque()
        self._next_index = 0
        self._logs_truncated = False

    def append_log(self, raw_line: str) -> None:
        cleaned = raw_line.rstrip("\r\n")
        if len(cleaned) > self._max_log_line_length:
            cleaned = cleaned[: self._max_log_line_length]
        if len(self._entries) >= self._max_log_lines:
            self._entries.popleft()
            self._logs_truncated = True
        self._entries.append((self._next_index, cleaned))
        self._next_index += 1

    def snapshot(self, *, after: int | None = None) -> AgentInstallJob:
        if after is None:
            logs = [text for _, text in self._entries]
        else:
            cursor = max(0, after)
            logs = [text for index, text in self._entries if index >= cursor]
        return AgentInstallJob(
            jobId=self.job_id,
            runtime=self.runtime,
            status=self.status,
            usingProxy=self.using_proxy,
            startedAt=self.started_at,
            finishedAt=self.finished_at,
            exitCode=self.exit_code,
            errorCode=self.error_code,
            errorMessage=self.error_message,
            logCursor=self._next_index,
            logs=logs,
            logsTruncated=self._logs_truncated,
            pluginSyncTriggered=self.plugin_sync_triggered,
        )


def _utc_now() -> datetime:
    return datetime.now(UTC)


def _agent_pref_fields(preferences: Preferences, runtime: AgentRuntime) -> tuple[str, str]:
    agents = preferences.agents
    if runtime == "codex":
        return agents.codex.path, agents.codex.https_proxy
    if runtime == "antigravity":
        return agents.antigravity.path, agents.antigravity.https_proxy
    if runtime == "grok":
        return agents.grok.path, agents.grok.https_proxy
    return agents.claude.path, agents.claude.https_proxy


class AgentSetupService:
    def __init__(
        self,
        preferences: AgentSetupPreferencesProvider,
        inspector: AgentEnvironmentInspector,
        installer: AgentInstallerRunner,
        *,
        on_install_succeeded: Callable[[AgentRuntime], bool] | None = None,
        cache_ttl_seconds: float = DEFAULT_PROBE_CACHE_TTL_SECONDS,
        install_timeout_seconds: float = DEFAULT_INSTALL_TIMEOUT_SECONDS,
        max_log_lines: int = DEFAULT_MAX_LOG_LINES,
        max_log_line_length: int = DEFAULT_MAX_LOG_LINE_LENGTH,
        clock: Callable[[], float] = monotonic,
        now: Callable[[], datetime] = _utc_now,
    ) -> None:
        self._preferences = preferences
        self._inspector = inspector
        self._installer = installer
        self._on_install_succeeded = on_install_succeeded
        self._cache_ttl_seconds = max(0.0, cache_ttl_seconds)
        self._install_timeout_seconds = max(0.1, install_timeout_seconds)
        self._max_log_lines = max_log_lines
        self._max_log_line_length = max_log_line_length
        self._clock = clock
        self._now = now

        self._lock = Lock()
        self._probe_cache: dict[AgentRuntime, _CachedProbe] = {}
        self._jobs: dict[AgentRuntime, _InstallJobState] = {}

    def invalidate_cache(self, runtime: AgentRuntime | None = None) -> None:
        with self._lock:
            if runtime is None:
                self._probe_cache.clear()
            else:
                self._probe_cache.pop(runtime, None)

    def get_all_setup(
        self,
        *,
        refresh: bool = False,
        local_access: bool = True,
    ) -> AgentsSetupSnapshot:
        preferences = self._preferences.get()
        agents: dict[AgentRuntime, AgentSetupItem] = {
            runtime: self._build_setup_item(
                runtime,
                preferences=preferences,
                refresh=refresh,
                local_access=local_access,
            )
            for runtime in AGENT_RUNTIMES
        }
        return AgentsSetupSnapshot(
            platform=self._inspector.platform,
            canInstall=self._inspector.can_install() if local_access else False,
            canOpenLoginTerminal=(
                self._inspector.can_open_login_terminal() if local_access else False
            ),
            agents=agents,
        )

    def get_agent_setup(
        self,
        runtime: AgentRuntime,
        *,
        refresh: bool = False,
        local_access: bool = True,
    ) -> AgentSetupDetailResponse:
        preferences = self._preferences.get()
        item = self._build_setup_item(
            runtime,
            preferences=preferences,
            refresh=refresh,
            local_access=local_access,
        )
        return AgentSetupDetailResponse(
            platform=self._inspector.platform,
            canInstall=self._inspector.can_install() if local_access else False,
            canOpenLoginTerminal=(
                self._inspector.can_open_login_terminal() if local_access else False
            ),
            agent=item,
        )

    def start_install(self, runtime: AgentRuntime) -> AgentInstallJobResponse:
        preferences = self._preferences.get()
        _, https_proxy = _agent_pref_fields(preferences, runtime)
        with self._lock:
            existing = self._jobs.get(runtime)
            if existing is not None and existing.status == "running":
                raise AgentInstallConflictError(runtime)

        self._installer.ensure_install_available(runtime)

        with self._lock:
            existing = self._jobs.get(runtime)
            if existing is not None and existing.status == "running":
                raise AgentInstallConflictError(runtime)
            state = _InstallJobState(
                job_id=f"job_{uuid4().hex[:16]}",
                runtime=runtime,
                using_proxy=bool(https_proxy.strip()),
                started_at=self._now(),
                max_log_lines=self._max_log_lines,
                max_log_line_length=self._max_log_line_length,
            )
            self._jobs[runtime] = state
            worker = Thread(
                target=self._run_install_job,
                args=(state, https_proxy.strip()),
                name=f"conflua-agent-install-{runtime}",
                daemon=True,
            )
            state.thread = worker
            initial_snapshot = state.snapshot(after=None)

        worker.start()
        return AgentInstallJobResponse(job=initial_snapshot)

    def get_install_status(
        self,
        runtime: AgentRuntime,
        *,
        after: int | None = None,
        local_access: bool = True,
    ) -> AgentInstallStatusResponse:
        if not local_access:
            return AgentInstallStatusResponse(job=None, agent=None)
        with self._lock:
            state = self._jobs.get(runtime)
            if state is None:
                return AgentInstallStatusResponse(job=None, agent=None)
            job = state.snapshot(after=after)
        if job.status == "running":
            return AgentInstallStatusResponse(job=job, agent=None)
        preferences = self._preferences.get()
        agent = self._build_setup_item(
            runtime,
            preferences=preferences,
            refresh=False,
            local_access=True,
            install_job_override=job,
        )
        return AgentInstallStatusResponse(job=job, agent=agent)

    def cancel_install(self, runtime: AgentRuntime) -> AgentInstallJobResponse:
        with self._lock:
            state = self._jobs.get(runtime)
            if state is None:
                raise AgentInstallNotFoundError(runtime)
            is_running = state.status == "running"
            cancellation = state.cancellation
            done_event = state.done_event

        if is_running:
            cancellation.cancel()
            done_event.wait(timeout=CANCEL_WAIT_TIMEOUT_SECONDS)

        with self._lock:
            return AgentInstallJobResponse(job=state.snapshot(after=None))

    def open_login_terminal(self, runtime: AgentRuntime) -> OpenLoginTerminalResponse:
        preferences = self._preferences.get()
        configured_path, https_proxy = _agent_pref_fields(preferences, runtime)
        probe = self._probe_cached(runtime, configured_path, refresh=False)
        if probe.status != "installed" or probe.resolved_path is None:
            probe = self._probe_cached(runtime, configured_path, refresh=True)
        if probe.status != "installed" or probe.resolved_path is None:
            raise AgentNotInstalledError(runtime)
        command = self._installer.open_login_terminal(
            runtime,
            probe.resolved_path,
            https_proxy=https_proxy.strip(),
        )
        return OpenLoginTerminalResponse(launched=True, command=command)

    def close(self, *, wait_timeout: float = 3.0) -> None:
        with self._lock:
            running = [state for state in self._jobs.values() if state.status == "running"]
        for state in running:
            state.cancellation.cancel()
        deadline = self._clock() + max(0.0, wait_timeout)
        for state in running:
            thread = state.thread
            if thread is not None and thread.is_alive():
                remaining = max(0.0, deadline - self._clock())
                thread.join(timeout=remaining)

    def _probe_cached(
        self,
        runtime: AgentRuntime,
        configured_path: str,
        *,
        refresh: bool,
    ) -> ProbeSnapshot:
        now = self._clock()
        if not refresh and self._cache_ttl_seconds > 0:
            with self._lock:
                cached = self._probe_cache.get(runtime)
                if (
                    cached is not None
                    and cached.configured_path == configured_path
                    and (now - cached.recorded_at) < self._cache_ttl_seconds
                ):
                    return cached.snapshot

        snapshot = self._inspector.probe(runtime, configured_path)
        with self._lock:
            self._probe_cache[runtime] = _CachedProbe(
                configured_path=configured_path,
                snapshot=snapshot,
                recorded_at=self._clock(),
            )
        return snapshot

    def _build_setup_item(
        self,
        runtime: AgentRuntime,
        *,
        preferences: Preferences,
        refresh: bool,
        local_access: bool,
        install_job_override: AgentInstallJob | None = None,
    ) -> AgentSetupItem:
        configured_path, https_proxy = _agent_pref_fields(preferences, runtime)
        probe = self._probe_cached(runtime, configured_path, refresh=refresh)
        guide = self._inspector.build_guide(runtime)

        job_snapshot: AgentInstallJob | None = None
        if local_access:
            if install_job_override is not None:
                job_snapshot = install_job_override
            else:
                with self._lock:
                    state = self._jobs.get(runtime)
                    if state is not None:
                        job_snapshot = state.snapshot(after=None)

        return AgentSetupItem(
            runtime=runtime,
            status=probe.status,
            configuredPath=probe.configured_path,
            resolvedPath=probe.resolved_path,
            detectedDefaultPath=probe.detected_default_path,
            version=probe.version,
            httpsProxy=https_proxy,
            prerequisites=list(probe.prerequisites),
            guide=guide,
            installJob=job_snapshot,
        )

    def _run_install_job(self, state: _InstallJobState, https_proxy: str) -> None:
        runtime = state.runtime

        def append_log(line: str) -> None:
            with self._lock:
                state.append_log(line)

        final_status: AgentInstallJobStatus = "failed"
        exit_code: int | None = None
        error_code: str | None = None
        error_message: str | None = None
        plugin_sync_triggered = False

        try:
            result = self._installer.run_install(
                runtime,
                https_proxy=https_proxy,
                timeout=self._install_timeout_seconds,
                on_log=append_log,
                cancellation=state.cancellation,
            )
            exit_code = result.exit_code
            if result.cancelled or state.cancellation.is_cancelled:
                final_status = "cancelled"
                error_code = "install_cancelled"
                error_message = result.error_message or "Installation was cancelled"
            elif result.timed_out:
                final_status = "failed"
                error_code = result.error_code or "install_timeout"
                error_message = (
                    result.error_message
                    or f"Installation timed out after {int(self._install_timeout_seconds)}s"
                )
            elif result.exit_code == 0:
                final_status = "succeeded"
                error_code = None
                error_message = None
            else:
                final_status = "failed"
                error_code = result.error_code or "install_failed"
                error_message = (
                    result.error_message or f"Installer exited with code {result.exit_code}"
                )
        except Exception as exc:
            if state.cancellation.is_cancelled:
                final_status = "cancelled"
                error_code = "install_cancelled"
                error_message = "Installation was cancelled"
            else:
                logger.warning("Agent installation job failed for %s: %s", runtime, exc)
                final_status = "failed"
                error_code = getattr(exc, "code", None) or "install_failed"
                error_message = str(exc) or "Agent installation failed"

        try:
            self.invalidate_cache(runtime)
            preferences = self._preferences.get()
            configured_path, _ = _agent_pref_fields(preferences, runtime)
            refreshed_probe = self._probe_cached(runtime, configured_path, refresh=True)
            if final_status == "succeeded":
                if refreshed_probe.status == "installed":
                    if self._on_install_succeeded is not None:
                        try:
                            plugin_sync_triggered = bool(self._on_install_succeeded(runtime))
                        except Exception as callback_exc:
                            logger.warning(
                                "Post-install plugin sync trigger failed for %s: %s",
                                runtime,
                                callback_exc,
                            )
                else:
                    append_log(
                        "[conflua] Installer exited with code 0, but the executable was not "
                        "detected at the configured path. Please verify the path or restart."
                    )
        except Exception as probe_exc:
            logger.warning("Post-install probe failed for %s: %s", runtime, probe_exc)
        finally:
            with self._lock:
                state.status = final_status
                state.finished_at = self._now()
                state.exit_code = exit_code
                state.error_code = error_code
                state.error_message = error_message
                state.plugin_sync_triggered = plugin_sync_triggered
                state.done_event.set()
