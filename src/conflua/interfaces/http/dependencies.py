import logging
from typing import Annotated, cast

from fastapi import Depends, Request
from starlette.requests import HTTPConnection

from conflua.application.config import AppConfig, LimitsConfig, LoggingConfig, SessionConfig
from conflua.interfaces.http.dto import HttpDependencies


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
