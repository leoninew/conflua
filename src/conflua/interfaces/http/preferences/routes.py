from typing import Annotated, Literal

from fastapi import APIRouter, Body

from conflua.application.dto.preferences import Preferences, UpdatePreferences
from conflua.interfaces.http.preferences.dependencies import (
    OptionalAgentSetupDependency,
    PreferencesDependency,
)

router = APIRouter(prefix="/preferences", tags=["preferences"])


@router.get("")
def get_preferences(service: PreferencesDependency) -> Preferences:
    return service.get()


@router.patch("")
def update_preferences(
    request: UpdatePreferences,
    service: PreferencesDependency,
    agent_setup: OptionalAgentSetupDependency,
) -> Preferences:
    updated = service.update(
        language=request.language,
        theme=request.theme,
        user_name=request.user_name,
        agents=request.agents,
        external_editor=request.external_editor,
        external_editor_command=request.external_editor_command,
    )
    if request.agents is not None and agent_setup is not None:
        agent_setup.invalidate_cache()
    return updated


@router.post("/codex-proxy/apply", status_code=204)
def apply_codex_proxy(
    confirmed: Annotated[Literal[True], Body(embed=True)], service: PreferencesDependency
) -> None:
    service.apply_codex_proxy()
