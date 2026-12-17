from typing import Annotated, cast

from fastapi import Depends
from starlette.requests import HTTPConnection

from conflua.application.agent_setup.service import AgentSetupService
from conflua.application.preferences.service import PreferencesService
from conflua.interfaces.http.dto import HttpDependencies


def get_preferences(connection: HTTPConnection) -> PreferencesService:
    dependencies = getattr(connection.app.state, "http_dependencies", None)
    if isinstance(dependencies, HttpDependencies) and dependencies.preferences is not None:
        return dependencies.preferences
    return cast(PreferencesService, connection.app.state.preferences)


def get_optional_agent_setup(connection: HTTPConnection) -> AgentSetupService | None:
    dependencies = getattr(connection.app.state, "http_dependencies", None)
    if isinstance(dependencies, HttpDependencies) and dependencies.agent_setup is not None:
        return dependencies.agent_setup
    service = getattr(connection.app.state, "agent_setup", None)
    return service if isinstance(service, AgentSetupService) else None


def get_agent_setup(connection: HTTPConnection) -> AgentSetupService:
    service = get_optional_agent_setup(connection)
    if service is None:
        raise RuntimeError("AgentSetupService is not configured")
    return service


PreferencesDependency = Annotated[PreferencesService, Depends(get_preferences)]
AgentSetupDependency = Annotated[AgentSetupService, Depends(get_agent_setup)]
OptionalAgentSetupDependency = Annotated[
    AgentSetupService | None, Depends(get_optional_agent_setup)
]
