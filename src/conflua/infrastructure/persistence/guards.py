from collections.abc import Generator
from contextlib import AbstractContextManager, contextmanager
from contextvars import ContextVar
from hashlib import sha256
from pathlib import Path

from conflua.domain.rooms.errors import RoomConflictError
from conflua.infrastructure.dispatch.lock import SubmitterLock

_held: ContextVar[frozenset[str]] = ContextVar("conflua_channel_guards", default=frozenset())


@contextmanager
def room_operation(directory: Path, room_id: str) -> Generator[None, None, None]:
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / sha256(room_id.encode()).hexdigest()
    key = str(path.resolve())
    if key in _held.get():
        yield
        return
    lock = SubmitterLock(path)
    if not lock.acquire():
        raise RoomConflictError("聊天室操作正在进行，请稍后重试", code="channel_operation_busy")
    token = _held.set(_held.get() | {key})
    try:
        yield
    finally:
        _held.reset(token)
        lock.release()


@contextmanager
def session_operation(directory: Path, session_id: str) -> Generator[None, None, None]:
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / ("session-" + sha256(session_id.encode()).hexdigest())
    lock = SubmitterLock(path)
    if not lock.acquire():
        raise RoomConflictError("会话操作正在进行，请稍后重试", code="session_operation_busy")
    try:
        yield
    finally:
        lock.release()


class FileOperationGuard:
    def __init__(self, *, directory: Path) -> None:
        self.directory = directory

    def room(self, room_id: str) -> AbstractContextManager[None]:
        return room_operation(self.directory, room_id)

    def session(self, session_id: str) -> AbstractContextManager[None]:
        return session_operation(self.directory, session_id)
