import logging
from typing import Annotated, Any, Protocol, cast
from urllib.parse import urlparse

from fastapi import Depends, HTTPException, Request, Response, status
from starlette.requests import HTTPConnection

from conflua.application.config import AppConfig, LimitsConfig, LoggingConfig, SessionConfig
from conflua.application.remote_access.peer_projects import RemotePeerProjectsService
from conflua.application.remote_access.peer_service import RemotePeerService
from conflua.application.remote_access.ports import RemotePeerProxyPort
from conflua.interfaces.http.dto import HttpDependencies

_LOOPBACK_HOSTS = frozenset({"127.0.0.1", "::1", "localhost", "testclient"})


class LocalRemoteAccessController(Protocol):
    def remote_access_get_state(self) -> dict[str, Any]: ...
    def remote_access_save_config(self, payload: dict[str, Any]) -> dict[str, Any]: ...
    def remote_access_set_enabled(self, enabled: bool) -> dict[str, Any]: ...
    def remote_access_save_lan_config(self, payload: dict[str, Any]) -> dict[str, Any]: ...
    def remote_access_set_lan_enabled(self, enabled: bool) -> dict[str, Any]: ...
    def remote_access_approve_pairing(self, request_id: str) -> dict[str, Any]: ...
    def remote_access_reject_pairing(self, request_id: str) -> dict[str, Any]: ...
    def remote_access_revoke_grant(self, grant_id: str) -> dict[str, Any]: ...
    def remote_access_add_gateway(self, payload: dict[str, Any]) -> dict[str, Any]: ...
    def remote_access_update_gateway(self, payload: dict[str, Any]) -> dict[str, Any]: ...
    def remote_access_select_gateway(self, gateway_id: str) -> dict[str, Any]: ...
    def remote_access_delete_gateway(self, gateway_id: str) -> dict[str, Any]: ...


def get_http_dependencies(connection: HTTPConnection) -> HttpDependencies:
    return cast(HttpDependencies, connection.app.state.http_dependencies)


def get_app_config(connection: HTTPConnection) -> AppConfig:
    config = getattr(connection.app.state, "config", None)
    if isinstance(config, AppConfig):
        return config
    dependencies = getattr(connection.app.state, "http_dependencies", None)
    if dependencies is None:
        return AppConfig()
    logging_config = getattr(dependencies, "logging", None)
    session_max = getattr(dependencies, "session_name_max_length", SessionConfig().name_max_length)
    return AppConfig(
        session=SessionConfig(name_max_length=session_max),
        logging=logging_config if isinstance(logging_config, LoggingConfig) else LoggingConfig(),
    )


AppConfigDependency = Annotated[AppConfig, Depends(get_app_config)]


def get_limits_config(config: AppConfigDependency) -> LimitsConfig:
    return config.limits


LimitsConfigDependency = Annotated[LimitsConfig, Depends(get_limits_config)]


def get_session_config(config: AppConfigDependency) -> SessionConfig:
    return config.session


SessionConfigDependency = Annotated[SessionConfig, Depends(get_session_config)]


def get_logging_config(config: AppConfigDependency) -> LoggingConfig:
    return config.logging


LoggingConfigDependency = Annotated[LoggingConfig, Depends(get_logging_config)]


def get_logger(request: Request) -> logging.Logger:
    return cast(logging.Logger, request.app.state.logger)


def _is_loopback_origin(origin: str) -> bool:
    parsed = urlparse(origin.strip())
    if parsed.scheme not in {"http", "https"}:
        return False
    return (parsed.hostname or "").lower() in {"127.0.0.1", "::1", "localhost"}


def get_optional_local_remote_access(
    connection: HTTPConnection,
) -> LocalRemoteAccessController | None:
    return cast(
        LocalRemoteAccessController | None,
        getattr(connection.app.state, "local_remote_access", None),
    )


OptionalLocalRemoteAccessDependency = Annotated[
    LocalRemoteAccessController | None, Depends(get_optional_local_remote_access)
]


def require_local_remote_access(request: Request) -> LocalRemoteAccessController:
    if request.scope.get("conflua_remote"):
        raise HTTPException(
            status_code=status.HTTP_403_FORBIDDEN,
            detail="Remote access administration is restricted to local sessions.",
        )
    client_host = (request.client.host if request.client else "").strip().lower()
    if client_host not in _LOOPBACK_HOSTS:
        raise HTTPException(
            status_code=status.HTTP_403_FORBIDDEN,
            detail="Remote access administration requires a local loopback connection.",
        )
    if request.method not in {"GET", "HEAD", "OPTIONS"}:
        origin = request.headers.get("origin")
        if origin is not None and not _is_loopback_origin(origin):
            raise HTTPException(
                status_code=status.HTTP_403_FORBIDDEN,
                detail="Cross-origin remote access administration is forbidden.",
            )
    controller = get_optional_local_remote_access(request)
    if controller is None:
        raise HTTPException(
            status_code=status.HTTP_404_NOT_FOUND,
            detail="Local remote access administration is disabled.",
        )
    return controller


LocalRemoteAccessDependency = Annotated[
    LocalRemoteAccessController, Depends(require_local_remote_access)
]


def get_remote_peers(request: Request, response: Response) -> RemotePeerService:
    response.headers["Cache-Control"] = "no-store"
    return cast(RemotePeerService, request.app.state.remote_peers)


RemotePeersDependency = Annotated[RemotePeerService, Depends(get_remote_peers)]


def get_remote_peer_projects(request: Request, response: Response) -> RemotePeerProjectsService:
    response.headers["Cache-Control"] = "no-store"
    return cast(RemotePeerProjectsService, request.app.state.remote_peer_projects)


RemotePeerProjectsDependency = Annotated[
    RemotePeerProjectsService, Depends(get_remote_peer_projects)
]


def get_remote_proxy(connection: HTTPConnection) -> RemotePeerProxyPort:
    return cast(RemotePeerProxyPort, connection.app.state.remote_proxy)


RemoteProxyDependency = Annotated[RemotePeerProxyPort, Depends(get_remote_proxy)]
