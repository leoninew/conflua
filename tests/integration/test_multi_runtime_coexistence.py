from __future__ import annotations

import logging
import time
from collections.abc import Callable, Sequence
from dataclasses import replace
from pathlib import Path

import pytest
from fastapi.testclient import TestClient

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
from conflua.application.members.service import MemberService
from conflua.application.runtimes.ports import SubmissionReceipt
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.http import create_app
from conflua.bootstrap.preferences import create_preferences_service
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.persistence.dependencies import (
    create_operation_guard,
    create_repository_scope,
)
from conflua.infrastructure.persistence.orm.database import Database
from conflua.infrastructure.runtimes.router import RuntimeRouter

pytestmark = pytest.mark.integration


class FakeCodexAdapter:
    runtime: AgentRuntime = "codex"

    def __init__(self, cwd: str) -> None:
        self.cwd = cwd
        self.sessions: dict[str, SessionInfo] = {}
        self.submitted: list[tuple[str, str, str]] = []
        self.models: dict[str, str] = {}

    def list_sessions(self, working_path: str | None = None) -> list[SessionInfo]:
        del working_path
        return list(self.sessions.values())

    def find_session(self, session_id: str) -> SessionInfo | None:
        return self.sessions.get(session_id)

    def connected_sessions(self, session_ids: frozenset[str]) -> list[SessionInfo]:
        return [info for sid, info in self.sessions.items() if sid in session_ids]

    def create_session(
        self, working_path: str, model: str, *, reasoning_effort: str | None = None
    ) -> SessionInfo:
        sid = f"00000000-0000-4000-8000-{len(self.sessions) + 1:012d}"
        info = SessionInfo(
            sid,
            "codex",
            "Codex Peer",
            "idle",
            model=model,
            reasoning_effort=reasoning_effort,
            cwd=working_path,
        )
        self.sessions[sid] = info
        self.models[sid] = model
        return info

    def close_session(self, session_id: str) -> ClosedSession:
        self.sessions.pop(session_id, None)
        return ClosedSession(session_id=session_id, status="closed")

    def rename_session(self, session_id: str, name: str) -> SessionInfo:
        info = replace(self.sessions[session_id], name=name)
        self.sessions[session_id] = info
        return info

    def inspect(self, session_id: str) -> SessionInfo:
        return self.sessions[session_id]

    def inspect_sessions(
        self, session_ids: Sequence[str], *, cancelled: Callable[[], bool] | None = None
    ) -> dict[str, SessionInfo | Exception]:
        del cancelled
        return {sid: self.sessions[sid] for sid in session_ids if sid in self.sessions}

    def interrupt(self, session_id: str) -> MemberInterruptResult:
        del session_id
        return MemberInterruptResult(status="interrupted", turn_id="codex-turn-1")

    def resume_session(self, session_id: str, *, cwd: str | None = None) -> SessionInfo:
        del cwd
        return self.sessions[session_id]

    def list_models(self) -> list[SessionModelOption]:
        return [
            SessionModelOption(
                id="gpt-5-codex", model="gpt-5-codex", display_name="GPT-5 Codex", description=""
            )
        ]

    def model_catalog(self, session_id: str) -> SessionModelCatalog:
        return SessionModelCatalog(
            session_id=session_id,
            provider="codex",
            current_model=self.models.get(session_id, "gpt-5-codex"),
            models=self.list_models(),
        )

    def update_model(self, session_id: str, request: UpdateSessionModel) -> SessionModelCatalog:
        self.models[session_id] = request.model
        return self.model_catalog(session_id)

    def submit(
        self, session_id: str, client_message_id: str, request: QueueRequest
    ) -> SubmissionReceipt:
        self.submitted.append((session_id, client_message_id, request.text))
        return QueueReceipt(
            id=f"q-{client_message_id}",
            metadata={"id": f"q-{client_message_id}", "clientUserMessageId": client_message_id},
        )

    def enqueue(
        self, thread_id: str, client_message_id: str, request: QueueRequest
    ) -> QueueReceipt:
        self.submitted.append((thread_id, client_message_id, request.text))
        return QueueReceipt(
            id=f"q-{client_message_id}",
            metadata={"id": f"q-{client_message_id}", "clientUserMessageId": client_message_id},
        )

    def delete(self, thread_id: str, queued_submission_id: str) -> bool:
        del thread_id, queued_submission_id
        return True

    def activation_candidate(self, thread_id: str) -> QueueHead | None:
        del thread_id
        return None

    def activate(self, thread_id: str, queued_submission_id: str) -> str:
        del thread_id, queued_submission_id
        return "activated"

    def read_input_page(self, thread_id: str, cursor: str | None = None) -> InputPage:
        del thread_id, cursor
        return InputPage((), None)

    def read_queue_page(self, thread_id: str, cursor: str | None = None) -> QueuePage:
        del thread_id, cursor
        return QueuePage((), None)

    def list_skills(self, workspace_path: str, *, force_reload: bool = False) -> SkillCatalog:
        del workspace_path, force_reload
        return SkillCatalog(skills=[], errors=[])

    def list_mcp_servers(self, session_id: str) -> McpCatalog:
        del session_id
        return McpCatalog(servers=[])

    def close(self) -> None:
        pass


class FakeAntigravityAdapter:
    """Adapter without ExternalQueueSupport returning DirectReceipt."""

    runtime: AgentRuntime = "antigravity"
    id_prefix = "11111111-1111"
    session_title = "Agy Peer"

    def __init__(self, cwd: str) -> None:
        self.cwd = cwd
        self.sessions: dict[str, SessionInfo] = {}
        self.submitted: list[tuple[str, str, str]] = []
        self.models: dict[str, str] = {}

    def list_sessions(self, working_path: str | None = None) -> list[SessionInfo]:
        del working_path
        return list(self.sessions.values())

    def find_session(self, session_id: str) -> SessionInfo | None:
        return self.sessions.get(session_id)

    def connected_sessions(self, session_ids: frozenset[str]) -> list[SessionInfo]:
        return [info for sid, info in self.sessions.items() if sid in session_ids]

    def create_session(
        self, working_path: str, model: str, *, reasoning_effort: str | None = None
    ) -> SessionInfo:
        sid = f"{self.id_prefix}-4000-8000-{len(self.sessions) + 1:012d}"
        info = SessionInfo(
            sid,
            self.runtime,
            self.session_title,
            "idle",
            model=model,
            reasoning_effort=reasoning_effort,
            cwd=working_path,
            runtime=self.runtime,
        )
        self.sessions[sid] = info
        self.models[sid] = model
        return info

    def close_session(self, session_id: str) -> ClosedSession:
        self.sessions.pop(session_id, None)
        return ClosedSession(session_id=session_id, status="closed")

    def rename_session(self, session_id: str, name: str) -> SessionInfo:
        raise SessionRenameUnsupportedError()

    def inspect(self, session_id: str) -> SessionInfo:
        return self.sessions[session_id]

    def inspect_sessions(
        self, session_ids: Sequence[str], *, cancelled: Callable[[], bool] | None = None
    ) -> dict[str, SessionInfo | Exception]:
        del cancelled
        return {sid: self.sessions[sid] for sid in session_ids if sid in self.sessions}

    def interrupt(self, session_id: str) -> MemberInterruptResult:
        del session_id
        return MemberInterruptResult(status="interrupted", turn_id="acp-1")

    def resume_session(self, session_id: str, *, cwd: str | None = None) -> SessionInfo:
        del cwd
        return self.sessions[session_id]

    def list_models(self) -> list[SessionModelOption]:
        return [
            SessionModelOption(
                id="gemini-3-flash",
                model="gemini-3-flash",
                display_name="Gemini 3 Flash",
                description="",
            ),
        ]

    def model_catalog(self, session_id: str) -> SessionModelCatalog:
        return SessionModelCatalog(
            session_id=session_id,
            provider="antigravity",
            current_model=self.models.get(session_id, "gemini-3-flash"),
            models=self.list_models(),
        )

    def update_model(self, session_id: str, request: UpdateSessionModel) -> SessionModelCatalog:
        self.models[session_id] = request.model
        return self.model_catalog(session_id)

    def submit(
        self, session_id: str, client_message_id: str, request: QueueRequest
    ) -> SubmissionReceipt:
        self.submitted.append((session_id, client_message_id, request.text))
        return DirectReceipt(item_id=client_message_id, turn_id="acp-turn-1")

    def list_skills(self, workspace_path: str, *, force_reload: bool = False) -> SkillCatalog:
        del workspace_path, force_reload
        return SkillCatalog(skills=[], errors=[])

    def list_mcp_servers(self, session_id: str) -> McpCatalog:
        del session_id
        return McpCatalog(servers=[])

    def close(self) -> None:
        pass


class FakeGrokAdapter(FakeAntigravityAdapter):
    runtime: AgentRuntime = "grok"
    id_prefix = "22222222-2222"
    session_title = "Grok Peer"


def _wait_for_deliveries(
    client: TestClient,
    channel_id: str,
    message_id: str,
    expected: dict[str, tuple[str, str]],
) -> None:
    deadline = time.monotonic() + 5.0
    actual: dict[str, tuple[str, str]] = {}
    while time.monotonic() < deadline:
        msg = client.get(f"/api/channel/{channel_id}/message/{message_id}").json()
        actual = {
            d["targetMemberId"]: (d["status"], d["submissionMethod"])
            for d in msg.get("deliveries", [])
        }
        if actual == expected:
            return
        time.sleep(0.05)
    raise AssertionError(f"Deliveries did not reach {expected}; last={actual}")


def test_three_runtimes_coexist_in_same_channel_with_db_routing(
    database: Database, tmp_path: Path
) -> None:
    workspace = tmp_path / "workspace"
    workspace.mkdir()
    codex = FakeCodexAdapter(str(workspace))
    agy = FakeAntigravityAdapter(str(workspace))
    grok = FakeGrokAdapter(str(workspace))

    scope = create_repository_scope(database)

    def lookup_runtime(session_id: str) -> AgentRuntime | None:
        with scope.read() as repos:
            return repos.members.session_runtime(session_id)

    def lookup_runtimes(session_ids: Sequence[str]) -> dict[str, AgentRuntime]:
        with scope.read() as repos:
            return repos.members.session_runtimes(session_ids)

    router = RuntimeRouter(
        {"codex": codex, "antigravity": agy, "grok": grok},
        runtime_lookup=lookup_runtime,
        batch_runtime_lookup=lookup_runtimes,
    )
    settings = load_settings()
    app = create_app(
        logging.getLogger("tests.integration.coexistence"),
        settings=settings,
        static_directory=tmp_path,
        database=database,
        session_driver=router,
        queue_driver=router,
        capability_driver=router,
        preferences_service=create_preferences_service(settings, user_root=tmp_path),
    )

    with TestClient(app) as client:
        # 1. Room & default channel
        room = client.post(
            "/api/room", json={"name": "Coexist", "workspacePath": str(workspace)}
        ).json()
        room_id = room["id"]
        ch_id = client.get(f"/api/room/{room_id}/channel").json()[0]["id"]

        # 2. Add Codex member + Antigravity member in the same channel
        codex_member = client.post(
            f"/api/channel/{ch_id}/member/add",
            json={
                "name": "CodexWorker",
                "session": {"kind": "new", "model": "gpt-5-codex", "runtime": "codex"},
            },
        ).json()
        agy_member = client.post(
            f"/api/channel/{ch_id}/member/add",
            json={
                "name": "AgyWorker",
                "session": {"kind": "new", "model": "gemini-3-flash", "runtime": "antigravity"},
            },
        ).json()
        grok_member = client.post(
            f"/api/channel/{ch_id}/member/add",
            json={
                "name": "GrokWorker",
                "session": {"kind": "new", "model": "grok-build", "runtime": "grok"},
            },
        ).json()

        # Verify persisted sessions.runtime in SQLite
        with scope.read() as repos:
            assert repos.members.session_runtime(codex_member["sessionId"]) == "codex"
            assert repos.members.session_runtime(agy_member["sessionId"]) == "antigravity"
            assert repos.members.session_runtime(grok_member["sessionId"]) == "grok"

        # 3. Listing antigravity candidates does NOT mark codex member unknown
        agy_candidates = client.get(
            f"/api/channel/{ch_id}/session", params={"runtime": "antigravity"}
        ).json()
        assert len(agy_candidates) == 1 and agy_candidates[0]["runtime"] == "antigravity"
        meta = client.get(f"/api/channel/{ch_id}/metadata").json()
        codex_meta = next(m for m in meta["members"] if m["id"] == codex_member["id"])
        assert codex_meta["presence"] == "available"

        # 4. Clear router cache to prove cold DB-backed runtime routing works for async delivery
        router._cache.clear()

        # 5. Human publishes to BOTH Codex & Antigravity simultaneously
        msg_both = client.post(
            f"/api/channel/{ch_id}/message",
            json={
                "publicationId": "pub-both",
                "content": "Hello both runtimes",
                "mentionedMemberIds": [codex_member["id"], agy_member["id"], grok_member["id"]],
            },
        ).json()
        _wait_for_deliveries(
            client,
            ch_id,
            msg_both["id"],
            {
                codex_member["id"]: ("queued", "queue"),
                agy_member["id"]: ("received", "prompt"),
                grok_member["id"]: ("received", "prompt"),
            },
        )
        assert len(codex.submitted) == 1
        assert len(agy.submitted) == 1
        assert len(grok.submitted) == 1
        resolved_grok = client.get(
            f"/api/channel/{ch_id}/session/{grok_member['sessionId']}/member"
        ).json()
        assert resolved_grok["id"] == grok_member["id"]

        # 6. Cross-runtime Agy -> Codex message (resolving member by session ID, like MCP/CLI)
        resolved_agy = client.get(
            f"/api/channel/{ch_id}/session/{agy_member['sessionId']}/member"
        ).json()
        assert resolved_agy["id"] == agy_member["id"]
        msg_a2c = client.post(
            f"/api/channel/{ch_id}/member/{resolved_agy['id']}/message",
            json={
                "publicationId": "pub-a2c",
                "content": "From Agy to Codex",
                "mentionedMemberIds": [codex_member["id"]],
            },
        ).json()
        assert msg_a2c["senderId"] == agy_member["id"]
        _wait_for_deliveries(
            client, ch_id, msg_a2c["id"], {codex_member["id"]: ("queued", "queue")}
        )

        # 7. Cross-runtime Codex -> Agy message
        resolved_codex = client.get(
            f"/api/channel/{ch_id}/session/{codex_member['sessionId']}/member"
        ).json()
        assert resolved_codex["id"] == codex_member["id"]
        msg_c2a = client.post(
            f"/api/channel/{ch_id}/member/{resolved_codex['id']}/message",
            json={
                "publicationId": "pub-c2a",
                "content": "From Codex to Agy",
                "mentionedMemberIds": [agy_member["id"]],
            },
        ).json()
        assert msg_c2a["senderId"] == codex_member["id"]
        _wait_for_deliveries(
            client, ch_id, msg_c2a["id"], {agy_member["id"]: ("received", "prompt")}
        )

        members = MemberService(scope, create_operation_guard(database), router)
        codex_id = codex_member["sessionId"]
        with scope.read() as repos:
            before = {item.id: item for item in repos.members.list_sessions(room_id, ch_id)}
        snapshot = members.rename_session(codex_id, "Renamed Codex")
        assert snapshot.name == "Renamed Codex" and snapshot.can_rename
        with pytest.raises(SessionRenameUnsupportedError):
            members.rename_session(agy_member["sessionId"], "Renamed Agy")
        with scope.read() as repos:
            cached = {item.id: item for item in repos.members.list_sessions(room_id, ch_id)}
        assert cached[codex_id].name == "Renamed Codex"
        assert cached[codex_id].presence == before[codex_id].presence
        assert cached[codex_id].model == before[codex_id].model
        assert not cached[agy_member["sessionId"]].can_rename
