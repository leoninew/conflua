import asyncio
import json
from types import SimpleNamespace
from typing import Literal
from unittest.mock import Mock

import pytest
from starlette.requests import Request
from websockets.exceptions import InvalidMessage

from conflua.application.dto.members import SessionCandidate, SessionInfo
from conflua.application.errors.capabilities import CapabilityUnavailableError
from conflua.application.errors.members import SessionUnavailableError
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError, RoomNotFoundError
from conflua.domain.rooms.rules import normalize_workspace_identity
from conflua.infrastructure.codex.errors import CodexDaemonNotRunningError
from conflua.interfaces.http.exception_handlers import (
    room_exception_handler,
    session_unavailable_handler,
)


@pytest.mark.parametrize(
    ("error", "status", "code"),
    [
        (RoomNotFoundError("原文", code="room_not_found"), 404, "room_not_found"),
        (RoomConflictError("原文", code="member_name_conflict"), 409, "member_name_conflict"),
        (RoomInputError("原文", code="no_recipients"), 422, "no_recipients"),
    ],
)
def test_business_error_retains_message_and_status(
    error: RoomNotFoundError | RoomConflictError | RoomInputError, status: int, code: str
) -> None:
    request = Request({"type": "http", "headers": [(b"x-request-id", b"req1")]})
    response = asyncio.run(room_exception_handler(request, error))
    assert response.status_code == status
    assert json.loads(bytes(response.body)) == {"code": code, "error": "原文", "requestId": "req1"}
    assert str(error) == "原文"


def test_metadata_error_does_not_expose_details() -> None:
    logger = Mock()
    request = Request(
        {
            "type": "http",
            "headers": [],
            "app": SimpleNamespace(state=SimpleNamespace(logger=logger)),
        }
    )
    error = SessionUnavailableError("private diagnostic", code="session_identity_mismatch")
    response = asyncio.run(session_unavailable_handler(request, error))
    body = json.loads(bytes(response.body))
    assert response.status_code == 503
    assert body["code"] == "session_identity_mismatch"
    assert "private diagnostic" not in str(body)
    assert body["requestId"] == response.headers["X-Request-Id"]
    logger.warning.assert_called_once()
    logger.error.assert_not_called()


def test_expected_runtime_unavailable_logs_warning_without_stack_and_unexpected_logs_error() -> (
    None
):
    expected_logger = Mock()
    expected_request = Request(
        {
            "type": "http",
            "headers": [(b"x-request-id", b"req_warn")],
            "app": SimpleNamespace(state=SimpleNamespace(logger=expected_logger)),
        }
    )
    try:
        try:
            raise EOFError("stream ends after 0 bytes")
        except EOFError as eof:
            raise InvalidMessage("did not receive a valid HTTP response") from eof
    except InvalidMessage as ws_exc:
        try:
            raise CodexDaemonNotRunningError("Codex 共享 daemon 未运行") from ws_exc
        except CodexDaemonNotRunningError as codex_exc:
            capability_error = CapabilityUnavailableError(
                "无法读取能力目录，请刷新后重试", code="capability_metadata_unavailable"
            )
            capability_error.__cause__ = codex_exc

    response = asyncio.run(session_unavailable_handler(expected_request, capability_error))
    assert response.status_code == 503
    expected_logger.warning.assert_called_once()
    assert "exc_info" not in expected_logger.warning.call_args.kwargs
    expected_logger.error.assert_not_called()

    bug_logger = Mock()
    bug_request = Request(
        {
            "type": "http",
            "headers": [(b"x-request-id", b"req_err")],
            "app": SimpleNamespace(state=SimpleNamespace(logger=bug_logger)),
        }
    )
    bug_error = CapabilityUnavailableError(
        "无法读取能力目录，请刷新后重试", code="capability_metadata_unavailable"
    )
    bug_error.__cause__ = KeyError("unexpected_field")

    bug_response = asyncio.run(session_unavailable_handler(bug_request, bug_error))
    assert bug_response.status_code == 503
    bug_logger.error.assert_called_once()
    assert bug_logger.error.call_args.kwargs["exc_info"] is bug_error
    bug_logger.warning.assert_not_called()


def test_domain_raises_explicit_code() -> None:
    with pytest.raises(RoomInputError) as caught:
        normalize_workspace_identity("relative")
    assert caught.value.code == "workspace_path_not_absolute"
    assert str(caught.value) == "请输入工作目录的绝对路径"


@pytest.mark.parametrize(
    ("status", "archived", "code"),
    [
        ("idle", False, None),
        ("active", True, "session_archived"),
        ("error", False, "session_error"),
        ("unavailable", False, "session_not_connected"),
    ],
)
def test_session_reasons(
    status: Literal["idle", "active", "error", "unavailable"],
    archived: bool,
    code: str | None,
) -> None:
    info = SessionInfo(id="id", provider="codex", name="name", status=status, archived=archived)
    assert info.unavailable_reason_code == code
    candidate = SessionCandidate(
        id=info.id,
        name=info.name,
        provider=info.provider,
        presence=info.presence,
        observed_at=None,
        archived=info.archived,
        usable=info.usable,
        unavailable_reason=info.unavailable_reason,
        unavailable_reason_code=info.unavailable_reason_code,
    )
    assert candidate.model_dump(by_alias=True)["unavailableReasonCode"] == code
