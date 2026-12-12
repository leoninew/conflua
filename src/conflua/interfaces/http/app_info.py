from fastapi import APIRouter, Request

from conflua import __version__
from conflua.interfaces.http.dependencies import (
    AppConfigDependency,
    OptionalLocalRemoteAccessDependency,
)
from conflua.interfaces.http.dto import AppInfo

router = APIRouter(tags=["application"])


@router.get("/app", response_model=AppInfo)
def get_app_info(
    request: Request,
    config: AppConfigDependency,
    local_remote_access: OptionalLocalRemoteAccessDependency,
) -> AppInfo:
    is_remote = bool(request.scope.get("conflua_remote"))
    return AppInfo(
        version=__version__,
        session_name_max_length=config.session.name_max_length,
        remote_access_visible=local_remote_access is not None and not is_remote,
    )
