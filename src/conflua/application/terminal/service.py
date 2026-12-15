from collections.abc import Callable, Mapping
from dataclasses import dataclass
from threading import Lock
from typing import TypeVar

from conflua.application.dto.terminal import (
    OpenedMemberActivityStream,
    OpenedMemberTerminal,
    TerminalActivityEvent,
)
from conflua.application.errors.terminal import (
    MemberTerminalUnsupportedError,
    TerminalCapacityExceededError,
    TerminalUnavailableError,
)
from conflua.application.persistence import Repositories, resolve_active_channel
from conflua.application.terminal.ports import (
    TerminalEventSubscription,
    TerminalStreamHub,
    TerminalStreamPrepare,
    TerminalSubscription,
)
from conflua.application.transactions import RepositoryScope
from conflua.domain.rooms.errors import RoomNotFoundError
from conflua.domain.rooms.models import AgentRuntime

DEFAULT_MAX_SUBSCRIPTIONS = 16

_SubscriptionT = TypeVar("_SubscriptionT")


@dataclass(frozen=True)
class _MemberSubscription:
    subscription: TerminalSubscription
    release: Callable[[], None]

    @property
    def initial_bytes(self) -> bytes:
        return self.subscription.initial_bytes

    def get(self, timeout: float | None = None) -> bytes | None:
        return self.subscription.get(timeout)

    def close(self) -> None:
        try:
            self.subscription.close()
        finally:
            self.release()


@dataclass(frozen=True)
class _MemberEventSubscription:
    subscription: TerminalEventSubscription
    release: Callable[[], None]

    @property
    def initial_events(self) -> tuple[TerminalActivityEvent, ...]:
        return self.subscription.initial_events

    def get(self, timeout: float | None = None) -> TerminalActivityEvent | None:
        return self.subscription.get(timeout)

    def close(self) -> None:
        try:
            self.subscription.close()
        finally:
            self.release()


class SessionTerminalService:
    def __init__(
        self,
        transactions: RepositoryScope[Repositories],
        hub: TerminalStreamHub,
        *,
        prepares: Mapping[AgentRuntime, TerminalStreamPrepare] | None = None,
        max_subscriptions: int = DEFAULT_MAX_SUBSCRIPTIONS,
    ) -> None:
        self._transactions = transactions
        self._hub = hub
        self._prepares = dict(prepares or {})
        self._max_subscriptions = max_subscriptions
        self._lock = Lock()
        self._reservations: set[object] = set()
        self._closed = False

    def open(self, room_id: str, channel_id: str, member_id: str) -> OpenedMemberTerminal:
        session_id, runtime, subscription, release = self._open_stream(
            room_id, channel_id, member_id, self._hub.subscribe
        )
        return OpenedMemberTerminal(session_id, runtime, _MemberSubscription(subscription, release))

    def open_events(
        self, room_id: str, channel_id: str, member_id: str
    ) -> OpenedMemberActivityStream:
        session_id, runtime, subscription, release = self._open_stream(
            room_id, channel_id, member_id, self._hub.subscribe_events
        )
        return OpenedMemberActivityStream(
            session_id, runtime, _MemberEventSubscription(subscription, release)
        )

    def _open_stream(
        self,
        room_id: str,
        channel_id: str,
        member_id: str,
        subscribe: Callable[[str], _SubscriptionT],
    ) -> tuple[str, AgentRuntime, _SubscriptionT, Callable[[], None]]:
        with self._transactions.read() as repos:
            room, channel = resolve_active_channel(repos, room_id, channel_id)
            member = repos.members.get_member(room.id, channel.id, member_id)
            if member is None or member.deleted_at is not None:
                raise RoomNotFoundError("成员不存在或已被移除", code="member_not_found")
            session_id = member.session_id
            if member.kind != "agent" or not session_id:
                raise MemberTerminalUnsupportedError()
            runtime = repos.members.session_runtime(session_id)
            if runtime is None:
                raise TerminalUnavailableError()

        token = object()
        with self._lock:
            if self._closed:
                raise TerminalUnavailableError()
            if len(self._reservations) >= self._max_subscriptions:
                raise TerminalCapacityExceededError()
            self._reservations.add(token)

        def release() -> None:
            with self._lock:
                self._reservations.discard(token)

        try:
            prepare = self._prepares.get(runtime)
            if prepare is not None:
                try:
                    prepare(session_id)
                except Exception as exc:
                    raise TerminalUnavailableError() from exc
            with self._lock:
                if self._closed:
                    raise TerminalUnavailableError()
                subscription = subscribe(session_id)
        except BaseException:
            release()
            raise

        return session_id, runtime, subscription, release

    def close_all(self) -> None:
        with self._lock:
            self._closed = True
            self._reservations.clear()
            self._hub.close_all()
