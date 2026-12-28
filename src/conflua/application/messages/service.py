import logging
from datetime import UTC, datetime

from conflua.application.delivery.ports import QueueDriver
from conflua.application.dto.messages import (
    MAX_MESSAGE_CONTENT_LENGTH,
    ClearedMessageQueue,
    CodexQueueClearResult,
    CreateMessage,
)
from conflua.application.errors.delivery import QueueRejectedError
from conflua.application.members.groups import active_member_groups
from conflua.application.persistence import (
    Repositories,
    enrich_messages,
    load_room_state,
    record_delivery_events,
    resolve_active_channel,
    resolve_channel,
)
from conflua.application.transactions import RepositoryScope
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError, RoomNotFoundError
from conflua.domain.rooms.members import active_member, publisher_member
from conflua.domain.rooms.models import Message
from conflua.domain.rooms.rules import (
    build_message,
    validate_publication_replay,
    validate_sender_targets,
)


class MessageService:
    def __init__(
        self,
        scope: RepositoryScope[Repositories],
        *,
        channel_id: str | None = None,
        max_content_length: int = MAX_MESSAGE_CONTENT_LENGTH,
    ) -> None:
        self.scope = scope
        self.channel_id = channel_id
        self.max_content_length = max_content_length

    def for_channel(self, channel_id: str) -> "MessageService":
        return MessageService(
            self.scope, channel_id=channel_id, max_content_length=self.max_content_length
        )

    def post_message(
        self, room_id: str, request: CreateMessage, *, member_id: str | None = None
    ) -> Message:
        with self.scope.write() as repos:
            return self.post_in_scope(
                repos,
                room_id,
                request,
                member_id=member_id,
                channel_id=self.channel_id,
                max_content_length=self.max_content_length,
            )

    @staticmethod
    def post_in_scope(
        repos: Repositories,
        room_id: str,
        request: CreateMessage,
        *,
        member_id: str | None = None,
        channel_id: str | None = None,
        max_content_length: int = MAX_MESSAGE_CONTENT_LENGTH,
    ) -> Message:
        if len(request.content) > max_content_length:
            raise RoomInputError(
                f"消息内容不能超过 {max_content_length} 个字符", code="message_too_long"
            )
        room, channel = resolve_active_channel(repos, room_id, channel_id, lock=True)
        members = repos.members.list_members(room.id, channel.id)
        sender = publisher_member(members, member_id)
        validate_sender_targets(sender, request.mentioned_member_ids)
        mentions = list(dict.fromkeys(request.mentioned_member_ids))
        group_ids = list(dict.fromkeys(request.mentioned_group_ids))
        reply_to_message_id = request.reply_to_message_id
        if request.reply_to_message_seq is not None:
            reply_to_message_id = repos.messages.message_id_by_seq(
                room.id, channel.id, request.reply_to_message_seq
            )
            if reply_to_message_id is None:
                raise RoomInputError("引用的消息不存在", code="reply_message_not_found")
        existing = repos.messages.publication(
            room.id, channel.id, sender.id, request.publication_id
        )
        if existing is not None:
            if not repos.messages.message_exists(room.id, channel.id, existing.id):
                raise RoomConflictError(
                    "该发布记录已清空，请使用新的发布标识", code="publication_cleared"
                )
            validate_publication_replay(
                existing,
                content=request.content,
                mentions=mentions,
                group_ids=group_ids,
                reply_to_message_id=reply_to_message_id,
                capabilities=request.capabilities,
            )
            return enrich_messages(repos, room.id, channel.id, [existing])[0].model_copy(deep=True)
        if reply_to_message_id is not None and not repos.messages.message_exists(
            room.id, channel.id, reply_to_message_id
        ):
            raise RoomInputError("引用的消息不存在", code="reply_message_not_found")
        state = load_room_state(repos, room.id, channel.id)
        message = build_message(
            state,
            content=request.content,
            mentioned_member_ids=mentions,
            mentioned_group_ids=group_ids,
            groups=active_member_groups(repos, room.id, channel.id) if group_ids else None,
            sender_id=sender.id,
            sender_name=sender.name,
            created_at=datetime.now(UTC),
            reply_to_message_id=reply_to_message_id,
            publication_id=request.publication_id,
            seq=repos.messages.next_seq(room.id, channel.id),
            capabilities=request.capabilities,
        )
        repos.messages.insert(room.id, channel.id, message)
        repos.events.append(room.id, channel.id, "message", message.id, message_id=message.id)
        if message.deliveries:
            repos.deliveries.insert_many(room.id, channel.id, message.id, message.deliveries)
            record_delivery_events(
                repos,
                [(room.id, channel.id, delivery.id, message.id) for delivery in message.deliveries],
            )
        return message.model_copy(deep=True)

    def publication(
        self, room_id: str, publication_id: str, *, member_id: str | None = None
    ) -> Message:
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            sender = publisher_member(repos.members.list_members(room.id, channel.id), member_id)
            message = repos.messages.publication(room.id, channel.id, sender.id, publication_id)
            if message is None or not repos.messages.message_exists(
                room.id, channel.id, message.id
            ):
                raise RoomNotFoundError("发布记录不存在", code="publication_not_found")
            return enrich_messages(repos, room.id, channel.id, [message])[0].model_copy(deep=True)

    def delete_message(self, room_id: str, message_id: str) -> None:
        with self.scope.write() as repos:
            room, channel = resolve_active_channel(repos, room_id, self.channel_id, lock=True)
            now = datetime.now(UTC)
            if not repos.messages.mark_deleted(room.id, channel.id, message_id, now):
                raise RoomNotFoundError("消息不存在", code="message_not_found")
            repos.deliveries.soft_delete_by_message(room.id, channel.id, message_id, now)
            repos.events.append(
                room.id,
                channel.id,
                "message_deleted",
                message_id,
                message_id=message_id,
            )

    def _clear_scoped_queue(
        self,
        repos: Repositories,
        room_id: str,
        *,
        member_id: str | None,
        message_id: str | None = None,
    ) -> tuple[str, int, list[str] | None]:
        room, channel = resolve_active_channel(repos, room_id, self.channel_id, lock=True)
        if member_id is not None:
            active_member(repos.members.list_members(room.id, channel.id), member_id)
        if message_id is not None and not repos.messages.message_exists(
            room.id, channel.id, message_id
        ):
            raise RoomNotFoundError("消息不存在", code="message_not_found")
        scoped_ids: list[str] | None = None
        if member_id is not None or message_id is not None:
            scoped_ids = repos.messages.visible_message_ids(
                room.id, channel.id, member_id=member_id, message_id=message_id
            )
        changed = repos.deliveries.soft_delete_active(
            room.id, channel.id, message_ids=scoped_ids, deleted_at=datetime.now(UTC)
        )
        record_delivery_events(
            repos,
            [
                (room.id, channel.id, delivery_id, item_message_id)
                for delivery_id, item_message_id in changed
            ],
        )
        removed = len({item_message_id for _delivery_id, item_message_id in changed})
        return channel.id, removed, scoped_ids

    def clear_queue(self, room_id: str, *, member_id: str | None = None) -> ClearedMessageQueue:
        with self.scope.write() as repos:
            _channel_id, removed, _scoped_ids = self._clear_scoped_queue(
                repos, room_id, member_id=member_id
            )
            return ClearedMessageQueue(removed_messages=removed)

    def delete_queue_message(self, room_id: str, message_id: str) -> ClearedMessageQueue:
        with self.scope.write() as repos:
            _channel_id, removed, _scoped_ids = self._clear_scoped_queue(
                repos, room_id, member_id=None, message_id=message_id
            )
            return ClearedMessageQueue(removed_messages=removed)

    def clear_queue_with_codex(
        self,
        room_id: str,
        driver: QueueDriver,
        *,
        member_id: str | None = None,
    ) -> ClearedMessageQueue:
        with self.scope.write() as repos:
            channel_id, removed, scoped_ids = self._clear_scoped_queue(
                repos, room_id, member_id=member_id
            )
            targets = repos.deliveries.codex_queue_targets(
                room_id, channel_id, message_ids=scoped_ids
            )
        summary = CodexQueueClearResult()
        logger = logging.getLogger(__name__)
        for target in targets:
            if not target.submission_id:
                summary.without_receipt += 1
                continue
            try:
                if driver.delete(target.session_id, target.submission_id):
                    summary.deleted += 1
                else:
                    summary.not_found += 1
            except QueueRejectedError:
                summary.rejected += 1
                logger.warning("Codex rejected queue deletion for room=%s", room_id, exc_info=True)
            except Exception:
                summary.unknown += 1
                logger.exception("Codex queue deletion outcome unknown for room=%s", room_id)
        return ClearedMessageQueue(removed_messages=removed, codex_queue=summary)
