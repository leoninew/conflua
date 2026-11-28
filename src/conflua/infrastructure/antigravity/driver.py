from __future__ import annotations

import base64
import hashlib
import logging
import shutil
import subprocess
import sys
from collections.abc import Callable, Sequence
from pathlib import Path
from threading import Lock
from time import monotonic
from typing import Any
from uuid import UUID

from conflua.application.dto.capabilities import McpCatalog, SkillCatalog, SkillOption
from conflua.application.dto.delivery import DirectReceipt, QueueRequest
from conflua.application.dto.members import ClosedSession, MemberInterruptResult, SessionInfo
from conflua.application.dto.preferences import AntigravityPermission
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
    SessionModelRejectedError,
    SessionUnavailableError,
)
from conflua.application.runtimes.ports import AntigravityRuntimeConfig, SubmissionReceipt
from conflua.domain.rooms.models import AgentRuntime
from conflua.domain.rooms.rules import normalize_workspace_identity, same_session_id
from conflua.infrastructure.antigravity.errors import (
    AcpConfigurationError,
    AcpDisconnectedError,
    AcpRejectedError,
)
from conflua.infrastructure.antigravity.models import (
    AcpCommandOption,
    AcpModelOption,
    AcpSessionSummary,
    parse_cli_models_output,
    parse_session_summary,
)
from conflua.infrastructure.antigravity.rpc import AcpRpcClient, resolve_acp_command
from conflua.infrastructure.antigravity.session import ManagedAcpSession

logger = logging.getLogger(__name__)

MODEL_CACHE_TTL_SECONDS = 30.0


def permission_launch_options(permission: AntigravityPermission) -> tuple[list[str], str | None]:
    if permission == "full-access":
        return ["--dangerously-skip-permissions"], None
    if permission == "sandbox-auto":
        return ["--sandbox"], "auto"
    if permission == "accept-edits":
        return [], "accept-edits"
    return [], "plan"


def resolve_conflua_mcp_command() -> tuple[str, list[str]]:
    if getattr(sys, "frozen", False):
        found = shutil.which("conflua")
        if found:
            return found, ["mcp"]
        return sys.executable, ["mcp"]
    return sys.executable, ["-m", "conflua.cli", "mcp"]


class AntigravityRuntimeAdapter:
    """AgentRuntimeAdapter backed by hosted `agy acp --stdio` session workers."""

    runtime: AgentRuntime = "antigravity"

    def __init__(
        self,
        command: Sequence[str],
        timeout: float,
        *,
        conflua_url: str = "http://127.0.0.1:9081",
        permission: AntigravityPermission = "full-access",
        config_provider: Callable[[], AntigravityRuntimeConfig] | None = None,
        rpc_factory: Callable[..., AcpRpcClient] = AcpRpcClient,
        on_activity_change: Callable[[str], None] | None = None,
    ) -> None:
        self.command = list(command)
        self.timeout = timeout
        self._conflua_url = conflua_url.rstrip("/")
        self.permission = permission
        self._config_provider = config_provider
        self._rpc_factory = rpc_factory
        self._on_activity_change = on_activity_change

        self._lock = Lock()
        self._workers: dict[str, ManagedAcpSession] = {}
        self._known_cwds: dict[str, str] = {}
        self._known_names: dict[str, str] = {}
        self._models_cache: tuple[float, tuple[AcpModelOption, ...]] | None = None

    def set_activity_callback(self, callback: Callable[[str], None] | None) -> None:
        self._on_activity_change = callback

    def _active_config(self) -> AntigravityRuntimeConfig:
        if self._config_provider is not None:
            return self._config_provider()
        return AntigravityRuntimeConfig(
            command=tuple(self.command),
            timeout=self.timeout,
            permission=self.permission,
        )

    def _launch_for_config(self, config: AntigravityRuntimeConfig) -> tuple[list[str], str | None]:
        flags, acp_mode = permission_launch_options(config.permission)
        command = list(config.command)
        for flag in flags:
            if flag not in command:
                command.append(flag)
        return command, acp_mode

    def _mcp_server_spec(self, session_id: str) -> dict[str, Any]:
        executable, args = resolve_conflua_mcp_command()
        return {
            "name": "conflua",
            "command": executable,
            "args": args,
            "env": [
                {"name": "CONFLUA_SESSION_ID", "value": session_id},
                {"name": "CONFLUA_URL", "value": self._conflua_url},
            ],
        }

    def _metadata_rpc(self) -> AcpRpcClient:
        config = self._active_config()
        rpc = self._rpc_factory(list(config.command), config.timeout)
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
            raise AcpDisconnectedError("Missing Antigravity session list")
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
        return summaries

    def _allocate_session(self, working_path: str) -> str:
        rpc = self._metadata_rpc()
        try:
            created = rpc.call("session/new", {"cwd": working_path, "mcpServers": []})
            raw_id = created.get("sessionId")
            if not isinstance(raw_id, str) or not raw_id.strip():
                raise AcpDisconnectedError("Antigravity session/new did not return a sessionId")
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
        config = self._active_config()
        command, acp_mode = self._launch_for_config(config)
        with self._lock:
            initial_name = self._known_names.get(session_id, "未命名会话")
        worker = ManagedAcpSession(
            session_id,
            cwd,
            command,
            config.timeout,
            mcp_server=self._mcp_server_spec(session_id),
            acp_mode=acp_mode,
            initial_name=initial_name,
            rpc_factory=self._rpc_factory,
            on_activity_change=self._on_activity_change,
        )
        worker.open(model=model, reasoning_effort=reasoning_effort)
        with self._lock:
            previous = self._workers.pop(session_id, None)
            self._workers[session_id] = worker
            self._known_cwds[session_id] = cwd
            if worker.available_models:
                self._models_cache = (monotonic(), worker.available_models)
        if previous is not None:
            previous.close(close_remote=False)
        return worker

    def _ensure_worker(self, session_id: str, cwd: str | None = None) -> ManagedAcpSession:
        with self._lock:
            existing = self._workers.get(session_id)
            if existing is not None and existing.is_alive:
                return existing
            resolved_cwd = cwd or self._known_cwds.get(session_id)
        if resolved_cwd is None:
            summary = self._find_summary(session_id)
            if summary is None or summary.cwd is None:
                raise SessionUnavailableError(
                    "无法定位 Antigravity 会话工作目录", code="session_not_found"
                )
            resolved_cwd = summary.cwd
        return self._open_worker(session_id, resolved_cwd)

    def _find_summary(self, session_id: str) -> AcpSessionSummary | None:
        for summary in self._list_summaries(None):
            if same_session_id(summary.session_id, session_id):
                return summary
        return None

    # -- AgentRuntimeAdapter: Sessions -------------------------------------

    def list_sessions(self, working_path: str | None = None) -> list[SessionInfo]:
        summaries = self._list_summaries(working_path)
        result: dict[str, SessionInfo] = {}
        with self._lock:
            workers = dict(self._workers)
        for summary in summaries:
            worker = workers.get(summary.session_id)
            if worker is not None and worker.is_alive:
                result[summary.session_id] = worker.snapshot()
            else:
                result[summary.session_id] = SessionInfo(
                    id=summary.session_id,
                    provider="antigravity",
                    name=summary.title,
                    status="idle",
                    archived=False,
                    cwd=summary.cwd,
                    runtime="antigravity",
                )
        expected_cwd = (
            normalize_workspace_identity(working_path) if working_path is not None else None
        )
        for sid, worker in workers.items():
            if sid in result or not worker.is_alive:
                continue
            info = worker.snapshot()
            if expected_cwd is not None and (
                info.cwd is None or normalize_workspace_identity(info.cwd) != expected_cwd
            ):
                continue
            result[sid] = info
        return list(result.values())

    def find_session(self, session_id: str) -> SessionInfo | None:
        with self._lock:
            worker = self._workers.get(session_id)
        if worker is not None and worker.is_alive:
            return worker.snapshot()
        summary = self._find_summary(session_id)
        if summary is None:
            return None
        return SessionInfo(
            id=session_id,
            provider="antigravity",
            name=summary.title,
            status="idle",
            archived=False,
            cwd=summary.cwd,
            runtime="antigravity",
        )

    def connected_sessions(self, session_ids: frozenset[str]) -> list[SessionInfo]:
        if not session_ids:
            return []
        result: list[SessionInfo] = []
        with self._lock:
            workers = dict(self._workers)
        for sid in sorted(session_ids):
            worker = workers.get(sid)
            if worker is not None and worker.is_alive:
                result.append(worker.snapshot())
        return result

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
            worker = self._open_worker(
                session_id, working_path, model=model, reasoning_effort=reasoning_effort
            )
            return worker.snapshot()
        except (SessionCreationRejectedError, SessionCreationUnknownError):
            raise
        except AcpRejectedError as exc:
            raise SessionCreationRejectedError(
                f"Antigravity 拒绝创建会话：{exc}", code="session_create_rejected"
            ) from exc
        except (AcpConfigurationError, FileNotFoundError, PermissionError) as exc:
            raise SessionCreationRejectedError(
                "Antigravity CLI 启动配置不可用", code="antigravity_unavailable"
            ) from exc
        except Exception as exc:
            if not attempted:
                raise SessionCreationRejectedError(
                    "Antigravity CLI 不可用", code="antigravity_unavailable"
                ) from exc
            raise SessionCreationUnknownError(
                "Antigravity 会话创建结果待确认，请先查询会话，不要重复创建",
                session_id=session_id,
            ) from exc

    def close_session(self, session_id: str) -> ClosedSession:
        with self._lock:
            worker = self._workers.pop(session_id, None)
        try:
            if worker is not None:
                worker.close(close_remote=True)
                return ClosedSession(session_id=session_id, status="closed")
            summary = self._find_summary(session_id)
            if summary is None:
                raise SessionCloseRejectedError(
                    "Antigravity 中不存在该会话或会话已失效",
                    session_id=session_id,
                    code="session_not_found",
                )
            return ClosedSession(session_id=session_id, status="closed")
        except (SessionCloseRejectedError, SessionCloseUnknownError):
            raise
        except (AcpConfigurationError, FileNotFoundError, PermissionError) as exc:
            raise SessionCloseRejectedError(
                "Antigravity CLI 启动配置不可用",
                session_id=session_id,
                code="antigravity_unavailable",
            ) from exc
        except Exception as exc:
            raise SessionCloseUnknownError(
                "Antigravity 会话关闭结果待确认，请先查询原会话",
                session_id=session_id,
            ) from exc

    def inspect(self, session_id: str) -> SessionInfo:
        info = self.find_session(session_id)
        if info is None:
            raise SessionUnavailableError(
                "无法读取 Antigravity 会话，请刷新后重试", code="session_metadata_unavailable"
            )
        return info

    def inspect_sessions(
        self,
        session_ids: Sequence[str],
        *,
        cancelled: Callable[[], bool] | None = None,
    ) -> dict[str, SessionInfo | Exception]:
        unique_ids = list(dict.fromkeys(session_ids))
        if not unique_ids or (cancelled is not None and cancelled()):
            return {}
        results: dict[str, SessionInfo | Exception] = {}
        missing: list[str] = []
        with self._lock:
            workers = dict(self._workers)
        for sid in unique_ids:
            worker = workers.get(sid)
            if worker is not None and worker.is_alive:
                results[sid] = worker.snapshot()
            else:
                missing.append(sid)
        if not missing or (cancelled is not None and cancelled()):
            return results
        try:
            summaries = {s.session_id: s for s in self._list_summaries(None)}
        except Exception as exc:
            for sid in missing:
                results[sid] = exc
            return results
        for sid in missing:
            summary = summaries.get(sid)
            if summary is None:
                results[sid] = SessionUnavailableError(
                    "Antigravity 会话不存在", code="session_not_found"
                )
            else:
                results[sid] = SessionInfo(
                    id=sid,
                    provider="antigravity",
                    name=summary.title,
                    status="idle",
                    archived=False,
                    cwd=summary.cwd,
                    runtime="antigravity",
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
                f"Antigravity 拒绝打断请求：{exc}", code="session_interrupt_rejected"
            ) from exc
        except Exception as exc:
            raise SessionUnavailableError(
                "无法确认 Antigravity 轮次已打断，请检查会话状态",
                code="session_interrupt_unknown",
            ) from exc

    # -- AgentRuntimeAdapter: Models ---------------------------------------

    def _load_models(self) -> tuple[AcpModelOption, ...]:
        now = monotonic()
        with self._lock:
            for worker in self._workers.values():
                if worker.is_alive and worker.available_models:
                    self._models_cache = (now, worker.available_models)
                    return worker.available_models
            if (
                self._models_cache is not None
                and now - self._models_cache[0] < MODEL_CACHE_TTL_SECONDS
            ):
                return self._models_cache[1]
        config = self._active_config()
        launch = resolve_acp_command([config.command[0], "models"])
        completed = subprocess.run(
            launch,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=config.timeout,
            check=False,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        if completed.returncode != 0:
            raise AcpDisconnectedError(
                completed.stderr.strip() or "Failed to query Antigravity models"
            )
        parsed = tuple(parse_cli_models_output(completed.stdout))
        with self._lock:
            self._models_cache = (monotonic(), parsed)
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
        except Exception as exc:
            raise SessionUnavailableError(
                "无法读取 Antigravity 模型列表", code="session_model_unavailable"
            ) from exc

    def model_catalog(self, session_id: str) -> SessionModelCatalog:
        try:
            worker = self._ensure_worker(session_id)
            models = worker.available_models or self._load_models()
            return SessionModelCatalog(
                session_id=session_id,
                provider="antigravity",
                current_model=worker.current_model_id,
                current_reasoning_effort=worker.current_reasoning_effort,
                models=self._model_options(models),
            )
        except (SessionModelRejectedError, SessionUnavailableError):
            raise
        except Exception as exc:
            raise SessionUnavailableError(
                "无法读取 Antigravity 会话模型", code="session_model_unavailable"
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
                provider="antigravity",
                current_model=worker.current_model_id,
                current_reasoning_effort=worker.current_reasoning_effort,
                models=self._model_options(models),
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

    @staticmethod
    def _prompt_blocks(request: QueueRequest) -> list[dict[str, Any]]:
        prefix_lines: list[str] = []
        skill_names = [cap.name for cap in request.capabilities if cap.type == "skill"]
        if skill_names:
            prefix_lines.append("技能参考：" + " ".join(f"/{name}" for name in skill_names))
        mcp_names = [cap.name for cap in request.capabilities if cap.type == "mcp_server"]
        if mcp_names:
            prefix_lines.append("MCP 参考：" + ", ".join(mcp_names))
        body = "\n".join(prefix_lines) + "\n\n" + request.text if prefix_lines else request.text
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
            turn_id = worker.submit_prompt(blocks)
            return DirectReceipt(item_id=client_message_id, turn_id=turn_id)
        except (SubmissionDeferredError, SubmissionRejectedError, SubmissionUnknownError):
            raise
        except (AcpConfigurationError, FileNotFoundError, PermissionError) as exc:
            if not sent:
                raise SubmissionRejectedError(
                    "Antigravity 启动配置无效、文件缺失或没有执行权限", "prompt"
                ) from exc
            raise SubmissionUnknownError(
                "Antigravity submission result is uncertain", "prompt"
            ) from exc
        except AcpRejectedError as exc:
            raise SubmissionRejectedError(str(exc), "prompt") from exc
        except (AcpDisconnectedError, TimeoutError, ConnectionError, OSError) as exc:
            if not sent:
                raise SubmissionDeferredError(
                    "提交前 Antigravity 通道暂时不可用，稍后重试"
                ) from exc
            raise SubmissionUnknownError(
                "Antigravity submission result is uncertain", "prompt"
            ) from exc
        except Exception as exc:
            if not sent:
                raise SubmissionRejectedError(
                    "Validation failed before submission", "prompt"
                ) from exc
            raise SubmissionUnknownError(
                "Antigravity submission result is uncertain", "prompt"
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
                id="skill-" + hashlib.sha256(f"antigravity:{cmd.name}".encode()).hexdigest(),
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
        for worker in workers:
            worker.close(close_remote=False)
