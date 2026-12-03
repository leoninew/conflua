from fastapi import APIRouter

from conflua import __version__
from conflua.interfaces.http.dependencies import SessionConfigDependency
from conflua.interfaces.http.dto import AppInfo

router = APIRouter(tags=["application"])


@router.get("/app", response_model=AppInfo)
def get_app_info(session: SessionConfigDependency) -> AppInfo:
    return AppInfo(version=__version__, session_name_max_length=session.name_max_length)
