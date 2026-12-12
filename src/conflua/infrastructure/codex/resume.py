from __future__ import annotations

import logging
from collections.abc import Callable
from contextlib import AbstractContextManager
from dataclasses import dataclass, replace
from time import monotonic

from conflua.application.dto.members import SessionInfo
from conflua.application.errors.members import (
    SessionResumeRejectedError,
    SessionUnavailableError,
)
from conflua.application.runtimes.ports import CodexRuntimeConfig
from conflua.domain.rooms.models import AgentRuntime
from conflua.domain.rooms.rules import same_session_id
from conflua.infrastructure.codex.errors import (
    CodexDaemonNotRunningError,
    ProxyConfigurationError,
    RpcDisconnectedError,
    RpcRejectedError,
)
from conflua.infrastructure.codex.parsing import (
    CODEX_SESSION_MISSING_MESSAGE,
    has_thread_history,
    parse_session,
    read_thread_summary,
    remaining_timeout,
    session_from_resume,
)
from conflua.infrastructure.codex.rpc import CodexRpc
from conflua.infrastructure.timeouts import codex_resume_timeout

logger = logging.getLogger(__name__)
RpcOpener = Callable[..., AbstractContextManager[CodexRpc]]


@dataclass(frozen=True)
class ResumeContext:
    runtime: AgentRuntime
    persistent: bool
    max_name_length: int
    is_subscribed: Callable[[str], bool]
    mark_subscribed: Callable[[str], None]
    clear_subscribed: Callable[[str], None]


@dataclass
class ResumeProgress:
    phase: str = "connect"
    unarchived: bool = False


def _resume_load_rejected(
    thread_id: str,
    *,
    runtime: AgentRuntime,
    unarchived: bool,
    code: str,
    message: str,
    unarchived_message: str,
) -> SessionResumeRejectedError:
    return SessionResumeRejectedError(
        unarchived_message if unarchived else message,
        code=code,
        outcome="partial" if unarchived else "rejected",
        phase="thread_resume",
        session_id=thread_id,
        recovery="refresh_session" if unarchived else None,
        unarchived=unarchived,
        runtime=runtime,
    )


def ensure_subscribed(
    rpc: CodexRpc,
    thread_id: str,
    session: SessionInfo,
    *,
    ctx: ResumeContext,
    resume_unloaded: bool,
) -> SessionInfo:
    if not ctx.persistent or session.id != thread_id:
        return session
    if session.archived or session.status == "error":
        ctx.clear_subscribed(thread_id)
        return session
    if session.usable:
        if ctx.is_subscribed(thread_id):
            return session
        try:
            resumed = rpc.call("thread/resume", {"threadId": thread_id, "excludeTurns": True})
        except RpcRejectedError:
            logger.warning(
                "Codex rejected subscription thread/resume for loaded session=%s",
                thread_id,
            )
            return session
        updated = session_from_resume(resumed, max_name_length=ctx.max_name_length)
        ctx.mark_subscribed(thread_id)
        return updated if updated is not None and updated.id == thread_id else session
    if not resume_unloaded:
        ctx.clear_subscribed(thread_id)
        return session
    if has_thread_history(rpc, thread_id, max_name_length=ctx.max_name_length, archived=True):
        ctx.clear_subscribed(thread_id)
        return replace(session, archived=True)
    try:
        resumed = rpc.call("thread/resume", {"threadId": thread_id, "excludeTurns": True})
    except RpcRejectedError as exc:
        logger.warning(
            "Codex rejected on-demand thread/resume session=%s code=%s reason=%s",
            thread_id,
            exc.code,
            exc,
        )
        ctx.clear_subscribed(thread_id)
        return session
    updated = session_from_resume(resumed, max_name_length=ctx.max_name_length)
    if updated is not None and updated.id == thread_id and updated.usable:
        ctx.mark_subscribed(thread_id)
        return updated
    ctx.clear_subscribed(thread_id)
    return session


def _resume_unarchive(
    rpc: CodexRpc,
    thread_id: str,
    *,
    ctx: ResumeContext,
    progress: ResumeProgress,
    deadline: float,
    clock: Callable[[], float],
) -> SessionInfo:
    ctx.clear_subscribed(thread_id)
    try:
        result = rpc.call(
            "thread/unarchive",
            {"threadId": thread_id},
            timeout=remaining_timeout(deadline, "thread/unarchive", clock=clock),
        )
    except RpcRejectedError as exc:
        if exc.code == -32601:
            raise SessionResumeRejectedError(
                "当前 Codex 版本不支持取消归档会话",
                code="session_resume_unarchive_unsupported",
                outcome="rejected",
                phase="thread_unarchive",
                session_id=thread_id,
                runtime=ctx.runtime,
            ) from exc
        raise SessionResumeRejectedError(
            "Codex 拒绝取消归档该会话",
            code="session_resume_rejected",
            outcome="rejected",
            phase="thread_unarchive",
            session_id=thread_id,
            runtime=ctx.runtime,
        ) from exc
    progress.unarchived = True
    progress.phase = "session_state_check"
    raw_thread = result.get("thread")
    if isinstance(raw_thread, dict):
        info = parse_session(raw_thread, max_name_length=ctx.max_name_length)
    else:
        info = read_thread_summary(
            rpc,
            thread_id,
            max_name_length=ctx.max_name_length,
            timeout=remaining_timeout(deadline, "thread/read", clock=clock),
        )
    if not same_session_id(info.id, thread_id):
        raise SessionUnavailableError(
            "无法核验会话身份",
            code="session_identity_mismatch",
            outcome="partial",
            phase="session_state_check",
            session_id=thread_id,
            unarchived=True,
            recovery="refresh_session",
            runtime=ctx.runtime,
        )
    if info.status == "error":
        ctx.clear_subscribed(thread_id)
        raise SessionResumeRejectedError(
            "会话已取消归档，但当前状态异常，无法恢复",
            code="session_error",
            outcome="partial",
            phase="session_state_check",
            session_id=thread_id,
            unarchived=True,
            recovery="refresh_session",
            runtime=ctx.runtime,
        )
    return info


def _resume_load(
    rpc: CodexRpc,
    thread_id: str,
    *,
    ctx: ResumeContext,
    progress: ResumeProgress,
    deadline: float,
    clock: Callable[[], float],
) -> SessionInfo:
    unarchived = progress.unarchived
    try:
        resumed = rpc.call(
            "thread/resume",
            {"threadId": thread_id, "excludeTurns": True},
            timeout=remaining_timeout(deadline, "thread/resume", clock=clock),
        )
    except RpcRejectedError as exc:
        ctx.clear_subscribed(thread_id)
        raise _resume_load_rejected(
            thread_id,
            runtime=ctx.runtime,
            unarchived=unarchived,
            code="session_resume_rejected",
            message="Codex 拒绝恢复该会话",
            unarchived_message="会话已取消归档，但 Codex 拒绝加载该会话",
        ) from exc
    updated = session_from_resume(resumed, max_name_length=ctx.max_name_length)
    if updated is None:
        raise RpcDisconnectedError("Missing thread in resume response")
    if not same_session_id(updated.id, thread_id):
        ctx.clear_subscribed(thread_id)
        raise SessionUnavailableError(
            "无法核验会话身份",
            code="session_identity_mismatch",
            outcome="partial" if unarchived else None,
            phase="thread_resume",
            session_id=thread_id,
            unarchived=unarchived,
            recovery="refresh_session" if unarchived else None,
            runtime=ctx.runtime,
        )
    if updated.status == "error":
        ctx.clear_subscribed(thread_id)
        raise _resume_load_rejected(
            thread_id,
            runtime=ctx.runtime,
            unarchived=unarchived,
            code="session_error",
            message="会话状态异常，无法恢复",
            unarchived_message="会话已取消归档，但当前状态异常，无法恢复",
        )
    if updated.status not in {"idle", "active"}:
        ctx.clear_subscribed(thread_id)
        raise _resume_load_rejected(
            thread_id,
            runtime=ctx.runtime,
            unarchived=unarchived,
            code="session_resume_rejected",
            message="Codex 拒绝恢复该会话",
            unarchived_message="会话已取消归档，但 Codex 拒绝加载该会话",
        )
    if ctx.persistent:
        ctx.mark_subscribed(thread_id)
    return replace(updated, id=thread_id)


def _unarchive_and_load(
    rpc: CodexRpc,
    thread_id: str,
    *,
    ctx: ResumeContext,
    progress: ResumeProgress,
    deadline: float,
    clock: Callable[[], float],
) -> SessionInfo:
    progress.phase = "thread_unarchive"
    unarchived_info = _resume_unarchive(
        rpc, thread_id, ctx=ctx, progress=progress, deadline=deadline, clock=clock
    )
    if unarchived_info.status in {"idle", "active"} and not ctx.persistent:
        return replace(unarchived_info, id=thread_id)
    progress.phase = "thread_resume"
    return _resume_load(rpc, thread_id, ctx=ctx, progress=progress, deadline=deadline, clock=clock)


def resume_session(
    open_rpc: RpcOpener,
    config: CodexRuntimeConfig,
    thread_id: str,
    *,
    ctx: ResumeContext,
    clock: Callable[[], float] = monotonic,
) -> SessionInfo:
    deadline = clock() + codex_resume_timeout(config.timeout)
    progress = ResumeProgress()
    try:
        with open_rpc(config, deadline=deadline) as rpc:
            progress.phase = "thread_read"
            try:
                info = read_thread_summary(
                    rpc,
                    thread_id,
                    max_name_length=ctx.max_name_length,
                    timeout=remaining_timeout(deadline, "thread/read", clock=clock),
                )
            except RpcRejectedError as exc:
                progress.phase = "thread_history"
                if has_thread_history(
                    rpc,
                    thread_id,
                    max_name_length=ctx.max_name_length,
                    archived=True,
                    deadline=deadline,
                    clock=clock,
                ):
                    return _unarchive_and_load(
                        rpc, thread_id, ctx=ctx, progress=progress, deadline=deadline, clock=clock
                    )
                if not has_thread_history(
                    rpc,
                    thread_id,
                    max_name_length=ctx.max_name_length,
                    archived=False,
                    deadline=deadline,
                    clock=clock,
                ):
                    raise SessionResumeRejectedError(
                        CODEX_SESSION_MISSING_MESSAGE,
                        code="session_not_found",
                        phase="thread_history",
                        session_id=thread_id,
                        runtime=ctx.runtime,
                    ) from exc
                raise SessionResumeRejectedError(
                    "Codex 拒绝恢复该会话",
                    code="session_resume_rejected",
                    phase="thread_read",
                    session_id=thread_id,
                    runtime=ctx.runtime,
                ) from exc
            if not same_session_id(info.id, thread_id):
                raise SessionUnavailableError(
                    "无法核验会话身份",
                    code="session_identity_mismatch",
                    phase="thread_read",
                    session_id=thread_id,
                    runtime=ctx.runtime,
                )
            if info.status == "error":
                ctx.clear_subscribed(thread_id)
                raise SessionResumeRejectedError(
                    "会话状态异常，无法恢复",
                    code="session_error",
                    phase="session_state_check",
                    session_id=thread_id,
                    runtime=ctx.runtime,
                )
            if info.status in {"idle", "active"}:
                if not ctx.persistent or ctx.is_subscribed(thread_id):
                    return replace(info, id=thread_id)
                progress.phase = "thread_resume"
                try:
                    return _resume_load(
                        rpc, thread_id, ctx=ctx, progress=progress, deadline=deadline, clock=clock
                    )
                except SessionResumeRejectedError as exc:
                    if exc.code == "session_resume_rejected":
                        progress.phase = "thread_history"
                        if has_thread_history(
                            rpc,
                            thread_id,
                            max_name_length=ctx.max_name_length,
                            archived=True,
                            deadline=deadline,
                            clock=clock,
                        ):
                            return _unarchive_and_load(
                                rpc,
                                thread_id,
                                ctx=ctx,
                                progress=progress,
                                deadline=deadline,
                                clock=clock,
                            )
                    raise
            progress.phase = "thread_history"
            if has_thread_history(
                rpc,
                thread_id,
                max_name_length=ctx.max_name_length,
                archived=True,
                deadline=deadline,
                clock=clock,
            ):
                return _unarchive_and_load(
                    rpc, thread_id, ctx=ctx, progress=progress, deadline=deadline, clock=clock
                )
            progress.phase = "thread_resume"
            return _resume_load(
                rpc, thread_id, ctx=ctx, progress=progress, deadline=deadline, clock=clock
            )
    except (SessionResumeRejectedError, SessionUnavailableError):
        ctx.clear_subscribed(thread_id)
        raise
    except (ProxyConfigurationError, FileNotFoundError, PermissionError) as exc:
        ctx.clear_subscribed(thread_id)
        if progress.unarchived:
            raise SessionUnavailableError(
                "会话已取消归档，但结果待确认，请先刷新核查",
                code="session_resume_unknown",
                outcome="unknown",
                phase=progress.phase,
                session_id=thread_id,
                unarchived=True,
                recovery="refresh_session",
                runtime=ctx.runtime,
            ) from exc
        raise SessionUnavailableError(
            "Codex 共享 daemon 启动配置不可用",
            code="codex_daemon_unavailable",
            phase=progress.phase,
            session_id=thread_id,
            runtime=ctx.runtime,
        ) from exc
    except CodexDaemonNotRunningError as exc:
        ctx.clear_subscribed(thread_id)
        if progress.unarchived:
            raise SessionUnavailableError(
                "会话已取消归档，但与 Codex 共享 daemon 连接中断，请先刷新核查",
                code="session_resume_unknown",
                outcome="unknown",
                phase=progress.phase,
                session_id=thread_id,
                unarchived=True,
                recovery="refresh_session",
                runtime=ctx.runtime,
            ) from exc
        raise SessionUnavailableError(
            "Codex 共享 daemon 不可用",
            code="codex_daemon_unavailable",
            phase=progress.phase,
            session_id=thread_id,
            runtime=ctx.runtime,
        ) from exc
    except Exception as exc:
        ctx.clear_subscribed(thread_id)
        timeout_step = str(exc) if isinstance(exc, TimeoutError) else ""
        effective_phase = (
            timeout_step
            if timeout_step in {"daemon_start", "connect", "initialize"}
            else progress.phase
        )
        raise SessionUnavailableError(
            "会话已取消归档，但恢复结果待确认，请先刷新核查"
            if progress.unarchived
            else "恢复会话结果待确认，请先刷新核查状态",
            code="session_resume_unknown",
            outcome="unknown",
            phase=effective_phase,
            session_id=thread_id,
            unarchived=progress.unarchived,
            recovery="refresh_session",
            runtime=ctx.runtime,
        ) from exc
