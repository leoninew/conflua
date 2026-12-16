from __future__ import annotations

import logging
from collections.abc import Callable, Sequence
from contextlib import AbstractContextManager
from dataclasses import replace
from typing import Any
from uuid import UUID

from websockets.exceptions import ConnectionClosed

from conflua.application.dto.members import ClosedSession, MemberInterruptResult, SessionInfo
from conflua.application.dto.session_models import (
    SessionModelCatalog,
    SessionModelOption,
    UpdateSessionModel,
)
from conflua.application.errors.delivery import QueueRejectedError
from conflua.application.errors.members import (
    CodexUnavailableError,
    SessionCloseRejectedError,
    SessionCloseUnknownError,
    SessionCreationRejectedError,
    SessionCreationUnknownError,
    SessionInterruptRejectedError,
    SessionModelCliUnavailableError,
    SessionModelRejectedError,
    SessionNotFoundError,
    SessionRenameRejectedError,
    SessionUnavailableError,
)
from conflua.application.members.sessions import normalize_session_name
from conflua.application.runtimes.ports import CodexRuntimeConfig
from conflua.domain.rooms.models import AgentRuntime
from conflua.domain.rooms.rules import (
    normalize_workspace_identity,
    normalize_workspace_path,
    same_session_id,
)
from conflua.infrastructure.codex.errors import (
    ProxyConfigurationError,
    RpcDisconnectedError,
    RpcRejectedError,
)
from conflua.infrastructure.codex.parsing import (
    CODEX_PERMISSION_POLICIES,
    CODEX_SESSION_MISSING_MESSAGE,
    active_turn,
    apply_reasoning_effort,
    has_loaded_thread,
    has_thread_history,
    is_thread_not_loaded_error,
    iter_loaded_pages,
    iter_session_history,
    model_matches,
    parse_session,
    read_thread_summary,
)
from conflua.infrastructure.codex.rpc import CodexRpc
from conflua.infrastructure.codex.session_models import (
    public_catalog,
    public_options,
    read_models,
)

logger = logging.getLogger(__name__)

RpcOpener = Callable[..., AbstractContextManager[CodexRpc]]
EnsureSubscribedFn = Callable[[CodexRpc, str, SessionInfo, bool], SessionInfo]
TargetSessionFn = Callable[[CodexRpc, str], SessionInfo]


def list_sessions(
    open_rpc: RpcOpener, working_path: str | None, *, max_name_length: int
) -> list[SessionInfo]:
    result: dict[str, SessionInfo] = {}
    with open_rpc() as rpc:
        for archived in (False, True):
            for info in iter_session_history(
                rpc, working_path, max_name_length=max_name_length, archived=archived
            ):
                result.setdefault(info.id, info)
        loaded: set[str] = set()
        for ids in iter_loaded_pages(rpc):
            loaded.update(ids)
        for sid, info in tuple(result.items()):
            if sid not in loaded:
                result[sid] = replace(info, status="unavailable")
        for sid in sorted(loaded):
            info = read_thread_summary(rpc, sid, max_name_length=max_name_length)
            if info.id != sid:
                raise RpcDisconnectedError("Loaded Codex session identity mismatch")
            if working_path is not None:
                if info.cwd is None:
                    if sid not in result:
                        continue
                else:
                    try:
                        in_working_path = normalize_workspace_identity(
                            info.cwd
                        ) == normalize_workspace_identity(working_path)
                    except ValueError as exc:
                        raise RpcDisconnectedError("Invalid Codex session directory") from exc
                    if not in_working_path:
                        result.pop(sid, None)
                        continue
            result[sid] = replace(info, archived=result[sid].archived) if sid in result else info
    return list(result.values())


def create_session(
    open_rpc: RpcOpener,
    config: CodexRuntimeConfig,
    working_path: str,
    model: str,
    *,
    reasoning_effort: str | None,
    max_name_length: int,
    persistent: bool,
    mark_subscribed: Callable[[str], None],
) -> SessionInfo:
    session_id: str | None = None
    attempted = False
    try:
        approval_policy, sandbox = CODEX_PERMISSION_POLICIES[config.permission]
        with open_rpc(config) as rpc:
            start_params: dict[str, Any] = {
                "cwd": working_path,
                "model": model,
                "approvalPolicy": approval_policy,
                "sandbox": sandbox,
            }
            if reasoning_effort is not None:
                start_params["config"] = {"model_reasoning_effort": reasoning_effort}
            try:
                attempted = True
                result = rpc.call("thread/start", start_params)
            except RpcRejectedError as exc:
                raise SessionCreationRejectedError(
                    "Codex 拒绝创建会话", code="session_create_rejected"
                ) from exc
            thread = result.get("thread")
            if isinstance(thread, dict) and isinstance(thread.get("id"), str):
                session_id = thread["id"] or None
            info = apply_reasoning_effort(
                result, parse_session(thread, max_name_length=max_name_length)
            )
            info = replace(info, id=str(UUID(info.id)))
            if info.cwd is None:
                raise RpcDisconnectedError("Created Codex session has no working directory")
            if normalize_workspace_identity(info.cwd) != normalize_workspace_identity(working_path):
                raise RpcDisconnectedError("Created Codex session directory does not match")
            if not model_matches(model, info):
                raise RpcDisconnectedError("Created Codex session model does not match")
            if reasoning_effort is not None and info.reasoning_effort != reasoning_effort:
                raise RpcDisconnectedError("Created Codex session reasoning effort does not match")
            if persistent:
                mark_subscribed(info.id)
            return info
    except (SessionCreationRejectedError, SessionCreationUnknownError):
        raise
    except (ProxyConfigurationError, FileNotFoundError, PermissionError) as exc:
        raise SessionCreationRejectedError(
            "Codex 共享 daemon 启动配置不可用", code="codex_daemon_unavailable"
        ) from exc
    except Exception as exc:
        if not attempted:
            raise SessionCreationRejectedError(
                "Codex 共享 daemon 不可用", code="codex_daemon_unavailable"
            ) from exc
        raise SessionCreationUnknownError(
            "Codex 会话创建结果待确认，请先查询会话，不要重复创建", session_id=session_id
        ) from exc


def rename_session(
    open_rpc: RpcOpener,
    session_id: str,
    name: str,
    *,
    max_name_length: int,
) -> SessionInfo:
    normalized = normalize_session_name(name, max_name_length)
    try:
        with open_rpc() as rpc:
            if has_thread_history(rpc, session_id, max_name_length=max_name_length, archived=True):
                raise SessionRenameRejectedError("会话已归档，无法修改名称")
            try:
                rpc.call("thread/name/set", {"threadId": session_id, "name": normalized})
                info = read_thread_summary(rpc, session_id, max_name_length=max_name_length)
            except RpcRejectedError as exc:
                detail = str(exc).lower()
                if exc.code != -32601 and any(
                    token in detail
                    for token in (
                        "not found",
                        "no rollout found",
                        "unknown thread",
                        "does not exist",
                    )
                ):
                    raise SessionNotFoundError() from exc
                raise SessionRenameRejectedError("Codex 拒绝修改会话名称") from exc
            if not same_session_id(info.id, session_id):
                raise RpcDisconnectedError("Codex session identity mismatch")
            if info.name != normalized:
                raise SessionRenameRejectedError("Codex 未确认会话的新名称")
            return info
    except (ConnectionClosed, OSError, RpcDisconnectedError) as exc:
        raise CodexUnavailableError() from exc
    except RpcRejectedError as exc:
        raise SessionRenameRejectedError("无法核验 Codex 会话的归档状态") from exc


def close_session(
    open_rpc: RpcOpener,
    thread_id: str,
    *,
    max_name_length: int,
    clear_subscribed: Callable[[str], None],
) -> ClosedSession:
    try:
        with open_rpc() as rpc:
            try:
                rpc.call("thread/archive", {"threadId": thread_id})
            except RpcRejectedError as exc:
                logger.warning(
                    "Codex rejected thread/archive session=%s code=%s message=%s data=%s",
                    thread_id,
                    exc.code,
                    exc,
                    exc.data,
                )
                if exc.code not in {-32600, -32601, -32602}:
                    raise SessionCloseUnknownError(
                        "Codex 关闭结果待确认，请查询原会话，不要重复关闭",
                        session_id=thread_id,
                    ) from exc
                if exc.code == -32601:
                    raise SessionCloseRejectedError(
                        "当前 Codex 版本不支持关闭会话",
                        session_id=thread_id,
                        code="session_close_unsupported",
                    ) from exc
                return _handle_close_rejection(rpc, thread_id, exc, max_name_length=max_name_length)
            closed = _confirm_closed(rpc, thread_id, max_name_length=max_name_length)
            clear_subscribed(thread_id)
            return closed
    except (SessionCloseRejectedError, SessionCloseUnknownError):
        raise
    except (ProxyConfigurationError, FileNotFoundError, PermissionError) as exc:
        raise SessionCloseRejectedError(
            "Codex 共享 daemon 启动配置不可用",
            session_id=thread_id,
            code="codex_daemon_unavailable",
        ) from exc
    except Exception as exc:
        raise SessionCloseUnknownError(
            "Codex 会话关闭结果待确认，请先查询原会话，不要重复关闭",
            session_id=thread_id,
        ) from exc


def _handle_close_rejection(
    rpc: CodexRpc,
    thread_id: str,
    exc: RpcRejectedError,
    *,
    max_name_length: int,
) -> ClosedSession:
    no_rollout = "no rollout found" in str(exc).lower()
    try:
        loaded = has_loaded_thread(rpc, thread_id)
        if loaded and not no_rollout:
            unarchived = False
            archived = False
        else:
            unarchived = has_thread_history(
                rpc, thread_id, max_name_length=max_name_length, archived=False
            )
            archived = (
                False
                if unarchived
                else has_thread_history(
                    rpc, thread_id, max_name_length=max_name_length, archived=True
                )
            )
    except Exception as check_exc:
        raise SessionCloseRejectedError(
            "Codex 拒绝关闭会话",
            session_id=thread_id,
            code="session_close_rejected",
        ) from check_exc
    if not loaded and not unarchived:
        if archived:
            return ClosedSession(session_id=thread_id, status="closed")
        raise SessionCloseRejectedError(
            "Codex 中不存在该会话或会话已失效，无需归档",
            session_id=thread_id,
            code="session_not_found",
        ) from exc
    if not unarchived and not archived and no_rollout:
        logger.warning(
            "Codex loaded session has no persisted rollout during close session=%s reason=%s",
            thread_id,
            exc,
        )
        raise SessionCloseRejectedError(
            "Codex 会话尚未持久化且无法归档，无需关闭",
            session_id=thread_id,
            code="session_not_found",
        ) from exc
    raise SessionCloseRejectedError(
        "Codex 拒绝关闭会话",
        session_id=thread_id,
        code="session_close_rejected",
    ) from exc


def _confirm_closed(rpc: CodexRpc, thread_id: str, *, max_name_length: int) -> ClosedSession:
    try:
        loaded = has_loaded_thread(rpc, thread_id)
        archived = (
            False
            if loaded
            else has_thread_history(rpc, thread_id, max_name_length=max_name_length, archived=True)
        )
    except Exception as exc:
        raise SessionCloseUnknownError(
            "已发出关闭请求，但无法确认会话已卸载；请先查询原会话，不要重复关闭",
            session_id=thread_id,
            code="session_close_unconfirmed",
        ) from exc
    if not archived or loaded:
        raise SessionCloseUnknownError(
            "无法确认会话已卸载且保留归档历史；请查询原会话，不要重复关闭",
            session_id=thread_id,
            code="session_close_unconfirmed",
        )
    return ClosedSession(session_id=thread_id, status="closed")


def find_session(
    open_rpc: RpcOpener, thread_id: str, *, max_name_length: int
) -> SessionInfo | None:
    with open_rpc() as rpc:
        loaded = has_loaded_thread(rpc, thread_id)
        matches = [
            info
            for archived in (False, True)
            for info in iter_session_history(
                rpc, None, max_name_length=max_name_length, archived=archived
            )
            if same_session_id(info.id, thread_id)
        ]
        if len(matches) > 1 or (loaded and matches and matches[0].archived):
            raise RpcDisconnectedError("Ambiguous Codex session state")
        if loaded:
            info = read_thread_summary(rpc, thread_id, max_name_length=max_name_length)
            if not same_session_id(info.id, thread_id):
                raise RpcDisconnectedError("Codex session identity mismatch")
            return replace(info, id=thread_id)
        if matches:
            return replace(matches[0], id=thread_id, status="unavailable")
        return None


def connected_sessions(
    open_rpc: RpcOpener, session_ids: frozenset[str], *, max_name_length: int
) -> list[SessionInfo]:
    if not session_ids:
        return []
    result: list[SessionInfo] = []
    with open_rpc() as rpc:
        loaded: set[str] = set()
        for ids in iter_loaded_pages(rpc):
            loaded.update(session_ids.intersection(ids))
            if loaded == session_ids:
                break
        for session_id in sorted(loaded):
            info = read_thread_summary(rpc, session_id, max_name_length=max_name_length)
            if info.id != session_id:
                raise RpcDisconnectedError("Loaded Codex session identity mismatch")
            result.append(info)
    return result


def read_stream_backfill(
    rpc: CodexRpc,
    session_id: str,
    *,
    subscribed: bool,
    backfill_turns: int,
    max_name_length: int,
    ensure_subscribed: EnsureSubscribedFn,
) -> list[dict[str, Any]]:
    if not subscribed:
        summary = read_thread_summary(rpc, session_id, max_name_length=max_name_length)
        if summary.id != session_id:
            raise RpcDisconnectedError("Codex session identity mismatch")
        ensure_subscribed(rpc, session_id, summary, False)
    if backfill_turns <= 0:
        return []
    page = rpc.call(
        "thread/turns/list",
        {
            "threadId": session_id,
            "limit": backfill_turns,
            "sortDirection": "desc",
            "itemsView": "full",
        },
    )
    data = page.get("data")
    if not isinstance(data, list):
        raise RpcDisconnectedError("Missing Codex terminal history page")
    return [turn for turn in reversed(data[:backfill_turns]) if isinstance(turn, dict)]


def inspect_session(
    open_rpc: RpcOpener,
    thread_id: str,
    *,
    check_archived: bool,
    max_name_length: int,
    ensure_subscribed: EnsureSubscribedFn,
) -> SessionInfo:
    with open_rpc() as rpc:
        try:
            info = read_thread_summary(rpc, thread_id, max_name_length=max_name_length)
        except RpcRejectedError as exc:
            if is_thread_not_loaded_error(exc, thread_id):
                raise SessionNotFoundError(CODEX_SESSION_MISSING_MESSAGE) from exc
            raise
        if not check_archived or info.id != thread_id:
            return ensure_subscribed(rpc, thread_id, info, False)
        working_path = normalize_workspace_path(info.cwd) if info.cwd is not None else None
        archived = has_thread_history(
            rpc,
            thread_id,
            max_name_length=max_name_length,
            archived=True,
            working_path=working_path,
        )
        return replace(info, archived=archived)


def inspect_sessions(
    open_rpc: RpcOpener,
    thread_ids: Sequence[str],
    *,
    cancelled: Callable[[], bool] | None,
    max_name_length: int,
    ensure_subscribed: EnsureSubscribedFn,
) -> dict[str, SessionInfo | Exception]:
    unique_ids = list(dict.fromkeys(thread_ids))
    if not unique_ids or (cancelled is not None and cancelled()):
        return {}
    results: dict[str, SessionInfo | Exception] = {}
    with open_rpc() as rpc:
        for index, thread_id in enumerate(unique_ids):
            if cancelled is not None and cancelled():
                return results
            try:
                summary = read_thread_summary(rpc, thread_id, max_name_length=max_name_length)
                results[thread_id] = ensure_subscribed(rpc, thread_id, summary, True)
            except (
                ConnectionError,
                TimeoutError,
                RpcDisconnectedError,
                ConnectionClosed,
                OSError,
            ) as exc:
                for remaining_id in unique_ids[index:]:
                    results[remaining_id] = exc
                break
            except RpcRejectedError as exc:
                results[thread_id] = (
                    SessionNotFoundError(CODEX_SESSION_MISSING_MESSAGE)
                    if is_thread_not_loaded_error(exc, thread_id)
                    else exc
                )
            except Exception as exc:
                results[thread_id] = exc
    return results


def _model_session(
    rpc: CodexRpc, thread_id: str, *, target_session: TargetSessionFn
) -> SessionInfo:
    try:
        return target_session(rpc, thread_id)
    except QueueRejectedError as exc:
        raise SessionModelRejectedError(
            "会话当前不可用", code="session_model_target_unavailable"
        ) from exc


def model_catalog(
    open_rpc: RpcOpener, thread_id: str, *, target_session: TargetSessionFn
) -> SessionModelCatalog:
    try:
        with open_rpc() as rpc:
            session = _model_session(rpc, thread_id, target_session=target_session)
            return public_catalog(session, read_models(rpc, session.provider))
    except (SessionModelRejectedError, SessionUnavailableError):
        raise
    except Exception as exc:
        raise SessionUnavailableError("无法读取会话模型", code="session_model_unavailable") from exc


def list_models(open_rpc: RpcOpener, *, runtime: AgentRuntime) -> list[SessionModelOption]:
    try:
        with open_rpc() as rpc:
            return public_options(read_models(rpc))
    except (ProxyConfigurationError, FileNotFoundError, PermissionError) as exc:
        raise SessionModelCliUnavailableError(runtime) from exc
    except Exception as exc:
        raise SessionUnavailableError(
            "无法读取新会话模型", code="session_model_unavailable"
        ) from exc


def update_model(
    open_rpc: RpcOpener,
    thread_id: str,
    request: UpdateSessionModel,
    *,
    target_session: TargetSessionFn,
) -> SessionModelCatalog:
    attempted = False
    try:
        with open_rpc() as rpc:
            if request.session_id != thread_id:
                raise SessionModelRejectedError("成员会话已变化", code="session_binding_changed")
            session = _model_session(rpc, thread_id, target_session=target_session)
            models = read_models(rpc, session.provider)
            selected = next((model for model in models if model.model == request.model), None)
            if selected is None:
                raise SessionModelRejectedError(
                    "模型已不可用，请刷新列表", code="session_model_not_available"
                )
            efforts = {option.reasoning_effort for option in selected.supported_reasoning_efforts}
            if request.reasoning_effort is not None:
                if efforts and request.reasoning_effort not in efforts:
                    raise SessionModelRejectedError(
                        "推理强度不受当前模型支持，请刷新列表",
                        code="session_model_update_rejected",
                    )
                effort = request.reasoning_effort
            else:
                effort = (
                    session.reasoning_effort
                    if session.reasoning_effort in efforts
                    else selected.default_reasoning_effort
                )
            if session.model == request.model and (
                request.reasoning_effort is None or session.reasoning_effort == effort
            ):
                return public_catalog(session, models)
            attempted = True
            try:
                rpc.call(
                    "thread/settings/update",
                    {"threadId": thread_id, "model": request.model, "effort": effort},
                )
            except RpcRejectedError as exc:
                raise SessionModelRejectedError(
                    "模型切换请求未被接受", code="session_model_update_rejected"
                ) from exc
            confirmed = target_session(rpc, thread_id)
            if (
                confirmed.provider != session.provider
                or confirmed.model != request.model
                or confirmed.reasoning_effort != effort
            ):
                raise RpcDisconnectedError("Codex model settings are not confirmed")
            return public_catalog(confirmed, models)
    except (SessionModelRejectedError, SessionUnavailableError):
        raise
    except Exception as exc:
        raise SessionUnavailableError(
            "模型切换结果待确认" if attempted else "无法读取会话模型",
            code="session_model_update_unknown" if attempted else "session_model_unavailable",
        ) from exc


def interrupt_session(
    open_rpc: RpcOpener,
    thread_id: str,
    *,
    timeout: float,
    target_session: TargetSessionFn,
    clock: Callable[[], float],
    sleeper: Callable[[float], None],
) -> MemberInterruptResult:
    try:
        with open_rpc() as rpc:
            try:
                session = target_session(rpc, thread_id)
            except QueueRejectedError as exc:
                raise SessionInterruptRejectedError(
                    "目标会话当前不可用", code="session_unavailable"
                ) from exc
            if session.status == "idle":
                return MemberInterruptResult(status="not_running")
            turn_id = active_turn(rpc, thread_id)
            if turn_id is None:
                raise SessionInterruptRejectedError(
                    "无法定位正在运行的轮次，请刷新会话状态",
                    code="session_interrupt_turn_unavailable",
                )
            try:
                rpc.call("turn/interrupt", {"threadId": thread_id, "turnId": turn_id})
            except RpcRejectedError as exc:
                raise SessionInterruptRejectedError(
                    "当前会话不支持打断" if exc.code == -32601 else "打断请求未被接受",
                    code="session_interrupt_unsupported"
                    if exc.code == -32601
                    else "session_interrupt_rejected",
                ) from exc
            except Exception as exc:
                raise SessionUnavailableError(
                    "打断结果待确认，请先检查会话状态", code="session_interrupt_unknown"
                ) from exc
            return _confirm_interrupt(
                rpc, thread_id, turn_id, timeout=timeout, clock=clock, sleeper=sleeper
            )
    except (SessionInterruptRejectedError, SessionUnavailableError):
        raise
    except Exception as exc:
        raise SessionUnavailableError(
            "无法读取 Codex 会话", code="session_metadata_unavailable"
        ) from exc


def _confirm_interrupt(
    rpc: CodexRpc,
    thread_id: str,
    turn_id: str,
    *,
    timeout: float,
    clock: Callable[[], float],
    sleeper: Callable[[float], None],
) -> MemberInterruptResult:
    deadline = clock() + min(timeout, 5)
    while (remaining := deadline - clock()) > 0:
        rpc.timeout = min(remaining, 1)
        try:
            page = rpc.call(
                "thread/turns/list",
                {
                    "threadId": thread_id,
                    "limit": 20,
                    "sortDirection": "desc",
                    "itemsView": "notLoaded",
                },
            )
            turns = page.get("data")
            if not isinstance(turns, list):
                break
            target = next(
                (turn for turn in turns if isinstance(turn, dict) and turn.get("id") == turn_id),
                None,
            )
            if target is not None:
                if target.get("status") == "interrupted":
                    return MemberInterruptResult(status="interrupted", turn_id=turn_id)
                if target.get("status") in {"completed", "failed"}:
                    return MemberInterruptResult(status="not_running", turn_id=turn_id)
        except Exception as exc:
            raise SessionUnavailableError(
                "无法确认目标轮次已打断，请检查会话状态", code="session_interrupt_unknown"
            ) from exc
        sleeper(min(0.1, max(0, deadline - clock())))
    raise SessionUnavailableError(
        "无法确认目标轮次已打断，请检查会话状态", code="session_interrupt_unknown"
    )
