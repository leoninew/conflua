from typing import Protocol

from conflua.application.dto.capabilities import McpCatalog, SkillCatalog


class CapabilityDriver(Protocol):
    def list_skills(self, workspace_path: str, *, force_reload: bool = False) -> SkillCatalog: ...
    def list_mcp_servers(self, thread_id: str) -> McpCatalog: ...
