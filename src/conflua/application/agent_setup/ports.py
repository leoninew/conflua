from __future__ import annotations

from collections.abc import Callable
from contextlib import suppress
from dataclasses import dataclass
from threading import Lock
from typing import Protocol

from conflua.application.dto.agent_setup import (
    AgentInstallGuide,
    AgentInstallStatus,
    AgentPrerequisite,
    AgentSetupPlatform,
)
from conflua.application.dto.preferences import Preferences
from conflua.domain.rooms.models import AgentRuntime


class InstallCancellation:
    """Thread-safe cancellation token that triggers registered process terminators immediately."""

    def __init__(self) -> None:
        self._lock = Lock()
        self._cancelled = False
        self._callbacks: list[Callable[[], None]] = []

    @property
    def is_cancelled(self) -> bool:
        with self._lock:
            return self._cancelled

    def register(self, callback: Callable[[], None]) -> Callable[[], None]:
        fire_now = False
        with self._lock:
            if self._cancelled:
                fire_now = True
            else:
                self._callbacks.append(callback)
        if fire_now:
            with suppress(Exception):
                callback()

        def unregister() -> None:
            with self._lock, suppress(ValueError):
                self._callbacks.remove(callback)

        return unregister

    def cancel(self) -> None:
        with self._lock:
            if self._cancelled:
                return
            self._cancelled = True
            callbacks = list(self._callbacks)
            self._callbacks.clear()
        for callback in callbacks:
            with suppress(Exception):
                callback()


@dataclass(frozen=True)
class InstallExecutionResult:
    exit_code: int | None
    cancelled: bool = False
    timed_out: bool = False
    error_code: str | None = None
    error_message: str | None = None


@dataclass(frozen=True)
class ProbeSnapshot:
    runtime: AgentRuntime
    status: AgentInstallStatus
    configured_path: str
    resolved_path: str | None = None
    detected_default_path: str | None = None
    version: str | None = None
    prerequisites: tuple[AgentPrerequisite, ...] = ()


class AgentSetupPreferencesProvider(Protocol):
    def get(self) -> Preferences: ...


class AgentEnvironmentInspector(Protocol):
    @property
    def platform(self) -> AgentSetupPlatform: ...

    def can_install(self) -> bool: ...

    def can_open_login_terminal(self) -> bool: ...

    def build_guide(self, runtime: AgentRuntime) -> AgentInstallGuide: ...

    def probe(self, runtime: AgentRuntime, configured_path: str) -> ProbeSnapshot: ...


class AgentInstallerRunner(Protocol):
    def ensure_install_available(self, runtime: AgentRuntime) -> None: ...

    def run_install(
        self,
        runtime: AgentRuntime,
        *,
        https_proxy: str,
        timeout: float,
        on_log: Callable[[str], None],
        cancellation: InstallCancellation,
    ) -> InstallExecutionResult: ...

    def open_login_terminal(
        self,
        runtime: AgentRuntime,
        resolved_path: str,
        *,
        https_proxy: str,
    ) -> str: ...
