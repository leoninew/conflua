from typing import Annotated, Literal

from fastapi import APIRouter, Body

from conflua.application.dto.preferences import Preferences, UpdatePreferences
from conflua.interfaces.http.preferences.dependencies import PreferencesDependency

router = APIRouter(prefix="/preferences", tags=["preferences"])


@router.get("")
def get_preferences(service: PreferencesDependency) -> Preferences:
    return service.get()


@router.patch("")
def update_preferences(request: UpdatePreferences, service: PreferencesDependency) -> Preferences:
    return service.update(
        language=request.language,
        theme=request.theme,
        user_name=request.user_name,
        agents=request.agents,
    )


@router.post("/codex-proxy/apply", status_code=204)
def apply_codex_proxy(
    confirmed: Annotated[Literal[True], Body(embed=True)], service: PreferencesDependency
) -> None:
    service.apply_codex_proxy()
