import logging
from sqlite3 import OperationalError as SQLiteOperationalError

from fastapi import FastAPI, Request
from fastapi.exceptions import RequestValidationError
from fastapi.responses import JSONResponse
from starlette.exceptions import HTTPException as StarletteHTTPException
from websockets.exceptions import WebSocketException

from conflua.application.errors.capabilities import CapabilityUnavailableError
from conflua.application.errors.members import (
    ChannelArchivePartialError,
    MemberAdditionFailedError,
    MemberGroupRemovalPartialError,
    MemberRemovalPartialError,
    MemberUpdatePartialError,
    RoomDeletionPartialError,
    SessionBindingUnavailableError,
    SessionBoundElsewhereError,
    SessionCloseRejectedError,
    SessionCloseUnknownError,
    SessionCreationUnknownError,
    SessionRenameRejectedError,
    SessionRenameUnsupportedError,
    SessionUnavailableError,
)
from conflua.application.errors.preferences import PreferenceReadError, PreferenceWriteError
from conflua.domain.rooms.errors import (
    RoomConflictError,
    RoomInputError,
    RoomNotFoundError,
)
from conflua.infrastructure.acp.errors import AcpConfigurationError, AcpDisconnectedError
from conflua.infrastructure.claude.errors import (
    ClaudeConfigurationError,
    ClaudeDisconnectedError,
    ClaudeRejectedError,
)
from conflua.infrastructure.codex.errors import ProxyConfigurationError, RpcDisconnectedError
from conflua.interfaces.http.dependencies import get_http_dependencies, get_logger
from conflua.interfaces.http.errors import error_json_response
from conflua.interfaces.http.middleware import log_request_failure

_EXPECTED_UNAVAILABLE_CAUSES = (
    SessionUnavailableError,
    ProxyConfigurationError,
    RpcDisconnectedError,
    AcpConfigurationError,
    AcpDisconnectedError,
    ClaudeConfigurationError,
    ClaudeDisconnectedError,
    ClaudeRejectedError,
    OSError,
    TimeoutError,
    EOFError,
    WebSocketException,
)


def _is_expected_unavailable(exc: BaseException) -> bool:
    cause = exc.__cause__
    if cause is None:
        return True
    seen: set[int] = set()
    while cause is not None and id(cause) not in seen:
        seen.add(id(cause))
        if not isinstance(cause, _EXPECTED_UNAVAILABLE_CAUSES):
            return False
        cause = cause.__cause__
    return True


def _unavailable_reason(exc: BaseException) -> str:
    reason = str(exc)
    cause = exc.__cause__
    seen: set[int] = set()
    while cause is not None and id(cause) not in seen:
        seen.add(id(cause))
        text = str(cause).strip()
        if text:
            reason = text
        cause = cause.__cause__
    return reason


def register_exception_handlers(app: FastAPI) -> None:
    app.exception_handler(PreferenceReadError)(preferences_exception_handler)
    app.exception_handler(PreferenceWriteError)(preferences_exception_handler)
    app.exception_handler(SessionCreationUnknownError)(session_creation_unknown_handler)
    app.exception_handler(MemberAdditionFailedError)(member_addition_failed_handler)
    app.exception_handler(MemberRemovalPartialError)(member_removal_partial_handler)
    app.exception_handler(MemberUpdatePartialError)(member_update_partial_handler)
    app.exception_handler(MemberGroupRemovalPartialError)(member_group_removal_partial_handler)
    app.exception_handler(ChannelArchivePartialError)(channel_archive_partial_handler)
    app.exception_handler(RoomDeletionPartialError)(room_deletion_partial_handler)
    app.exception_handler(SessionCloseRejectedError)(session_close_rejected_handler)
    app.exception_handler(SessionCloseUnknownError)(session_close_unknown_handler)
    app.exception_handler(SessionBoundElsewhereError)(session_bound_elsewhere_handler)
    app.exception_handler(SessionBindingUnavailableError)(session_binding_unavailable_handler)
    app.exception_handler(SessionRenameUnsupportedError)(session_rename_exception_handler)
    app.exception_handler(SessionRenameRejectedError)(session_rename_exception_handler)
    app.exception_handler(SessionUnavailableError)(session_unavailable_handler)
    app.exception_handler(CapabilityUnavailableError)(session_unavailable_handler)
    app.exception_handler(StarletteHTTPException)(http_exception_handler)
    app.exception_handler(RequestValidationError)(request_validation_exception_handler)
    for error_type in (RoomNotFoundError, RoomConflictError, RoomInputError):
        app.exception_handler(error_type)(room_exception_handler)


async def preferences_exception_handler(
    request: Request, exc: PreferenceReadError | PreferenceWriteError
) -> JSONResponse:
    code = (
        "preferences_read_failed"
        if isinstance(exc, PreferenceReadError)
        else "preferences_save_failed"
    )
    response = error_json_response(request, 503, code=code)
    get_logger(request).error(
        "Preferences operation failed request_id=%s", response.headers["X-Request-Id"], exc_info=exc
    )
    return response


async def room_exception_handler(
    request: Request,
    exc: RoomNotFoundError | RoomConflictError | RoomInputError,
) -> JSONResponse:
    if isinstance(exc, RoomNotFoundError):
        status_code = 404
    elif isinstance(exc, RoomConflictError):
        status_code = 409
    else:
        status_code = 422
    return error_json_response(request, status_code, str(exc), code=exc.code)


async def http_exception_handler(
    request: Request,
    exc: StarletteHTTPException,
) -> JSONResponse:
    return error_json_response(
        request,
        exc.status_code,
        exc.detail,
        headers=exc.headers,
    )


async def request_validation_exception_handler(
    request: Request,
    exc: RequestValidationError,
) -> JSONResponse:
    return error_json_response(request, 422, "Validation error", code="validation_error")


def _is_database_lock_timeout(exc: BaseException) -> bool:
    pending = [exc]
    seen: set[int] = set()
    while pending:
        item = pending.pop()
        if id(item) in seen:
            continue
        seen.add(id(item))
        if getattr(item, "sqlstate", None) == "55P03":
            return True
        if isinstance(item, SQLiteOperationalError):
            message = str(item).lower()
            if "database is locked" in message or "lock timeout" in message:
                return True
        for nested in (getattr(item, "orig", None), item.__cause__):
            if isinstance(nested, BaseException):
                pending.append(nested)
    return False


async def unexpected_exception_handler(request: Request, exc: Exception) -> JSONResponse:
    if _is_database_lock_timeout(exc):
        response = error_json_response(
            request,
            503,
            code="database_busy",
            extra={"error": "Database is busy. Please try again later."},
        )
        get_logger(request).warning(
            "Database lock timeout request_id=%s code=database_busy",
            response.headers["X-Request-Id"],
        )
        return response
    response = error_json_response(request, 500)
    log_request_failure(
        get_logger(request), exc, get_http_dependencies(request).logging.request_failed, request
    )
    return response


async def session_unavailable_handler(
    request: Request, exc: SessionUnavailableError | CapabilityUnavailableError
) -> JSONResponse:
    extra = (
        {"recovery": exc.recovery}
        if isinstance(exc, SessionUnavailableError) and exc.recovery
        else None
    )
    response = error_json_response(request, 503, code=exc.code, extra=extra)
    request_id = response.headers["X-Request-Id"]
    logger = get_logger(request)
    if _is_expected_unavailable(exc):
        logger.warning(
            "Runtime metadata unavailable request_id=%s code=%s reason=%s",
            request_id,
            exc.code,
            _unavailable_reason(exc),
        )
    else:
        logger.error(
            "Runtime metadata unavailable request_id=%s code=%s",
            request_id,
            exc.code,
            exc_info=exc,
        )
    return response


async def session_rename_exception_handler(
    request: Request, exc: SessionRenameUnsupportedError | SessionRenameRejectedError
) -> JSONResponse:
    status_code = 400 if isinstance(exc, SessionRenameUnsupportedError) else 409
    return error_json_response(request, status_code, str(exc), code=exc.code)


async def member_update_partial_handler(
    request: Request, exc: MemberUpdatePartialError
) -> JSONResponse:
    cause = exc.cause
    if isinstance(
        cause,
        SessionRenameUnsupportedError
        | SessionRenameRejectedError
        | RoomNotFoundError
        | RoomInputError,
    ):
        rename_error = {"code": cause.code, "error": str(cause)}
    elif isinstance(cause, SessionUnavailableError):
        rename_error = {"code": cause.code, "error": "会话服务暂不可用，请稍后重试"}
    else:
        rename_error = {"code": "internal_error", "error": "无法修改会话名称"}

    response = error_json_response(
        request,
        409,
        str(exc),
        code=exc.code,
        extra={
            "outcome": exc.outcome,
            "details": {
                "member": exc.member.model_dump(mode="json", by_alias=True),
                "sessionRenameError": rename_error,
            },
        },
    )
    if isinstance(cause, SessionUnavailableError) and _is_expected_unavailable(cause):
        get_logger(request).warning(
            "Session rename skipped after member update request_id=%s member=%s code=%s reason=%s",
            response.headers["X-Request-Id"],
            exc.member.id,
            cause.code,
            _unavailable_reason(cause),
        )
    elif rename_error["code"] == "internal_error" or isinstance(cause, SessionUnavailableError):
        get_logger(request).error(
            "Session rename failed after member update request_id=%s member=%s",
            response.headers["X-Request-Id"],
            exc.member.id,
            exc_info=cause,
        )
    return response


async def session_creation_unknown_handler(
    request: Request, exc: SessionCreationUnknownError
) -> JSONResponse:
    return error_json_response(
        request,
        503,
        code=exc.code,
        extra={
            "outcome": "unknown",
            "sessionId": exc.session_id,
            "recovery": "query_session" if exc.session_id else "list_sessions",
        },
    )


async def member_addition_failed_handler(
    request: Request, exc: MemberAdditionFailedError
) -> JSONResponse:
    response = error_json_response(
        request,
        503,
        str(exc),
        code=exc.code,
        extra={"outcome": "partial", "sessionId": exc.session_id},
    )
    get_logger(request).error(
        "Member addition failed after session creation request_id=%s session=%s",
        response.headers["X-Request-Id"],
        exc.session_id,
        exc_info=exc,
    )
    return response


async def member_removal_partial_handler(
    request: Request, exc: MemberRemovalPartialError
) -> JSONResponse:
    cause = exc.cause
    status_code = (
        409 if isinstance(cause, (SessionCloseRejectedError, SessionBoundElsewhereError)) else 503
    )
    extra: dict[str, object] = {
        "outcome": "partial",
        "sessionId": exc.session_id,
        "member": exc.member.model_dump(mode="json", by_alias=True),
        "sessionClose": {
            "sessionId": exc.session_id,
            "status": "unknown" if isinstance(cause, SessionCloseUnknownError) else "rejected",
        },
        "recovery": "query_session",
    }
    if isinstance(cause, SessionBoundElsewhereError):
        extra["bindings"] = [binding.model_dump(by_alias=True) for binding in cause.bindings]
    response = error_json_response(request, status_code, str(cause), code=cause.code, extra=extra)
    if isinstance(cause, SessionCloseUnknownError):
        get_logger(request).error(
            "Session close unconfirmed after member removal request_id=%s member=%s session=%s",
            response.headers["X-Request-Id"],
            exc.member.id,
            exc.session_id,
            exc_info=exc,
        )
    else:
        get_logger(request).warning(
            "Session close rejected after member removal "
            "request_id=%s member=%s session=%s code=%s reason=%s",
            response.headers["X-Request-Id"],
            exc.member.id,
            exc.session_id,
            cause.code,
            cause,
        )
    return response


async def member_group_removal_partial_handler(
    request: Request, exc: MemberGroupRemovalPartialError
) -> JSONResponse:
    unknown = any(isinstance(cause, SessionCloseUnknownError) for cause in exc.failures.values())
    failures = [
        {
            "sessionId": session_id,
            "code": cause.code,
            "status": "unknown" if isinstance(cause, SessionCloseUnknownError) else "rejected",
            "bindings": [binding.model_dump(by_alias=True) for binding in cause.bindings]
            if isinstance(cause, SessionBoundElsewhereError)
            else [],
        }
        for session_id, cause in exc.failures.items()
    ]
    response = error_json_response(
        request,
        503 if unknown else 409,
        str(exc),
        code=exc.code,
        extra={"outcome": "partial", "groupId": exc.group_id, "sessionCloseFailures": failures},
    )
    logger = get_logger(request)
    for session_id, cause in exc.failures.items():
        logger.log(
            logging.ERROR if isinstance(cause, SessionCloseUnknownError) else logging.WARNING,
            "Group removal session close incomplete request_id=%s group=%s session=%s code=%s",
            response.headers["X-Request-Id"],
            exc.group_id,
            session_id,
            cause.code,
            exc_info=cause if isinstance(cause, SessionCloseUnknownError) else None,
        )
    return response


async def channel_archive_partial_handler(
    request: Request, exc: ChannelArchivePartialError
) -> JSONResponse:
    unknown = any(isinstance(cause, SessionCloseUnknownError) for cause in exc.failures.values())
    failures = [
        {
            "sessionId": session_id,
            "code": cause.code,
            "status": "unknown" if isinstance(cause, SessionCloseUnknownError) else "rejected",
            "bindings": [binding.model_dump(by_alias=True) for binding in cause.bindings]
            if isinstance(cause, SessionBoundElsewhereError)
            else [],
        }
        for session_id, cause in exc.failures.items()
    ]
    response = error_json_response(
        request,
        503 if unknown else 409,
        str(exc),
        code=exc.code,
        extra={
            "outcome": "partial",
            "channelId": exc.channel.id,
            "channel": exc.channel.model_dump(mode="json", by_alias=True),
            "sessionCloseFailures": failures,
        },
    )
    logger = get_logger(request)
    for session_id, cause in exc.failures.items():
        logger.log(
            logging.ERROR if isinstance(cause, SessionCloseUnknownError) else logging.WARNING,
            "Channel archive session close incomplete request_id=%s channel=%s session=%s code=%s",
            response.headers["X-Request-Id"],
            exc.channel.id,
            session_id,
            cause.code,
            exc_info=cause if isinstance(cause, SessionCloseUnknownError) else None,
        )
    return response


async def room_deletion_partial_handler(
    request: Request, exc: RoomDeletionPartialError
) -> JSONResponse:
    unknown = any(isinstance(cause, SessionCloseUnknownError) for cause in exc.failures.values())
    failures = [
        {
            "sessionId": session_id,
            "code": cause.code,
            "status": "unknown" if isinstance(cause, SessionCloseUnknownError) else "rejected",
            "bindings": [binding.model_dump(by_alias=True) for binding in cause.bindings]
            if isinstance(cause, SessionBoundElsewhereError)
            else [],
        }
        for session_id, cause in exc.failures.items()
    ]
    response = error_json_response(
        request,
        503 if unknown else 409,
        code=exc.code,
        extra={
            "error": str(exc),
            "outcome": "partial",
            "roomId": exc.room_id,
            "sessionCloseFailures": failures,
        },
    )
    logger = get_logger(request)
    for session_id, cause in exc.failures.items():
        logger.log(
            logging.ERROR if isinstance(cause, SessionCloseUnknownError) else logging.WARNING,
            "Room deletion session close incomplete request_id=%s room=%s session=%s code=%s",
            response.headers["X-Request-Id"],
            exc.room_id,
            session_id,
            cause.code,
            exc_info=cause if isinstance(cause, SessionCloseUnknownError) else None,
        )
    return response


async def session_close_rejected_handler(
    request: Request, exc: SessionCloseRejectedError
) -> JSONResponse:
    response = error_json_response(
        request,
        409,
        str(exc),
        code=exc.code,
        extra={
            "outcome": "rejected",
            "sessionId": exc.session_id,
            "recovery": "query_session",
        },
    )
    get_logger(request).warning(
        "Session close rejected request_id=%s session=%s code=%s reason=%s",
        response.headers["X-Request-Id"],
        exc.session_id,
        exc.code,
        exc,
    )
    return response


async def session_close_unknown_handler(
    request: Request, exc: SessionCloseUnknownError
) -> JSONResponse:
    return error_json_response(
        request,
        503,
        str(exc),
        code=exc.code,
        extra={
            "outcome": "unknown",
            "sessionId": exc.session_id,
            "recovery": "query_session",
        },
    )


async def session_bound_elsewhere_handler(
    request: Request, exc: SessionBoundElsewhereError
) -> JSONResponse:
    return error_json_response(
        request,
        409,
        str(exc),
        code=exc.code,
        extra={
            "outcome": "rejected",
            "sessionId": exc.session_id,
            "bindings": [binding.model_dump(by_alias=True) for binding in exc.bindings],
        },
    )


async def session_binding_unavailable_handler(
    request: Request, exc: SessionBindingUnavailableError
) -> JSONResponse:
    return error_json_response(
        request,
        409,
        str(exc),
        code=exc.code,
        extra={"sessionId": exc.session_id},
    )
