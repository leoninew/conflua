from datetime import UTC, datetime

from conflua.application.dto.context import ContextMessage, ContextQuery, ContextResult
from conflua.application.persistence import Repositories, enrich_messages, resolve_active_channel
from conflua.application.transactions import RepositoryScope
from conflua.domain.identifiers import new_tsid
from conflua.domain.rooms.errors import RoomNotFoundError
from conflua.domain.rooms.members import active_member


class ContextService:
    def __init__(self, scope: RepositoryScope[Repositories], channel_id: str) -> None:
        self.scope = scope
        self.channel_id = channel_id

    def provide(self, room_id: str, member_id: str, request: ContextQuery) -> ContextResult:
        with self.scope.write() as repos:
            room, channel = resolve_active_channel(repos, room_id, self.channel_id)
            repos.channels.working_path(room.id, channel.id, workspace_path=room.workspace_path)
            if repos.members.get_member(room.id, channel.id, member_id) is None:
                raise RoomNotFoundError("聊天室成员不存在", code="member_not_found")
            active_member(repos.members.list_members(room.id, channel.id), member_id)
            target_message_id = request.message_id
            if request.message_seq is not None:
                target_message_id = repos.messages.message_id_by_seq(
                    room.id, channel.id, request.message_seq
                )
                if target_message_id is None:
                    raise RoomNotFoundError(
                        "消息不存在或不在查阅范围内", code="message_not_visible"
                    )
            forward = request.after_seq is not None
            raw_messages, has_older, has_newer = repos.messages.select_window(
                room.id,
                channel.id,
                visible_to_member_id=member_id,
                message_id=target_message_id,
                keyword=request.keyword,
                before_seq=request.before_seq,
                after_seq=request.after_seq,
                forward=forward,
                limit=request.limit,
            )
            more = has_newer if forward else has_older
            if (
                request.message_id is not None or request.message_seq is not None
            ) and not raw_messages:
                raise RoomNotFoundError("消息不存在或不在查阅范围内", code="message_not_visible")
            enriched = enrich_messages(
                repos, room.id, channel.id, raw_messages, include_deliveries=False
            )
            messages = [ContextMessage.model_validate(item.model_dump()) for item in enriched]
            query_id = None
            if messages:
                query_id = new_tsid()
                audit_request = (
                    request.model_copy(update={"message_id": target_message_id})
                    if request.message_seq is not None
                    else request
                )
                repos.context.record_provision(
                    room.id,
                    channel.id,
                    member_id,
                    audit_request,
                    messages,
                    query_id,
                    datetime.now(UTC),
                )
            return ContextResult(
                query_id=query_id,
                messages=messages,
                has_more=more,
                next_before_seq=messages[0].seq if more and not forward else None,
                next_after_seq=messages[-1].seq if more and forward else None,
            )
