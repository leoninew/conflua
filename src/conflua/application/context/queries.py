from conflua.application.context.ports import ContextQueries
from conflua.application.dto.context import CatalogMember, MemberCatalog
from conflua.application.persistence import Repositories, resolve_channel
from conflua.application.transactions import RepositoryScope
from conflua.domain.rooms.errors import RoomNotFoundError


class ContextReader(ContextQueries):
    def __init__(self, scope: RepositoryScope[Repositories], channel_id: str) -> None:
        self.scope = scope
        self.channel_id = channel_id

    def catalog(self, room_id: str, member_id: str) -> MemberCatalog:
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            working_path = repos.channels.working_path(
                room.id, channel.id, workspace_path=room.workspace_path
            )
            members = repos.members.list_members(room.id, channel.id)
            if not any(member.id == member_id for member in members):
                raise RoomNotFoundError("聊天室成员不存在", code="member_not_found")
            return MemberCatalog(
                room_id=room.id,
                room_name=room.name,
                room_description=room.description,
                workspace_path=room.workspace_path,
                channel_id=channel.id,
                working_path=working_path,
                member_id=member_id,
                members=[
                    CatalogMember(
                        id=member.id,
                        kind=member.kind,
                        name=member.name,
                        group_id=member.group_id,
                    )
                    for member in members
                ],
            )
