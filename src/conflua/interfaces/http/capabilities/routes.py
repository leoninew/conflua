from typing import Annotated

from fastapi import APIRouter, Query

from conflua.application.dto.capabilities import McpCatalog, SkillCatalog
from conflua.domain.rooms.models import AgentRuntime
from conflua.interfaces.http.capabilities.dependencies import CapabilityServiceDependency
from conflua.interfaces.http.persistence import IndependentManagementRoomIdDependency

router = APIRouter(prefix="/channel/{channel_id}", tags=["capabilities"])


@router.get("/skills")
def list_skills(
    room_id: IndependentManagementRoomIdDependency,
    service: CapabilityServiceDependency,
    force_reload: Annotated[bool, Query()] = False,
    runtime: Annotated[list[AgentRuntime] | None, Query()] = None,
) -> SkillCatalog:
    return service.skills(room_id, force_reload=force_reload, runtimes=runtime)


@router.get("/member/{member_id}/mcp")
def list_mcp_servers(
    member_id: str,
    room_id: IndependentManagementRoomIdDependency,
    service: CapabilityServiceDependency,
) -> McpCatalog:
    return service.mcp_servers(room_id, member_id)
