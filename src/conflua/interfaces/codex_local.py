from __future__ import annotations

import os
from contextlib import suppress
from pathlib import Path
from typing import TYPE_CHECKING
from uuid import UUID

from conflua.interfaces.errors import ConfluaClientError

if TYPE_CHECKING:
    from conflua.application.dto.members import SessionInfo
    from conflua.infrastructure.codex.dependencies import CodexDriver


def _driver() -> CodexDriver:
    from conflua.infrastructure.codex.dependencies import create_codex_driver

    return create_codex_driver(["codex", "app-server", "proxy"], 30.0)


def _directory(cwd: str) -> Path:
    try:
        path = Path(cwd).resolve(strict=True)
        if not path.is_dir():
            raise ValueError("Not a directory")
    except (OSError, ValueError, RuntimeError) as exc:
        raise ConfluaClientError(
            2, "codex_directory_invalid", "工作目录必须是本机已存在的目录"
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


def _status(
    session: SessionInfo, working_path: str | None, live_session_ids: set[str]
) -> tuple[str, str, str | None]:
    daemon_status = "not_loaded" if session.status == "unavailable" else session.status
    if session.archived:
        return "archived", daemon_status, "archive_index"
    if session.status != "unavailable":
        return session.status, daemon_status, "daemon"
    if working_path is not None and _directory_matches(session, working_path):
        if session.id == os.environ.get("CODEX_THREAD_ID"):
            return "open", daemon_status, "current_session"
        if session.id in live_session_ids:
            return "open", daemon_status, "process"
    return "unknown", daemon_status, None


def list_models() -> list[dict[str, object]]:
    from websockets.exceptions import WebSocketException

    from conflua.infrastructure.codex.errors import RpcDisconnectedError, RpcRejectedError

    try:
        models = _driver().list_models()
    except (OSError, ValueError, RpcDisconnectedError, RpcRejectedError, WebSocketException) as exc:
        raise ConfluaClientError(
            5, "codex_models_failed", "无法查询本机共享 Codex daemon 的模型列表"
        ) from exc
    return [model.model_dump(by_alias=True) for model in models]


def list_sessions(cwd: str = ".") -> list[dict[str, str]]:
    from websockets.exceptions import WebSocketException

    from conflua.domain.rooms.rules import normalize_workspace_path
    from conflua.infrastructure.codex.dependencies import running_codex_session_ids
    from conflua.infrastructure.codex.errors import RpcDisconnectedError, RpcRejectedError

    directory = _directory(cwd)
    try:
        working_path = normalize_workspace_path(str(directory))
        sessions = _driver().list_sessions(working_path)
    except (OSError, ValueError, RpcDisconnectedError, RpcRejectedError, WebSocketException) as exc:
        raise ConfluaClientError(
            5, "codex_session_list_failed", "无法查询本机共享 Codex daemon 的会话"
        ) from exc

    live_session_ids = running_codex_session_ids(working_path)
    rows = []
    for session in sessions:
        if session.archived:
            continue
        runtime_status, daemon_status, _source = _status(session, working_path, live_session_ids)
        rows.append(
            {
                "id": session.id,
                "name": session.name,
                "status": runtime_status,
                "daemonStatus": daemon_status,
            }
        )
    rows.sort(key=lambda row: row["id"], reverse=True)
    return rows


def _read_session(
    driver: CodexDriver, session_id: UUID, cwd: Path | None, *, check_archived: bool = False
) -> SessionInfo:
    from websockets.exceptions import WebSocketException

    from conflua.infrastructure.codex.errors import RpcDisconnectedError, RpcRejectedError

    try:
        session = driver.inspect(str(session_id), check_archived=check_archived)
    except (OSError, ValueError, RpcDisconnectedError, RpcRejectedError, WebSocketException) as exc:
        raise ConfluaClientError(
            5, "codex_session_get_failed", "无法查询指定的 Codex 会话"
        ) from exc
    if session.id != str(session_id):
        raise ConfluaClientError(5, "session_identity_mismatch", "Codex 返回的会话身份不匹配")
    if cwd is not None and not _directory_matches(session, str(cwd)):
        raise ConfluaClientError(5, "codex_session_directory_mismatch", "无法确认会话属于指定目录")
    return session


def get_session(session_id: UUID, cwd: str | None = None) -> dict[str, str | None]:
    from conflua.domain.rooms.rules import normalize_workspace_path
    from conflua.infrastructure.codex.dependencies import running_codex_session_ids

    directory = _directory(cwd) if cwd is not None else None
    session = _read_session(_driver(), session_id, directory, check_archived=True)
    working_path = normalize_workspace_path(session.cwd) if session.cwd is not None else None
    status, daemon_status, source = _status(session, working_path, set())
    if status == "unknown" and working_path is not None:
        status, daemon_status, source = _status(
            session, working_path, running_codex_session_ids(working_path)
        )
    return {
        "id": session.id,
        "name": session.name,
        "cwd": session.cwd,
        "daemonStatus": daemon_status,
        "status": status,
        "statusSource": source,
        "modelProvider": session.provider,
        "model": session.model,
        "reasoningEffort": session.reasoning_effort,
    }


def list_queue(session_id: UUID, cwd: str | None = None) -> list[dict[str, str | None]]:
    from websockets.exceptions import WebSocketException

    from conflua.infrastructure.codex.errors import RpcDisconnectedError, RpcRejectedError

    directory = _directory(cwd) if cwd is not None else None
    driver = _driver()
    session = _read_session(driver, session_id, directory)
    try:
        entries = driver.list_queue_entries(session.id)
    except (OSError, ValueError, RpcDisconnectedError, RpcRejectedError, WebSocketException) as exc:
        if isinstance(exc, RpcRejectedError) and exc.code == -32601:
            raise ConfluaClientError(
                5, "codex_queue_unsupported", "当前 Codex daemon 不支持查询等待队列"
            ) from exc
        raise ConfluaClientError(5, "codex_queue_list_failed", "无法查询 Codex 等待队列") from exc
    return [{"id": entry.id, "clientUserMessageId": entry.client_message_id} for entry in entries]
