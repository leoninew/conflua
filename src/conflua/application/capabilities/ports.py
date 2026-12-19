from collections.abc import Sequence
from typing import Protocol

from conflua.application.dto.capabilities import McpCatalog, SkillCatalog
from conflua.domain.rooms.models import AgentRuntime


class CapabilityDriver(Protocol):
    def list_skills(
        self,
        workspace_path: str,
        *,
        force_reload: bool = False,
        runtime: AgentRuntime | None = None,
        runtimes: Sequence[AgentRuntime] | None = None,
    ) -> SkillCatalog: ...
    def list_mcp_servers(self, thread_id: str) -> McpCatalog: ...
