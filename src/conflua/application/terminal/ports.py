from __future__ import annotations

from typing import TYPE_CHECKING, Protocol

if TYPE_CHECKING:
    from conflua.application.dto.terminal import TerminalActivityEvent


class TerminalSubscription(Protocol):
    @property
    def initial_bytes(self) -> bytes: ...

    def get(self, timeout: float | None = None) -> bytes | None:
        """Return the next frame or None on close. Raise queue.Empty on timeout."""
        ...

    def close(self) -> None: ...


class TerminalEventSubscription(Protocol):
    @property
    def initial_events(self) -> tuple[TerminalActivityEvent, ...]: ...

    def get(self, timeout: float | None = None) -> TerminalActivityEvent | None:
        """Return the next event or None on close. Raise queue.Empty on timeout."""
        ...

    def close(self) -> None: ...


class TerminalStreamPrepare(Protocol):
    def __call__(self, session_id: str) -> None: ...


class TerminalStreamHub(Protocol):
    def subscribe(self, session_id: str) -> TerminalSubscription: ...

    def subscribe_events(self, session_id: str) -> TerminalEventSubscription: ...

    def close_all(self) -> None: ...
