from conflua.application.dto.groups import MemberGroupNode, MemberTree
from conflua.application.dto.messages import (
    MessagePage,
    MessageQueuePage,
    MessageSearchFilter,
    MessageUpdatesQuery,
    validate_message_search_filter,
)
from conflua.application.dto.rooms import (
    ChannelMessageHead,
    RoomActivity,
    RoomEventPage,
    RoomMetadata,
    RoomSnapshot,
)
from conflua.application.persistence import (
    Repositories,
    attach_metadata_repository_key,
    attach_repository_key,
    build_activity,
    build_metadata,
    enrich_messages,
    resolve_active_channel,
    resolve_channel,
)
from conflua.application.rooms.ports import RepositoryKeyResolver, RoomQueries
from conflua.application.transactions import RepositoryScope
from conflua.domain.rooms.errors import RoomInputError, RoomNotFoundError
from conflua.domain.rooms.groups import validate_member_tree
from conflua.domain.rooms.members import active_member, session_member
from conflua.domain.rooms.models import Member, Message, Room


def _validate_cursor_args(
    before_seq: int | None,
    after_seq: int | None,
    around_seq: int | None,
) -> None:
    if sum(seq is not None for seq in (before_seq, after_seq, around_seq)) > 1:
        raise RoomInputError(
            "before_seq、after_seq、around_seq 只能指定一个",
            code="validation_error",
        )


class RoomReader(RoomQueries):
    def __init__(
        self,
        scope: RepositoryScope[Repositories],
        *,
        channel_id: str | None = None,
        repository_resolver: RepositoryKeyResolver | None = None,
    ) -> None:
        self.scope = scope
        self.channel_id = channel_id
        self._repository_resolver = repository_resolver

    def for_channel(self, channel_id: str) -> "RoomReader":
        return RoomReader(
            self.scope,
            channel_id=channel_id,
            repository_resolver=self._repository_resolver,
        )

    def rooms(self) -> list[Room]:
        with self.scope.read() as repos:
            rooms = repos.rooms.rooms()
        return [attach_repository_key(room, self._repository_resolver) for room in rooms]

    def require_active_channel(self, room_id: str) -> None:
        with self.scope.read() as repos:
            resolve_active_channel(repos, room_id, self.channel_id)

    def channel_message_heads(self) -> list[ChannelMessageHead]:
        heads, _has_active_agents = self.channel_message_heads_summary()
        return heads

    def channel_message_heads_summary(self) -> tuple[list[ChannelMessageHead], bool]:
        with self.scope.read() as repos:
            rooms = {room.id: room.workspace_path for room in repos.rooms.rooms()}
            channels = repos.channels.list_active_for_rooms(rooms)
            if not channels:
                return [], False
            pairs = [(channel.room_id, channel.id) for channel in channels]
            has_active_agents = repos.members.has_active_agent_sessions(pairs)
            humans = repos.members.human_member_ids(pairs)
            seqs = repos.messages.latest_seqs_excluding_publishers(
                [
                    (room_id, channel_id, humans.get((room_id, channel_id), ""))
                    for room_id, channel_id in pairs
                ]
            )
            heads = [
                ChannelMessageHead(
                    room_id=channel.room_id,
                    channel_id=channel.id,
                    latest_seq=seqs.get((channel.room_id, channel.id), 0),
                )
                for channel in channels
            ]
            return heads, has_active_agents

    def member_for_session(self, room_id: str, session_id: str) -> Member:
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            return session_member(repos.members.list_members(room.id, channel.id), session_id)

    def member_tree(self, room_id: str) -> MemberTree:
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            groups = {
                group.id: group
                for group in repos.groups.list_groups(room.id, channel.id, include_deleted=False)
            }
            members = repos.members.list_members(room.id, channel.id, include_deleted=False)
            validate_member_tree(groups, members)
            return MemberTree(
                groups=[
                    MemberGroupNode.model_validate(group)
                    for group in sorted(groups.values(), key=lambda group: (group.name, group.id))
                ],
                members=sorted(members, key=lambda member: (member.name, member.id)),
            )

    def metadata(self, room_id: str) -> RoomMetadata:
        with self.scope.read() as repos:
            metadata = build_metadata(repos, room_id, self.channel_id)
        return attach_metadata_repository_key(metadata, self._repository_resolver)

    def activity(self, room_id: str) -> RoomActivity:
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            return build_activity(repos, room.id, channel.id)

    def message_updates(self, room_id: str, request: MessageUpdatesQuery) -> list[Message]:
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            if request.member_id is not None:
                active_member(repos.members.list_members(room.id, channel.id), request.member_id)
            raw = repos.messages.list_updates(room.id, channel.id, request)
            return enrich_messages(repos, room.id, channel.id, raw)

    def snapshot(
        self,
        room_id: str,
        *,
        member_id: str | None = None,
        keyword: str | None = None,
        before_seq: int | None = None,
        after_seq: int | None = None,
        around_seq: int | None = None,
        limit: int = 50,
    ) -> RoomSnapshot:
        _validate_cursor_args(before_seq, after_seq, around_seq)
        with self.scope.read() as repos:
            metadata = build_metadata(repos, room_id, self.channel_id)
            page = self._page_in_scope(
                repos,
                room_id,
                member_id=member_id,
                keyword=keyword,
                before_seq=before_seq,
                after_seq=after_seq,
                around_seq=around_seq,
                limit=limit,
            )
        metadata = attach_metadata_repository_key(metadata, self._repository_resolver)
        return RoomSnapshot(**metadata.model_dump(), **page.model_dump())

    def _page_in_scope(
        self,
        repos: Repositories,
        room_id: str,
        *,
        member_id: str | None,
        keyword: str | None,
        before_seq: int | None,
        after_seq: int | None = None,
        around_seq: int | None = None,
        limit: int,
        search_filter: MessageSearchFilter | None = None,
    ) -> MessagePage:
        _validate_cursor_args(before_seq, after_seq, around_seq)
        validated_filter = (
            validate_message_search_filter(search_filter) if search_filter is not None else None
        )
        active_filter = (
            validated_filter
            if validated_filter is not None and not validated_filter.is_empty()
            else None
        )
        room, channel = resolve_channel(repos, room_id, self.channel_id)
        if member_id is not None:
            active_member(repos.members.list_members(room.id, channel.id), member_id)
        if around_seq is not None:
            if active_filter is not None:
                raw, has_more, has_newer = repos.messages.select_around_window(
                    room.id,
                    channel.id,
                    around_seq=around_seq,
                    visible_to_member_id=member_id,
                    keyword=keyword,
                    search_filter=active_filter,
                    limit=limit,
                )
            else:
                raw, has_more, has_newer = repos.messages.select_around_window(
                    room.id,
                    channel.id,
                    around_seq=around_seq,
                    visible_to_member_id=member_id,
                    keyword=keyword,
                    limit=limit,
                )
        elif after_seq is not None:
            if active_filter is not None:
                raw, has_more, has_newer = repos.messages.select_window(
                    room.id,
                    channel.id,
                    visible_to_member_id=member_id,
                    keyword=keyword,
                    search_filter=active_filter,
                    after_seq=after_seq,
                    forward=True,
                    limit=limit,
                )
            else:
                raw, has_more, has_newer = repos.messages.select_window(
                    room.id,
                    channel.id,
                    visible_to_member_id=member_id,
                    keyword=keyword,
                    after_seq=after_seq,
                    forward=True,
                    limit=limit,
                )
        else:
            if active_filter is not None:
                raw, has_more, has_newer = repos.messages.select_window(
                    room.id,
                    channel.id,
                    visible_to_member_id=member_id,
                    keyword=keyword,
                    search_filter=active_filter,
                    before_seq=before_seq,
                    forward=False,
                    limit=limit,
                )
            else:
                raw, has_more, has_newer = repos.messages.select_window(
                    room.id,
                    channel.id,
                    visible_to_member_id=member_id,
                    keyword=keyword,
                    before_seq=before_seq,
                    forward=False,
                    limit=limit,
                )
        messages = enrich_messages(repos, room.id, channel.id, raw)
        return MessagePage(
            messages=messages,
            has_more=has_more,
            next_before_seq=messages[0].seq if has_more and messages else None,
            has_newer=has_newer,
            next_after_seq=messages[-1].seq if has_newer and messages else None,
        )

    def page(
        self,
        room_id: str,
        *,
        member_id: str | None = None,
        keyword: str | None = None,
        search_filter: MessageSearchFilter | None = None,
        before_seq: int | None = None,
        after_seq: int | None = None,
        around_seq: int | None = None,
        limit: int = 50,
    ) -> MessagePage:
        _validate_cursor_args(before_seq, after_seq, around_seq)
        validated_filter = (
            validate_message_search_filter(search_filter) if search_filter is not None else None
        )
        with self.scope.read() as repos:
            return self._page_in_scope(
                repos,
                room_id,
                member_id=member_id,
                keyword=keyword,
                search_filter=validated_filter,
                before_seq=before_seq,
                after_seq=after_seq,
                around_seq=around_seq,
                limit=limit,
            )

    def message(self, room_id: str, message_id: str) -> Message:
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            found = repos.messages.message(room.id, channel.id, message_id)
            if found is None:
                raise RoomNotFoundError("消息不存在", code="message_not_found")
            return enrich_messages(repos, room.id, channel.id, [found])[0]

    def message_by_seq(self, room_id: str, seq: int) -> Message:
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            message_id = repos.messages.message_id_by_seq(room.id, channel.id, seq)
            if message_id is None:
                raise RoomNotFoundError("消息不存在", code="message_not_found")
            found = repos.messages.message(room.id, channel.id, message_id)
            if found is None:
                raise RoomNotFoundError("消息不存在", code="message_not_found")
            return enrich_messages(repos, room.id, channel.id, [found])[0]

    def queue(
        self,
        room_id: str,
        *,
        member_id: str | None = None,
        before_seq: int | None = None,
        limit: int = 50,
    ) -> MessageQueuePage:
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            if member_id is not None:
                active_member(repos.members.list_members(room.id, channel.id), member_id)
            active_ids = repos.deliveries.active_message_ids(room.id, channel.id)
            if not active_ids:
                return MessageQueuePage(
                    messages=[], total_messages=0, has_more=False, next_before_seq=None
                )
            visible_ids = repos.messages.visible_message_ids(
                room.id, channel.id, member_id=member_id
            )
            queued_visible_ids = [
                message_id for message_id in active_ids if message_id in set(visible_ids)
            ]
            total = len(queued_visible_ids)
            raw, has_more, _ = repos.messages.select_window(
                room.id,
                channel.id,
                message_ids=queued_visible_ids,
                before_seq=before_seq,
                forward=False,
                limit=limit,
            )
            descending = list(reversed(raw))
            messages = enrich_messages(repos, room.id, channel.id, descending)
            return MessageQueuePage(
                messages=messages,
                total_messages=total,
                has_more=has_more,
                next_before_seq=messages[-1].seq if has_more else None,
            )

    def events(self, room_id: str, after_event_id: int, limit: int = 200) -> RoomEventPage:
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            return repos.events.events(room.id, channel.id, after_event_id, limit)
