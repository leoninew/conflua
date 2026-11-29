from typing import Protocol


class TerminalSubscription(Protocol):
    @property
    def initial_bytes(self) -> bytes: ...

    def get(self, timeout: float | None = None) -> bytes | None:
        """Return the next frame or None on close. Raise queue.Empty on timeout."""
        ...

    def close(self) -> None: ...


class TerminalStreamPrepare(Protocol):
    def __call__(self, session_id: str) -> None: ...


class TerminalStreamHub(Protocol):
    def subscribe(self, session_id: str) -> TerminalSubscription: ...

    def close_all(self) -> None: ...
