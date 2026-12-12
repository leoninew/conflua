from typing import Annotated, cast

from fastapi import Depends
from starlette.requests import HTTPConnection

from conflua.application.preferences.service import PreferencesService
from conflua.interfaces.http.dto import HttpDependencies


def get_preferences(connection: HTTPConnection) -> PreferencesService:
    dependencies = getattr(connection.app.state, "http_dependencies", None)
    if isinstance(dependencies, HttpDependencies) and dependencies.preferences is not None:
        return dependencies.preferences
    return cast(PreferencesService, connection.app.state.preferences)


PreferencesDependency = Annotated[PreferencesService, Depends(get_preferences)]
