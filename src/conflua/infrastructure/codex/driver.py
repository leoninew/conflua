from __future__ import annotations

import logging
import re
from collections.abc import Callable, Iterator, Sequence
from contextlib import contextmanager
from dataclasses import dataclass, replace
from threading import Lock
from time import monotonic, sleep
from typing import Any, cast
from uuid import UUID

from websockets.exceptions import ConnectionClosed

from conflua.application.dto.capabilities import McpCatalog, SkillCatalog
from conflua.application.dto.delivery import (
    InputPage,
    QueuedInput,
    QueueEntry,
    QueueHead,
    QueuePage,
    QueueReceipt,
    QueueRequest,
    ReceivedInput,
    SteerReceipt,
)
from conflua.application.dto.members import (
    ClosedSession,
    MemberInterruptResult,
    SessionInfo,
    SessionStatus,
)
from conflua.application.dto.preferences import CodexPermission
from conflua.application.dto.session_models import (
    SessionModelCatalog,
    SessionModelOption,
    UpdateSessionModel,
)
from conflua.application.errors.delivery import (
    ActivationRejectedError,
    InputHistoryUnavailableError,
    QueueRejectedError,
    SubmissionDeferredError,
    SubmissionRejectedError,
    SubmissionUnknownError,
    TargetSessionUnavailableError,
)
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
    SessionResumeRejectedError,
    SessionUnavailableError,
)
from conflua.application.members.sessions import normalize_session_name
from conflua.application.runtimes.ports import CodexRuntimeConfig, ExternalQueueSupport
from conflua.domain.rooms.models import AgentRuntime, SubmissionMethod
from conflua.domain.rooms.names import DEFAULT_SESSION_NAME_MAX_LENGTH, truncate_name
from conflua.domain.rooms.rules import (
    normalize_workspace_identity,
    normalize_workspace_path,
    same_session_id,
)
from conflua.infrastructure.codex.catalog import decode_skills, server_option
from conflua.infrastructure.codex.errors import (
    CodexDaemonNotRunningError,
    ProxyConfigurationError,
    RpcDisconnectedError,
    RpcRejectedError,
)
from conflua.infrastructure.codex.models import McpPage, SkillBinding, SkillDiscovery
from conflua.infrastructure.codex.rpc import (
    CodexRpc,
    PersistentProxyRpc,
    ProxyRpc,
    start_codex_daemon,
)
from conflua.infrastructure.codex.session_models import (
    public_catalog,
    public_options,
    read_models,
)
from conflua.infrastructure.runtimes.network import https_proxy_overrides
from conflua.infrastructure.timeouts import codex_resume_timeout

logger = logging.getLogger(__name__)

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


_CODEX_PERMISSION_POLICIES: dict[CodexPermission, tuple[str, str]] = {
    "full-access": ("never", "danger-full-access"),
    "workspace-write": ("on-request", "workspace-write"),
    "read-only": ("on-request", "read-only"),
}

_DELIVERY_FOOTER = re.compile(
    r"channelId:\S+ messageSeq:[0-9]+ sender:\S+ recipient:\S+(?: referMessageSeq:[0-9]+)?"
)
_LEGACY_DELIVERY_FIELDS = ("channelId: ", "messageSeq: ", "sender: ", "recipient: ")


def _preview_title(preview: str, max_length: int) -> str:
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


_DAEMON_START_FAILURE_COOLDOWN_SECONDS = 60.0
_DAEMON_START_CONCURRENT_GRACE_SECONDS = 1.0


@dataclass
class _ResumeProgress:
    phase: str = "connect"
    unarchived: bool = False


def _remaining_timeout(deadline: float, step: str) -> float:
    remaining = deadline - monotonic()
    if remaining <= 0:
        raise TimeoutError(step)
    return remaining


def _is_thread_not_loaded_error(exc: RpcRejectedError, thread_id: str) -> bool:
    return exc.code == -32600 and str(exc) == f"thread not loaded: {thread_id}"


_CODEX_SESSION_MISSING_MESSAGE = (
    "Codex 会话已不存在（未产生对话的会话不会持久化，重启后会自动清除且无法恢复），请解绑或添加会话"
)


class CodexDriver:
    runtime: AgentRuntime = "codex"

    def __init__(
        self,
        command: list[str],
        timeout: float,
        *,
        permission: CodexPermission = "full-access",
        config_provider: Callable[[], CodexRuntimeConfig] | None = None,
        persistent: bool = False,
        persistent_rpc_factory: Callable[..., PersistentProxyRpc] = PersistentProxyRpc,
        daemon_starter: Callable[[CodexRuntimeConfig], bool] = start_codex_daemon,
        on_activity_change: Callable[[str], None] | None = None,
        session_name_max_length: int = DEFAULT_SESSION_NAME_MAX_LENGTH,
    ) -> None:
        self.command = command
        self.timeout = timeout
        self.permission = permission
        self._config_provider = config_provider
        self._persistent = persistent
        self._persistent_rpc_factory = persistent_rpc_factory
        self._daemon_starter = daemon_starter
        self._on_activity_change = on_activity_change
        self._session_name_max_length = session_name_max_length
        self._on_notification: Callable[[str, dict[str, Any]], None] | None = None
        self._persistent_lock = Lock()
        self._persistent_client: PersistentProxyRpc | None = None
        self._has_connected_once = False
        self._on_reconnect: Callable[[], None] | None = None
        self._persistent_command: tuple[str, ...] | None = None
        self._subscribed_threads: set[str] = set()
        self._daemon_start_lock = Lock()
        self._daemon_start_cooldown_until: dict[tuple[tuple[str, ...], str], float] = {}
        self._daemon_started_at: dict[tuple[tuple[str, ...], str], float] = {}

    def set_reconnect_callback(self, callback: Callable[[], None] | None) -> None:
        with self._persistent_lock:
            self._on_reconnect = callback
            client = self._persistent_client
            if client is not None and hasattr(client, "set_disconnect_callback"):
                client.set_disconnect_callback(callback)

    def set_activity_callback(self, callback: Callable[[str], None] | None) -> None:
        self._on_activity_change = callback
        with self._persistent_lock:
            client = self._persistent_client
        if client is not None:
            client.set_activity_callback(callback)

    def set_notification_callback(
        self, callback: Callable[[str, dict[str, Any]], None] | None
    ) -> None:
        with self._persistent_lock:
            self._on_notification = callback
            if self._persistent_client is not None:
                self._persistent_client.set_notification_callback(callback)

    def _active_config(self) -> CodexRuntimeConfig:
        if self._config_provider is not None:
            return self._config_provider()
        return CodexRuntimeConfig(
            command=tuple(self.command),
            timeout=self.timeout,
            permission=self.permission,
        )

    def _try_start_daemon(
        self, config: CodexRuntimeConfig, *, deadline: float | None = None
    ) -> bool:
        if tuple(config.command[1:]) != ("app-server", "proxy"):
            return False
        key = (tuple(config.command), config.https_proxy)
        failed_at = monotonic()
        with self._daemon_start_lock:
            if deadline is not None:
                _remaining_timeout(deadline, "daemon_start")
            started_at = self._daemon_started_at.get(key)
            if (
                started_at is not None
                and started_at > failed_at - _DAEMON_START_CONCURRENT_GRACE_SECONDS
            ):
                return True
            cooldown_until = self._daemon_start_cooldown_until.get(key)
            if cooldown_until is not None and monotonic() < cooldown_until:
                return False
            if deadline is not None and self._daemon_starter is start_codex_daemon:
                started = start_codex_daemon(
                    config, timeout=_remaining_timeout(deadline, "daemon_start")
                )
            else:
                started = self._daemon_starter(config)
            if started:
                self._daemon_started_at[key] = monotonic()
                self._daemon_start_cooldown_until.pop(key, None)
                return True
            self._daemon_start_cooldown_until[key] = (
                monotonic() + _DAEMON_START_FAILURE_COOLDOWN_SECONDS
            )
            return False

    def _ensure_persistent(
        self, config: CodexRuntimeConfig, *, deadline: float | None = None
    ) -> PersistentProxyRpc:
        desired_command = tuple(config.command)
        stale: PersistentProxyRpc | None = None
        with self._persistent_lock:
            current = self._persistent_client
            if (
                current is not None
                and current.is_alive
                and self._persistent_command == desired_command
            ):
                if deadline is None:
                    current.timeout = config.timeout
                return current
            if current is not None:
                stale = current
                self._persistent_client = None
                self._persistent_command = None
        if stale is not None:
            stale.close()
        with self._persistent_lock:
            current = self._persistent_client
            if (
                current is not None
                and current.is_alive
                and self._persistent_command == desired_command
            ):
                if deadline is None:
                    current.timeout = config.timeout
                return current
            env = https_proxy_overrides(config.https_proxy)
            client_kwargs: dict[str, Any] = {"on_activity_change": self._on_activity_change}
            if env:
                client_kwargs["env"] = env
            client: PersistentProxyRpc | None = None
            for attempt in range(2):
                candidate = self._persistent_rpc_factory(
                    desired_command,
                    config.timeout,
                    **client_kwargs,
                )
                if self._on_notification is not None:
                    candidate.set_notification_callback(self._on_notification)
                if hasattr(candidate, "set_disconnect_callback"):
                    candidate.set_disconnect_callback(self._on_reconnect)
                try:
                    if deadline is not None:
                        candidate.start(timeout=_remaining_timeout(deadline, "initialize"))
                    else:
                        candidate.start()
                    client = candidate
                    break
                except CodexDaemonNotRunningError:
                    if attempt == 0 and self._try_start_daemon(config, deadline=deadline):
                        continue
                    raise
            assert client is not None
            self._persistent_client = client
            self._persistent_command = desired_command
            self._subscribed_threads.clear()
            callback = self._on_reconnect if self._has_connected_once else None
            self._has_connected_once = True
        if callback is not None:
            try:
                callback()
            except Exception:
                logger.exception("Codex reconnect callback failed")
        return client

    @contextmanager
    def _rpc(
        self, config: CodexRuntimeConfig | None = None, *, deadline: float | None = None
    ) -> Iterator[CodexRpc]:
        active = config if config is not None else self._active_config()
        if not self._persistent:
            env = https_proxy_overrides(active.https_proxy)
            rpc_kwargs: dict[str, Any] = {"env": env} if env else {}
            for attempt in range(2):
                timeout = (
                    _remaining_timeout(deadline, "connect")
                    if deadline is not None
                    else active.timeout
                )
                context = ProxyRpc(list(active.command), timeout, **rpc_kwargs)
                try:
                    entered = context.__enter__()
                except CodexDaemonNotRunningError:
                    if attempt == 0 and self._try_start_daemon(active, deadline=deadline):
                        continue
                    raise
                try:
                    yield entered
                except BaseException as exc:
                    context.__exit__(type(exc), exc, exc.__traceback__)
                    raise
                else:
                    context.__exit__(None, None, None)
                return
            return
        yield self._ensure_persistent(active, deadline=deadline)

    def external_queue(self, session_id: str) -> ExternalQueueSupport | None:
        del session_id
        return self

    def close(self) -> None:
        with self._persistent_lock:
            client = self._persistent_client
            self._persistent_client = None
            self._persistent_command = None
            self._subscribed_threads.clear()
        if client is not None:
            client.close()

    def _mark_subscribed(self, thread_id: str) -> None:
        with self._persistent_lock:
            self._subscribed_threads.add(thread_id)

    def _clear_subscribed(self, thread_id: str) -> None:
        with self._persistent_lock:
            self._subscribed_threads.discard(thread_id)

    def _is_subscribed(self, thread_id: str) -> bool:
        with self._persistent_lock:
            return thread_id in self._subscribed_threads

    def _ensure_subscribed(
        self,
        rpc: CodexRpc,
        thread_id: str,
        session: SessionInfo,
        *,
        resume_unloaded: bool,
    ) -> SessionInfo:
        if not self._persistent or session.id != thread_id:
            return session
        if session.archived or session.status == "error":
            self._clear_subscribed(thread_id)
            return session
        if session.usable:
            if self._is_subscribed(thread_id):
                return session
            try:
                resumed = rpc.call("thread/resume", {"threadId": thread_id, "excludeTurns": True})
            except RpcRejectedError:
                logger.warning(
                    "Codex rejected subscription thread/resume for loaded session=%s",
                    thread_id,
                )
                return session
            updated = self._session_from_resume(resumed)
            self._mark_subscribed(thread_id)
            return updated if updated is not None and updated.id == thread_id else session
        if not resume_unloaded:
            self._clear_subscribed(thread_id)
            return session
        if self._has_thread_history(rpc, thread_id, archived=True):
            self._clear_subscribed(thread_id)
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
            self._clear_subscribed(thread_id)
            return session
        updated = self._session_from_resume(resumed)
        if updated is not None and updated.id == thread_id and updated.usable:
            self._mark_subscribed(thread_id)
            return updated
        self._clear_subscribed(thread_id)
        return session

    def _session_from_resume(self, result: dict[str, Any]) -> SessionInfo | None:
        thread = result.get("thread")
        if not isinstance(thread, dict):
            return None
        info = self._session(thread)
        if info.reasoning_effort is None:
            raw_effort = result.get("reasoningEffort")
            if isinstance(raw_effort, str) and raw_effort.strip():
                info = replace(info, reasoning_effort=raw_effort.strip())
        return info

    def _session(self, thread: Any, *, archived: bool = False) -> SessionInfo:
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
            name = _preview_title(preview, self._session_name_max_length)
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

    def list_sessions(
        self, working_path: str | None = None, *, runtime: AgentRuntime | None = None
    ) -> list[SessionInfo]:
        del runtime
        result: dict[str, SessionInfo] = {}
        with self._rpc() as rpc:
            for archived in (False, True):
                for info in self._session_history(rpc, working_path, archived=archived):
                    result.setdefault(info.id, info)
            loaded: set[str] = set()
            cursor = None
            seen = set()
            while True:
                page = rpc.call("thread/loaded/list", {"cursor": cursor, "limit": 100})
                ids = page.get("data")
                if not isinstance(ids, list) or any(not isinstance(sid, str) for sid in ids):
                    raise RpcDisconnectedError("Invalid loaded Codex session list")
                loaded.update(ids)
                cursor = page.get("nextCursor")
                if cursor is None:
                    break
                if not isinstance(cursor, str) or not cursor or cursor in seen:
                    raise RpcDisconnectedError("Invalid loaded Codex pagination cursor")
                seen.add(cursor)
            for sid, info in tuple(result.items()):
                if sid not in loaded:
                    result[sid] = replace(info, status="unavailable")
            for sid in sorted(loaded):
                row = rpc.call("thread/read", {"threadId": sid, "includeTurns": False})
                info = self._session(row.get("thread"))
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
                result[sid] = (
                    replace(info, archived=result[sid].archived) if sid in result else info
                )
        return list(result.values())

    @staticmethod
    def _model_matches(requested: str, session: SessionInfo) -> bool:
        if session.model is None:
            return False
        return requested in {session.model, f"{session.provider}/{session.model}"}

    def create_session(
        self,
        working_path: str,
        model: str,
        *,
        runtime: AgentRuntime | None = None,
        reasoning_effort: str | None = None,
    ) -> SessionInfo:
        del runtime
        session_id: str | None = None
        attempted = False
        try:
            config = self._active_config()
            approval_policy, sandbox = _CODEX_PERMISSION_POLICIES[config.permission]
            with self._rpc(config) as rpc:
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
                info = self._session(thread)
                if info.reasoning_effort is None:
                    raw_effort = result.get("reasoningEffort")
                    if isinstance(raw_effort, str) and raw_effort.strip():
                        info = replace(info, reasoning_effort=raw_effort.strip())
                info = replace(info, id=str(UUID(info.id)))
                if info.cwd is None:
                    raise RpcDisconnectedError("Created Codex session has no working directory")
                if normalize_workspace_identity(info.cwd) != normalize_workspace_identity(
                    working_path
                ):
                    raise RpcDisconnectedError("Created Codex session directory does not match")
                if not self._model_matches(model, info):
                    raise RpcDisconnectedError("Created Codex session model does not match")
                if reasoning_effort is not None and info.reasoning_effort != reasoning_effort:
                    raise RpcDisconnectedError(
                        "Created Codex session reasoning effort does not match"
                    )
                if self._persistent:
                    self._mark_subscribed(info.id)
                return info
        except (SessionCreationRejectedError, SessionCreationUnknownError):
            raise
        except (ProxyConfigurationError, FileNotFoundError, PermissionError) as exc:
            raise SessionCreationRejectedError(
                "Codex 共享 daemon 启动配置不可用", code="codex_daemon_unavailable"
            ) from exc
        except (
            ConnectionError,
            TimeoutError,
            RpcDisconnectedError,
            ConnectionClosed,
            OSError,
        ) as exc:
            if not attempted:
                raise SessionCreationRejectedError(
                    "Codex 共享 daemon 不可用", code="codex_daemon_unavailable"
                ) from exc
            raise SessionCreationUnknownError(
                "Codex 会话创建结果待确认，请先查询会话，不要重复创建", session_id=session_id
            ) from exc
        except Exception as exc:
            if not attempted:
                raise SessionCreationRejectedError(
                    "Codex 共享 daemon 不可用", code="codex_daemon_unavailable"
                ) from exc
            raise SessionCreationUnknownError(
                "Codex 会话创建结果待确认，请先查询会话，不要重复创建", session_id=session_id
            ) from exc

    def rename_session(self, session_id: str, name: str) -> SessionInfo:
        normalized = normalize_session_name(name, self._session_name_max_length)
        try:
            with self._rpc() as rpc:
                if self._has_thread_history(rpc, session_id, archived=True):
                    raise SessionRenameRejectedError("会话已归档，无法修改名称")
                try:
                    rpc.call("thread/name/set", {"threadId": session_id, "name": normalized})
                    info = self._read_thread_summary(rpc, session_id)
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

    def close_session(self, thread_id: str) -> ClosedSession:
        try:
            with self._rpc() as rpc:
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
                    return self._handle_close_rejection(rpc, thread_id, exc)
                closed = self._confirm_closed(rpc, thread_id)
                self._clear_subscribed(thread_id)
                return closed
        except (SessionCloseRejectedError, SessionCloseUnknownError):
            raise
        except (ProxyConfigurationError, FileNotFoundError, PermissionError) as exc:
            raise SessionCloseRejectedError(
                "Codex 共享 daemon 启动配置不可用",
                session_id=thread_id,
                code="codex_daemon_unavailable",
            ) from exc
        except (
            ConnectionError,
            TimeoutError,
            RpcDisconnectedError,
            ConnectionClosed,
            OSError,
        ) as exc:
            raise SessionCloseUnknownError(
                "Codex 会话关闭结果待确认，请先查询原会话，不要重复关闭",
                session_id=thread_id,
            ) from exc
        except Exception as exc:
            raise SessionCloseUnknownError(
                "Codex 会话关闭结果待确认，请先查询原会话，不要重复关闭",
                session_id=thread_id,
            ) from exc

    def _handle_close_rejection(
        self, rpc: CodexRpc, thread_id: str, exc: RpcRejectedError
    ) -> ClosedSession:
        try:
            loaded = self._has_loaded_thread(rpc, thread_id)
            unarchived = self._has_thread_history(rpc, thread_id, archived=False)
            archived = self._has_thread_history(rpc, thread_id, archived=True)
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
        if not unarchived and not archived and "no rollout found" in str(exc).lower():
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

    def _confirm_closed(self, rpc: CodexRpc, thread_id: str) -> ClosedSession:
        try:
            archived = self._has_thread_history(rpc, thread_id, archived=True)
            loaded = self._has_loaded_thread(rpc, thread_id)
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

    def _iter_loaded_pages(self, rpc: CodexRpc) -> Iterator[list[str]]:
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

    def _has_loaded_thread(self, rpc: CodexRpc, thread_id: str) -> bool:
        return any(
            any(same_session_id(value, thread_id) for value in ids)
            for ids in self._iter_loaded_pages(rpc)
        )

    def _has_thread_history(
        self,
        rpc: CodexRpc,
        thread_id: str,
        *,
        archived: bool,
        working_path: str | None = None,
        deadline: float | None = None,
    ) -> bool:
        return any(
            same_session_id(info.id, thread_id)
            for info in self._session_history(
                rpc, working_path, archived=archived, deadline=deadline
            )
        )

    def _session_history(
        self,
        rpc: CodexRpc,
        working_path: str | None,
        *,
        archived: bool,
        deadline: float | None = None,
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
                    timeout=_remaining_timeout(deadline, "thread/list"),
                )
                if deadline is not None
                else rpc.call("thread/list", list_params)
            )
            data = page.get("data")
            if not isinstance(data, list):
                raise RpcDisconnectedError("Missing Codex session list")
            for row in data:
                yield self._session(row, archived=archived)
            cursor = page.get("nextCursor")
            if cursor is None:
                return
            if not isinstance(cursor, str) or not cursor or cursor in seen:
                raise RpcDisconnectedError("Invalid Codex pagination cursor")
            seen.add(cursor)

    def find_session(
        self, thread_id: str, *, runtime: AgentRuntime | None = None
    ) -> SessionInfo | None:
        del runtime
        with self._rpc() as rpc:
            loaded = self._has_loaded_thread(rpc, thread_id)
            matches = [
                info
                for archived in (False, True)
                for info in self._session_history(rpc, None, archived=archived)
                if same_session_id(info.id, thread_id)
            ]
            if len(matches) > 1 or (loaded and matches and matches[0].archived):
                raise RpcDisconnectedError("Ambiguous Codex session state")
            if loaded:
                info = self._read_thread_summary(rpc, thread_id)
                if not same_session_id(info.id, thread_id):
                    raise RpcDisconnectedError("Codex session identity mismatch")
                return replace(info, id=thread_id)
            if matches:
                return replace(matches[0], id=thread_id, status="unavailable")
            return None

    def connected_sessions(self, session_ids: frozenset[str]) -> list[SessionInfo]:
        if not session_ids:
            return []
        result = []
        with self._rpc() as rpc:
            loaded: set[str] = set()
            for ids in self._iter_loaded_pages(rpc):
                loaded.update(session_ids.intersection(ids))
                if loaded == session_ids:
                    break
            for session_id in sorted(loaded):
                info = self._read_thread_summary(rpc, session_id)
                if info.id != session_id:
                    raise RpcDisconnectedError("Loaded Codex session identity mismatch")
                result.append(info)
        return result

    def _read_thread_summary(
        self, rpc: CodexRpc, thread_id: str, *, timeout: float | None = None
    ) -> SessionInfo:
        params = {"threadId": thread_id, "includeTurns": False}
        result = (
            rpc.call("thread/read", params, timeout=timeout)
            if timeout is not None
            else rpc.call("thread/read", params)
        )
        return self._session(result.get("thread"))

    def ensure_stream_ready(
        self, session_id: str, *, backfill_turns: int = 3
    ) -> list[dict[str, Any]]:
        with self._persistent_lock:
            rpc = self._persistent_client
            if rpc is None or not rpc.is_alive:
                return []
            subscribed = session_id in self._subscribed_threads
        if not subscribed:
            summary = self._read_thread_summary(rpc, session_id)
            if summary.id != session_id:
                raise RpcDisconnectedError("Codex session identity mismatch")
            self._ensure_subscribed(rpc, session_id, summary, resume_unloaded=False)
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

    def inspect(
        self,
        thread_id: str,
        *,
        check_archived: bool = False,
        runtime: AgentRuntime | None = None,
    ) -> SessionInfo:
        del runtime
        with self._rpc() as rpc:
            try:
                info = self._read_thread_summary(rpc, thread_id)
            except RpcRejectedError as exc:
                if _is_thread_not_loaded_error(exc, thread_id):
                    raise SessionNotFoundError(_CODEX_SESSION_MISSING_MESSAGE) from exc
                raise
            if not check_archived or info.id != thread_id:
                return self._ensure_subscribed(rpc, thread_id, info, resume_unloaded=False)
            working_path = normalize_workspace_path(info.cwd) if info.cwd is not None else None
            archived = self._has_thread_history(
                rpc, thread_id, archived=True, working_path=working_path
            )
            return replace(info, archived=archived)

    def inspect_sessions(
        self,
        thread_ids: Sequence[str],
        *,
        cancelled: Callable[[], bool] | None = None,
        include_offline: bool = True,
    ) -> dict[str, SessionInfo | Exception]:
        del include_offline
        unique_ids = list(dict.fromkeys(thread_ids))
        if not unique_ids or (cancelled is not None and cancelled()):
            return {}
        results: dict[str, SessionInfo | Exception] = {}
        with self._rpc() as rpc:
            for index, thread_id in enumerate(unique_ids):
                if cancelled is not None and cancelled():
                    return results
                try:
                    summary = self._read_thread_summary(rpc, thread_id)
                    results[thread_id] = self._ensure_subscribed(
                        rpc, thread_id, summary, resume_unloaded=True
                    )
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
                        SessionNotFoundError(_CODEX_SESSION_MISSING_MESSAGE)
                        if _is_thread_not_loaded_error(exc, thread_id)
                        else exc
                    )
                except Exception as exc:
                    results[thread_id] = exc
        return results

    def model_catalog(self, thread_id: str) -> SessionModelCatalog:
        try:
            with self._rpc() as rpc:
                session = self._model_session(rpc, thread_id)
                return public_catalog(session, read_models(rpc, session.provider))
        except (SessionModelRejectedError, SessionUnavailableError):
            raise
        except Exception as exc:
            raise SessionUnavailableError(
                "无法读取会话模型", code="session_model_unavailable"
            ) from exc

    def list_models(self, *, runtime: AgentRuntime | None = None) -> list[SessionModelOption]:
        del runtime
        try:
            with self._rpc() as rpc:
                return public_options(read_models(rpc))
        except (ProxyConfigurationError, FileNotFoundError, PermissionError) as exc:
            raise SessionModelCliUnavailableError(self.runtime) from exc
        except Exception as exc:
            raise SessionUnavailableError(
                "无法读取新会话模型", code="session_model_unavailable"
            ) from exc

    def _model_session(self, rpc: CodexRpc, thread_id: str) -> SessionInfo:
        try:
            return self._target_session(rpc, thread_id)
        except QueueRejectedError as exc:
            raise SessionModelRejectedError(
                "会话当前不可用", code="session_model_target_unavailable"
            ) from exc

    def update_model(self, thread_id: str, request: UpdateSessionModel) -> SessionModelCatalog:
        attempted = False
        try:
            with self._rpc() as rpc:
                if request.session_id != thread_id:
                    raise SessionModelRejectedError(
                        "成员会话已变化", code="session_binding_changed"
                    )
                session = self._model_session(rpc, thread_id)
                models = read_models(rpc, session.provider)
                selected = next((model for model in models if model.model == request.model), None)
                if selected is None:
                    raise SessionModelRejectedError(
                        "模型已不可用，请刷新列表", code="session_model_not_available"
                    )
                efforts = {
                    option.reasoning_effort for option in selected.supported_reasoning_efforts
                }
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
                confirmed = self._target_session(rpc, thread_id)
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

    def interrupt(self, thread_id: str) -> MemberInterruptResult:
        try:
            with self._rpc() as rpc:
                try:
                    session = self._target_session(rpc, thread_id)
                except QueueRejectedError as exc:
                    raise SessionInterruptRejectedError(
                        "目标会话当前不可用", code="session_unavailable"
                    ) from exc
                if session.status == "idle":
                    return MemberInterruptResult(status="not_running")
                turn_id = self._active_turn(rpc, thread_id)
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
                return self._confirm_interrupt(rpc, thread_id, turn_id)
        except (SessionInterruptRejectedError, SessionUnavailableError):
            raise
        except Exception as exc:
            raise SessionUnavailableError(
                "无法读取 Codex 会话", code="session_metadata_unavailable"
            ) from exc

    def _resume_unarchive(
        self,
        rpc: CodexRpc,
        thread_id: str,
        *,
        progress: _ResumeProgress,
        deadline: float,
    ) -> SessionInfo:
        self._clear_subscribed(thread_id)
        try:
            result = rpc.call(
                "thread/unarchive",
                {"threadId": thread_id},
                timeout=_remaining_timeout(deadline, "thread/unarchive"),
            )
        except RpcRejectedError as exc:
            if exc.code == -32601:
                raise SessionResumeRejectedError(
                    "当前 Codex 版本不支持取消归档会话",
                    code="session_resume_unarchive_unsupported",
                    outcome="rejected",
                    phase="thread_unarchive",
                    session_id=thread_id,
                    runtime=self.runtime,
                ) from exc
            raise SessionResumeRejectedError(
                "Codex 拒绝取消归档该会话",
                code="session_resume_rejected",
                outcome="rejected",
                phase="thread_unarchive",
                session_id=thread_id,
                runtime=self.runtime,
            ) from exc
        progress.unarchived = True
        progress.phase = "session_state_check"
        raw_thread = result.get("thread")
        if isinstance(raw_thread, dict):
            info = self._session(raw_thread)
        else:
            info = self._read_thread_summary(
                rpc, thread_id, timeout=_remaining_timeout(deadline, "thread/read")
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
                runtime=self.runtime,
            )
        if info.status == "error":
            self._clear_subscribed(thread_id)
            raise SessionResumeRejectedError(
                "会话已取消归档，但当前状态异常，无法恢复",
                code="session_error",
                outcome="partial",
                phase="session_state_check",
                session_id=thread_id,
                unarchived=True,
                recovery="refresh_session",
                runtime=self.runtime,
            )
        return info

    def _resume_load(
        self,
        rpc: CodexRpc,
        thread_id: str,
        *,
        progress: _ResumeProgress,
        deadline: float,
    ) -> SessionInfo:
        unarchived = progress.unarchived
        try:
            resumed = rpc.call(
                "thread/resume",
                {"threadId": thread_id, "excludeTurns": True},
                timeout=_remaining_timeout(deadline, "thread/resume"),
            )
        except RpcRejectedError as exc:
            self._clear_subscribed(thread_id)
            raise SessionResumeRejectedError(
                "会话已取消归档，但 Codex 拒绝加载该会话" if unarchived else "Codex 拒绝恢复该会话",
                code="session_resume_rejected",
                outcome="partial" if unarchived else "rejected",
                phase="thread_resume",
                session_id=thread_id,
                recovery="refresh_session" if unarchived else None,
                unarchived=unarchived,
                runtime=self.runtime,
            ) from exc
        updated = self._session_from_resume(resumed)
        if updated is None:
            raise RpcDisconnectedError("Missing thread in resume response")
        if not same_session_id(updated.id, thread_id):
            self._clear_subscribed(thread_id)
            raise SessionUnavailableError(
                "无法核验会话身份",
                code="session_identity_mismatch",
                outcome="partial" if unarchived else None,
                phase="thread_resume",
                session_id=thread_id,
                unarchived=unarchived,
                recovery="refresh_session" if unarchived else None,
                runtime=self.runtime,
            )
        if updated.status == "error":
            self._clear_subscribed(thread_id)
            raise SessionResumeRejectedError(
                "会话已取消归档，但当前状态异常，无法恢复"
                if unarchived
                else "会话状态异常，无法恢复",
                code="session_error",
                outcome="partial" if unarchived else "rejected",
                phase="thread_resume",
                session_id=thread_id,
                recovery="refresh_session" if unarchived else None,
                unarchived=unarchived,
                runtime=self.runtime,
            )
        if updated.status not in {"idle", "active"}:
            self._clear_subscribed(thread_id)
            raise SessionResumeRejectedError(
                "会话已取消归档，但 Codex 拒绝加载该会话" if unarchived else "Codex 拒绝恢复该会话",
                code="session_resume_rejected",
                outcome="partial" if unarchived else "rejected",
                phase="thread_resume",
                session_id=thread_id,
                recovery="refresh_session" if unarchived else None,
                unarchived=unarchived,
                runtime=self.runtime,
            )
        if self._persistent:
            self._mark_subscribed(thread_id)
        return replace(updated, id=thread_id)

    def _unarchive_and_load(
        self,
        rpc: CodexRpc,
        thread_id: str,
        *,
        progress: _ResumeProgress,
        deadline: float,
    ) -> SessionInfo:
        progress.phase = "thread_unarchive"
        unarchived_info = self._resume_unarchive(
            rpc, thread_id, progress=progress, deadline=deadline
        )
        if unarchived_info.status in {"idle", "active"} and not self._persistent:
            return replace(unarchived_info, id=thread_id)
        progress.phase = "thread_resume"
        return self._resume_load(rpc, thread_id, progress=progress, deadline=deadline)

    def resume_session(self, thread_id: str, *, cwd: str | None = None) -> SessionInfo:
        del cwd
        active = self._active_config()
        deadline = monotonic() + codex_resume_timeout(active.timeout)
        progress = _ResumeProgress()
        try:
            with self._rpc(active, deadline=deadline) as rpc:
                progress.phase = "thread_read"
                try:
                    info = self._read_thread_summary(
                        rpc, thread_id, timeout=_remaining_timeout(deadline, "thread/read")
                    )
                except RpcRejectedError as exc:
                    progress.phase = "thread_history"
                    if self._has_thread_history(rpc, thread_id, archived=True, deadline=deadline):
                        return self._unarchive_and_load(
                            rpc, thread_id, progress=progress, deadline=deadline
                        )
                    if not self._has_thread_history(
                        rpc, thread_id, archived=False, deadline=deadline
                    ):
                        raise SessionResumeRejectedError(
                            _CODEX_SESSION_MISSING_MESSAGE,
                            code="session_not_found",
                            phase="thread_history",
                            session_id=thread_id,
                            runtime=self.runtime,
                        ) from exc
                    raise SessionResumeRejectedError(
                        "Codex 拒绝恢复该会话",
                        code="session_resume_rejected",
                        phase="thread_read",
                        session_id=thread_id,
                        runtime=self.runtime,
                    ) from exc
                if not same_session_id(info.id, thread_id):
                    raise SessionUnavailableError(
                        "无法核验会话身份",
                        code="session_identity_mismatch",
                        phase="thread_read",
                        session_id=thread_id,
                        runtime=self.runtime,
                    )
                if info.status == "error":
                    self._clear_subscribed(thread_id)
                    raise SessionResumeRejectedError(
                        "会话状态异常，无法恢复",
                        code="session_error",
                        phase="session_state_check",
                        session_id=thread_id,
                        runtime=self.runtime,
                    )
                if info.status in {"idle", "active"}:
                    if not self._persistent or self._is_subscribed(thread_id):
                        return replace(info, id=thread_id)
                    progress.phase = "thread_resume"
                    try:
                        return self._resume_load(
                            rpc, thread_id, progress=progress, deadline=deadline
                        )
                    except SessionResumeRejectedError as exc:
                        if exc.code == "session_resume_rejected":
                            progress.phase = "thread_history"
                            if self._has_thread_history(
                                rpc, thread_id, archived=True, deadline=deadline
                            ):
                                return self._unarchive_and_load(
                                    rpc, thread_id, progress=progress, deadline=deadline
                                )
                        raise
                progress.phase = "thread_history"
                if self._has_thread_history(rpc, thread_id, archived=True, deadline=deadline):
                    return self._unarchive_and_load(
                        rpc, thread_id, progress=progress, deadline=deadline
                    )
                progress.phase = "thread_resume"
                return self._resume_load(rpc, thread_id, progress=progress, deadline=deadline)
        except (SessionResumeRejectedError, SessionUnavailableError):
            self._clear_subscribed(thread_id)
            raise
        except (ProxyConfigurationError, FileNotFoundError, PermissionError) as exc:
            self._clear_subscribed(thread_id)
            if progress.unarchived:
                raise SessionUnavailableError(
                    "会话已取消归档，但结果待确认，请先刷新核查",
                    code="session_resume_unknown",
                    outcome="unknown",
                    phase=progress.phase,
                    session_id=thread_id,
                    unarchived=True,
                    recovery="refresh_session",
                    runtime=self.runtime,
                ) from exc
            raise SessionUnavailableError(
                "Codex 共享 daemon 启动配置不可用",
                code="codex_daemon_unavailable",
                phase=progress.phase,
                session_id=thread_id,
                runtime=self.runtime,
            ) from exc
        except CodexDaemonNotRunningError as exc:
            self._clear_subscribed(thread_id)
            if progress.unarchived:
                raise SessionUnavailableError(
                    "会话已取消归档，但与 Codex 共享 daemon 连接中断，请先刷新核查",
                    code="session_resume_unknown",
                    outcome="unknown",
                    phase=progress.phase,
                    session_id=thread_id,
                    unarchived=True,
                    recovery="refresh_session",
                    runtime=self.runtime,
                ) from exc
            raise SessionUnavailableError(
                "Codex 共享 daemon 不可用",
                code="codex_daemon_unavailable",
                phase=progress.phase,
                session_id=thread_id,
                runtime=self.runtime,
            ) from exc
        except Exception as exc:
            self._clear_subscribed(thread_id)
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
                runtime=self.runtime,
            ) from exc

    def _confirm_interrupt(
        self, rpc: CodexRpc, thread_id: str, turn_id: str
    ) -> MemberInterruptResult:
        deadline = monotonic() + min(self.timeout, 5)
        while (remaining := deadline - monotonic()) > 0:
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
                    (
                        turn
                        for turn in turns
                        if isinstance(turn, dict) and turn.get("id") == turn_id
                    ),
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
            sleep(min(0.1, max(0, deadline - monotonic())))
        raise SessionUnavailableError(
            "无法确认目标轮次已打断，请检查会话状态", code="session_interrupt_unknown"
        )

    def discover_skills(self, workspace_path: str, *, force_reload: bool = False) -> SkillDiscovery:
        with self._rpc() as rpc:
            payload = rpc.call(
                "skills/list", {"cwds": [workspace_path], "forceReload": force_reload}
            )
            return decode_skills(payload, workspace_path)

    def list_skills(
        self,
        workspace_path: str,
        *,
        force_reload: bool = False,
        runtime: object = None,
    ) -> SkillCatalog:
        del runtime
        return self.discover_skills(workspace_path, force_reload=force_reload).public_catalog()

    def resolve_skill(self, workspace_path: str, skill_id: str) -> SkillBinding:
        discovery = self.discover_skills(workspace_path, force_reload=True)
        for binding in discovery.bindings:
            if binding.option.id == skill_id and binding.option.enabled:
                return binding
        raise RpcDisconnectedError("Selected skill is unavailable")

    def list_mcp_servers(self, thread_id: str) -> McpCatalog:
        with self._rpc() as rpc:
            return self._mcp_catalog(rpc, thread_id)

    @staticmethod
    def _mcp_catalog(
        rpc: CodexRpc,
        thread_id: str,
        required_ids: frozenset[str] = frozenset(),
        server_name: str | None = None,
    ) -> McpCatalog:
        servers = []
        cursor: str | None = None
        seen_cursors: set[str] = set()
        seen_servers: set[str] = set()
        while True:
            page = McpPage.model_validate(
                rpc.call(
                    "mcpServerStatus/list",
                    {
                        "threadId": thread_id,
                        "cursor": cursor,
                        "limit": 100,
                        "detail": "toolsAndAuthOnly",
                        "serverName": server_name,
                    },
                )
            )
            for server in page.data:
                if server_name is not None and server.name != server_name:
                    raise RpcDisconnectedError("MCP server does not match the requested name")
                if server.name in seen_servers:
                    raise RpcDisconnectedError("Duplicate MCP server identity")
                seen_servers.add(server.name)
                option = server_option(server)
                if option.id in required_ids and not option.available:
                    if (
                        server.runtime_status in {"disabled", "authenticationRequired"}
                        or server.auth_status == "notLoggedIn"
                    ):
                        raise QueueRejectedError("选中的 MCP 服务器已禁用或需要认证")
                    raise SubmissionDeferredError("选中的 MCP 服务器暂时未就绪，稍后重试")
                servers.append(option)
            cursor = page.next_cursor
            if cursor is None:
                return McpCatalog(servers=servers)
            if not cursor or cursor in seen_cursors:
                raise RpcDisconnectedError("Invalid MCP pagination cursor")
            seen_cursors.add(cursor)

    def _target_session(self, rpc: CodexRpc, thread_id: str) -> SessionInfo:
        metadata = rpc.call("thread/read", {"threadId": thread_id, "includeTurns": False})
        session = self._session(metadata.get("thread"))
        if session.id != thread_id:
            raise QueueRejectedError("目标 Codex 会话标识与绑定不符")
        session = self._ensure_subscribed(rpc, thread_id, session, resume_unloaded=True)
        if not session.usable:
            raise TargetSessionUnavailableError("目标 Codex 会话暂时未接入或状态异常，稍后重试")
        return session

    def _queue_inputs(
        self, rpc: CodexRpc, thread_id: str, request: QueueRequest
    ) -> list[dict[str, Any]]:
        self._target_session(rpc, thread_id)
        discovery = decode_skills(
            rpc.call("skills/list", {"cwds": [request.workspace_path], "forceReload": True}),
            request.workspace_path,
        )
        required = [
            binding
            for binding in discovery.bindings
            if binding.native_name == "conflua:conflua"
            and binding.option.plugin_id == "conflua@conflua-local"
            and binding.option.enabled
        ]
        if len(required) != 1:
            raise QueueRejectedError("Conflua skill unavailable; run make install for Codex")
        required_skill = required[0]
        inputs: list[dict[str, Any]] = [
            {"type": "text", "text": request.text},
            {
                "type": "skill",
                "name": required_skill.native_name,
                "path": required_skill.native_path,
            },
        ]
        seen = {("skill", required_skill.option.id)}
        skills = {binding.option.id: binding for binding in discovery.bindings}
        mcp_references = {ref.name: ref for ref in request.capabilities if ref.type == "mcp_server"}
        servers = {
            server.id: server
            for name, reference in mcp_references.items()
            for server in self._mcp_catalog(
                rpc, thread_id, frozenset({reference.id}), server_name=name
            ).servers
        }
        for reference in request.capabilities:
            key = (reference.type, reference.id)
            if key in seen:
                continue
            seen.add(key)
            if reference.type == "skill":
                binding = skills.get(reference.id)
                if binding is None or not binding.option.enabled:
                    raise QueueRejectedError("Selected skill is unavailable")
                inputs.append(
                    {"type": "skill", "name": binding.native_name, "path": binding.native_path}
                )
            else:
                server = servers.get(reference.id)
                if server is None or not server.available:
                    raise QueueRejectedError("Selected MCP server is unavailable in this session")
                inputs.append(
                    {"type": "mention", "name": server.name, "path": f"mcp://{server.name}"}
                )
        return inputs

    def enqueue(
        self, thread_id: str, client_message_id: str, request: QueueRequest
    ) -> QueueReceipt:
        with self._rpc() as rpc:
            try:
                inputs = self._queue_inputs(rpc, thread_id, request)
            except Exception as exc:
                raise QueueRejectedError(
                    "Capability validation failed before queue submission"
                ) from exc
            return self._enqueue(rpc, thread_id, client_message_id, inputs)

    @staticmethod
    def _enqueue(
        rpc: CodexRpc, thread_id: str, client_message_id: str, inputs: list[dict[str, Any]]
    ) -> QueueReceipt:
        try:
            result = rpc.call(
                "thread/queue/add",
                {
                    "threadId": thread_id,
                    "clientUserMessageId": client_message_id,
                    "input": inputs,
                },
            )
        except RpcRejectedError as exc:
            if exc.code not in {-32600, -32601, -32602}:
                raise SubmissionUnknownError("Queue acceptance is uncertain", "queue") from exc
            raise QueueRejectedError(str(exc)) from exc
        receipt = result.get("queuedSubmission")
        if (
            not isinstance(receipt, dict)
            or not isinstance(receipt.get("id"), str)
            or not receipt["id"]
            or receipt.get("clientUserMessageId") != client_message_id
        ):
            raise RpcDisconnectedError("Queue receipt does not match this submission")
        return QueueReceipt(
            receipt["id"], {key: value for key, value in receipt.items() if key != "input"}
        )

    @staticmethod
    def _active_turn(rpc: CodexRpc, thread_id: str) -> str | None:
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

    def _steer_fallback(self, rpc: CodexRpc, thread_id: str, expected_turn_id: str) -> bool:
        try:
            session = self._target_session(rpc, thread_id)
            if session.status == "idle":
                return True
            turn_id = self._active_turn(rpc, thread_id)
            return turn_id is not None and turn_id != expected_turn_id
        except Exception:
            return False

    def submit(
        self, thread_id: str, client_message_id: str, request: QueueRequest
    ) -> QueueReceipt | SteerReceipt:
        method: SubmissionMethod | None = None
        try:
            with self._rpc() as rpc:
                inputs = self._queue_inputs(rpc, thread_id, request)
                session = self._target_session(rpc, thread_id)
                turn_id = self._active_turn(rpc, thread_id) if session.status == "active" else None
                note = None
                if turn_id is not None:
                    method = "steer"
                    try:
                        result = rpc.call(
                            "turn/steer",
                            {
                                "threadId": thread_id,
                                "expectedTurnId": turn_id,
                                "clientUserMessageId": client_message_id,
                                "input": inputs,
                            },
                        )
                    except RpcRejectedError as exc:
                        if exc.code == -32601:
                            note = "当前输入通道不支持即时送达，已入队等待接收"
                        elif exc.code in {-32600, -32602}:
                            if not self._steer_fallback(rpc, thread_id, turn_id):
                                raise SubmissionRejectedError(
                                    "Steer request was not accepted", method
                                ) from exc
                            note = "当前轮次已变化，已入队等待接收"
                        else:
                            raise SubmissionUnknownError(
                                "Steer result is uncertain", method
                            ) from exc
                    else:
                        if result.get("turnId") != turn_id:
                            raise RpcDisconnectedError(
                                "Steer response does not match the active turn"
                            )
                        return SteerReceipt(turn_id)
                elif session.status == "active":
                    note = "暂时无法定位当前轮次，已入队等待接收"
                method = "queue"
                return replace(self._enqueue(rpc, thread_id, client_message_id, inputs), note=note)
        except (SubmissionDeferredError, SubmissionRejectedError, SubmissionUnknownError):
            raise
        except TargetSessionUnavailableError as exc:
            if method is None:
                raise SubmissionDeferredError(str(exc)) from exc
            raise SubmissionUnknownError("Codex submission result is uncertain", method) from exc
        except QueueRejectedError as exc:
            raise SubmissionRejectedError(str(exc), method) from exc
        except (ProxyConfigurationError, FileNotFoundError, PermissionError) as exc:
            if method is None:
                raise SubmissionRejectedError("Codex 启动配置无效、文件缺失或没有执行权限") from exc
            raise SubmissionUnknownError("Codex submission result is uncertain", method) from exc
        except (ConnectionError, TimeoutError, RpcDisconnectedError, ConnectionClosed) as exc:
            if method is None:
                raise SubmissionDeferredError("提交前 Codex 通道暂时不可用，稍后重试") from exc
            raise SubmissionUnknownError("Codex submission result is uncertain", method) from exc
        except OSError as exc:
            if method is None:
                raise SubmissionRejectedError("Codex 启动或连接配置不可用，未提交输入") from exc
            raise SubmissionUnknownError("Codex submission result is uncertain", method) from exc
        except RpcRejectedError as exc:
            if method is None and (
                exc.code == -32603
                or (exc.code == -32600 and str(exc) == f"thread not loaded: {thread_id}")
            ):
                raise SubmissionDeferredError("提交前 Codex 服务暂时不可用，稍后重试") from exc
            if method is None:
                raise SubmissionRejectedError(str(exc)) from exc
            raise SubmissionUnknownError("Codex submission result is uncertain", method) from exc
        except Exception as exc:
            if method is None:
                raise SubmissionRejectedError("Validation failed before submission") from exc
            raise SubmissionUnknownError("Codex submission result is uncertain", method) from exc

    def read_queue_page(self, thread_id: str, cursor: str | None = None) -> QueuePage:
        with self._rpc() as rpc:
            rows, next_cursor = self._queue_page(rpc, thread_id, cursor)
        inputs = []
        for entry, row in rows:
            if entry.client_message_id is not None:
                metadata = {key: value for key, value in row.items() if key != "input"}
                inputs.append(
                    QueuedInput(entry.client_message_id, QueueReceipt(entry.id, metadata))
                )
        return QueuePage(tuple(inputs), next_cursor)

    def list_queue_entries(self, thread_id: str) -> list[QueueEntry]:
        entries: list[QueueEntry] = []
        cursor: str | None = None
        seen: set[str] = set()
        with self._rpc() as rpc:
            while True:
                rows, cursor = self._queue_page(rpc, thread_id, cursor)
                entries.extend(entry for entry, _row in rows)
                if cursor is None:
                    return entries
                if cursor in seen:
                    raise RpcDisconnectedError("Repeated Codex queue pagination cursor")
                seen.add(cursor)

    @staticmethod
    def _queue_page(
        rpc: CodexRpc, thread_id: str, cursor: str | None
    ) -> tuple[list[tuple[QueueEntry, dict[str, Any]]], str | None]:
        page = rpc.call(
            "thread/queue/list", {"threadId": thread_id, "cursor": cursor, "limit": 100}
        )
        data = page.get("data")
        if not isinstance(data, list):
            raise RpcDisconnectedError("Missing Codex queue page")
        rows = []
        for row in data:
            if not isinstance(row, dict) or not isinstance(row.get("id"), str) or not row["id"]:
                raise RpcDisconnectedError("Invalid Codex queued input")
            client_id = row.get("clientUserMessageId")
            if client_id is not None and (not isinstance(client_id, str) or not client_id):
                raise RpcDisconnectedError("Invalid Codex queued client identity")
            rows.append((QueueEntry(row["id"], client_id), row))
        next_cursor = page.get("nextCursor")
        if next_cursor is not None and (
            not isinstance(next_cursor, str) or not next_cursor or next_cursor == cursor
        ):
            raise RpcDisconnectedError("Invalid Codex queue pagination cursor")
        return rows, next_cursor

    def delete(self, thread_id: str, queued_submission_id: str) -> bool:
        with self._rpc() as rpc:
            try:
                result = rpc.call(
                    "thread/queue/delete",
                    {"threadId": thread_id, "queuedSubmissionId": queued_submission_id},
                )
            except RpcRejectedError as exc:
                raise QueueRejectedError(str(exc)) from exc
            deleted = result.get("deleted")
            if not isinstance(deleted, bool):
                raise RpcDisconnectedError("Missing Codex queue deletion result")
            return deleted

    def activation_candidate(self, thread_id: str) -> QueueHead | None:
        with self._rpc() as rpc:
            metadata = rpc.call("thread/read", {"threadId": thread_id, "includeTurns": False})
            info = self._session(metadata.get("thread"))
            if info.id != thread_id:
                raise RpcDisconnectedError("Codex session identity mismatch")
            if info.status != "idle":
                return None
            page = rpc.call("thread/queue/list", {"threadId": thread_id, "limit": 1})
            data = page.get("data")
            if not isinstance(data, list):
                raise RpcDisconnectedError("Missing Codex queue list")
            if not data:
                return None
            head = data[0]
            if not isinstance(head, dict) or not isinstance(head.get("id"), str) or not head["id"]:
                raise RpcDisconnectedError("Invalid Codex queue head")
            client_id = head.get("clientUserMessageId")
            return QueueHead(head["id"], client_id if isinstance(client_id, str) else None)

    def activate(self, thread_id: str, queued_submission_id: str) -> str:
        with self._rpc() as rpc:
            try:
                result = rpc.call(
                    "thread/queue/start",
                    {"threadId": thread_id, "queuedSubmissionId": queued_submission_id},
                )
            except RpcRejectedError as exc:
                raise ActivationRejectedError(str(exc)) from exc
            turn = result.get("turn")
            if not isinstance(turn, dict) or not isinstance(turn.get("id"), str) or not turn["id"]:
                raise RpcDisconnectedError("Missing started Codex turn identity")
            return cast(str, turn["id"])

    def read_input_page(self, thread_id: str, cursor: str | None = None) -> InputPage:
        with self._rpc() as rpc:
            try:
                return self._read_input_page(rpc, thread_id, cursor)
            except RpcRejectedError as exc:
                if exc.code == -32601:
                    raise InputHistoryUnavailableError(
                        "Codex input history methods are unsupported"
                    ) from exc
                if exc.code == -32600 and str(exc) == f"thread not loaded: {thread_id}":
                    raise InputHistoryUnavailableError("Codex session is not loaded") from exc
                raise

    @staticmethod
    def _read_input_page(rpc: CodexRpc, thread_id: str, cursor: str | None) -> InputPage:
        source = "items"
        if cursor is not None:
            source, separator, cursor = cursor.partition(":")
            if not separator or source not in {"items", "turns"} or not cursor:
                raise RpcDisconnectedError("Invalid Codex input history cursor")
        params = {"threadId": thread_id, "cursor": cursor, "limit": 100, "sortDirection": "desc"}
        if source == "items":
            try:
                page = rpc.call("thread/items/list", params)
            except RpcRejectedError as exc:
                if exc.code != -32601:
                    raise
                source = "turns"
                params = {**params, "cursor": None}
        if source == "turns":
            page = rpc.call("thread/turns/list", {**params, "itemsView": "full"})
        data = page.get("data")
        if not isinstance(data, list):
            raise RpcDisconnectedError("Missing Codex input history page")
        if source == "turns":
            rows: list[dict[str, Any]] = []
            for turn in data:
                if not isinstance(turn, dict) or not isinstance(turn.get("items"), list):
                    raise RpcDisconnectedError("Invalid Codex history turn")
                rows.extend({"turnId": turn.get("id"), "item": item} for item in turn["items"])
            data = rows
        inputs = []
        for row in data:
            if not isinstance(row, dict) or not isinstance(row.get("item"), dict):
                raise RpcDisconnectedError("Invalid Codex history item")
            item = row["item"]
            if item.get("type") != "userMessage" or not item.get("clientId"):
                continue
            values = (item["clientId"], item.get("id"), row.get("turnId"))
            if any(not isinstance(value, str) or not value for value in values):
                raise RpcDisconnectedError("Incomplete Codex input identity")
            inputs.append(ReceivedInput(*(cast(str, value) for value in values)))
        next_cursor = page.get("nextCursor")
        if next_cursor is not None:
            if not isinstance(next_cursor, str) or not next_cursor:
                raise RpcDisconnectedError("Invalid Codex input history cursor")
            next_cursor = f"{source}:{next_cursor}"
        return InputPage(tuple(inputs), next_cursor)
