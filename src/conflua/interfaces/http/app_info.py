from fastapi import APIRouter

from conflua import __version__
from conflua.interfaces.http.dto import AppInfo

router = APIRouter(tags=["application"])


@router.get("/app", response_model=AppInfo)
def get_app_info() -> AppInfo:
    return AppInfo(version=__version__)
