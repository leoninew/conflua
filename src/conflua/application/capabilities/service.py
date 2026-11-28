from collections.abc import Callable

from conflua.application.capabilities.ports import CapabilityDriver
from conflua.application.dto.capabilities import McpCatalog, SkillCatalog
from conflua.application.errors.capabilities import CapabilityUnavailableError
from conflua.application.persistence import Repositories, resolve_channel
from conflua.application.transactions import RepositoryScope
from conflua.domain.rooms.errors import RoomInputError
from conflua.domain.rooms.members import active_member
from conflua.domain.rooms.models import AgentRuntime


class CapabilityService:
    def __init__(
        self,
        scope: RepositoryScope[Repositories],
        driver: CapabilityDriver,
        *,
        channel_id: str | None = None,
    ) -> None:
        self.scope = scope
        self.driver = driver
        self.channel_id = channel_id

    @staticmethod
    def _catalog[CatalogT](query: Callable[[], CatalogT]) -> CatalogT:
        try:
            return query()
        except Exception as exc:
            raise CapabilityUnavailableError(
                "无法读取能力目录，请刷新后重试", code="capability_metadata_unavailable"
            ) from exc

    def skills(
        self,
        room_id: str,
        *,
        force_reload: bool = False,
        runtime: AgentRuntime | None = None,
    ) -> SkillCatalog:
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            workspace_path = repos.channels.working_path(
                room.id, channel.id, workspace_path=room.workspace_path
            )
        if runtime is None:
            return self._catalog(
                lambda: self.driver.list_skills(workspace_path, force_reload=force_reload)
            )
        return self._catalog(
            lambda: self.driver.list_skills(
                workspace_path, force_reload=force_reload, runtime=runtime
            )
        )

    def mcp_servers(self, room_id: str, member_id: str) -> McpCatalog:
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            member = active_member(repos.members.list_members(room.id, channel.id), member_id)
            if member.kind != "agent" or member.session_id is None:
                raise RoomInputError(
                    "仅绑定智能体会话的成员支持 MCP 目录", code="member_mcp_unsupported"
                )
            thread_id = member.session_id
        return self._catalog(lambda: self.driver.list_mcp_servers(thread_id))
