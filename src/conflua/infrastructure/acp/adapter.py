from __future__ import annotations

import base64
import hashlib
import logging
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, replace
from pathlib import Path
from threading import Lock
from time import monotonic
from typing import Any
from uuid import UUID

from conflua.application.dto.capabilities import McpCatalog, SkillCatalog, SkillOption
from conflua.application.dto.delivery import DirectReceipt, QueueRequest
from conflua.application.dto.members import ClosedSession, MemberInterruptResult, SessionInfo
from conflua.application.dto.session_models import (
    SessionModelCatalog,
    SessionModelOption,
    UpdateSessionModel,
)
from conflua.application.errors.delivery import (
    SubmissionDeferredError,
    SubmissionRejectedError,
    SubmissionUnknownError,
)
from conflua.application.errors.members import (
    SessionCloseRejectedError,
    SessionCloseUnknownError,
    SessionCreationRejectedError,
    SessionCreationUnknownError,
    SessionInterruptRejectedError,
    SessionModelCliUnavailableError,
    SessionModelRejectedError,
    SessionRenameUnsupportedError,
    SessionResumeRejectedError,
    SessionUnavailableError,
)
from conflua.application.runtimes.ports import SubmissionReceipt
from conflua.domain.rooms.models import AgentRuntime
from conflua.domain.rooms.rules import normalize_workspace_identity, same_session_id
from conflua.infrastructure.acp.dialect import AcpDialect
from conflua.infrastructure.acp.errors import (
    AcpConfigurationError,
    AcpDisconnectedError,
    AcpRejectedError,
)
from conflua.infrastructure.acp.models import (
    AcpCommandOption,
    AcpModelOption,
    AcpSessionSummary,
    parse_session_summary,
)
from conflua.infrastructure.acp.rpc import AcpRpcClient
from conflua.infrastructure.acp.session import ManagedAcpSession
from conflua.infrastructure.runtimes.hosted import build_conflua_mcp_server

logger = logging.getLogger(__name__)

MODEL_CACHE_TTL_SECONDS = 300.0
SUMMARY_CACHE_TTL_SECONDS = 300.0
type _ModelCacheKey = tuple[tuple[str, ...], tuple[tuple[str, str], ...]]


@dataclass(frozen=True)
class AcpLaunchConfig:
    base_command: tuple[str, ...]
    worker_command: tuple[str, ...]
    timeout: float
    acp_mode: str | None = None
    env: Mapping[str, str] | None = None


class AcpRuntimeAdapter:
    """Protocol-generic AgentRuntimeAdapter backed by hosted ACP session workers."""

    def __init__(
        self,
        dialect: AcpDialect,
        *,
        launch_provider: Callable[[], AcpLaunchConfig],
        conflua_url: str | None = None,
        rpc_factory: Callable[..., AcpRpcClient] = AcpRpcClient,
        on_activity_change: Callable[[str], None] | None = None,
        allow_busy_prompt: bool = True,
        prompt_prefix: str = "",
        report_allocated_session_on_rejection: bool = False,
        close_remote_on_shutdown: bool = False,
        model_cache_ttl_seconds: float = MODEL_CACHE_TTL_SECONDS,
        summary_cache_ttl_seconds: float = SUMMARY_CACHE_TTL_SECONDS,
    ) -> None:
        self._dialect = dialect
        self.runtime: AgentRuntime = dialect.runtime
        self._launch_provider = launch_provider
        self._conflua_url = conflua_url.rstrip("/") if conflua_url is not None else None
        self._rpc_factory = rpc_factory
        self._on_activity_change = on_activity_change
        self._allow_busy_prompt = allow_busy_prompt
        self._prompt_prefix = prompt_prefix
        self._report_allocated_session_on_rejection = report_allocated_session_on_rejection
        self._close_remote_on_shutdown = close_remote_on_shutdown
        self._model_cache_ttl_seconds = model_cache_ttl_seconds
        self._summary_cache_ttl_seconds = summary_cache_ttl_seconds
        self._on_terminal_event: Callable[[str, str, dict[str, Any]], None] | None = None

        self._lock = Lock()
        self._summary_lock = Lock()
        self._models_lock = Lock()
        self._summaries_cache: tuple[float, dict[str, AcpSessionSummary]] | None = None
        self._session_locks: dict[str, Lock] = {}
        self._workers: dict[str, ManagedAcpSession] = {}
        self._worker_launch_keys: dict[str, _ModelCacheKey] = {}
        self._known_cwds: dict[str, str] = {}
        self._known_names: dict[str, str] = {}
        self._models_cache: tuple[_ModelCacheKey, float, tuple[AcpModelOption, ...]] | None = None

    def set_activity_callback(self, callback: Callable[[str], None] | None) -> None:
        self._on_activity_change = callback

    def set_terminal_event_callback(
        self, callback: Callable[[str, str, dict[str, Any]], None] | None
    ) -> None:
        self._on_terminal_event = callback

    def _notify_terminal_event(self, session_id: str, event: str, data: dict[str, Any]) -> None:
        callback = self._on_terminal_event
        if callback is not None:
            callback(session_id, event, data)

    def _notify_activity_change(self, session_id: str) -> None:
        callback = self._on_activity_change
        if callback is not None:
            callback(session_id)

    def _mcp_server_spec(self, session_id: str) -> dict[str, Any]:
        if not self._conflua_url:
            raise AcpConfigurationError("Conflua server URL is required to host ACP sessions")
        return build_conflua_mcp_server(session_id, self._conflua_url)

    def _metadata_rpc(self) -> AcpRpcClient:
        launch = self._launch_provider()
        kwargs: dict[str, Any] = {}
        if launch.env:
            kwargs["env"] = launch.env
        if self._rpc_factory is AcpRpcClient:
            kwargs["runtime_label"] = self._dialect.display_name
        rpc = self._rpc_factory(list(launch.base_command), launch.timeout, **kwargs)
        rpc.start()
        try:
            rpc.call(
                "initialize",
                {
                    "protocolVersion": 1,
                    "clientCapabilities": {},
                    "clientInfo": {"name": "conflua", "version": "0.1.0"},
                },
            )
            return rpc
        except BaseException:
            rpc.close()
            raise

    def _list_summaries(self, working_path: str | None = None) -> list[AcpSessionSummary]:
        params: dict[str, Any] = {}
        if working_path is not None:
            params["cwd"] = working_path
        rpc = self._metadata_rpc()
        try:
            result = rpc.call("session/list", params)
        finally:
            rpc.close()
        raw_sessions = result.get("sessions")
        if not isinstance(raw_sessions, list):
            raise AcpDisconnectedError(f"Missing {self._dialect.display_name} session list")
        summaries: list[AcpSessionSummary] = []
        expected_cwd = (
            normalize_workspace_identity(working_path) if working_path is not None else None
        )
        for row in raw_sessions:
            summary = parse_session_summary(row)
            if summary is None:
                continue
            if expected_cwd is not None:
                if summary.cwd is None:
                    continue
                try:
                    if normalize_workspace_identity(summary.cwd) != expected_cwd:
                        continue
                except ValueError:
                    continue
            with self._lock:
                if summary.cwd is not None:
                    self._known_cwds[summary.session_id] = summary.cwd
                self._known_names[summary.session_id] = summary.title
            summaries.append(summary)
        if working_path is not None and summaries:
            with self._summary_lock:
                if self._summaries_cache is not None:
                    cached_at, cached_rows = self._summaries_cache
                    if monotonic() - cached_at < self._summary_cache_ttl_seconds:
                        missing = [s for s in summaries if s.session_id not in cached_rows]
                        if missing:
                            merged = dict(cached_rows)
                            for s in missing:
                                merged[s.session_id] = s
                            self._summaries_cache = (cached_at, merged)
        return summaries

    def _allocate_session(self, working_path: str) -> str:
        rpc = self._metadata_rpc()
        try:
            created = rpc.call("session/new", {"cwd": working_path, "mcpServers": []})
            raw_id = created.get("sessionId")
            if not isinstance(raw_id, str) or not raw_id.strip():
                raise AcpDisconnectedError(
                    f"{self._dialect.display_name} session/new did not return a sessionId"
                )
            session_id = str(UUID(raw_id.strip()))
            rpc.call("session/close", {"sessionId": session_id})
            return session_id
        finally:
            rpc.close()

    def _open_worker(
        self,
        session_id: str,
        cwd: str,
        *,
        model: str | None = None,
        reasoning_effort: str | None = None,
    ) -> ManagedAcpSession:
        launch = self._launch_provider()
        with self._lock:
            initial_name = self._known_names.get(session_id, "未命名会话")
        worker = ManagedAcpSession(
            session_id,
            cwd,
            launch.worker_command,
            launch.timeout,
            dialect=self._dialect,
            mcp_server=self._mcp_server_spec(session_id),
            acp_mode=launch.acp_mode,
            env=launch.env,
            initial_name=initial_name,
            rpc_factory=self._rpc_factory,
            on_activity_change=self._notify_activity_change,
            on_terminal_event=self._notify_terminal_event,
        )
        worker.open(model=model, reasoning_effort=reasoning_effort)
        launch_key = self._models_cache_key(launch)
        with self._lock:
            previous = self._workers.pop(session_id, None)
            self._workers[session_id] = worker
            self._worker_launch_keys[session_id] = launch_key
            self._known_cwds[session_id] = cwd
            if worker.available_models:
                self._models_cache = (launch_key, monotonic(), worker.available_models)
        if previous is not None:
            previous.close(close_remote=False)
        return worker

    def _session_lock(self, session_id: str) -> Lock:
        with self._lock:
            return self._session_locks.setdefault(session_id, Lock())

    @staticmethod
    def _live_snapshot(worker: ManagedAcpSession | None) -> SessionInfo | None:
        if worker is None:
            return None
        snapshot = worker.snapshot()
        return None if snapshot.status == "unavailable" else snapshot

    def _ensure_worker(self, session_id: str, cwd: str | None = None) -> ManagedAcpSession:
        with self._lock:
            existing = self._workers.get(session_id)
            if existing is not None and existing.is_alive:
                return existing
        with self._session_lock(session_id):
            with self._lock:
                existing = self._workers.get(session_id)
                if existing is not None and existing.is_alive:
                    return existing
                resolved_cwd = cwd or self._known_cwds.get(session_id)
            if resolved_cwd is None:
                summary = self._find_summary(session_id)
                if summary is None or summary.cwd is None:
                    raise SessionUnavailableError(
                        f"无法定位 {self._dialect.display_name} 会话工作目录",
                        code="session_not_found",
                    )
                resolved_cwd = summary.cwd
            return self._open_worker(session_id, resolved_cwd)

    def _cached_summaries(self) -> dict[str, AcpSessionSummary] | None:
        cached = self._summaries_cache
        if cached is not None and monotonic() - cached[0] < self._summary_cache_ttl_seconds:
            return cached[1]
        return None

    def _get_all_summaries(
        self, *, refresh: bool = False, cancelled: Callable[[], bool] | None = None
    ) -> dict[str, AcpSessionSummary]:
        if not refresh and (cached := self._cached_summaries()) is not None:
            return cached
        with self._summary_lock:
            if cancelled is not None and cancelled():
                return {}
            if not refresh and (cached := self._cached_summaries()) is not None:
                return cached
            summaries = {row.session_id: row for row in self._list_summaries(None)}
            self._summaries_cache = (monotonic(), summaries)
            return summaries

    def _invalidate_summary_cache(self) -> None:
        with self._summary_lock:
            self._summaries_cache = None

    def _find_summary(self, session_id: str, *, refresh: bool = False) -> AcpSessionSummary | None:
        summaries = self._get_all_summaries(refresh=refresh)
        if session_id in summaries:
            return summaries[session_id]
        for summary in summaries.values():
            if same_session_id(summary.session_id, session_id):
                return summary
        return None

    # -- AgentRuntimeAdapter: Sessions -------------------------------------

    def list_sessions(self, working_path: str | None = None) -> list[SessionInfo]:
        summaries = list(
            self._get_all_summaries(refresh=True).values()
            if working_path is None
            else self._list_summaries(working_path)
        )
        if any(summary.updated_at for summary in summaries):
            summaries.sort(key=lambda summary: summary.updated_at or "", reverse=True)
        expected_cwd = (
            normalize_workspace_identity(working_path) if working_path is not None else None
        )
        live_result: dict[str, SessionInfo] = {}
        offline_result: dict[str, SessionInfo] = {}
        with self._lock:
            workers = dict(self._workers)
        for summary in summaries:
            live = self._live_snapshot(workers.get(summary.session_id))
            if live is not None:
                live_result[summary.session_id] = live
            else:
                offline_result[summary.session_id] = SessionInfo(
                    id=summary.session_id,
                    provider=self.runtime,
                    name=summary.title,
                    status="offline",
                    archived=False,
                    cwd=summary.cwd,
                    runtime=self.runtime,
                )
        for sid, worker in workers.items():
            if sid in live_result or sid in offline_result:
                continue
            info = self._live_snapshot(worker)
            if info is None:
                continue
            if expected_cwd is not None and (
                info.cwd is None or normalize_workspace_identity(info.cwd) != expected_cwd
            ):
                continue
            live_result[sid] = info
        return [*live_result.values(), *offline_result.values()]

    def _worker_presence(self, session_id: str) -> SessionInfo | None:
        with self._lock:
            worker = self._workers.get(session_id)
            if worker is None:
                return None
            info = worker.snapshot()
            if info.status != "unavailable":
                return info
            del self._workers[session_id]
            self._worker_launch_keys.pop(session_id, None)
        worker.close(close_remote=False)
        return replace(info, status="offline")

    def find_session(self, session_id: str) -> SessionInfo | None:
        info = self._worker_presence(session_id)
        if info is not None:
            return info
        summary = self._find_summary(session_id)
        if summary is None:
            return None
        return SessionInfo(
            id=session_id,
            provider=self.runtime,
            name=summary.title,
            status="offline",
            archived=False,
            cwd=summary.cwd,
            runtime=self.runtime,
        )

    def connected_sessions(self, session_ids: frozenset[str]) -> list[SessionInfo]:
        if not session_ids:
            return []
        result: list[SessionInfo] = []
        with self._lock:
            workers = dict(self._workers)
        for sid in sorted(session_ids):
            live = self._live_snapshot(workers.get(sid))
            if live is not None:
                result.append(live)
        return result

    def active_worker_session_ids(self) -> list[str]:
        with self._lock:
            return [session_id for session_id, worker in self._workers.items() if worker.is_alive]

    def create_session(
        self,
        working_path: str,
        model: str,
        *,
        reasoning_effort: str | None = None,
    ) -> SessionInfo:
        session_id: str | None = None
        attempted = False
        try:
            attempted = True
            session_id = self._allocate_session(working_path)
            with self._session_lock(session_id):
                worker = self._open_worker(
                    session_id, working_path, model=model, reasoning_effort=reasoning_effort
                )
                return worker.snapshot()
        except (SessionCreationRejectedError, SessionCreationUnknownError):
            raise
        except AcpRejectedError as exc:
            if session_id is not None and self._report_allocated_session_on_rejection:
                raise SessionCreationUnknownError(
                    f"{self._dialect.display_name} 已分配会话，请查询原会话后继续",
                    session_id=session_id,
                ) from exc
            raise SessionCreationRejectedError(
                f"{self._dialect.display_name} 拒绝创建会话：{exc}",
                code="session_create_rejected",
            ) from exc
        except (AcpConfigurationError, FileNotFoundError, PermissionError) as exc:
            raise SessionCreationRejectedError(
                f"{self._dialect.display_name} CLI 启动配置不可用",
                code=self._dialect.unavailable_error_code,
            ) from exc
        except Exception as exc:
            if not attempted:
                raise SessionCreationRejectedError(
                    f"{self._dialect.display_name} CLI 不可用",
                    code=self._dialect.unavailable_error_code,
                ) from exc
            raise SessionCreationUnknownError(
                f"{self._dialect.display_name} 会话创建结果待确认，请先查询会话，不要重复创建",
                session_id=session_id,
            ) from exc
        finally:
            self._invalidate_summary_cache()

    def rename_session(self, session_id: str, name: str) -> SessionInfo:
        raise SessionRenameUnsupportedError()

    def close_session(self, session_id: str) -> ClosedSession:
        with self._session_lock(session_id):
            with self._lock:
                worker = self._workers.pop(session_id, None)
                self._worker_launch_keys.pop(session_id, None)
            try:
                if worker is not None:
                    was_alive = worker.is_alive
                    worker.close(close_remote=True)
                    if was_alive:
                        return ClosedSession(session_id=session_id, status="closed")
                summary = self._find_summary(session_id, refresh=True)
                if summary is None:
                    raise SessionCloseRejectedError(
                        f"{self._dialect.display_name} 中不存在该会话或会话已失效",
                        session_id=session_id,
                        code="session_not_found",
                    )
                return ClosedSession(session_id=session_id, status="closed")
            except (SessionCloseRejectedError, SessionCloseUnknownError):
                raise
            except (AcpConfigurationError, FileNotFoundError, PermissionError) as exc:
                raise SessionCloseRejectedError(
                    f"{self._dialect.display_name} CLI 启动配置不可用",
                    session_id=session_id,
                    code=self._dialect.unavailable_error_code,
                ) from exc
            except Exception as exc:
                raise SessionCloseUnknownError(
                    f"{self._dialect.display_name} 会话关闭结果待确认，请先查询原会话",
                    session_id=session_id,
                ) from exc
            finally:
                self._invalidate_summary_cache()

    def inspect(self, session_id: str) -> SessionInfo:
        info = self.find_session(session_id)
        if info is None:
            raise SessionUnavailableError(
                f"无法读取 {self._dialect.display_name} 会话，请刷新后重试",
                code="session_metadata_unavailable",
            )
        return info

    def inspect_sessions(
        self,
        session_ids: Sequence[str],
        *,
        cancelled: Callable[[], bool] | None = None,
        include_offline: bool = True,
    ) -> dict[str, SessionInfo | Exception]:
        unique_ids = list(dict.fromkeys(session_ids))
        if not unique_ids or (cancelled is not None and cancelled()):
            return {}
        results: dict[str, SessionInfo | Exception] = {}
        missing: list[str] = []
        for sid in unique_ids:
            info = self._worker_presence(sid)
            if info is not None:
                results[sid] = info
            elif include_offline:
                missing.append(sid)
        if not missing or (cancelled is not None and cancelled()):
            return results
        try:
            summaries = self._get_all_summaries(cancelled=cancelled)
        except Exception as exc:
            for sid in missing:
                results[sid] = exc
            return results
        if cancelled is not None and cancelled():
            return results
        for sid in missing:
            summary = summaries.get(sid)
            if summary is None:
                results[sid] = SessionUnavailableError(
                    f"{self._dialect.display_name} 会话不存在", code="session_not_found"
                )
            else:
                results[sid] = SessionInfo(
                    id=sid,
                    provider=self.runtime,
                    name=summary.title,
                    status="offline",
                    archived=False,
                    cwd=summary.cwd,
                    runtime=self.runtime,
                )
        return results

    def interrupt(self, session_id: str) -> MemberInterruptResult:
        with self._lock:
            worker = self._workers.get(session_id)
        if worker is None or not worker.is_alive:
            return MemberInterruptResult(status="not_running")
        try:
            return worker.cancel()
        except AcpRejectedError as exc:
            raise SessionInterruptRejectedError(
                f"{self._dialect.display_name} 拒绝打断请求：{exc}",
                code="session_interrupt_rejected",
            ) from exc
        except Exception as exc:
            raise SessionUnavailableError(
                f"无法确认 {self._dialect.display_name} 轮次已打断，请检查会话状态",
                code="session_interrupt_unknown",
            ) from exc

    def resume_session(self, session_id: str, *, cwd: str | None = None) -> SessionInfo:
        with self._lock:
            worker = self._workers.get(session_id)
        live = self._live_snapshot(worker)
        if live is not None:
            return live
        with self._session_lock(session_id):
            with self._lock:
                worker = self._workers.get(session_id)
            live = self._live_snapshot(worker)
            if live is not None:
                return live
            phase = "acp_lookup"
            try:
                summary = self._find_summary(session_id, refresh=True)
                if summary is None:
                    raise SessionResumeRejectedError(
                        f"{self._dialect.display_name} 中不存在该会话或会话已失效",
                        code="session_not_found",
                        phase=phase,
                        session_id=session_id,
                        runtime=self.runtime,
                    )
                resolved_cwd = cwd or summary.cwd
                if resolved_cwd is None:
                    raise SessionResumeRejectedError(
                        f"无法定位 {self._dialect.display_name} 会话工作目录",
                        code="session_not_found",
                        phase=phase,
                        session_id=session_id,
                        runtime=self.runtime,
                    )
                phase = "acp_open"
                worker = self._open_worker(session_id, resolved_cwd)
                return worker.snapshot()
            except (SessionResumeRejectedError, SessionUnavailableError):
                raise
            except AcpRejectedError as exc:
                raise SessionResumeRejectedError(
                    f"{self._dialect.display_name} 拒绝恢复会话",
                    code="session_resume_rejected",
                    phase=phase,
                    session_id=session_id,
                    runtime=self.runtime,
                ) from exc
            except (AcpConfigurationError, FileNotFoundError, PermissionError) as exc:
                raise SessionUnavailableError(
                    f"{self._dialect.display_name} CLI 启动配置不可用",
                    code=self._dialect.unavailable_error_code,
                    phase=phase,
                    session_id=session_id,
                    runtime=self.runtime,
                ) from exc
            except Exception as exc:
                raise SessionUnavailableError(
                    f"无法确认 {self._dialect.display_name} 会话恢复结果，请先刷新核查",
                    code="session_resume_unknown",
                    recovery="refresh_session",
                    outcome="unknown",
                    phase=phase,
                    session_id=session_id,
                    runtime=self.runtime,
                ) from exc

    # -- AgentRuntimeAdapter: Models ---------------------------------------

    @staticmethod
    def _models_cache_key(launch: AcpLaunchConfig) -> _ModelCacheKey:
        env_items = tuple(sorted((launch.env or {}).items()))
        return (tuple(launch.base_command), env_items)

    def _cached_models(
        self, cache_key: _ModelCacheKey, now: float
    ) -> tuple[AcpModelOption, ...] | None:
        with self._lock:
            if self._models_cache is not None:
                cached_key, cached_at, cached_models = self._models_cache
                if cached_key == cache_key:
                    if now - cached_at < self._model_cache_ttl_seconds:
                        return cached_models
                else:
                    self._models_cache = None
            for worker in self._workers.values():
                if (
                    worker.is_alive
                    and worker.available_models
                    and self._worker_launch_keys.get(worker.session_id) == cache_key
                ):
                    self._models_cache = (cache_key, now, worker.available_models)
                    return worker.available_models
        return None

    def _load_models(self) -> tuple[AcpModelOption, ...]:
        launch = self._launch_provider()
        cache_key = self._models_cache_key(launch)
        if (cached := self._cached_models(cache_key, monotonic())) is not None:
            return cached
        with self._models_lock:
            if (cached := self._cached_models(cache_key, monotonic())) is not None:
                return cached
            try:
                parsed = self._dialect.load_cli_models(
                    launch.base_command, launch.timeout, env=launch.env
                )
            except (AcpConfigurationError, OSError) as exc:
                raise SessionModelCliUnavailableError(self.runtime) from exc
            with self._lock:
                self._models_cache = (cache_key, monotonic(), parsed)
            return parsed

    @staticmethod
    def _model_options(models: Sequence[AcpModelOption]) -> list[SessionModelOption]:
        return [
            SessionModelOption(
                id=model.model_id,
                model=model.model_id,
                display_name=model.name,
                description="",
                default_reasoning_effort=model.default_reasoning_effort,
                supported_reasoning_efforts=list(model.supported_reasoning_efforts),
            )
            for model in models
        ]

    def list_models(self) -> list[SessionModelOption]:
        try:
            return self._model_options(self._load_models())
        except SessionUnavailableError:
            raise
        except Exception as exc:
            raise SessionUnavailableError(
                f"无法读取 {self._dialect.display_name} 模型列表",
                code="session_model_unavailable",
            ) from exc

    def model_catalog(self, session_id: str) -> SessionModelCatalog:
        try:
            worker = self._ensure_worker(session_id)
            models = worker.available_models or self._load_models()
            return SessionModelCatalog(
                session_id=session_id,
                provider=self.runtime,
                current_model=worker.current_model_id,
                current_reasoning_effort=worker.current_reasoning_effort,
                models=self._model_options(models),
            )
        except (SessionModelRejectedError, SessionUnavailableError):
            raise
        except Exception as exc:
            raise SessionUnavailableError(
                f"无法读取 {self._dialect.display_name} 会话模型",
                code="session_model_unavailable",
            ) from exc

    def update_model(self, session_id: str, request: UpdateSessionModel) -> SessionModelCatalog:
        if request.session_id != session_id:
            raise SessionModelRejectedError("成员会话已变化", code="session_binding_changed")
        attempted = False
        try:
            worker = self._ensure_worker(session_id)
            models = worker.available_models or self._load_models()
            selected = next((m for m in models if m.model_id == request.model), None)
            if models and selected is None:
                raise SessionModelRejectedError(
                    "模型已不可用，请刷新列表", code="session_model_not_available"
                )
            if (
                request.reasoning_effort is not None
                and selected is not None
                and selected.supported_reasoning_efforts
                and request.reasoning_effort not in selected.supported_reasoning_efforts
            ):
                raise SessionModelRejectedError(
                    "推理强度不受当前模型支持，请刷新列表", code="session_model_update_rejected"
                )
            needs_model = worker.current_model_id != request.model
            needs_effort = (
                request.reasoning_effort is not None
                and worker.current_reasoning_effort != request.reasoning_effort
            )
            if needs_model or needs_effort:
                attempted = True
                worker.set_model(request.model, reasoning_effort=request.reasoning_effort)
            return SessionModelCatalog(
                session_id=session_id,
                provider=self.runtime,
                current_model=worker.current_model_id,
                current_reasoning_effort=worker.current_reasoning_effort,
                models=self._model_options(worker.available_models or models),
            )
        except (SessionModelRejectedError, SessionUnavailableError):
            raise
        except AcpRejectedError as exc:
            raise SessionModelRejectedError(
                "模型切换请求未被接受", code="session_model_update_rejected"
            ) from exc
        except Exception as exc:
            raise SessionUnavailableError(
                "模型切换结果待确认" if attempted else "无法读取会话模型",
                code="session_model_update_unknown" if attempted else "session_model_unavailable",
            ) from exc

    # -- AgentRuntimeAdapter: Delivery -------------------------------------

    def _prompt_blocks(self, request: QueueRequest) -> list[dict[str, Any]]:
        prefix_lines: list[str] = []
        skill_names = [cap.name for cap in request.capabilities if cap.type == "skill"]
        if skill_names:
            prefix_lines.append("技能参考：" + " ".join(f"/{name}" for name in skill_names))
        mcp_names = [cap.name for cap in request.capabilities if cap.type == "mcp_server"]
        if mcp_names:
            prefix_lines.append("MCP 参考：" + ", ".join(mcp_names))
        body = "\n".join(prefix_lines) + "\n\n" + request.text if prefix_lines else request.text
        if self._prompt_prefix:
            body = f"{self._prompt_prefix}\n\n{body}"
        blocks: list[dict[str, Any]] = [{"type": "text", "text": body}]
        for image in request.images:
            image_path = Path(image.path)
            if not image_path.is_file():
                continue
            encoded = base64.b64encode(image_path.read_bytes()).decode("ascii")
            blocks.append(
                {
                    "type": "image",
                    "mimeType": image.media_type,
                    "data": encoded,
                }
            )
        return blocks

    def submit(
        self, session_id: str, client_message_id: str, request: QueueRequest
    ) -> SubmissionReceipt:
        sent = False
        try:
            worker = self._ensure_worker(session_id, cwd=request.workspace_path)
            blocks = self._prompt_blocks(request)
            sent = True
            turn_id = worker.submit_prompt(blocks, allow_busy=self._allow_busy_prompt)
            return DirectReceipt(item_id=client_message_id, turn_id=turn_id)
        except (SubmissionDeferredError, SubmissionRejectedError, SubmissionUnknownError):
            raise
        except (AcpConfigurationError, FileNotFoundError, PermissionError) as exc:
            if not sent:
                raise SubmissionRejectedError(
                    f"{self._dialect.display_name} 启动配置无效、文件缺失或没有执行权限",
                    "prompt",
                ) from exc
            raise SubmissionUnknownError(
                f"{self._dialect.display_name} submission result is uncertain", "prompt"
            ) from exc
        except AcpRejectedError as exc:
            raise SubmissionRejectedError(str(exc), "prompt") from exc
        except (AcpDisconnectedError, TimeoutError, ConnectionError, OSError) as exc:
            if not sent:
                raise SubmissionDeferredError(
                    f"提交前 {self._dialect.display_name} 通道暂时不可用，稍后重试"
                ) from exc
            raise SubmissionUnknownError(
                f"{self._dialect.display_name} submission result is uncertain", "prompt"
            ) from exc
        except Exception as exc:
            if not sent:
                raise SubmissionRejectedError(
                    "Validation failed before submission", "prompt"
                ) from exc
            raise SubmissionUnknownError(
                f"{self._dialect.display_name} submission result is uncertain", "prompt"
            ) from exc

    # -- AgentRuntimeAdapter: Capabilities & Lifecycle ---------------------

    def list_skills(self, workspace_path: str, *, force_reload: bool = False) -> SkillCatalog:
        del workspace_path, force_reload
        commands: tuple[AcpCommandOption, ...] = ()
        with self._lock:
            for worker in self._workers.values():
                if worker.is_alive and worker.available_commands:
                    commands = worker.available_commands
                    break
        skills = [
            SkillOption(
                id="skill-" + hashlib.sha256(f"{self.runtime}:{cmd.name}".encode()).hexdigest(),
                name=cmd.name,
                display_name=cmd.name,
                description=cmd.description,
                scope="user",
                source="user",
                plugin_id=None,
                enabled=True,
            )
            for cmd in commands
        ]
        return SkillCatalog(skills=skills, errors=[])

    def list_mcp_servers(self, session_id: str) -> McpCatalog:
        del session_id
        return McpCatalog(servers=[])

    def close(self) -> None:
        with self._lock:
            workers = list(self._workers.values())
            self._workers.clear()
            self._worker_launch_keys.clear()
        for worker in workers:
            worker.close(close_remote=self._close_remote_on_shutdown)
