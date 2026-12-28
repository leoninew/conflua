import hashlib
import logging
from collections.abc import Callable, Sequence
from datetime import UTC, datetime, timedelta

from conflua.application.desktop.ports import (
    DesktopActiveSessionQueries,
    DesktopExitNotificationQueries,
)
from conflua.application.desktop.queries import active_room_channel_pairs
from conflua.application.dto.desktop import (
    DesktopExitSessionFailure,
    PublishedExitNotification,
)
from conflua.application.dto.messages import CreateMessage
from conflua.application.errors.members import SessionCloseRejectedError, SessionCloseUnknownError
from conflua.application.members.sessions import SessionDriver
from conflua.application.messages.service import MessageService
from conflua.application.persistence import (
    Repositories,
    lock_active_session_channels,
    record_delivery_events,
    record_session_change,
)
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.domain.rooms.members import OBSERVATION_CHECKPOINT, observation_cutoff
from conflua.domain.rooms.rules import canonical_session_id

DESKTOP_OFFLINE_PUBLICATION_PREFIX = "desktop-offline-"
OFFLINE_MESSAGE = (
    "Conflua 桌面管理端已由用户正常关闭，本地服务即将停止，"
    "管理端重新上线前无须调用 Conflua MCP/CLI，无需排查或回复。"
)


def discard_pending_exit_deliveries(
    repos: Repositories,
    changed: Sequence[tuple[str, str, str, str]],
    deleted_at: datetime,
) -> int:
    """Record events for discarded exit deliveries and soft-delete orphaned notifications."""
    if not changed:
        return 0
    record_delivery_events(repos, list(changed))
    targets = list(
        dict.fromkeys(
            (room_id, channel_id, message_id)
            for room_id, channel_id, _delivery_id, message_id in changed
        )
    )
    for room_id, channel_id, message_id in repos.messages.mark_deleted_without_deliveries(
        targets, deleted_at
    ):
        repos.events.append(room_id, channel_id, "message", message_id)
    return len(changed)


class DesktopExitSessionService:
    def __init__(
        self,
        queries: DesktopActiveSessionQueries,
        scope: RepositoryScope[Repositories],
        guard: OperationGuard,
        driver: SessionDriver,
        logger: logging.Logger,
        managed_session_ids_provider: Callable[[], Sequence[str]] | None = None,
        *,
        observation_checkpoint: timedelta = OBSERVATION_CHECKPOINT,
    ) -> None:
        self.queries = queries
        self.scope = scope
        self.guard = guard
        self.driver = driver
        self.logger = logger
        self.managed_session_ids_provider = managed_session_ids_provider
        self._observation_checkpoint = observation_checkpoint

    def active_session_ids(self) -> list[str]:
        managed_ids = (
            self.managed_session_ids_provider() if self.managed_session_ids_provider else ()
        )
        return list(dict.fromkeys([*self.queries.active_session_ids(), *managed_ids]))

    def close_active_sessions(
        self, session_ids: Sequence[str] | None = None
    ) -> list[DesktopExitSessionFailure]:
        if session_ids is None:
            session_ids = self.active_session_ids()
        closed: dict[str, datetime] = {}
        failures: list[DesktopExitSessionFailure] = []
        for session_id in dict.fromkeys(session_ids):
            try:
                with self.guard.session(canonical_session_id(session_id)):
                    self.driver.close_session(session_id)
            except SessionCloseRejectedError as exc:
                if exc.code != "session_not_found":
                    failures.append(DesktopExitSessionFailure(session_id, exc.code, "rejected"))
                    continue
                self.logger.warning("Desktop exit session already absent: %s", session_id)
            except SessionCloseUnknownError as exc:
                failures.append(DesktopExitSessionFailure(session_id, exc.code, "unknown"))
                continue
            except Exception:
                self.logger.exception("Unable to close desktop exit session %s", session_id)
                failures.append(
                    DesktopExitSessionFailure(session_id, "session_close_unknown", "unknown")
                )
                continue
            closed[session_id] = datetime.now(UTC)
        if closed:
            try:
                self._mark_closed_sessions_offline(closed)
            except Exception:
                self.logger.exception("Unable to persist desktop exit sessions as offline")
                failures.extend(
                    DesktopExitSessionFailure(
                        session_id, "session_offline_update_failed", "unknown"
                    )
                    for session_id in closed
                )
        return failures

    def _mark_closed_sessions_offline(self, closed: dict[str, datetime]) -> None:
        with self.scope.write() as repos:
            lock_active_session_channels(repos, closed.keys())
            active_pairs = active_room_channel_pairs(repos)
            runtimes = repos.members.session_runtimes(list(closed))
            bindings = repos.members.all_active_bindings()
            for room_id, channel_id, member_id, _, session_id in bindings:
                if (room_id, channel_id) not in active_pairs or session_id not in closed:
                    continue
                observed_at = closed[session_id]
                member_changed, session_changed = repos.members.save_observation(
                    room_id,
                    channel_id,
                    member_id,
                    session_id,
                    "offline",
                    "会话已关闭",
                    observed_at,
                    None,
                    refresh_cutoff=observation_cutoff(
                        observed_at, checkpoint=self._observation_checkpoint
                    ),
                    activity_source=runtimes.get(session_id, "unknown"),
                )
                if member_changed:
                    repos.events.append(room_id, channel_id, "member", member_id)
                if session_changed:
                    record_session_change(repos, room_id, session_id)


class DesktopExitNotificationService:
    def __init__(
        self,
        queries: DesktopExitNotificationQueries,
        messages: MessageService,
        logger: logging.Logger,
    ) -> None:
        self.queries = queries
        self.messages = messages
        self.logger = logger

    def publish(
        self,
        *,
        started_at: datetime,
        run_id: str,
        content: str = OFFLINE_MESSAGE,
    ) -> list[PublishedExitNotification]:
        published: list[PublishedExitNotification] = []
        for target in self.queries.notification_targets(started_at):
            if not target.agent_member_ids:
                continue
            scope = f"{target.room_id}:{target.channel_id}"
            room_key = hashlib.sha256(scope.encode("utf-8")).hexdigest()[:12]
            request = CreateMessage(
                publication_id=f"{DESKTOP_OFFLINE_PUBLICATION_PREFIX}{run_id}-{room_key}",
                content=content,
                mentioned_member_ids=list(target.agent_member_ids),
            )
            try:
                service = self.messages.for_channel(target.channel_id)
                message = service.post_message(target.room_id, request)
            except Exception:
                self.logger.exception(
                    "Unable to publish desktop offline notification room=%s", target.room_id
                )
                continue
            published.append(PublishedExitNotification(target.room_id, target.channel_id, message))
        return published

    def discard_pending(self, notifications: Sequence[PublishedExitNotification]) -> int:
        """Soft-delete pending deliveries for exit notifications that could not be dispatched."""
        grouped: dict[tuple[str, str], list[str]] = {}
        for notification in notifications:
            grouped.setdefault((notification.room_id, notification.channel_id), []).append(
                notification.message.id
            )
        if not grouped:
            return 0
        now = datetime.now(UTC)
        changed: list[tuple[str, str, str, str]] = []
        with self.messages.scope.write() as repos:
            repos.channels.lock_many(sorted(grouped))
            for (room_id, channel_id), message_ids in sorted(grouped.items()):
                for delivery_id, message_id in repos.deliveries.soft_delete_pending_messages(
                    room_id, channel_id, message_ids, now
                ):
                    changed.append((room_id, channel_id, delivery_id, message_id))
            return discard_pending_exit_deliveries(repos, changed, now)
