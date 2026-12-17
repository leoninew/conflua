from __future__ import annotations

import re

from fastapi import APIRouter, Depends, Query, Request

from conflua.application.dto.agent_setup import (
    AgentInstallJobResponse,
    AgentInstallStatusResponse,
    AgentSetupDetailResponse,
    AgentsSetupSnapshot,
    OpenLoginTerminalResponse,
    StartAgentInstallRequest,
)
from conflua.application.errors.agent_setup import LocalOnlyOperationError
from conflua.domain.rooms.models import AgentRuntime
from conflua.interfaces.http.preferences.dependencies import AgentSetupDependency

_LOOPBACK_HOSTS = frozenset({"127.0.0.1", "::1", "localhost", "testclient"})
_LOOPBACK_ORIGIN_RE = re.compile(
    r"https?://(?:127\.0\.0\.1|\[::1\]|localhost)(?::([0-9]{1,5}))?", re.I
)

router = APIRouter(prefix="/preferences/agents", tags=["preferences"])


def is_local_agent_setup_request(request: Request) -> bool:
    if request.scope.get("conflua_remote"):
        return False
    if request.client is None or request.client.host not in _LOOPBACK_HOSTS:
        return False
    origins = request.headers.getlist("origin")
    if origins:
        if len(origins) != 1:
            return False
        match = _LOOPBACK_ORIGIN_RE.fullmatch(origins[0])
        if match is None:
            return False
        if match[1] is not None and not (0 < int(match[1]) <= 65535):
            return False
    return True


def require_local_agent_setup_access(request: Request) -> None:
    if not is_local_agent_setup_request(request):
        raise LocalOnlyOperationError()


@router.get("/setup", response_model=AgentsSetupSnapshot, response_model_by_alias=True)
def get_all_agent_setup(
    request: Request,
    service: AgentSetupDependency,
    refresh: bool = Query(default=False),
) -> AgentsSetupSnapshot:
    return service.get_all_setup(
        refresh=refresh,
        local_access=is_local_agent_setup_request(request),
    )


@router.get(
    "/{runtime}/setup",
    response_model=AgentSetupDetailResponse,
    response_model_by_alias=True,
)
def get_agent_setup(
    runtime: AgentRuntime,
    request: Request,
    service: AgentSetupDependency,
    refresh: bool = Query(default=False),
) -> AgentSetupDetailResponse:
    return service.get_agent_setup(
        runtime,
        refresh=refresh,
        local_access=is_local_agent_setup_request(request),
    )


@router.post(
    "/{runtime}/install",
    status_code=202,
    response_model=AgentInstallJobResponse,
    response_model_by_alias=True,
    dependencies=[Depends(require_local_agent_setup_access)],
)
def start_agent_install(
    runtime: AgentRuntime,
    body: StartAgentInstallRequest,
    service: AgentSetupDependency,
) -> AgentInstallJobResponse:
    del body
    return service.start_install(runtime)


@router.get(
    "/{runtime}/install",
    response_model=AgentInstallStatusResponse,
    response_model_by_alias=True,
)
def get_agent_install_status(
    runtime: AgentRuntime,
    request: Request,
    service: AgentSetupDependency,
    after: int | None = Query(default=None, ge=0),
) -> AgentInstallStatusResponse:
    return service.get_install_status(
        runtime,
        after=after,
        local_access=is_local_agent_setup_request(request),
    )


@router.post(
    "/{runtime}/install/cancel",
    response_model=AgentInstallJobResponse,
    response_model_by_alias=True,
    dependencies=[Depends(require_local_agent_setup_access)],
)
def cancel_agent_install(
    runtime: AgentRuntime,
    service: AgentSetupDependency,
) -> AgentInstallJobResponse:
    return service.cancel_install(runtime)


@router.post(
    "/{runtime}/login-terminal",
    response_model=OpenLoginTerminalResponse,
    response_model_by_alias=True,
    dependencies=[Depends(require_local_agent_setup_access)],
)
def open_agent_login_terminal(
    runtime: AgentRuntime,
    service: AgentSetupDependency,
) -> OpenLoginTerminalResponse:
    return service.open_login_terminal(runtime)
