from __future__ import annotations

from contextlib import suppress
from pathlib import Path
from typing import TYPE_CHECKING
from uuid import UUID

from conflua.interfaces.errors import ConfluaClientError

if TYPE_CHECKING:
    from conflua.application.dto.members import SessionInfo
    from conflua.infrastructure.antigravity.driver import AntigravityRuntimeAdapter


def _driver() -> AntigravityRuntimeAdapter:
    from conflua.infrastructure.antigravity.driver import AntigravityRuntimeAdapter

    return AntigravityRuntimeAdapter(["agy", "acp", "--stdio"], 30.0)


def _directory(cwd: str) -> Path:
    try:
        path = Path(cwd).resolve(strict=True)
        if not path.is_dir():
            raise ValueError("Not a directory")
    except (OSError, ValueError, RuntimeError) as exc:
        raise ConfluaClientError(
            2, "agy_directory_invalid", "工作目录必须是本机已存在的目录"
        ) from exc
    return path


def _directory_matches(session: SessionInfo, working_path: str) -> bool:
    from conflua.domain.rooms.rules import normalize_workspace_identity

    if session.cwd is not None:
        with suppress(ValueError):
            return normalize_workspace_identity(session.cwd) == normalize_workspace_identity(
                working_path
            )
    return False


def list_models() -> list[dict[str, object]]:
    from conflua.application.errors.members import SessionUnavailableError
    from conflua.infrastructure.antigravity.errors import (
        AcpConfigurationError,
        AcpDisconnectedError,
        AcpRejectedError,
    )

    try:
        models = _driver().list_models()
    except (
        OSError,
        ValueError,
        SessionUnavailableError,
        AcpConfigurationError,
        AcpDisconnectedError,
        AcpRejectedError,
    ) as exc:
        raise ConfluaClientError(
            5, "agy_models_failed", "无法查询本机 Antigravity 模型列表"
        ) from exc
    return [model.model_dump(by_alias=True) for model in models]


def list_sessions(cwd: str = ".") -> list[dict[str, str | None]]:
    from conflua.application.errors.members import SessionUnavailableError
    from conflua.domain.rooms.rules import normalize_workspace_path
    from conflua.infrastructure.antigravity.errors import (
        AcpConfigurationError,
        AcpDisconnectedError,
        AcpRejectedError,
    )

    directory = _directory(cwd)
    try:
        working_path = normalize_workspace_path(str(directory))
        sessions = _driver().list_sessions(working_path)
    except (
        OSError,
        ValueError,
        SessionUnavailableError,
        AcpConfigurationError,
        AcpDisconnectedError,
        AcpRejectedError,
    ) as exc:
        raise ConfluaClientError(
            5, "agy_session_list_failed", "无法查询本机 Antigravity 会话"
        ) from exc

    rows: list[dict[str, str | None]] = [
        {
            "id": session.id,
            "name": session.name,
            "cwd": session.cwd,
            "status": session.status,
        }
        for session in sessions
    ]
    rows.sort(key=lambda row: str(row["id"]), reverse=True)
    return rows


def get_session(session_id: UUID, cwd: str | None = None) -> dict[str, str | None]:
    from conflua.application.errors.members import SessionUnavailableError
    from conflua.infrastructure.antigravity.errors import (
        AcpConfigurationError,
        AcpDisconnectedError,
        AcpRejectedError,
    )

    directory = _directory(cwd) if cwd is not None else None
    try:
        session = _driver().find_session(str(session_id))
    except (
        OSError,
        ValueError,
        SessionUnavailableError,
        AcpConfigurationError,
        AcpDisconnectedError,
        AcpRejectedError,
    ) as exc:
        raise ConfluaClientError(
            5, "agy_session_get_failed", "无法查询指定的 Antigravity 会话"
        ) from exc
    if session is None:
        raise ConfluaClientError(3, "agy_session_not_found", "本机不存在指定的 Antigravity 会话")
    if session.id != str(session_id):
        raise ConfluaClientError(5, "session_identity_mismatch", "Antigravity 返回的会话身份不匹配")
    if directory is not None and not _directory_matches(session, str(directory)):
        raise ConfluaClientError(5, "agy_session_directory_mismatch", "无法确认会话属于指定目录")
    return {
        "id": session.id,
        "name": session.name,
        "cwd": session.cwd,
        "runtime": session.runtime,
        "provider": session.provider,
        "status": session.status,
    }
