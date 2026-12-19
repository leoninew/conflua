from collections.abc import Callable, Sequence

from conflua.application.capabilities.ports import CapabilityDriver
from conflua.application.dto.capabilities import McpCatalog, SkillCatalog
from conflua.application.errors.capabilities import CapabilityUnavailableError
from conflua.application.persistence import Repositories, resolve_channel
from conflua.application.transactions import RepositoryScope
from conflua.domain.rooms.errors import RoomInputError
from conflua.domain.rooms.members import active_member
from conflua.domain.rooms.models import AGENT_RUNTIMES, AgentRuntime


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
        runtime: AgentRuntime | Sequence[AgentRuntime] | None = None,
        runtimes: Sequence[AgentRuntime] | None = None,
    ) -> SkillCatalog:
        explicit_targets: list[AgentRuntime] | None = None
        if runtime is not None or runtimes is not None:
            explicit_targets = []
            if runtimes is not None:
                for item in runtimes:
                    if item not in explicit_targets:
                        explicit_targets.append(item)
            if isinstance(runtime, str):
                if runtime not in explicit_targets:
                    explicit_targets.append(runtime)
            elif runtime is not None:
                for item in runtime:
                    if item not in explicit_targets:
                        explicit_targets.append(item)

        session_ids: list[str] = []
        stored_runtimes: dict[str, AgentRuntime] = {}
        with self.scope.read() as repos:
            room, channel = resolve_channel(repos, room_id, self.channel_id)
            workspace_path = repos.channels.working_path(
                room.id, channel.id, workspace_path=room.workspace_path
            )
            if explicit_targets is None:
                members = repos.members.list_members(room.id, channel.id)
                session_ids = [
                    member.session_id
                    for member in members
                    if member.kind == "agent"
                    and member.session_id is not None
                    and member.deleted_at is None
                ]
                if session_ids:
                    stored_runtimes = repos.members.session_runtimes(session_ids)

        if explicit_targets is not None:
            target_runtimes: tuple[AgentRuntime, ...] = tuple(explicit_targets)
        elif not session_ids:
            target_runtimes = ()
        else:
            resolve_runtime = getattr(self.driver, "resolve_runtime", None)
            resolved: set[AgentRuntime] = set()
            for session_id in session_ids:
                candidate = stored_runtimes.get(session_id)
                if candidate is None and callable(resolve_runtime):
                    looked_up = resolve_runtime(session_id)
                    if looked_up in AGENT_RUNTIMES:
                        candidate = looked_up
                resolved.add(candidate if candidate is not None else "codex")
            target_runtimes = tuple(sorted(resolved))

        if len(target_runtimes) == 1:
            selected = target_runtimes[0]
            return self._catalog(
                lambda: self.driver.list_skills(
                    workspace_path, force_reload=force_reload, runtime=selected
                )
            )
        return self._catalog(
            lambda: self.driver.list_skills(
                workspace_path, force_reload=force_reload, runtimes=target_runtimes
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
