from __future__ import annotations

import logging
from collections import defaultdict
from collections.abc import Callable, Mapping, Sequence
from threading import Lock
from typing import Protocol, cast

from conflua.application.dto.capabilities import McpCatalog, SkillCatalog, SkillOption
from conflua.application.dto.delivery import (
    InputPage,
    QueueHead,
    QueuePage,
    QueueReceipt,
    QueueRequest,
)
from conflua.application.dto.members import ClosedSession, MemberInterruptResult, SessionInfo
from conflua.application.dto.session_models import (
    SessionModelCatalog,
    SessionModelOption,
    UpdateSessionModel,
)
from conflua.application.errors.delivery import InputHistoryUnavailableError, QueueRejectedError
from conflua.application.errors.members import SessionUnavailableError
from conflua.application.runtimes.ports import (
    ActivityCallbackSupport,
    AgentRuntimeAdapter,
    ExternalQueueSupport,
    LiveSkillSupport,
    ReconnectCallbackSupport,
    SubmissionReceipt,
    as_external_queue,
)
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.runtimes.skills import (
    DiscoveredSkill,
    deduplicate_discovered_skills,
    discover_fallback_skills,
    discover_runtime_skills,
    filter_live_skill_aliases,
    is_newer,
    sort_skill_options,
)

logger = logging.getLogger(__name__)


class LocalSkillDiscovery(Protocol):
    def __call__(
        self,
        workspace_path: str,
        /,
        *,
        runtimes: Sequence[AgentRuntime] | None = None,
    ) -> Sequence[DiscoveredSkill] | SkillCatalog: ...


def _default_local_skill_discovery(
    workspace_path: str,
    *,
    runtimes: Sequence[AgentRuntime] | None = None,
) -> list[DiscoveredSkill]:
    if not runtimes:
        return discover_fallback_skills(workspace_path)
    discovered: list[DiscoveredSkill] = []
    for runtime in dict.fromkeys(runtimes):
        discovered.extend(discover_runtime_skills(workspace_path, runtime))
    return discovered


class RuntimeRouter:
    """Single registry and routing facade across all configured agent runtimes."""

    def __init__(
        self,
        adapters: Mapping[AgentRuntime, AgentRuntimeAdapter],
        *,
        default_runtime: AgentRuntime = "codex",
        runtime_lookup: Callable[[str], AgentRuntime | None] | None = None,
        batch_runtime_lookup: Callable[[Sequence[str]], dict[str, AgentRuntime]] | None = None,
        local_skill_discovery: LocalSkillDiscovery = _default_local_skill_discovery,
    ) -> None:
        if not adapters:
            raise ValueError("At least one agent runtime adapter must be registered")
        if default_runtime not in adapters:
            raise ValueError(f"Default runtime {default_runtime!r} is not registered")
        self._adapters: dict[AgentRuntime, AgentRuntimeAdapter] = dict(adapters)
        self._default_runtime: AgentRuntime = default_runtime
        self._runtime_lookup = runtime_lookup
        self._batch_runtime_lookup = batch_runtime_lookup
        self._local_skill_discovery = local_skill_discovery
        self._cache: dict[str, AgentRuntime] = {}
        self._lock = Lock()

    def register(self, session_id: str, runtime: AgentRuntime) -> None:
        with self._lock:
            self._cache[session_id] = runtime

    def adapter(self, runtime: AgentRuntime | None = None) -> AgentRuntimeAdapter:
        selected = runtime or self._default_runtime
        found = self._adapters.get(selected)
        if found is None:
            raise SessionUnavailableError(
                f"不支持的智能体运行时：{selected}", code="runtime_unavailable"
            )
        return found

    def resolve_runtime(
        self, session_id: str, *, explicit: AgentRuntime | None = None
    ) -> AgentRuntime:
        if explicit is not None:
            return explicit
        with self._lock:
            cached = self._cache.get(session_id)
        if cached is not None:
            return cached
        if self._runtime_lookup is not None:
            stored = self._runtime_lookup(session_id)
            if stored is not None and stored in self._adapters:
                self.register(session_id, stored)
                return stored
        return self._default_runtime

    def _adapter_for_session(
        self, session_id: str, *, explicit: AgentRuntime | None = None
    ) -> AgentRuntimeAdapter:
        return self.adapter(self.resolve_runtime(session_id, explicit=explicit))

    def _resolve_batch(self, session_ids: Sequence[str]) -> dict[AgentRuntime, list[str]]:
        unique_ids = list(dict.fromkeys(session_ids))
        missing: list[str] = []
        resolved: dict[str, AgentRuntime] = {}
        with self._lock:
            for sid in unique_ids:
                cached = self._cache.get(sid)
                if cached is not None:
                    resolved[sid] = cached
                else:
                    missing.append(sid)
        if missing and self._batch_runtime_lookup is not None:
            found = self._batch_runtime_lookup(missing)
            with self._lock:
                for sid, runtime in found.items():
                    if runtime in self._adapters:
                        self._cache[sid] = runtime
                        resolved[sid] = runtime
        grouped: dict[AgentRuntime, list[str]] = defaultdict(list)
        for sid in unique_ids:
            selected_runtime: AgentRuntime | None = resolved.get(sid)
            if selected_runtime is None and self._runtime_lookup is not None:
                looked_up = self._runtime_lookup(sid)
                if looked_up is not None and looked_up in self._adapters:
                    selected_runtime = looked_up
                    self.register(sid, looked_up)
            grouped[selected_runtime or self._default_runtime].append(sid)
        return grouped

    # -- SessionDriver -----------------------------------------------------

    def list_sessions(
        self, working_path: str | None = None, *, runtime: AgentRuntime | None = None
    ) -> list[SessionInfo]:
        adapter = self.adapter(runtime)
        sessions = adapter.list_sessions(working_path)
        for info in sessions:
            self.register(info.id, info.runtime)
        return sessions

    def find_session(
        self, thread_id: str, *, runtime: AgentRuntime | None = None
    ) -> SessionInfo | None:
        if runtime is not None:
            info = self.adapter(runtime).find_session(thread_id)
            if info is not None:
                self.register(info.id, info.runtime)
            return info

        primary = self.resolve_runtime(thread_id)
        candidates = [primary, *(rt for rt in self._adapters if rt != primary)]
        last_error: Exception | None = None
        for candidate in candidates:
            try:
                info = self._adapters[candidate].find_session(thread_id)
            except Exception as exc:
                last_error = exc
                continue
            if info is not None:
                self.register(info.id, info.runtime)
                return info
        if last_error is not None:
            raise last_error
        return None

    def connected_sessions(self, session_ids: frozenset[str]) -> list[SessionInfo]:
        if not session_ids:
            return []
        result: list[SessionInfo] = []
        for runtime, ids in self._resolve_batch(sorted(session_ids)).items():
            result.extend(self._adapters[runtime].connected_sessions(frozenset(ids)))
        return result

    def active_managed_session_ids(self) -> list[str]:
        active: dict[str, AgentRuntime] = {}
        for runtime, adapter in self._adapters.items():
            worker_ids = getattr(adapter, "active_worker_session_ids", None)
            if callable(worker_ids):
                for session_id in worker_ids():
                    active.setdefault(session_id, runtime)
        with self._lock:
            self._cache.update(active)
        return list(active)

    def create_session(
        self,
        working_path: str,
        model: str,
        *,
        runtime: AgentRuntime | None = None,
        reasoning_effort: str | None = None,
    ) -> SessionInfo:
        info = self.adapter(runtime).create_session(
            working_path, model, reasoning_effort=reasoning_effort
        )
        self.register(info.id, info.runtime)
        return info

    def close_session(self, thread_id: str) -> ClosedSession:
        return self._adapter_for_session(thread_id).close_session(thread_id)

    def close_session_on_removal(self, thread_id: str) -> ClosedSession:
        adapter = self._adapter_for_session(thread_id)
        close_on_removal = getattr(adapter, "close_session_on_removal", None)
        if callable(close_on_removal):
            return cast(ClosedSession, close_on_removal(thread_id))
        return adapter.close_session(thread_id)

    def rename_session(self, session_id: str, name: str) -> SessionInfo:
        return self._adapter_for_session(session_id).rename_session(session_id, name)

    def inspect(self, thread_id: str, *, runtime: AgentRuntime | None = None) -> SessionInfo:
        info = self._adapter_for_session(thread_id, explicit=runtime).inspect(thread_id)
        self.register(info.id, info.runtime)
        return info

    def inspect_sessions(
        self,
        thread_ids: Sequence[str],
        *,
        cancelled: Callable[[], bool] | None = None,
        include_offline: bool = True,
    ) -> dict[str, SessionInfo | Exception]:
        if not thread_ids or (cancelled is not None and cancelled()):
            return {}
        results: dict[str, SessionInfo | Exception] = {}
        for runtime, ids in self._resolve_batch(thread_ids).items():
            if cancelled is not None and cancelled():
                return results
            try:
                outcomes = self._adapters[runtime].inspect_sessions(
                    ids, cancelled=cancelled, include_offline=include_offline
                )
            except Exception as exc:
                results.update(dict.fromkeys(ids, exc))
                continue
            for sid, outcome in outcomes.items():
                if isinstance(outcome, SessionInfo):
                    self.register(outcome.id, outcome.runtime)
                results[sid] = outcome
        return results

    def interrupt(self, thread_id: str) -> MemberInterruptResult:
        return self._adapter_for_session(thread_id).interrupt(thread_id)

    def resume_session(self, session_id: str, *, cwd: str | None = None) -> SessionInfo:
        runtime = self.resolve_runtime(session_id)
        try:
            info = self.adapter(runtime).resume_session(session_id, cwd=cwd)
        except SessionUnavailableError as exc:
            if exc.phase is None:
                exc.phase = "resolve_runtime"
            if exc.session_id is None:
                exc.session_id = session_id
            if exc.runtime is None:
                exc.runtime = runtime
            raise
        self.register(info.id, info.runtime)
        return info

    def list_models(self, *, runtime: AgentRuntime | None = None) -> list[SessionModelOption]:
        return self.adapter(runtime).list_models()

    def model_catalog(self, thread_id: str) -> SessionModelCatalog:
        return self._adapter_for_session(thread_id).model_catalog(thread_id)

    def update_model(self, thread_id: str, request: UpdateSessionModel) -> SessionModelCatalog:
        return self._adapter_for_session(thread_id).update_model(thread_id, request)

    # -- DeliveryDriver / ExternalQueueSupport -----------------------------

    def submit(
        self, thread_id: str, client_message_id: str, request: QueueRequest
    ) -> SubmissionReceipt:
        return self._adapter_for_session(thread_id).submit(thread_id, client_message_id, request)

    def external_queue(self, session_id: str) -> ExternalQueueSupport | None:
        return as_external_queue(self._adapter_for_session(session_id))

    def enqueue(
        self, thread_id: str, client_message_id: str, request: QueueRequest
    ) -> QueueReceipt:
        queue = self.external_queue(thread_id)
        if queue is None:
            raise QueueRejectedError("当前会话运行时不支持外部队列入队")
        return queue.enqueue(thread_id, client_message_id, request)

    def delete(self, thread_id: str, queued_submission_id: str) -> bool:
        queue = self.external_queue(thread_id)
        if queue is None:
            return False
        return queue.delete(thread_id, queued_submission_id)

    def activation_candidate(self, thread_id: str) -> QueueHead | None:
        queue = self.external_queue(thread_id)
        if queue is None:
            return None
        return queue.activation_candidate(thread_id)

    def activate(self, thread_id: str, queued_submission_id: str) -> str:
        queue = self.external_queue(thread_id)
        if queue is None:
            raise QueueRejectedError("当前会话运行时不支持外部队列激活")
        return queue.activate(thread_id, queued_submission_id)

    def read_input_page(self, thread_id: str, cursor: str | None = None) -> InputPage:
        queue = self.external_queue(thread_id)
        if queue is None:
            raise InputHistoryUnavailableError("当前会话运行时无需轮询外部输入历史")
        return queue.read_input_page(thread_id, cursor)

    def read_queue_page(self, thread_id: str, cursor: str | None = None) -> QueuePage:
        queue = self.external_queue(thread_id)
        if queue is None:
            return QueuePage((), None)
        return queue.read_queue_page(thread_id, cursor)

    # -- CapabilityDriver --------------------------------------------------

    def _safe_local_skills(
        self,
        workspace_path: str,
        *,
        runtimes: Sequence[AgentRuntime],
    ) -> list[DiscoveredSkill]:
        try:
            discovered = self._local_skill_discovery(workspace_path, runtimes=runtimes)
        except Exception as exc:
            logger.warning("Local skill discovery failed for %s: %s", workspace_path, exc)
            return []
        if isinstance(discovered, SkillCatalog):
            return [DiscoveredSkill(option=skill) for skill in discovered.skills]
        return list(discovered)

    def _discover_runtime_skills(
        self,
        workspace_path: str,
        runtime: AgentRuntime,
        *,
        force_reload: bool = False,
    ) -> tuple[dict[str, DiscoveredSkill], dict[str, str]]:
        adapter = self.adapter(runtime)
        if runtime == "codex":
            try:
                codex_catalog = adapter.list_skills(workspace_path, force_reload=force_reload)
            except Exception as exc:
                logger.warning(
                    "Skill catalog unavailable for runtime=%s; falling back to local discovery: %s",
                    runtime,
                    exc,
                )
            else:
                disk_skills = self._safe_local_skills(workspace_path, runtimes=(runtime,))
                by_bucket: dict[tuple[bool, str], DiscoveredSkill] = {}
                for candidate in disk_skills:
                    bucket_key = (
                        candidate.option.scope == "repo",
                        candidate.option.name.casefold(),
                    )
                    existing = by_bucket.get(bucket_key)
                    if existing is None or is_newer(candidate, existing):
                        by_bucket[bucket_key] = candidate
                by_name = deduplicate_discovered_skills(disk_skills)
                enriched: list[DiscoveredSkill] = []
                for option in codex_catalog.skills:
                    key = option.name.casefold()
                    meta = by_bucket.get((option.scope == "repo", key)) or by_name.get(key)
                    enriched.append(
                        DiscoveredSkill(
                            option=option,
                            version_raw=meta.version_raw if meta is not None else None,
                            mtime=meta.mtime if meta is not None else None,
                        )
                    )
                deduped = deduplicate_discovered_skills(enriched)
                authoritative_ids = {
                    key: item.option.id for key, item in deduped.items() if item.option.enabled
                }
                return deduped, authoritative_ids
            disk_skills = self._safe_local_skills(workspace_path, runtimes=(runtime,))
            return deduplicate_discovered_skills(disk_skills), {}

        live_skills: list[DiscoveredSkill] = []
        try:
            live_catalog = (
                adapter.list_live_skills(workspace_path)
                if isinstance(adapter, LiveSkillSupport)
                else adapter.list_skills(workspace_path, force_reload=force_reload)
            )
            live_skills = [DiscoveredSkill(option=skill) for skill in live_catalog.skills]
        except Exception as exc:
            logger.warning(
                "Skill catalog unavailable for runtime=%s; falling back to local discovery: %s",
                runtime,
                exc,
            )
        disk_skills = self._safe_local_skills(workspace_path, runtimes=(runtime,))
        filtered_live = filter_live_skill_aliases(live_skills, disk_skills)
        return deduplicate_discovered_skills((*filtered_live, *disk_skills)), {}

    def list_skills(
        self,
        workspace_path: str,
        *,
        force_reload: bool = False,
        runtime: AgentRuntime | None = None,
        runtimes: Sequence[AgentRuntime] | None = None,
    ) -> SkillCatalog:
        targets: list[AgentRuntime] = []
        if runtimes is not None:
            for item in runtimes:
                if item not in targets:
                    targets.append(item)
        if runtime is not None and runtime not in targets:
            targets.append(runtime)

        for target in targets:
            self.adapter(target)

        if not targets:
            fallback = deduplicate_discovered_skills(
                self._safe_local_skills(workspace_path, runtimes=())
            )
            return SkillCatalog(
                skills=sort_skill_options(item.option for item in fallback.values()),
                errors=[],
            )

        if len(targets) == 1:
            deduped, _ = self._discover_runtime_skills(
                workspace_path, targets[0], force_reload=force_reload
            )
            return SkillCatalog(
                skills=sort_skill_options(item.option for item in deduped.values()),
                errors=[],
            )

        ordered_targets = sorted(targets)
        per_runtime: dict[AgentRuntime, dict[str, DiscoveredSkill]] = {}
        codex_authoritative_ids: dict[str, str] = {}
        for target in ordered_targets:
            deduped, auth_ids = self._discover_runtime_skills(
                workspace_path, target, force_reload=force_reload
            )
            per_runtime[target] = {
                key: item for key, item in deduped.items() if item.option.enabled
            }
            if target == "codex":
                codex_authoritative_ids = auth_ids

        common_keys = set.intersection(*(set(items) for items in per_runtime.values()))
        if not common_keys:
            return SkillCatalog(skills=[], errors=[])

        intersected: list[SkillOption] = []
        for key in sorted(common_keys):
            winner = per_runtime[ordered_targets[0]][key]
            for target in ordered_targets[1:]:
                candidate = per_runtime[target][key]
                if is_newer(candidate, winner):
                    winner = candidate
            option = winner.option
            codex_id = codex_authoritative_ids.get(key)
            if codex_id is not None and option.id != codex_id:
                option = option.model_copy(update={"id": codex_id})
            intersected.append(option)

        return SkillCatalog(skills=sort_skill_options(intersected), errors=[])

    def list_mcp_servers(self, thread_id: str) -> McpCatalog:
        return self._adapter_for_session(thread_id).list_mcp_servers(thread_id)

    # -- Lifecycle ---------------------------------------------------------

    def set_reconnect_callback(self, callback: Callable[[], None] | None) -> None:
        for adapter in self._adapters.values():
            if isinstance(adapter, ReconnectCallbackSupport):
                adapter.set_reconnect_callback(callback)

    def set_activity_callback(self, callback: Callable[[str], None] | None) -> None:
        for adapter in self._adapters.values():
            if isinstance(adapter, ActivityCallbackSupport):
                adapter.set_activity_callback(callback)

    def close(self) -> None:
        for adapter in self._adapters.values():
            adapter.close()
