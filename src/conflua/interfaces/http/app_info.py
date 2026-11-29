from fastapi import APIRouter

from conflua import __version__
from conflua.domain.rooms.names import DEFAULT_SESSION_NAME_MAX_LENGTH
from conflua.interfaces.http.dto import AppInfo
from conflua.interfaces.http.members.dependencies import SessionNameMaxLengthDependency

router = APIRouter(tags=["application"])


@router.get("/app", response_model=AppInfo)
def get_app_info(
    session_name_max_length: SessionNameMaxLengthDependency = DEFAULT_SESSION_NAME_MAX_LENGTH,
) -> AppInfo:
    return AppInfo(version=__version__, session_name_max_length=session_name_max_length)
