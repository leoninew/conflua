from collections.abc import Callable, Sequence
from dataclasses import replace
from unittest.mock import Mock, call

import pytest

from conflua.application.dto.capabilities import McpCatalog, SkillCatalog, SkillOption
from conflua.application.dto.delivery import (
    DirectReceipt,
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
from conflua.application.errors.members import (
    SessionRenameUnsupportedError,
    SessionUnavailableError,
)
from conflua.application.runtimes.ports import SubmissionReceipt
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.runtimes.router import RuntimeRouter
from conflua.infrastructure.runtimes.skills import DiscoveredSkill


class _FakeCodexAdapter:
    runtime: AgentRuntime = "codex"

    def __init__(self) -> None:
        self.closed = False
        self.sessions: dict[str, SessionInfo] = {}

    def list_sessions(self, working_path: str | None = None) -> list[SessionInfo]:
        return list(self.sessions.values())

    def find_session(self, session_id: str) -> SessionInfo | None:
        return self.sessions.get(session_id)

    def connected_sessions(self, session_ids: frozenset[str]) -> list[SessionInfo]:
        return [info for sid, info in self.sessions.items() if sid in session_ids]

    def create_session(
        self,
        working_path: str,
        model: str,
        *,
        reasoning_effort: str | None = None,
    ) -> SessionInfo:
        info = SessionInfo(
            id="codex-1",
            provider="openai",
            name="Codex",
            status="idle",
            model=model,
            reasoning_effort=reasoning_effort,
            cwd=working_path,
            runtime="codex",
        )
        self.sessions[info.id] = info
        return info

    def close_session(self, session_id: str) -> ClosedSession:
        return ClosedSession(session_id=session_id, status="closed")

    def rename_session(self, session_id: str, name: str) -> SessionInfo:
        info = replace(self.sessions[session_id], name=name)
        self.sessions[session_id] = info
        return info

    def inspect(self, session_id: str) -> SessionInfo:
        return self.sessions[session_id]

    def inspect_sessions(
        self,
        session_ids: Sequence[str],
        *,
        cancelled: Callable[[], bool] | None = None,
        include_offline: bool = True,
    ) -> dict[str, SessionInfo | Exception]:
        return {sid: self.sessions[sid] for sid in session_ids if sid in self.sessions}

    def interrupt(self, session_id: str) -> MemberInterruptResult:
        return MemberInterruptResult(status="interrupted", turn_id="codex-turn")

    def resume_session(self, session_id: str, *, cwd: str | None = None) -> SessionInfo:
        del cwd
        return self.sessions[session_id]

    def list_models(self) -> list[SessionModelOption]:
        return [
            SessionModelOption(
                id="gpt", model="openai/gpt", display_name="GPT", description="Codex model"
            )
        ]

    def model_catalog(self, session_id: str) -> SessionModelCatalog:
        return SessionModelCatalog(
            session_id=session_id,
            provider="openai",
            current_model="openai/gpt",
            models=self.list_models(),
        )

    def update_model(self, session_id: str, request: UpdateSessionModel) -> SessionModelCatalog:
        return self.model_catalog(session_id)

    def submit(
        self, session_id: str, client_message_id: str, request: QueueRequest
    ) -> SubmissionReceipt:
        return QueueReceipt("q-1", {"id": "q-1"})

    def enqueue(
        self, thread_id: str, client_message_id: str, request: QueueRequest
    ) -> QueueReceipt:
        return QueueReceipt("q-1", {"id": "q-1"})

    def delete(self, thread_id: str, queued_submission_id: str) -> bool:
        return True

    def activation_candidate(self, thread_id: str) -> QueueHead | None:
        return None

    def activate(self, thread_id: str, queued_submission_id: str) -> str:
        return "turn-1"

    def read_input_page(self, thread_id: str, cursor: str | None = None) -> InputPage:
        return InputPage((), None)

    def read_queue_page(self, thread_id: str, cursor: str | None = None) -> QueuePage:
        return QueuePage((), None)

    def list_skills(self, workspace_path: str, *, force_reload: bool = False) -> SkillCatalog:
        return SkillCatalog(skills=[], errors=[])

    def list_mcp_servers(self, session_id: str) -> McpCatalog:
        return McpCatalog(servers=[])

    def close(self) -> None:
        self.closed = True


class _FakeAntigravityAdapter:
    runtime: AgentRuntime = "antigravity"

    def __init__(self) -> None:
        self.closed = False
        self.sessions: dict[str, SessionInfo] = {}

    def list_sessions(self, working_path: str | None = None) -> list[SessionInfo]:
        return list(self.sessions.values())

    def find_session(self, session_id: str) -> SessionInfo | None:
        return self.sessions.get(session_id)

    def connected_sessions(self, session_ids: frozenset[str]) -> list[SessionInfo]:
        return [info for sid, info in self.sessions.items() if sid in session_ids]

    def create_session(
        self,
        working_path: str,
        model: str,
        *,
        reasoning_effort: str | None = None,
    ) -> SessionInfo:
        info = SessionInfo(
            id="agy-1",
            provider="antigravity",
            name="Agy",
            status="idle",
            model=model,
            reasoning_effort=reasoning_effort,
            cwd=working_path,
            runtime="antigravity",
        )
        self.sessions[info.id] = info
        return info

    def close_session(self, session_id: str) -> ClosedSession:
        return ClosedSession(session_id=session_id, status="closed")

    def rename_session(self, session_id: str, name: str) -> SessionInfo:
        raise SessionRenameUnsupportedError()

    def inspect(self, session_id: str) -> SessionInfo:
        return self.sessions[session_id]

    def inspect_sessions(
        self,
        session_ids: Sequence[str],
        *,
        cancelled: Callable[[], bool] | None = None,
        include_offline: bool = True,
    ) -> dict[str, SessionInfo | Exception]:
        return {sid: self.sessions[sid] for sid in session_ids if sid in self.sessions}

    def interrupt(self, session_id: str) -> MemberInterruptResult:
        return MemberInterruptResult(status="interrupted", turn_id="acp-1")

    def resume_session(self, session_id: str, *, cwd: str | None = None) -> SessionInfo:
        del cwd
        return self.sessions[session_id]

    def list_models(self) -> list[SessionModelOption]:
        return [
            SessionModelOption(
                id="gemini",
                model="gemini-4-neon-high",
                display_name="Gemini 4 Neon (High)",
                description="",
            )
        ]

    def model_catalog(self, session_id: str) -> SessionModelCatalog:
        return SessionModelCatalog(
            session_id=session_id,
            provider="antigravity",
            current_model="gemini-4-neon-high",
            models=self.list_models(),
        )

    def update_model(self, session_id: str, request: UpdateSessionModel) -> SessionModelCatalog:
        return self.model_catalog(session_id)

    def submit(
        self, session_id: str, client_message_id: str, request: QueueRequest
    ) -> SubmissionReceipt:
        return DirectReceipt(client_message_id, "acp-1")

    def list_skills(self, workspace_path: str, *, force_reload: bool = False) -> SkillCatalog:
        return SkillCatalog(skills=[], errors=[])

    def list_mcp_servers(self, session_id: str) -> McpCatalog:
        return McpCatalog(servers=[])

    def close(self) -> None:
        self.closed = True


class _CallbackCodexAdapter(_FakeCodexAdapter):
    def __init__(self) -> None:
        super().__init__()
        self.set_activity_callback = Mock()
        self.set_reconnect_callback = Mock()


class _CallbackAntigravityAdapter(_FakeAntigravityAdapter):
    def __init__(self) -> None:
        super().__init__()
        self.set_activity_callback = Mock()


def test_runtime_router_discovers_and_routes_unbound_managed_sessions(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    codex = _FakeCodexAdapter()

    class ManagedAdapter(_FakeAntigravityAdapter):
        def active_worker_session_ids(self) -> list[str]:
            return ["managed-1", "managed-2", "managed-1"]

    managed = ManagedAdapter()
    close_session = Mock(return_value=ClosedSession(session_id="managed-1", status="closed"))
    monkeypatch.setattr(managed, "close_session", close_session)
    router = RuntimeRouter({"codex": codex, "antigravity": managed})

    assert router.active_managed_session_ids() == ["managed-1", "managed-2"]
    router.close_session("managed-1")
    close_session.assert_called_once_with("managed-1")


@pytest.mark.parametrize("agy_supports_callback", [True, False])
def test_runtime_router_sets_and_clears_activity_callback_on_supporting_adapters(
    agy_supports_callback: bool,
) -> None:
    codex = _CallbackCodexAdapter()
    agy = _CallbackAntigravityAdapter() if agy_supports_callback else _FakeAntigravityAdapter()
    router = RuntimeRouter({"codex": codex, "antigravity": agy})
    callback = Mock()

    router.set_activity_callback(callback)
    router.set_reconnect_callback(callback)
    router.set_reconnect_callback(None)
    assert codex.set_reconnect_callback.call_args_list == [call(callback), call(None)]
    router.set_activity_callback(None)
    assert codex.set_activity_callback.call_args_list == [call(callback), call(None)]
    if isinstance(agy, _CallbackAntigravityAdapter):
        assert agy.set_activity_callback.call_args_list == [call(callback), call(None)]


def test_runtime_router_dispatches_sessions_delivery_and_external_queue_by_runtime() -> None:
    codex = _FakeCodexAdapter()
    agy = _FakeAntigravityAdapter()
    lookup = Mock(side_effect=lambda sid: "antigravity" if sid == "agy-1" else "codex")
    router = RuntimeRouter({"codex": codex, "antigravity": agy}, runtime_lookup=lookup)

    assert router.list_models()[0].model == "openai/gpt"
    assert router.list_models(runtime="antigravity")[0].model == "gemini-4-neon-high"

    c_info = router.create_session("/ws", "openai/gpt", runtime="codex", reasoning_effort="high")
    a_info = router.create_session(
        "/ws", "gemini-4-neon", runtime="antigravity", reasoning_effort="medium"
    )
    assert c_info.runtime == "codex" and c_info.reasoning_effort == "high"
    assert a_info.runtime == "antigravity" and a_info.reasoning_effort == "medium"

    assert isinstance(router.submit("codex-1", "cm-1", QueueRequest("hi", "/ws")), QueueReceipt)
    assert isinstance(router.submit("agy-1", "cm-2", QueueRequest("hi", "/ws")), DirectReceipt)

    assert router.external_queue("codex-1") is codex
    assert router.external_queue("agy-1") is None

    inspected = router.inspect_sessions(["codex-1", "agy-1"])
    assert inspected["codex-1"] == c_info
    assert inspected["agy-1"] == a_info
    assert router.rename_session("codex-1", "New name").can_rename
    assert codex.sessions["codex-1"].name == "New name"
    assert not a_info.can_rename
    with pytest.raises(SessionRenameUnsupportedError):
        router.rename_session("agy-1", "New name")

    router.close()
    assert codex.closed and agy.closed


def test_light_inspection_keeps_omissions_when_another_runtime_fails(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    codex = _FakeCodexAdapter()
    agy = _FakeAntigravityAdapter()
    router = RuntimeRouter({"codex": codex, "antigravity": agy})
    router.register("hosted", "antigravity")
    failure = TimeoutError()
    monkeypatch.setattr(codex, "inspect_sessions", Mock(side_effect=failure))
    inspect = Mock(return_value={})
    monkeypatch.setattr(agy, "inspect_sessions", inspect)
    assert router.inspect_sessions(["shared", "hosted"], include_offline=False) == {
        "shared": failure
    }
    inspect.assert_called_once_with(["hosted"], cancelled=None, include_offline=False)


def test_runtime_router_find_session_probes_registered_adapters() -> None:
    codex = _FakeCodexAdapter()
    agy = _FakeAntigravityAdapter()
    agy.create_session("/ws", "gemini-4-neon-high")
    router = RuntimeRouter({"codex": codex, "antigravity": agy})

    found = router.find_session("agy-1")
    assert found is not None and found.runtime == "antigravity"
    assert router.resolve_runtime("agy-1") == "antigravity"

    with pytest.raises(ValueError):
        RuntimeRouter({}, default_runtime="codex")


def test_runtime_router_close_session_on_removal_prefers_fast_path_with_fallback(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    codex = _FakeCodexAdapter()
    agy = _FakeAntigravityAdapter()
    close_codex = Mock(return_value=ClosedSession(session_id="codex-1", status="closed"))
    close_agy_removal = Mock(return_value=ClosedSession(session_id="agy-1", status="closed"))
    close_agy_direct = Mock(return_value=ClosedSession(session_id="agy-1", status="closed"))
    monkeypatch.setattr(codex, "close_session", close_codex)
    monkeypatch.setattr(agy, "close_session_on_removal", close_agy_removal, raising=False)
    monkeypatch.setattr(agy, "close_session", close_agy_direct)
    router = RuntimeRouter(
        {"codex": codex, "antigravity": agy},
        runtime_lookup=lambda sid: "antigravity" if sid == "agy-1" else "codex",
    )

    assert router.close_session_on_removal("agy-1").status == "closed"
    close_agy_removal.assert_called_once_with("agy-1")
    close_agy_direct.assert_not_called()

    assert router.close_session_on_removal("codex-1").status == "closed"
    close_codex.assert_called_once_with("codex-1")


def _skill(
    skill_id: str,
    name: str,
    *,
    display_name: str | None = None,
    description: str | None = None,
    scope: str = "user",
    source: str = "plugin",
    plugin_id: str | None = None,
    enabled: bool = True,
) -> SkillOption:
    return SkillOption(
        id=skill_id,
        name=name,
        display_name=display_name or name,
        description=description if description is not None else f"{name} desc",
        scope=scope,  # type: ignore[arg-type]
        source=source,  # type: ignore[arg-type]
        plugin_id=plugin_id,
        enabled=enabled,
    )


class _FakeClaudeAdapter(_FakeAntigravityAdapter):
    runtime: AgentRuntime = "claude"

    def __init__(self, live_skills: list[SkillOption] | None = None) -> None:
        super().__init__()
        self._live_skills = live_skills or []

    def list_live_skills(self, workspace_path: str) -> SkillCatalog:
        del workspace_path
        return SkillCatalog(skills=list(self._live_skills))


def test_runtime_router_list_skills_never_fails_when_all_agents_unavailable(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    codex = _FakeCodexAdapter()
    agy = _FakeAntigravityAdapter()
    claude = _FakeClaudeAdapter()
    monkeypatch.setattr(codex, "list_skills", Mock(side_effect=FileNotFoundError("codex missing")))
    monkeypatch.setattr(agy, "list_skills", Mock(side_effect=RuntimeError("agy offline")))
    claude_cold_probe = Mock(side_effect=AssertionError("must not cold-probe Claude"))
    monkeypatch.setattr(claude, "list_skills", claude_cold_probe)

    repo_skill = _skill("skill-repo", "orbit-build-deploy", scope="repo", source="repo")
    bundled_skill = _skill("skill-bundled", "conflua:conflua", scope="user", source="plugin")
    seen_calls: list[Sequence[AgentRuntime] | None] = []

    def fake_local(
        _ws: str, *, runtimes: Sequence[AgentRuntime] | None = None
    ) -> list[DiscoveredSkill]:
        seen_calls.append(runtimes)
        if not runtimes:
            return [
                DiscoveredSkill(option=bundled_skill, mtime=10.0, is_bundled=True),
                DiscoveredSkill(option=repo_skill, mtime=10.0),
            ]
        return [DiscoveredSkill(option=repo_skill, mtime=10.0)]

    router = RuntimeRouter(
        {"codex": codex, "antigravity": agy, "claude": claude},
        local_skill_discovery=fake_local,
    )

    fallback = router.list_skills("/ws")
    assert [s.id for s in fallback.skills] == ["skill-repo", "skill-bundled"]
    assert fallback.errors == []

    for rt in ("codex", "antigravity", "claude"):
        catalog = router.list_skills("/ws", runtime=rt)
        assert [s.id for s in catalog.skills] == ["skill-repo"]
        assert catalog.errors == []

    multi = router.list_skills("/ws", runtimes=("antigravity", "codex", "claude"))
    assert [s.id for s in multi.skills] == ["skill-repo"]
    assert multi.errors == []
    claude_cold_probe.assert_not_called()
    assert seen_calls[0] == ()


def test_runtime_router_single_runtime_scoping_ordering_and_claude_no_cold_probe(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    codex = _FakeCodexAdapter()
    agy = _FakeAntigravityAdapter()
    claude = _FakeClaudeAdapter(
        live_skills=[
            _skill("skill-claude-live-only", "claude:live-only", source="user"),
            _skill(
                "skill-claude-live-dup", "conflua:lead", description="Live stale", source="user"
            ),
        ]
    )

    # Codex RPC returns duplicate repo + user for same name; disk enrichment picks newer one
    codex_rpc_repo = _skill(
        "skill-codex-repo-id",
        "deploy",
        description="Codex repo old",
        scope="repo",
        source="repo",
    )
    codex_rpc_user = _skill(
        "skill-codex-user-id",
        "deploy",
        description="Codex user v2",
        scope="user",
        source="user",
    )
    codex_rpc_repo_other = _skill(
        "skill-codex-alpha-repo",
        "alpha-repo",
        scope="repo",
        source="repo",
    )
    monkeypatch.setattr(
        codex,
        "list_skills",
        Mock(
            return_value=SkillCatalog(skills=[codex_rpc_user, codex_rpc_repo, codex_rpc_repo_other])
        ),
    )
    monkeypatch.setattr(
        agy,
        "list_skills",
        Mock(return_value=SkillCatalog(skills=[_skill("skill-agy-cmd", "plan", source="user")])),
    )
    claude_cold_probe = Mock(side_effect=AssertionError("must not cold-probe Claude"))
    monkeypatch.setattr(claude, "list_skills", claude_cold_probe)

    def fake_local(
        _ws: str, *, runtimes: Sequence[AgentRuntime] | None = None
    ) -> list[DiscoveredSkill]:
        if runtimes == ("codex",):
            return [
                DiscoveredSkill(option=codex_rpc_repo, version_raw="1.0.0", mtime=100.0),
                DiscoveredSkill(option=codex_rpc_user, version_raw="2.0.0", mtime=50.0),
                DiscoveredSkill(
                    option=_skill("skill-codex-unlisted", "unlisted-disk-only"),
                    version_raw="1.0.0",
                    mtime=500.0,
                ),
            ]
        if runtimes == ("claude",):
            return [
                DiscoveredSkill(
                    option=_skill(
                        "skill-claude-disk-lead",
                        "conflua:lead",
                        description="Disk fresh",
                        scope="user",
                        source="plugin",
                        plugin_id="conflua@conflua-local",
                    ),
                    version_raw="1.0.0",
                    mtime=200.0,
                ),
                DiscoveredSkill(
                    option=_skill("skill-claude-repo", "zeta-repo", scope="repo", source="repo"),
                    mtime=100.0,
                ),
            ]
        if runtimes == ("antigravity",):
            return [
                DiscoveredSkill(
                    option=_skill("skill-agy-repo", "repo-task", scope="repo", source="repo"),
                    mtime=100.0,
                ),
                DiscoveredSkill(
                    option=_skill("skill-agy-only", "agy:only", scope="user", source="plugin"),
                    mtime=100.0,
                ),
            ]
        return []

    router = RuntimeRouter(
        {"codex": codex, "antigravity": agy, "claude": claude},
        local_skill_discovery=fake_local,
    )

    codex_catalog = router.list_skills("/ws", runtime="codex")
    # Codex RPC is authoritative (disk-only excluded); deploy deduplicates to v2.0.0; repo first
    assert [(s.scope, s.name, s.id) for s in codex_catalog.skills] == [
        ("repo", "alpha-repo", "skill-codex-alpha-repo"),
        ("user", "deploy", "skill-codex-user-id"),
    ]

    claude_catalog = router.list_skills("/ws", runtime="claude", force_reload=True)
    claude_cold_probe.assert_not_called()
    # Repo first, disk metadata wins over live stale duplicate, live-only preserved
    assert [(s.scope, s.name, s.description) for s in claude_catalog.skills] == [
        ("repo", "zeta-repo", "zeta-repo desc"),
        ("user", "claude:live-only", "claude:live-only desc"),
        ("user", "conflua:lead", "Disk fresh"),
    ]

    agy_catalog = router.list_skills("/ws", runtime="antigravity")
    assert [(s.scope, s.name) for s in agy_catalog.skills] == [
        ("repo", "repo-task"),
        ("user", "agy:only"),
        ("user", "plan"),
    ]


def test_runtime_router_multi_runtime_intersection_preserves_codex_id_and_latest_metadata(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    codex = _FakeCodexAdapter()
    agy = _FakeAntigravityAdapter()
    claude = _FakeClaudeAdapter()

    codex_common = _skill(
        "skill-codex-rpc-commit",
        "best-practices:dev-commit",
        display_name="Dev Commit v1",
        description="Old Codex description",
        scope="user",
        source="plugin",
        plugin_id="best-practices@codex",
        enabled=True,
    )
    codex_repo_shared = _skill(
        "skill-codex-rpc-repo",
        "orbit-build-deploy",
        description="Codex repo desc",
        scope="repo",
        source="repo",
        enabled=True,
    )
    codex_disabled = _skill(
        "skill-codex-rpc-disabled",
        "disabled-skill",
        scope="repo",
        source="repo",
        enabled=False,
    )
    codex_only = _skill("skill-codex-only", "codex:exclusive")
    monkeypatch.setattr(
        codex,
        "list_skills",
        Mock(
            return_value=SkillCatalog(
                skills=[codex_common, codex_repo_shared, codex_disabled, codex_only]
            )
        ),
    )
    monkeypatch.setattr(agy, "list_skills", Mock(return_value=SkillCatalog(skills=[])))
    claude_cold_probe = Mock(side_effect=AssertionError("must not cold-probe Claude"))
    monkeypatch.setattr(claude, "list_skills", claude_cold_probe)

    def fake_local(
        _ws: str, *, runtimes: Sequence[AgentRuntime] | None = None
    ) -> list[DiscoveredSkill]:
        if runtimes == ("codex",):
            return [
                DiscoveredSkill(option=codex_common, version_raw="1.0.0", mtime=100.0),
                DiscoveredSkill(option=codex_repo_shared, version_raw="dev", mtime=100.0),
            ]
        if runtimes == ("antigravity",):
            return [
                DiscoveredSkill(
                    option=_skill(
                        "skill-agy-commit",
                        "Best-Practices:Dev-Commit",
                        display_name="Dev Commit v2",
                        description="Newer AGY v2 description",
                        scope="user",
                        source="plugin",
                        plugin_id="best-practices",
                    ),
                    version_raw="2.0.0",
                    mtime=50.0,
                ),
                DiscoveredSkill(
                    option=_skill(
                        "skill-agy-repo",
                        "orbit-build-deploy",
                        description="Newer AGY repo desc",
                        scope="repo",
                        source="repo",
                    ),
                    version_raw="abc1234",
                    mtime=300.0,
                ),
                DiscoveredSkill(
                    option=_skill("skill-agy-disabled-match", "disabled-skill", scope="repo"),
                    mtime=500.0,
                ),
                DiscoveredSkill(option=_skill("skill-agy-only", "agy:exclusive"), mtime=500.0),
            ]
        return []

    router = RuntimeRouter(
        {"codex": codex, "antigravity": agy, "claude": claude},
        local_skill_discovery=fake_local,
    )

    forward = router.list_skills("/ws", runtimes=("antigravity", "codex"))
    reverse = router.list_skills("/ws", runtimes=("codex", "antigravity"))
    assert forward == reverse
    assert forward.errors == []
    # Enabled common skills only; repo first; newer metadata + Codex authoritative IDs
    assert [(s.scope, s.id, s.display_name, s.description) for s in forward.skills] == [
        ("repo", "skill-codex-rpc-repo", "orbit-build-deploy", "Newer AGY repo desc"),
        ("user", "skill-codex-rpc-commit", "Dev Commit v2", "Newer AGY v2 description"),
    ]
    claude_cold_probe.assert_not_called()


def test_runtime_router_explicit_runtime_falls_back_to_local_and_rejects_unknown(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    codex = _FakeCodexAdapter()
    agy = _FakeAntigravityAdapter()
    monkeypatch.setattr(codex, "list_skills", Mock(side_effect=OSError("Exec format error")))
    monkeypatch.setattr(
        agy,
        "list_skills",
        Mock(return_value=SkillCatalog(skills=[_skill("skill-agy-cmd", "plan", source="user")])),
    )

    local_calls: list[Sequence[AgentRuntime] | None] = []

    def fake_local(_ws: str, *, runtimes: Sequence[AgentRuntime] | None = None) -> SkillCatalog:
        local_calls.append(runtimes)
        return SkillCatalog(skills=[_skill("skill-local", "conflua:lead")])

    router = RuntimeRouter(
        {"codex": codex, "antigravity": agy},
        local_skill_discovery=fake_local,
    )

    codex_catalog = router.list_skills("/ws", runtime="codex")
    assert [s.name for s in codex_catalog.skills] == ["conflua:lead"]
    assert codex_catalog.errors == []

    agy_catalog = router.list_skills("/ws", runtime="antigravity")
    assert [s.name for s in agy_catalog.skills] == ["conflua:lead", "plan"]
    assert local_calls == [("codex",), ("antigravity",)]

    with pytest.raises(SessionUnavailableError):
        router.list_skills("/ws", runtime="grok")
    with pytest.raises(SessionUnavailableError):
        router.list_skills("/ws", runtimes=("codex", "grok"))


def test_runtime_router_antigravity_deduplicates_acp_plugin_bare_aliases_and_keeps_system_commands(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    codex = _FakeCodexAdapter()
    agy = _FakeAntigravityAdapter()

    codex_rpc_specflow = _skill(
        "skill-codex-rpc-specflow",
        "conflua:specflow",
        description="Codex specflow v1",
        scope="user",
        source="plugin",
        plugin_id="conflua@conflua-local",
    )
    codex_rpc_repo = _skill(
        "skill-codex-rpc-orbit",
        "orbit-build-deploy",
        description="Codex repo orbit",
        scope="repo",
        source="repo",
    )
    monkeypatch.setattr(
        codex,
        "list_skills",
        Mock(return_value=SkillCatalog(skills=[codex_rpc_specflow, codex_rpc_repo])),
    )
    monkeypatch.setattr(
        agy,
        "list_skills",
        Mock(
            return_value=SkillCatalog(
                skills=[
                    _skill("skill-acp-specflow", "specflow", scope="system", source="system"),
                    _skill("skill-acp-conflua", "conflua", scope="system", source="system"),
                    _skill(
                        "skill-acp-orbit", "orbit-build-deploy", scope="system", source="system"
                    ),
                    _skill("skill-acp-cua", "cua-driver", scope="system", source="system"),
                    _skill(
                        "skill-acp-guide", "agy-customizations", scope="system", source="system"
                    ),
                    _skill(
                        "skill-acp-compact",
                        "compact",
                        description="Compact conversation",
                        scope="system",
                        source="system",
                    ),
                ]
            )
        ),
    )

    def fake_local(
        _ws: str, *, runtimes: Sequence[AgentRuntime] | None = None
    ) -> list[DiscoveredSkill]:
        if runtimes == ("antigravity",):
            return [
                DiscoveredSkill(
                    option=_skill(
                        "skill-disk-orbit",
                        "orbit-build-deploy",
                        description="Repo orbit",
                        scope="repo",
                        source="repo",
                    ),
                    mtime=200.0,
                ),
                DiscoveredSkill(
                    option=_skill(
                        "skill-disk-cua",
                        "cua-driver",
                        description="User cua-driver",
                        scope="user",
                        source="user",
                    ),
                    mtime=200.0,
                ),
                DiscoveredSkill(
                    option=_skill(
                        "skill-disk-guide",
                        "agy-customizations",
                        description="Builtin guide",
                        scope="system",
                        source="system",
                    ),
                    mtime=200.0,
                ),
                DiscoveredSkill(
                    option=_skill(
                        "skill-disk-conflua",
                        "conflua:conflua",
                        description="Plugin conflua",
                        scope="user",
                        source="plugin",
                        plugin_id="conflua",
                    ),
                    version_raw="0.225.0",
                    mtime=200.0,
                ),
                DiscoveredSkill(
                    option=_skill(
                        "skill-disk-specflow",
                        "conflua:specflow",
                        description="Plugin specflow v2",
                        scope="user",
                        source="plugin",
                        plugin_id="conflua",
                    ),
                    version_raw="0.225.0",
                    mtime=200.0,
                ),
            ]
        if runtimes == ("codex",):
            return [
                DiscoveredSkill(option=codex_rpc_specflow, version_raw="0.220.0", mtime=100.0),
                DiscoveredSkill(option=codex_rpc_repo, mtime=100.0),
            ]
        return []

    router = RuntimeRouter({"codex": codex, "antigravity": agy}, local_skill_discovery=fake_local)

    agy_catalog = router.list_skills("/ws", runtime="antigravity")
    assert [
        (s.scope, s.source, s.name, s.plugin_id, s.description) for s in agy_catalog.skills
    ] == [
        ("repo", "repo", "orbit-build-deploy", None, "Repo orbit"),
        ("system", "system", "agy-customizations", None, "Builtin guide"),
        ("system", "system", "compact", None, "Compact conversation"),
        ("user", "plugin", "conflua:conflua", "conflua", "Plugin conflua"),
        ("user", "plugin", "conflua:specflow", "conflua", "Plugin specflow v2"),
        ("user", "user", "cua-driver", None, "User cua-driver"),
    ]

    shared = router.list_skills("/ws", runtimes=("antigravity", "codex"))
    assert [(s.scope, s.id, s.name, s.description) for s in shared.skills] == [
        ("repo", "skill-codex-rpc-orbit", "orbit-build-deploy", "Repo orbit"),
        ("user", "skill-codex-rpc-specflow", "conflua:specflow", "Plugin specflow v2"),
    ]
