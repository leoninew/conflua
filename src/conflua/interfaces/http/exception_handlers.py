import logging
from collections.abc import Mapping
from sqlite3 import OperationalError as SQLiteOperationalError

from fastapi import FastAPI, Request
from fastapi.exceptions import RequestValidationError
from fastapi.responses import JSONResponse
from starlette.exceptions import HTTPException as StarletteHTTPException
from websockets.exceptions import WebSocketException

from conflua.application.errors.agent_setup import (
    AgentInstallConflictError,
    AgentInstallNotFoundError,
    AgentNotInstalledError,
    AgentSetupError,
    InstallerUnavailableError,
    LocalOnlyOperationError,
    LoginTerminalUnavailableError,
)
from conflua.application.errors.capabilities import CapabilityUnavailableError
from conflua.application.errors.filesystem import DirectoryAccessError
from conflua.application.errors.members import (
    ChannelArchivePartialError,
    ChannelDeletionPartialError,
    ExpectedRuntimeUnavailableError,
    MemberAdditionFailedError,
    MemberGroupRemovalPartialError,
    MemberRemovalPartialError,
    MemberResumeConflictError,
    MemberResumeNotFoundError,
    MemberResumeUnavailableError,
    MemberUpdatePartialError,
    RoomDeletionPartialError,
    SessionBindingUnavailableError,
    SessionBoundElsewhereError,
    SessionCloseFailure,
    SessionCloseRejectedError,
    SessionCloseUnknownError,
    SessionCreationUnknownError,
    SessionRenameRejectedError,
    SessionRenameUnsupportedError,
    SessionUnavailableError,
)
from conflua.application.errors.preferences import PreferenceReadError, PreferenceWriteError
from conflua.application.errors.read_cursors import ReadCursorsReadError, ReadCursorsWriteError
from conflua.application.errors.ui_order import UiOrderReadError, UiOrderWriteError
from conflua.application.workspace_files.errors import WorkspaceFilesError
from conflua.domain.rooms.errors import (
    RoomConflictError,
    RoomInputError,
    RoomNotFoundError,
)
from conflua.interfaces.http.dependencies import get_app_config, get_logger
from conflua.interfaces.http.errors import error_json_response
from conflua.interfaces.http.middleware import log_request_failure

_EXPECTED_UNAVAILABLE_CAUSES = (
    SessionUnavailableError,
    ExpectedRuntimeUnavailableError,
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
    app.exception_handler(UiOrderReadError)(ui_order_exception_handler)
    app.exception_handler(UiOrderWriteError)(ui_order_exception_handler)
    app.exception_handler(ReadCursorsReadError)(read_cursors_exception_handler)
    app.exception_handler(ReadCursorsWriteError)(read_cursors_exception_handler)
    app.exception_handler(SessionCreationUnknownError)(session_creation_unknown_handler)
    app.exception_handler(MemberAdditionFailedError)(member_addition_failed_handler)
    app.exception_handler(MemberRemovalPartialError)(member_removal_partial_handler)
    app.exception_handler(MemberResumeNotFoundError)(member_resume_not_found_handler)
    app.exception_handler(MemberResumeConflictError)(member_resume_conflict_handler)
    app.exception_handler(MemberResumeUnavailableError)(member_resume_unavailable_handler)
    app.exception_handler(MemberUpdatePartialError)(member_update_partial_handler)
    app.exception_handler(MemberGroupRemovalPartialError)(member_group_removal_partial_handler)
    app.exception_handler(ChannelArchivePartialError)(channel_archive_partial_handler)
    app.exception_handler(ChannelDeletionPartialError)(channel_deletion_partial_handler)
    app.exception_handler(RoomDeletionPartialError)(room_deletion_partial_handler)
    app.exception_handler(SessionCloseRejectedError)(session_close_rejected_handler)
    app.exception_handler(SessionCloseUnknownError)(session_close_unknown_handler)
    app.exception_handler(SessionBoundElsewhereError)(session_bound_elsewhere_handler)
    app.exception_handler(SessionBindingUnavailableError)(session_binding_unavailable_handler)
    app.exception_handler(SessionRenameUnsupportedError)(session_rename_exception_handler)
    app.exception_handler(SessionRenameRejectedError)(session_rename_exception_handler)
    app.exception_handler(SessionUnavailableError)(session_unavailable_handler)
    app.exception_handler(CapabilityUnavailableError)(session_unavailable_handler)
    app.exception_handler(DirectoryAccessError)(directory_access_exception_handler)
    app.exception_handler(WorkspaceFilesError)(workspace_files_exception_handler)
    app.exception_handler(StarletteHTTPException)(http_exception_handler)
    app.exception_handler(RequestValidationError)(request_validation_exception_handler)
    for error_type in (RoomNotFoundError, RoomConflictError, RoomInputError):
        app.exception_handler(error_type)(room_exception_handler)
    for agent_setup_error in _AGENT_SETUP_STATUS_CODES:
        app.exception_handler(agent_setup_error)(agent_setup_exception_handler)


_AGENT_SETUP_STATUS_CODES: dict[type[AgentSetupError], int] = {
    LocalOnlyOperationError: 403,
    AgentInstallNotFoundError: 404,
    AgentInstallConflictError: 409,
    AgentNotInstalledError: 409,
    InstallerUnavailableError: 503,
    LoginTerminalUnavailableError: 503,
}


async def agent_setup_exception_handler(request: Request, exc: AgentSetupError) -> JSONResponse:
    status_code = _AGENT_SETUP_STATUS_CODES.get(type(exc), 500)
    return error_json_response(request, status_code, str(exc), code=exc.code)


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


async def ui_order_exception_handler(
    request: Request, exc: UiOrderReadError | UiOrderWriteError
) -> JSONResponse:
    code = "ui_order_read_failed" if isinstance(exc, UiOrderReadError) else "ui_order_save_failed"
    response = error_json_response(request, 503, code=code)
    get_logger(request).error(
        "UI order operation failed request_id=%s", response.headers["X-Request-Id"], exc_info=exc
    )
    return response


async def read_cursors_exception_handler(
    request: Request, exc: ReadCursorsReadError | ReadCursorsWriteError
) -> JSONResponse:
    code = (
        "read_cursors_read_failed"
        if isinstance(exc, ReadCursorsReadError)
        else "read_cursors_save_failed"
    )
    response = error_json_response(request, 503, code=code)
    get_logger(request).error(
        "Read cursors operation failed request_id=%s",
        response.headers["X-Request-Id"],
        exc_info=exc,
    )
    return response


async def directory_access_exception_handler(
    request: Request, exc: DirectoryAccessError
) -> JSONResponse:
    return error_json_response(request, exc.status_code, str(exc), code=exc.code)


async def workspace_files_exception_handler(
    request: Request, exc: WorkspaceFilesError
) -> JSONResponse:
    return error_json_response(request, exc.status_code, str(exc), code=exc.code)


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
        get_logger(request), exc, get_app_config(request).logging.request_failed, request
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


def _session_close_partial_response(
    request: Request,
    *,
    code: str,
    detail: object = None,
    failures: Mapping[str, SessionCloseFailure],
    extra: Mapping[str, object],
    log_template: str,
    entity_id: str,
    unknown_override: bool = False,
) -> JSONResponse:
    unknown = unknown_override or any(
        isinstance(cause, SessionCloseUnknownError) for cause in failures.values()
    )
    serialized_failures = [
        {
            "sessionId": session_id,
            "code": cause.code,
            "status": "unknown" if isinstance(cause, SessionCloseUnknownError) else "rejected",
            "bindings": [binding.model_dump(by_alias=True) for binding in cause.bindings]
            if isinstance(cause, SessionBoundElsewhereError)
            else [],
        }
        for session_id, cause in failures.items()
    ]
    response = error_json_response(
        request,
        503 if unknown else 409,
        detail,
        code=code,
        extra={**extra, "sessionCloseFailures": serialized_failures},
    )
    logger = get_logger(request)
    request_id = response.headers["X-Request-Id"]
    for session_id, cause in failures.items():
        logger.log(
            logging.ERROR if isinstance(cause, SessionCloseUnknownError) else logging.WARNING,
            log_template,
            request_id,
            entity_id,
            session_id,
            cause.code,
            exc_info=cause if isinstance(cause, SessionCloseUnknownError) else None,
        )
    return response


async def member_group_removal_partial_handler(
    request: Request, exc: MemberGroupRemovalPartialError
) -> JSONResponse:
    return _session_close_partial_response(
        request,
        code=exc.code,
        detail=str(exc),
        failures=exc.failures,
        extra={"outcome": "partial", "groupId": exc.group_id},
        log_template=(
            "Group removal session close incomplete request_id=%s group=%s session=%s code=%s"
        ),
        entity_id=exc.group_id,
    )


async def channel_archive_partial_handler(
    request: Request, exc: ChannelArchivePartialError
) -> JSONResponse:
    return _session_close_partial_response(
        request,
        code=exc.code,
        detail=str(exc),
        failures=exc.failures,
        extra={
            "outcome": "partial",
            "channelId": exc.channel.id,
            "channel": exc.channel.model_dump(mode="json", by_alias=True),
        },
        log_template=(
            "Channel archive session close incomplete request_id=%s channel=%s session=%s code=%s"
        ),
        entity_id=exc.channel.id,
    )


async def channel_deletion_partial_handler(
    request: Request, exc: ChannelDeletionPartialError
) -> JSONResponse:
    extra: dict[str, object] = {"outcome": "partial", "channelId": exc.channel_id}
    worktree_failure = exc.worktree_cleanup_failure
    if worktree_failure is not None:
        extra["worktreeCleanupFailure"] = {
            "stage": worktree_failure.stage,
            "code": worktree_failure.code,
            "message": worktree_failure.message,
            "path": worktree_failure.path,
            "branch": worktree_failure.branch,
        }
    response = _session_close_partial_response(
        request,
        code=exc.code,
        detail=str(exc),
        failures=exc.failures,
        extra=extra,
        log_template=(
            "Channel deletion session close incomplete request_id=%s channel=%s session=%s code=%s"
        ),
        entity_id=exc.channel_id,
        unknown_override=(
            worktree_failure is not None and worktree_failure.code == "worktree_operation_uncertain"
        ),
    )
    if worktree_failure is not None:
        get_logger(request).log(
            logging.ERROR
            if worktree_failure.code == "worktree_operation_uncertain"
            else logging.WARNING,
            "Channel deletion worktree cleanup incomplete "
            "request_id=%s channel=%s stage=%s code=%s",
            response.headers["X-Request-Id"],
            exc.channel_id,
            worktree_failure.stage,
            worktree_failure.code,
        )
    return response


async def room_deletion_partial_handler(
    request: Request, exc: RoomDeletionPartialError
) -> JSONResponse:
    return _session_close_partial_response(
        request,
        code=exc.code,
        failures=exc.failures,
        extra={"error": str(exc), "outcome": "partial", "roomId": exc.room_id},
        log_template=(
            "Room deletion session close incomplete request_id=%s room=%s session=%s code=%s"
        ),
        entity_id=exc.room_id,
    )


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


_SAFE_RESUME_REASONS: dict[str, str] = {
    "room_not_found": "room_not_found",
    "channel_not_found": "channel_not_found",
    "member_not_found": "member_not_found",
    "member_resume_unsupported": "member_resume_unsupported",
    "session_not_found": "session_not_found",
    "session_error": "session_error",
    "session_identity_mismatch": "session_identity_mismatch",
    "session_resume_rejected": "session_resume_rejected",
    "session_resume_unarchive_unsupported": "unarchive_unsupported",
    "session_binding_changed": "session_binding_changed",
    "codex_daemon_unavailable": "codex_daemon_unavailable",
    "antigravity_unavailable": "antigravity_unavailable",
    "grok_unavailable": "grok_unavailable",
    "runtime_unavailable": "runtime_unavailable",
    "session_resume_unavailable": "session_resume_unavailable",
    "session_resume_unknown": "session_resume_unknown",
}


def _resume_cause_summary(exc: BaseException) -> tuple[str, str]:
    deepest = exc
    rpc_code: int | None = None
    seen: set[int] = set()
    cause = exc.__cause__
    while cause is not None and id(cause) not in seen:
        seen.add(id(cause))
        deepest = cause
        candidate_code = getattr(cause, "code", None)
        if type(candidate_code) is int:
            rpc_code = candidate_code
        cause = cause.__cause__
    return type(deepest).__name__, (str(rpc_code) if rpc_code is not None else "-")


def _resume_error_extra(
    exc: MemberResumeConflictError | MemberResumeUnavailableError,
) -> dict[str, object] | None:
    extra: dict[str, object] = {}
    if exc.outcome:
        extra["outcome"] = exc.outcome
    if exc.phase:
        extra["phase"] = exc.phase
    if exc.session_id:
        extra["sessionId"] = exc.session_id
    if exc.recovery:
        extra["recovery"] = exc.recovery
    if exc.unarchived:
        extra["unarchived"] = True
    return extra or None


def _log_member_resume_failure(
    request: Request,
    response: JSONResponse,
    exc: MemberResumeNotFoundError | MemberResumeConflictError | MemberResumeUnavailableError,
    *,
    status_code: int,
    level: int,
) -> None:
    cause_type, rpc_code = _resume_cause_summary(exc)
    reason = _SAFE_RESUME_REASONS.get(exc.code, "member_resume_failed")
    get_logger(request).log(
        level,
        "Member resume failed request_id=%s status=%s channel_id=%s member_id=%s session_id=%s "
        "runtime=%s phase=%s outcome=%s code=%s unarchived=%s cause=%s rpc_code=%s reason=%s",
        response.headers["X-Request-Id"],
        status_code,
        exc.channel_id or "-",
        exc.member_id or "-",
        getattr(exc, "session_id", None) or "-",
        getattr(exc, "runtime", None) or "-",
        exc.phase or "-",
        getattr(exc, "outcome", None) or "-",
        exc.code,
        bool(getattr(exc, "unarchived", False)),
        cause_type,
        rpc_code,
        reason,
    )


async def member_resume_not_found_handler(
    request: Request, exc: MemberResumeNotFoundError
) -> JSONResponse:
    response = error_json_response(request, 404, str(exc), code=exc.code)
    _log_member_resume_failure(request, response, exc, status_code=404, level=logging.WARNING)
    return response


async def member_resume_conflict_handler(
    request: Request, exc: MemberResumeConflictError
) -> JSONResponse:
    response = error_json_response(
        request, 409, str(exc), code=exc.code, extra=_resume_error_extra(exc)
    )
    _log_member_resume_failure(request, response, exc, status_code=409, level=logging.WARNING)
    return response


async def member_resume_unavailable_handler(
    request: Request, exc: MemberResumeUnavailableError
) -> JSONResponse:
    response = error_json_response(request, 503, code=exc.code, extra=_resume_error_extra(exc))
    expected = _is_expected_unavailable(exc)
    level = (
        logging.ERROR if exc.outcome in {"unknown", "partial"} or not expected else logging.WARNING
    )
    _log_member_resume_failure(request, response, exc, status_code=503, level=level)
    return response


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
