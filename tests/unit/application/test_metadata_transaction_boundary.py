from __future__ import annotations

from collections.abc import Iterator
from contextlib import contextmanager
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.dto.members import BindMember, CreateMember, SessionInfo, UpdateMember
from conflua.application.errors.members import MemberUpdatePartialError
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.application.persistence import Repositories
from conflua.application.rooms.queries import RoomReader
from conflua.application.rooms.service import RoomService
from conflua.application.transactions import RepositoryScope
from conflua.domain.rooms.models import Member, RoomState


class _TrackingScope(RepositoryScope[Repositories]):
    def __init__(self, repos: Repositories) -> None:
        self._repos = repos
        self.active_depth = 0
        self.read_count = 0
        self.write_count = 0

    @contextmanager
    def read(self) -> Iterator[Repositories]:
        self.read_count += 1
        self.active_depth += 1
        try:
            yield self._repos
        finally:
            self.active_depth -= 1

    @contextmanager
    def write(self) -> Iterator[Repositories]:
        self.write_count += 1
        self.active_depth += 1
        try:
            yield self._repos
        finally:
            self.active_depth -= 1


class _OutsideScopeResolver:
    def __init__(self, scope: _TrackingScope, key: str = "github.com/example/conflua") -> None:
        self._scope = scope
        self._key = key
        self.calls: list[tuple[str, int]] = []

    def resolve(self, workspace_path: str) -> str | None:
        self.calls.append((workspace_path, self._scope.active_depth))
        assert self._scope.active_depth == 0, (
            f"repository_resolver.resolve() called inside active DB scope "
            f"(depth={self._scope.active_depth})"
        )
        return self._key


def test_room_reader_resolves_repository_key_outside_read_scope(
    repositories: Mock,
) -> None:
    repositories.messages.select_window.return_value = ([], False, False)
    scope = _TrackingScope(repositories)
    resolver = _OutsideScopeResolver(scope)
    reader = RoomReader(scope, repository_resolver=resolver)

    rooms = reader.rooms()
    metadata = reader.metadata("conflua")
    snapshot = reader.snapshot("conflua")

    assert rooms[0].repository_key == "github.com/example/conflua"
    assert metadata.room.repository_key == "github.com/example/conflua"
    assert snapshot.room.repository_key == "github.com/example/conflua"
    assert len(resolver.calls) == 3
    assert all(depth == 0 for _, depth in resolver.calls)
    assert scope.active_depth == 0


def test_room_service_clear_room_resolves_repository_key_outside_write_scope(
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    repositories.members.update_session_name.return_value = ["conflua"]
    driver = Mock(spec=SessionDriver)
    driver.connected_sessions.return_value = []
    scope = _TrackingScope(repositories)
    resolver = _OutsideScopeResolver(scope)
    service = RoomService(scope, operation_guard, repository_resolver=resolver)

    cleared = service.clear_room("conflua", driver)

    assert cleared.metadata.room.repository_key == "github.com/example/conflua"
    assert resolver.calls == [("d:/project", 0)]
    assert scope.write_count == 1
    assert scope.active_depth == 0


def test_member_service_mutations_resolve_repository_key_outside_scope(
    room_state: RoomState,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    repositories.members.update_session_name.return_value = ["conflua"]
    driver = Mock(spec=SessionDriver)
    driver.inspect.return_value = SessionInfo(
        "00000000-0000-4000-8000-000000000001",
        "codex",
        "Session 1",
        "idle",
        cwd=room_state.working_path,
    )
    driver.rename_session.return_value = SessionInfo(
        "00000000-0000-4000-8000-000000000001",
        "codex",
        "Renamed Session",
        "idle",
        cwd=room_state.working_path,
    )
    scope = _TrackingScope(repositories)
    resolver = _OutsideScopeResolver(scope)
    service = MemberService(scope, operation_guard, driver, repository_resolver=resolver)

    created = service.create_member("conflua", CreateMember(name="qa-worker"))
    assert created.metadata.room.repository_key == "github.com/example/conflua"

    unbound = Member(
        id="unbound-member",
        name="Unbound",
        initials="UN",
        session_id=None,
        presence="unknown",
        activity="",
    )
    room_state.members.append(unbound)
    bound = service.bind(
        "conflua",
        unbound.id,
        BindMember(session_id="00000000-0000-4000-8000-000000000001"),
    )
    assert bound.metadata.room.repository_key == "github.com/example/conflua"

    unbound_res = service.unbind("conflua", "test-worker")
    assert unbound_res.metadata.room.repository_key == "github.com/example/conflua"

    updated = service.update_member(
        "conflua",
        unbound.id,
        UpdateMember(name="lead", session_name="Renamed Session"),
    )
    assert updated.metadata.room.repository_key == "github.com/example/conflua"

    deleted = service.delete_member("conflua", "backend-worker")
    assert deleted.metadata.room.repository_key == "github.com/example/conflua"

    assert len(resolver.calls) == 6
    assert all(depth == 0 for _, depth in resolver.calls)
    assert scope.active_depth == 0


def test_update_member_partial_error_still_resolves_metadata_outside_scope(
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    repositories.members.update_session_name.return_value = ["conflua"]
    driver = Mock(spec=SessionDriver)
    driver.rename_session.side_effect = RuntimeError("rename failed")
    scope = _TrackingScope(repositories)
    resolver = _OutsideScopeResolver(scope)
    service = MemberService(scope, operation_guard, driver, repository_resolver=resolver)

    with pytest.raises(MemberUpdatePartialError) as exc_info:
        service.update_member(
            "conflua",
            "coordinator",
            UpdateMember(name="lead", session_name="New Title"),
        )

    assert exc_info.value.member.metadata.room.repository_key == "github.com/example/conflua"
    assert resolver.calls == [("d:/project", 0)]
    assert scope.active_depth == 0


def test_session_resume_and_close_resolve_repository_key_outside_write_scope(
    room_state: RoomState,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    repositories.members.update_session_name.return_value = ["conflua"]
    driver = Mock(spec=SessionDriver)
    driver.resume_session.return_value = SessionInfo(
        id="frontend-worker-session",
        provider="antigravity",
        runtime="antigravity",
        name="Frontend Session",
        status="idle",
        cwd=room_state.working_path,
    )
    scope = _TrackingScope(repositories)
    resolver = _OutsideScopeResolver(scope)
    service = MemberService(scope, operation_guard, driver, repository_resolver=resolver)

    resumed = service.resume("conflua", "frontend-worker")
    assert resumed.metadata.room.repository_key == "github.com/example/conflua"

    closed = service.close_member_session("conflua", "frontend-worker")
    assert closed.metadata.room.repository_key == "github.com/example/conflua"

    assert len(resolver.calls) == 2
    assert all(depth == 0 for _, depth in resolver.calls)
    assert scope.active_depth == 0
