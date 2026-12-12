from __future__ import annotations

import re
from collections.abc import Callable, Iterator
from dataclasses import replace
from time import monotonic
from typing import Any, cast

from conflua.application.dto.members import SessionInfo, SessionStatus
from conflua.application.dto.preferences import CodexPermission
from conflua.domain.rooms.names import truncate_name
from conflua.domain.rooms.rules import same_session_id
from conflua.infrastructure.codex.errors import RpcDisconnectedError, RpcRejectedError
from conflua.infrastructure.codex.rpc import CodexRpc

SOURCE_KINDS = [
    "cli",
    "vscode",
    "exec",
    "appServer",
    "subAgent",
    "subAgentReview",
    "subAgentCompact",
    "subAgentThreadSpawn",
    "subAgentOther",
    "unknown",
]

CODEX_PERMISSION_POLICIES: dict[CodexPermission, tuple[str, str]] = {
    "full-access": ("never", "danger-full-access"),
    "workspace-write": ("on-request", "workspace-write"),
    "read-only": ("on-request", "read-only"),
}

CODEX_SESSION_MISSING_MESSAGE = (
    "Codex 会话已不存在（未产生对话的会话不会持久化，重启后会自动清除且无法恢复），请解绑或添加会话"
)

_DELIVERY_FOOTER = re.compile(
    r"channelId:\S+ messageSeq:[0-9]+ sender:\S+ recipient:\S+(?: referMessageSeq:[0-9]+)?"
)
_LEGACY_DELIVERY_FIELDS = ("channelId: ", "messageSeq: ", "sender: ", "recipient: ")


def preview_title(preview: str, max_length: int) -> str:
    lines = preview.strip().splitlines()
    if lines and _DELIVERY_FOOTER.fullmatch(lines[-1].strip()):
        lines.pop()
    if len(lines) >= len(_LEGACY_DELIVERY_FIELDS) and all(
        line.startswith(field) for line, field in zip(lines, _LEGACY_DELIVERY_FIELDS, strict=False)
    ):
        lines = lines[len(_LEGACY_DELIVERY_FIELDS) :]
        if lines and lines[0].startswith("referMessageSeq: "):
            lines = lines[1:]
    first_line = next((line for line in lines if line.strip()), "")
    return truncate_name(" ".join(first_line.split()), max_length)


def remaining_timeout(
    deadline: float, step: str, *, clock: Callable[[], float] = monotonic
) -> float:
    remaining = deadline - clock()
    if remaining <= 0:
        raise TimeoutError(step)
    return remaining


def is_thread_not_loaded_error(exc: RpcRejectedError, thread_id: str) -> bool:
    return exc.code == -32600 and str(exc) == f"thread not loaded: {thread_id}"


def apply_reasoning_effort(result: dict[str, Any], info: SessionInfo) -> SessionInfo:
    if info.reasoning_effort is None:
        raw_effort = result.get("reasoningEffort")
        if isinstance(raw_effort, str) and raw_effort.strip():
            return replace(info, reasoning_effort=raw_effort.strip())
    return info


def parse_session(thread: Any, *, max_name_length: int, archived: bool = False) -> SessionInfo:
    if not isinstance(thread, dict):
        raise RpcDisconnectedError("Missing Codex thread metadata")
    values = [thread.get(key) for key in ("id", "modelProvider")]
    if any(not isinstance(value, str) or not value for value in values):
        raise RpcDisconnectedError("Incomplete Codex session identity")
    raw_status = thread.get("status")
    status = raw_status.get("type") if isinstance(raw_status, dict) else None
    if status not in {"notLoaded", "idle", "active", "systemError"}:
        raise RpcDisconnectedError("Invalid Codex thread status")
    name = thread.get("name")
    if name is not None and not isinstance(name, str):
        raise RpcDisconnectedError("Invalid Codex thread name")
    name = (name or "").strip()
    preview = thread.get("preview")
    if not name and isinstance(preview, str):
        name = preview_title(preview, max_name_length)
    cwd = thread.get("cwd")
    if cwd is not None and (not isinstance(cwd, str) or not cwd.strip()):
        raise RpcDisconnectedError("Invalid Codex session directory")
    for key in ("model", "reasoningEffort"):
        value = thread.get(key)
        if value is not None and (not isinstance(value, str) or not value.strip()):
            raise RpcDisconnectedError("Invalid Codex model settings")
    return SessionInfo(
        id=cast(str, values[0]),
        provider=cast(str, values[1]),
        name=name or "未命名会话",
        status=cast(
            SessionStatus,
            {
                "notLoaded": "unavailable",
                "idle": "idle",
                "active": "active",
                "systemError": "error",
            }[status],
        ),
        archived=archived,
        model=thread.get("model"),
        reasoning_effort=thread.get("reasoningEffort"),
        cwd=cwd,
    )


def session_from_resume(result: dict[str, Any], *, max_name_length: int) -> SessionInfo | None:
    thread = result.get("thread")
    if not isinstance(thread, dict):
        return None
    return apply_reasoning_effort(result, parse_session(thread, max_name_length=max_name_length))


def model_matches(requested: str, session: SessionInfo) -> bool:
    if session.model is None:
        return False
    return requested in {session.model, f"{session.provider}/{session.model}"}


def read_thread_summary(
    rpc: CodexRpc,
    thread_id: str,
    *,
    max_name_length: int,
    timeout: float | None = None,
) -> SessionInfo:
    params = {"threadId": thread_id, "includeTurns": False}
    result = (
        rpc.call("thread/read", params, timeout=timeout)
        if timeout is not None
        else rpc.call("thread/read", params)
    )
    return parse_session(result.get("thread"), max_name_length=max_name_length)


def iter_loaded_pages(rpc: CodexRpc) -> Iterator[list[str]]:
    cursor: str | None = None
    seen: set[str] = set()
    while True:
        page = rpc.call("thread/loaded/list", {"cursor": cursor, "limit": 100})
        ids = page.get("data")
        if not isinstance(ids, list) or any(not isinstance(value, str) for value in ids):
            raise RpcDisconnectedError("Invalid loaded Codex session list")
        yield ids
        cursor = page.get("nextCursor")
        if cursor is None:
            return
        if not isinstance(cursor, str) or not cursor or cursor in seen:
            raise RpcDisconnectedError("Invalid loaded Codex pagination cursor")
        seen.add(cursor)


def has_loaded_thread(rpc: CodexRpc, thread_id: str) -> bool:
    return any(
        any(same_session_id(value, thread_id) for value in ids) for ids in iter_loaded_pages(rpc)
    )


def iter_session_history(
    rpc: CodexRpc,
    working_path: str | None,
    *,
    max_name_length: int,
    archived: bool,
    deadline: float | None = None,
    clock: Callable[[], float] = monotonic,
) -> Iterator[SessionInfo]:
    cursor: str | None = None
    seen: set[str] = set()
    while True:
        list_params = {
            "cursor": cursor,
            "limit": 100,
            "modelProviders": [],
            "sourceKinds": SOURCE_KINDS,
            "archived": archived,
            "useStateDbOnly": True,
            "cwd": working_path,
        }
        page = (
            rpc.call(
                "thread/list",
                list_params,
                timeout=remaining_timeout(deadline, "thread/list", clock=clock),
            )
            if deadline is not None
            else rpc.call("thread/list", list_params)
        )
        data = page.get("data")
        if not isinstance(data, list):
            raise RpcDisconnectedError("Missing Codex session list")
        for row in data:
            yield parse_session(row, max_name_length=max_name_length, archived=archived)
        cursor = page.get("nextCursor")
        if cursor is None:
            return
        if not isinstance(cursor, str) or not cursor or cursor in seen:
            raise RpcDisconnectedError("Invalid Codex pagination cursor")
        seen.add(cursor)


def has_thread_history(
    rpc: CodexRpc,
    thread_id: str,
    *,
    max_name_length: int,
    archived: bool,
    working_path: str | None = None,
    deadline: float | None = None,
    clock: Callable[[], float] = monotonic,
) -> bool:
    return any(
        same_session_id(info.id, thread_id)
        for info in iter_session_history(
            rpc,
            working_path,
            max_name_length=max_name_length,
            archived=archived,
            deadline=deadline,
            clock=clock,
        )
    )


def active_turn(rpc: CodexRpc, thread_id: str) -> str | None:
    try:
        result = rpc.call(
            "thread/turns/list",
            {
                "threadId": thread_id,
                "limit": 1,
                "sortDirection": "desc",
                "itemsView": "notLoaded",
            },
        )
    except RpcRejectedError as exc:
        if exc.code == -32601:
            return None
        raise
    data = result.get("data")
    if not isinstance(data, list):
        raise RpcDisconnectedError("Missing Codex turn page")
    if not data:
        return None
    turn = data[0]
    if not isinstance(turn, dict):
        raise RpcDisconnectedError("Invalid Codex turn")
    if turn.get("status") != "inProgress":
        return None
    turn_id = turn.get("id")
    if not isinstance(turn_id, str) or not turn_id.strip():
        raise RpcDisconnectedError("Missing Codex active turn identity")
    return turn_id
