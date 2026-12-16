from collections.abc import Callable, Sequence
from dataclasses import replace
from unittest.mock import Mock, call

import pytest

from conflua.application.dto.capabilities import McpCatalog, SkillCatalog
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
from conflua.application.errors.members import SessionRenameUnsupportedError
from conflua.application.runtimes.ports import SubmissionReceipt
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.runtimes.router import RuntimeRouter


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
