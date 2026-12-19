from __future__ import annotations

import json
import os
import subprocess
from collections.abc import Callable, Iterator, Sequence
from contextlib import contextmanager, suppress
from hashlib import sha256
from pathlib import Path
from threading import Lock
from time import monotonic
from typing import Any
from uuid import UUID, uuid4

from conflua.application.dto.capabilities import McpCatalog, SkillCatalog
from conflua.application.dto.delivery import DirectReceipt, QueueRequest
from conflua.application.dto.members import ClosedSession, MemberInterruptResult, SessionInfo
from conflua.application.dto.session_models import (
    SessionModelCatalog,
    SessionModelOption,
    UpdateSessionModel,
)
from conflua.application.errors.delivery import SubmissionDeferredError, SubmissionRejectedError
from conflua.application.errors.members import (
    SessionCloseRejectedError,
    SessionCreationRejectedError,
    SessionInterruptRejectedError,
    SessionModelCliUnavailableError,
    SessionModelRejectedError,
    SessionRenameUnsupportedError,
    SessionResumeRejectedError,
    SessionUnavailableError,
)
from conflua.application.runtimes.ports import ClaudeRuntimeConfig, TerminalEventCallback
from conflua.domain.rooms.models import AgentRuntime
from conflua.domain.rooms.rules import normalize_workspace_identity
from conflua.infrastructure.claude.errors import (
    ClaudeConfigurationError,
    ClaudeDisconnectedError,
    ClaudeRejectedError,
)
from conflua.infrastructure.claude.protocol import resolve_claude_command
from conflua.infrastructure.claude.session import ManagedClaudeSession, login_error, prompt_blocks
from conflua.infrastructure.claude.sessions_store import ClaudeSessionStore
from conflua.infrastructure.runtimes.network import child_environment, https_proxy_overrides

type LaunchKey = tuple[tuple[str, ...], bytes]
CACHE_SECONDS = 30.0


def _key(config: ClaudeRuntimeConfig) -> LaunchKey:
    environment = dict(os.environ) | https_proxy_overrides(config.https_proxy)
    return config.command, sha256(json.dumps(environment, sort_keys=True).encode()).digest()


class ClaudeRuntimeAdapter:
    runtime: AgentRuntime = "claude"

    def __init__(
        self,
        *,
        conflua_url: str,
        config_provider: Callable[[], ClaudeRuntimeConfig],
        cache_ttl_seconds: float = CACHE_SECONDS,
        config_dir: Path | None = None,
    ) -> None:
        self._url = conflua_url
        self._config = config_provider
        self._cache_ttl_seconds = cache_ttl_seconds
        self._config_dir = config_dir.expanduser() if config_dir is not None else None
        self._lock = Lock()
        self._lifecycle = Lock()
        self._workers: dict[str, tuple[LaunchKey, ManagedClaudeSession]] = {}
        self._auth: tuple[LaunchKey, float, dict[str, Any]] | None = None
        self._models: tuple[LaunchKey, float, list[SessionModelOption]] | None = None
        self._activity_callback: Callable[[str], None] | None = None
        self._terminal_callback: TerminalEventCallback | None = None
        self._closed = False

    def set_activity_callback(self, callback: Callable[[str], None] | None) -> None:
        self._activity_callback = callback

    def set_terminal_event_callback(self, callback: TerminalEventCallback | None) -> None:
        self._terminal_callback = callback

    def _activity(self, session_id: str) -> None:
        if self._activity_callback:
            with suppress(Exception):
                self._activity_callback(session_id)

    def _terminal(self, session_id: str, event: str, data: dict[str, Any]) -> None:
        if self._terminal_callback:
            with suppress(Exception):
                self._terminal_callback(session_id, event, data)

    def _auth_status(self, config: ClaudeRuntimeConfig) -> dict[str, Any]:
        key = _key(config)
        with self._lock:
            if (
                self._auth
                and self._auth[0] == key
                and monotonic() - self._auth[1] < self._cache_ttl_seconds
            ):
                return self._auth[2]
        try:
            result = subprocess.run(
                [*resolve_claude_command(config.command), "auth", "status"],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                timeout=config.timeout,
                env=child_environment(https_proxy_overrides(config.https_proxy)),
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
            parsed = json.loads(result.stdout)
            status = parsed if isinstance(parsed, dict) else {}
        except (ValueError, OSError, subprocess.TimeoutExpired, ClaudeConfigurationError):
            status = {}
        with self._lock:
            if status.get("loggedIn") is True:
                self._auth = key, monotonic(), status
            else:
                self._auth = None
        return status

    def _store(self, config: ClaudeRuntimeConfig) -> ClaudeSessionStore:
        projects = self._auth_status(config).get("projectsDirectory")
        if isinstance(projects, str) and Path(projects).is_absolute():
            return ClaudeSessionStore(Path(projects))
        return ClaudeSessionStore((self._config_dir or Path.home() / ".claude") / "projects")

    def _open(
        self,
        config: ClaudeRuntimeConfig,
        session_id: str,
        cwd: str,
        *,
        resume: bool = False,
        name: str = "未命名会话",
        model: str | None = None,
        initial_model: str | None = None,
        effort: str | None = None,
        probe: bool = False,
    ) -> ManagedClaudeSession:
        if self._auth_status(config).get("loggedIn") is False:
            raise login_error()
        try:
            return ManagedClaudeSession(
                session_id,
                cwd,
                config=config,
                url=self._url,
                resume=resume,
                name=name,
                model=model,
                initial_model=initial_model,
                reasoning_effort=effort,
                on_activity=(lambda _: None) if probe else self._activity,
                on_terminal=(lambda *_: None) if probe else self._terminal,
            )
        except ClaudeConfigurationError as exc:
            raise SessionModelCliUnavailableError(self.runtime) from exc
        except OSError as exc:
            raise SessionUnavailableError(
                "Claude Code 握手失败",
                code="session_model_unavailable" if probe else "session_resume_unavailable",
            ) from exc

    def _live(self, session_id: str) -> ManagedClaudeSession | None:
        with self._lock:
            entry = self._workers.get(session_id)
            return entry[1] if entry and entry[1].client.is_alive else None

    def _worker(
        self,
        session_id: str,
        cwd: str | None = None,
        *,
        model: str | None = None,
        effort: str | None = None,
    ) -> ManagedClaudeSession:
        try:
            session_id = str(UUID(session_id))
        except ValueError as exc:
            raise SessionResumeRejectedError(
                "无效的 Claude Code 会话 ID", code="session_not_found"
            ) from exc
        if worker := self._live(session_id):
            return worker
        with self._lifecycle:
            if self._closed:
                raise ClaudeDisconnectedError("Claude adapter closed")
            if worker := self._live(session_id):
                return worker
            config = self._config()
            store = self._store(config)
            path = store.path_for(session_id)
            with self._lock:
                previous = self._workers.pop(session_id, None)
            info = store.summary(path) if path else None
            if previous:
                previous[1].client.close()
                info = info or previous[1].snapshot()
            if info and info.cwd:
                if cwd and normalize_workspace_identity(cwd) != normalize_workspace_identity(
                    info.cwd
                ):
                    raise SessionResumeRejectedError("Claude Code 会话工作目录不匹配")
                cwd = info.cwd
            if not cwd:
                raise SessionResumeRejectedError(
                    "无法定位 Claude Code 会话", code="session_not_found"
                )
            worker = self._open(
                config,
                session_id,
                cwd,
                resume=path is not None,
                name=info.name if info else "未命名会话",
                model=model,
                initial_model=info.model if info else None,
                effort=effort,
            )
            with self._lock:
                self._workers[session_id] = _key(config), worker
            return worker

    def active_worker_session_ids(self) -> list[str]:
        with self._lock:
            return [sid for sid, (_, worker) in self._workers.items() if worker.client.is_alive]

    def connected_sessions(self, session_ids: frozenset[str]) -> list[SessionInfo]:
        return [worker.snapshot() for sid in sorted(session_ids) if (worker := self._live(sid))]

    def list_sessions(self, working_path: str | None = None) -> list[SessionInfo]:
        results = {
            info.id: info for info in self._store(self._config()).list_sessions(working_path)
        }
        expected = normalize_workspace_identity(working_path) if working_path is not None else None
        with self._lock:
            for _, worker in self._workers.values():
                if not expected or expected == normalize_workspace_identity(worker.cwd):
                    results[worker.session_id] = worker.snapshot()
        return list(results.values())

    def _worker_presence(self, session_id: str) -> SessionInfo | None:
        with self._lock:
            entry = self._workers.get(session_id)
            if entry is None:
                return None
            worker = entry[1]
            info = worker.snapshot()
            if info.status != "offline":
                return info
            del self._workers[session_id]
        worker.client.close()
        return info

    def find_session(self, session_id: str) -> SessionInfo | None:
        if info := self._worker_presence(session_id):
            return info
        store = self._store(self._config())
        path = store.path_for(session_id)
        return store.summary(path) if path else None

    def inspect(self, session_id: str) -> SessionInfo:
        info = self.find_session(session_id)
        if info is None:
            raise SessionUnavailableError("Claude Code 会话不存在", code="session_not_found")
        return info

    def inspect_sessions(
        self,
        session_ids: Sequence[str],
        *,
        cancelled: Callable[[], bool] | None = None,
        include_offline: bool = True,
    ) -> dict[str, SessionInfo | Exception]:
        result: dict[str, SessionInfo | Exception] = {}
        for session_id in dict.fromkeys(session_ids):
            if cancelled and cancelled():
                break
            try:
                info = (
                    self.inspect(session_id)
                    if include_offline
                    else self._worker_presence(session_id)
                )
                if info is not None:
                    result[session_id] = info
            except Exception as exc:
                result[session_id] = exc
        return result

    def create_session(
        self, working_path: str, model: str, *, reasoning_effort: str | None = None
    ) -> SessionInfo:
        try:
            return self._worker(
                str(uuid4()), working_path, model=model, effort=reasoning_effort
            ).snapshot()
        except ClaudeRejectedError as exc:
            raise SessionCreationRejectedError("Claude Code 拒绝创建会话") from exc

    def resume_session(self, session_id: str, *, cwd: str | None = None) -> SessionInfo:
        try:
            return self._worker(session_id, cwd).snapshot()
        except ClaudeRejectedError as exc:
            raise SessionResumeRejectedError("Claude Code 拒绝恢复会话") from exc

    def rename_session(self, session_id: str, name: str) -> SessionInfo:
        raise SessionRenameUnsupportedError()

    def close_session(self, session_id: str) -> ClosedSession:
        with self._lifecycle:
            with self._lock:
                entry = self._workers.pop(session_id, None)
            if entry:
                entry[1].client.close()
            elif not self.find_session(session_id):
                raise SessionCloseRejectedError(
                    "Claude Code 会话不存在", session_id=session_id, code="session_not_found"
                )
        return ClosedSession(session_id=session_id, status="closed")

    def close_session_on_removal(self, session_id: str) -> ClosedSession:
        with self._lifecycle:
            with self._lock:
                entry = self._workers.pop(session_id, None)
            if entry:
                entry[1].client.close()
        return ClosedSession(session_id=session_id, status="closed")

    def interrupt(self, session_id: str) -> MemberInterruptResult:
        worker = self._live(session_id)
        if not worker:
            return MemberInterruptResult(status="not_running")
        try:
            return worker.interrupt()
        except ClaudeRejectedError as exc:
            raise SessionInterruptRejectedError(
                "Claude Code 拒绝打断请求", code="session_interrupt_rejected"
            ) from exc
        except OSError as exc:
            raise SessionUnavailableError(
                "无法确认 Claude Code 轮次已打断", code="session_interrupt_unknown"
            ) from exc

    def submit(
        self, session_id: str, client_message_id: str, request: QueueRequest
    ) -> DirectReceipt:
        try:
            worker = self._worker(session_id, request.workspace_path)
            blocks = prompt_blocks(request)
        except SessionUnavailableError as exc:
            if exc.recovery:
                raise SubmissionRejectedError(str(exc), "prompt") from exc
            raise SubmissionDeferredError("Claude Code 提交前暂时不可用") from exc
        except (ClaudeRejectedError, OSError, ValueError, SessionResumeRejectedError) as exc:
            raise SubmissionRejectedError("无法准备 Claude Code 投递", "prompt") from exc
        return DirectReceipt(item_id=client_message_id, turn_id=worker.submit(blocks))

    @contextmanager
    def _probe(self, config: ClaudeRuntimeConfig, cwd: str) -> Iterator[ManagedClaudeSession]:
        try:
            worker = self._open(config, str(uuid4()), cwd, probe=True)
        except ClaudeRejectedError as exc:
            raise SessionUnavailableError(
                "无法读取 Claude Code 目录", code="session_model_unavailable"
            ) from exc
        try:
            yield worker
        finally:
            worker.client.close()

    def list_models(self) -> list[SessionModelOption]:
        config = self._config()
        key = _key(config)
        with self._lock:
            for worker_key, worker in self._workers.values():
                if worker_key == key and worker.client.is_alive and worker.models:
                    return list(worker.models)
            if (
                self._models
                and self._models[0] == key
                and monotonic() - self._models[1] < self._cache_ttl_seconds
            ):
                return list(self._models[2])
        with self._probe(config, str(Path.cwd())) as worker:
            models = worker.models
            if not models:
                raise SessionUnavailableError(
                    "Claude Code 未报告可用模型", code="session_model_unavailable"
                )
        with self._lock:
            self._models = key, monotonic(), models
        return list(models)

    def model_catalog(self, session_id: str) -> SessionModelCatalog:
        try:
            return self._worker(session_id).catalog()
        except (ClaudeRejectedError, SessionResumeRejectedError) as exc:
            raise SessionUnavailableError(
                "无法读取 Claude Code 会话模型", code="session_model_unavailable"
            ) from exc

    def update_model(self, session_id: str, request: UpdateSessionModel) -> SessionModelCatalog:
        if session_id != request.session_id:
            raise SessionModelRejectedError("成员会话已变化", code="session_binding_changed")
        try:
            return self._worker(session_id).set_model(request.model, request.reasoning_effort)
        except ClaudeRejectedError as exc:
            raise SessionModelRejectedError(
                "Claude Code 拒绝模型或推理强度", code="session_model_update_rejected"
            ) from exc
        except SessionResumeRejectedError as exc:
            raise SessionUnavailableError(
                "无法读取 Claude Code 会话模型", code="session_model_unavailable"
            ) from exc
        except OSError as exc:
            raise SessionUnavailableError(
                "模型切换结果待确认", code="session_model_update_unknown"
            ) from exc

    def _live_worker_for_workspace(
        self, config: ClaudeRuntimeConfig, workspace_path: str
    ) -> ManagedClaudeSession | None:
        launch_key = _key(config)
        workspace = normalize_workspace_identity(workspace_path)
        with self._lock:
            for key, worker in self._workers.values():
                if (
                    worker.client.is_alive
                    and key == launch_key
                    and normalize_workspace_identity(worker.cwd) == workspace
                ):
                    return worker
        return None

    def list_live_skills(self, workspace_path: str) -> SkillCatalog:
        worker = self._live_worker_for_workspace(self._config(), workspace_path)
        return worker.skills() if worker is not None else SkillCatalog(skills=[])

    def list_skills(self, workspace_path: str, *, force_reload: bool = False) -> SkillCatalog:
        config = self._config()
        if not force_reload:
            worker = self._live_worker_for_workspace(config, workspace_path)
            if worker is not None:
                return worker.skills()
        with self._probe(config, workspace_path) as worker:
            return worker.skills()

    def list_mcp_servers(self, session_id: str) -> McpCatalog:
        return self._worker(session_id).mcp_catalog()

    def close(self) -> None:
        with self._lifecycle:
            self._closed = True
            with self._lock:
                workers = list(self._workers.values())
                self._workers.clear()
            for _, worker in workers:
                worker.client.close()
