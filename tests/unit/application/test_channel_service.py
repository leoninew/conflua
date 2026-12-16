from datetime import UTC, datetime
from pathlib import Path
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.channels.ports import (
    ResolvedWorktreeBase,
    WorktreeDriver,
    WorktreeRemovalState,
    WorktreeRepositoryContext,
)
from conflua.application.channels.service import ChannelService
from conflua.application.dto.channels import CreateChannel, UpdateChannel
from conflua.application.dto.members import ClosedSession
from conflua.application.errors.members import (
    ChannelArchivePartialError,
    ChannelDeletionPartialError,
    SessionCloseRejectedError,
    SessionCloseUnknownError,
)
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.domain.identifiers import is_tsid
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError
from conflua.domain.rooms.models import Channel, Member, RoomState


@pytest.mark.parametrize("use_worktree", [False, True])
def test_channel_creation_supplies_initial_resources_to_persistence(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
    use_worktree: bool,
) -> None:
    events: list[str] = []
    repositories.channels.insert.side_effect = lambda *_args, **_kwargs: events.append("insert")

    def enter_write() -> Mock:
        events.append("write_enter")
        return repositories

    def resolve_head(*_args: object) -> ResolvedWorktreeBase:
        events.append("git_resolve_base")
        return ResolvedWorktreeBase(base_branch="develop", base_commit="current-head")

    room_scope.write.return_value.__enter__.side_effect = enter_write
    driver = Mock(spec=WorktreeDriver)
    driver.resolve_base.side_effect = resolve_head
    driver.available.side_effect = lambda *_args: events.append("git_available")
    driver.create.side_effect = lambda *_args: events.append("git_create")
    driver.verify.side_effect = lambda *_args: events.append("git_verify")
    service = ChannelService(room_scope, operation_guard, driver, tmp_path)

    channel = service.create(
        room_state.room.id,
        CreateChannel(
            name="API",
            description="Backend work",
            channel_id="0000000000123",
            use_worktree=use_worktree,
        ),
    )

    repositories.channels.insert.assert_called_once_with(channel)
    _, saved_channel_id, saved_members, original_members = (
        repositories.members.save_members.call_args.args
    )
    assert saved_channel_id == channel.id
    assert len(saved_members) == 1 and saved_members[0].kind == "human"
    assert original_members == []
    assert is_tsid(saved_members[0].id)
    if use_worktree:
        assert channel.working_path == "d:/project-api"
        assert channel.branch == "conflua/api"
        assert channel.base_branch == "develop"
        assert channel.base_commit == "current-head"
        driver.resolve_base.assert_called_once_with(room_state.room.workspace_path, None)
        driver.create.assert_called_once_with(
            room_state.room.workspace_path, channel.working_path, channel.branch, "current-head"
        )
        driver.verify.assert_called_once_with(
            room_state.room.workspace_path, channel.working_path, channel.branch, "current-head"
        )
        assert events == [
            "git_resolve_base",
            "git_available",
            "git_create",
            "git_verify",
            "write_enter",
            "insert",
        ]
    else:
        assert channel.working_path == room_state.room.workspace_path
        assert channel.base_branch is None
        assert driver.mock_calls == []
        assert events == ["write_enter", "insert"]


def test_worktree_path_collision_is_rejected_before_git(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    repositories.channels.worktree_paths.return_value = ["d:/project-api"]
    driver = Mock(spec=WorktreeDriver)

    with pytest.raises(RoomConflictError) as error:
        ChannelService(room_scope, operation_guard, driver, tmp_path).create(
            room_state.room.id,
            CreateChannel(
                name="API",
                channel_id="0000000000123",
                use_worktree=True,
                worktree_name="api",
            ),
        )
    assert error.value.code == "worktree_path_exists"
    room_scope.write.assert_not_called()
    repositories.channels.insert.assert_not_called()
    driver.inspect.assert_not_called()


def test_sibling_worktree_uses_explicit_slug_and_avoids_auto_collisions(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    driver = Mock(spec=WorktreeDriver)
    driver.resolve_base.return_value = ResolvedWorktreeBase(
        base_branch="main", base_commit="head-sha"
    )
    service = ChannelService(room_scope, operation_guard, driver, tmp_path)

    explicit = service.create(
        room_state.room.id,
        CreateChannel(
            name="1205 题目 AI-MCP",
            channel_id="0000000000124",
            use_worktree=True,
            worktree_name=" AI-MCP ",
        ),
    )
    assert explicit.working_path == "d:/project-ai-mcp"
    assert explicit.branch == "conflua/ai-mcp"
    assert explicit.base_branch == "main"

    repositories.channels.worktree_paths.return_value = ["d:/project-api"]
    auto_channel = service.create(
        room_state.room.id,
        CreateChannel(
            name="API",
            channel_id="0000000000125",
            use_worktree=True,
        ),
    )
    assert auto_channel.working_path == "d:/project-api-2"
    assert auto_channel.branch == "conflua/api-2"

    repositories.channels.worktree_paths.return_value = []
    race_driver = Mock(spec=WorktreeDriver)
    race_driver.resolve_base.return_value = ResolvedWorktreeBase(
        base_branch="main", base_commit="head-sha"
    )
    race_driver.available.side_effect = [
        None,
        RoomConflictError("Worktree 目录已存在", code="worktree_path_exists"),
        None,
    ]
    race_driver.create.side_effect = [
        RoomInputError("Git 操作失败，请核对仓库状态", code="worktree_git_failed"),
        None,
    ]
    raced = ChannelService(room_scope, operation_guard, race_driver, tmp_path).create(
        room_state.room.id,
        CreateChannel(
            name="API",
            channel_id="0000000000126",
            use_worktree=True,
        ),
    )
    assert raced.working_path == "d:/project-api-2"
    assert raced.branch == "conflua/api-2"


def test_channel_creation_never_replays_an_existing_id(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    repositories.channels.channel_exists.return_value = True
    driver = Mock(spec=WorktreeDriver)
    request = CreateChannel(name="Existing", channel_id="0000000000123", use_worktree=True)

    with pytest.raises(RoomConflictError) as error:
        ChannelService(room_scope, operation_guard, driver, tmp_path).create(
            room_state.room.id, request
        )

    assert error.value.code == "channel_id_conflict"
    repositories.channels.channel_exists.assert_called_once_with(
        room_state.room.id, request.channel_id
    )
    room_scope.write.assert_not_called()
    repositories.channels.insert.assert_not_called()
    assert driver.mock_calls == []


def test_channel_archive_passes_name_into_one_guarded_write_without_git(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    driver = Mock(spec=WorktreeDriver)

    result = ChannelService(room_scope, operation_guard, driver, tmp_path).archive(
        room_state.room.id, "channel-api", name="Finished API"
    )

    assert result.name == "Finished API"
    assert result.status == "archived"
    assert result.archived_at is not None
    operation_guard.room.assert_called_once_with(room_state.room.id)
    repositories.channels.save.assert_called_once_with(result)
    repositories.channels.mark_deleted.assert_not_called()
    assert driver.mock_calls == []


def test_channel_archive_closes_only_unreferenced_sessions_outside_lock_and_tx(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    only_api_session = "0194f1c1-1111-7000-8000-000000000001"
    shared_session = "0194f1c1-2222-7000-8000-000000000002"
    expired_session = "0194f1c1-3333-7000-8000-000000000003"
    room_state.members[1].session_id = shared_session
    git_driver = Mock(spec=WorktreeDriver)
    session_driver = Mock(spec=SessionDriver)
    repositories.members.list_members.side_effect = None
    repositories.members.list_members.return_value = [
        Member(
            id="m-human",
            kind="human",
            session_id=None,
            name="用户",
            initials="用户",
            presence="available",
            activity="",
        ),
        Member(
            id="m-unbound",
            kind="agent",
            session_id=None,
            name="Unbound",
            initials="UN",
            presence="unknown",
            activity="",
        ),
        Member(
            id="m-only-1",
            kind="agent",
            session_id=only_api_session,
            name="API Worker 1",
            initials="A1",
            presence="available",
            activity="",
        ),
        Member(
            id="m-only-2",
            kind="agent",
            session_id=only_api_session,
            name="API Worker 2",
            initials="A2",
            presence="available",
            activity="",
        ),
        Member(
            id="m-shared",
            kind="agent",
            session_id=shared_session,
            name="Shared Worker",
            initials="SW",
            presence="available",
            activity="",
        ),
        Member(
            id="m-missing",
            kind="agent",
            session_id=expired_session,
            name="Expired Worker",
            initials="EW",
            presence="available",
            activity="",
        ),
    ]
    repositories.members.session_runtimes.return_value = {
        only_api_session: "antigravity",
        expired_session: "codex",
    }
    repositories.members.save_observation.return_value = (True, True)
    closed: list[str] = []

    def close_session(session_id: str) -> ClosedSession:
        room_scope.write.return_value.__exit__.assert_called_once()
        operation_guard.room.return_value.__exit__.assert_called_once()
        closed.append(session_id)
        if session_id == expired_session:
            raise SessionCloseRejectedError(
                "not found", session_id=session_id, code="session_not_found"
            )
        return ClosedSession(session_id=session_id, status="closed")

    session_driver.close_session.side_effect = close_session

    result = ChannelService(room_scope, operation_guard, git_driver, tmp_path).archive(
        room_state.room.id,
        "channel-api",
        name="Finished API",
        driver=session_driver,
    )

    assert result.status == "archived"
    assert closed == [only_api_session, expired_session]
    operation_guard.session.assert_any_call(only_api_session)
    operation_guard.session.assert_any_call(shared_session)
    operation_guard.session.assert_any_call(expired_session)
    assert [
        (
            call.args[1],
            call.args[2],
            call.args[3],
            call.args[4],
            call.kwargs["activity_source"],
        )
        for call in repositories.members.save_observation.call_args_list
    ] == [
        ("channel-api", "m-only-1", only_api_session, "offline", "antigravity"),
        ("channel-api", "m-only-2", only_api_session, "offline", "antigravity"),
        ("channel-api", "m-missing", expired_session, "offline", "codex"),
    ]
    repositories.events.append.assert_any_call(
        room_state.room.id, "channel-api", "member", "m-only-1"
    )
    repositories.events.append.assert_any_call(
        room_state.room.id, "channel-api", "member", "m-only-2"
    )
    repositories.events.append.assert_any_call(
        room_state.room.id, "channel-api", "member", "m-missing"
    )


def test_channel_archive_skips_closing_sessions_when_disabled_or_already_archived(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    only_api_session = "0194f1c1-1111-7000-8000-000000000001"
    git_driver = Mock(spec=WorktreeDriver)
    session_driver = Mock(spec=SessionDriver)
    repositories.members.list_members.side_effect = None
    repositories.members.list_members.return_value = [
        Member(
            id="m-only",
            kind="agent",
            session_id=only_api_session,
            name="API Worker",
            initials="AW",
            presence="available",
            activity="",
        )
    ]

    result = ChannelService(room_scope, operation_guard, git_driver, tmp_path).archive(
        room_state.room.id,
        "channel-api",
        close_session=False,
        driver=session_driver,
    )
    assert result.status == "archived"
    session_driver.close_session.assert_not_called()
    repositories.members.save_observation.assert_not_called()

    archived_channel = Channel(
        id="channel-api",
        room_id=room_state.room.id,
        name="API",
        description="",
        working_path=room_state.working_path,
        is_default=False,
        status="archived",
        workspace_kind="existing",
    )
    repositories.channels.channel.side_effect = None
    repositories.channels.channel.return_value = archived_channel
    repositories.channels.save.reset_mock()

    repeated = ChannelService(room_scope, operation_guard, git_driver, tmp_path).archive(
        room_state.room.id,
        "channel-api",
        close_session=True,
        driver=session_driver,
    )
    assert repeated == archived_channel
    repositories.channels.save.assert_not_called()
    session_driver.close_session.assert_not_called()
    repositories.members.save_observation.assert_not_called()


def test_channel_archive_raises_partial_error_when_session_close_fails(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    closed_session = "0194f1c1-3333-7000-8000-000000000003"
    rejected_session = "0194f1c1-4444-7000-8000-000000000004"
    unknown_session = "0194f1c1-5555-7000-8000-000000000005"
    git_driver = Mock(spec=WorktreeDriver)
    session_driver = Mock(spec=SessionDriver)
    repositories.members.list_members.side_effect = None
    repositories.members.list_members.return_value = [
        Member(
            id="m-0",
            kind="agent",
            session_id=closed_session,
            name="Worker 0",
            initials="W0",
            presence="available",
            activity="",
            activity_source="antigravity",
        ),
        Member(
            id="m-1",
            kind="agent",
            session_id=rejected_session,
            name="Worker 1",
            initials="W1",
            presence="available",
            activity="",
        ),
        Member(
            id="m-2",
            kind="agent",
            session_id=unknown_session,
            name="Worker 2",
            initials="W2",
            presence="available",
            activity="",
        ),
    ]
    repositories.members.session_runtimes.return_value = {closed_session: "antigravity"}

    def close_session(session_id: str) -> ClosedSession:
        if session_id == closed_session:
            return ClosedSession(session_id=session_id, status="closed")
        if session_id == rejected_session:
            raise SessionCloseRejectedError("rejected", session_id=session_id)
        raise SessionCloseUnknownError("unknown", session_id=session_id)

    session_driver.close_session.side_effect = close_session

    with pytest.raises(ChannelArchivePartialError) as caught:
        ChannelService(room_scope, operation_guard, git_driver, tmp_path).archive(
            room_state.room.id,
            "channel-api",
            name="Finished API",
            driver=session_driver,
        )

    assert caught.value.code == "channel_archive_partial"
    assert caught.value.channel.status == "archived"
    assert caught.value.channel.name == "Finished API"
    assert list(caught.value.failures.keys()) == [rejected_session, unknown_session]
    assert isinstance(caught.value.failures[rejected_session], SessionCloseRejectedError)
    assert isinstance(caught.value.failures[unknown_session], SessionCloseUnknownError)
    repositories.channels.save.assert_called_once_with(caught.value.channel)
    assert [
        (call.args[1], call.args[2], call.args[3], call.args[4], call.kwargs["activity_source"])
        for call in repositories.members.save_observation.call_args_list
    ] == [("channel-api", "m-0", closed_session, "offline", "antigravity")]


def test_channel_list_routes_status_filter_to_repository(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    active = Channel(
        id="channel-default",
        room_id=room_state.room.id,
        name="默认",
        description="",
        working_path=room_state.working_path,
        is_default=True,
        status="active",
        workspace_kind="existing",
    )
    archived = Channel(
        id="channel-archived",
        room_id=room_state.room.id,
        name="Archived",
        description="",
        working_path=room_state.working_path,
        is_default=False,
        status="archived",
        workspace_kind="existing",
        archived_at=datetime(2026, 12, 4, tzinfo=UTC),
    )
    repositories.channels.list_active.side_effect = None
    repositories.channels.list_active.return_value = [active]
    repositories.channels.list_by_status.side_effect = None
    repositories.channels.list_by_status.side_effect = (
        lambda room_id, *, workspace_path, status, keyword=None, limit=None, offset=0: (
            [archived] if status == "archived" else [active, archived]
        )
    )
    repositories.channels.count_by_status.return_value = 7

    service = ChannelService(room_scope, operation_guard, Mock(spec=WorktreeDriver), tmp_path)
    assert service.channels(room_state.room.id) == [active]
    assert service.channels_summary(
        room_state.room.id, status="archived", keyword="Arch", limit=5, offset=5
    ) == ([archived], 7)
    assert service.channels_summary(room_state.room.id, status="archived", offset=2) == (
        [archived],
        7,
    )
    assert service.channels(room_state.room.id, status="all") == [active, archived]
    repositories.channels.list_active.assert_called_once_with(
        room_state.room.id, workspace_path=room_state.room.workspace_path
    )
    repositories.channels.list_by_status.assert_any_call(
        room_state.room.id,
        workspace_path=room_state.room.workspace_path,
        status="archived",
        keyword="Arch",
        limit=5,
        offset=5,
    )
    repositories.channels.list_by_status.assert_any_call(
        room_state.room.id,
        workspace_path=room_state.room.workspace_path,
        status="archived",
        keyword=None,
        limit=None,
        offset=2,
    )
    repositories.channels.count_by_status.assert_any_call(
        room_state.room.id, status="archived", keyword="Arch"
    )
    repositories.channels.count_by_status.assert_any_call(
        room_state.room.id, status="archived", keyword=None
    )
    repositories.channels.list_by_status.assert_any_call(
        room_state.room.id,
        workspace_path=room_state.room.workspace_path,
        status="all",
        keyword=None,
        limit=None,
        offset=0,
    )


@pytest.mark.parametrize("workspace_kind", ["existing", "worktree"])
def test_channel_unarchive_restores_channel_without_resuming_sessions(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
    workspace_kind: str,
) -> None:
    archived = Channel(
        id="channel-api",
        room_id=room_state.room.id,
        name="API",
        description="",
        working_path=str(tmp_path) if workspace_kind == "worktree" else room_state.working_path,
        is_default=False,
        status="archived",
        workspace_kind="worktree" if workspace_kind == "worktree" else "existing",
        archived_at=datetime(2026, 12, 4, tzinfo=UTC),
    )
    repositories.channels.channel.side_effect = None
    repositories.channels.channel.return_value = archived
    repositories.channels.active_names.return_value = ["默认", "API"]
    git_driver = Mock(spec=WorktreeDriver)

    service = ChannelService(room_scope, operation_guard, git_driver, tmp_path)
    restored = service.unarchive(room_state.room.id, "channel-api", name="API-Restored")

    assert restored.status == "active"
    assert restored.archived_at is None
    assert restored.name == "API-Restored"
    operation_guard.room.assert_called_once_with(room_state.room.id)
    repositories.channels.save.assert_called_once_with(restored)
    repositories.events.append.assert_any_call(
        room_state.room.id, "channel-api", "room", "channel-api"
    )
    repositories.events.append.assert_any_call(
        room_state.room.id, "channel-default", "room", "channel-api"
    )
    if workspace_kind == "worktree":
        repositories.channels.working_path.assert_called_once_with(
            room_state.room.id, "channel-api", workspace_path=room_state.room.workspace_path
        )
    else:
        repositories.channels.working_path.assert_not_called()
    assert git_driver.mock_calls == []

    repositories.channels.save.reset_mock()
    repositories.events.append.reset_mock()
    repositories.channels.channel.return_value = restored
    idempotent = service.unarchive(room_state.room.id, "channel-api")
    assert idempotent == restored
    repositories.channels.save.assert_not_called()
    repositories.events.append.assert_not_called()


def test_channel_delete_soft_deletes_archived_channel(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    archived = Channel(
        id="channel-archived",
        room_id=room_state.room.id,
        name="Archived",
        description="",
        working_path=room_state.working_path,
        is_default=False,
        status="archived",
        workspace_kind="existing",
        archived_at=datetime(2026, 12, 4, tzinfo=UTC),
    )
    repositories.channels.channel.side_effect = None
    repositories.channels.channel.return_value = archived

    ChannelService(room_scope, operation_guard, Mock(spec=WorktreeDriver), tmp_path).delete(
        room_state.room.id, "channel-archived"
    )

    repositories.channels.mark_deleted.assert_called_once()
    mark_room_id, mark_channel_id, deleted_at = repositories.channels.mark_deleted.call_args.args
    assert (mark_room_id, mark_channel_id) == (room_state.room.id, "channel-archived")
    repositories.members.mark_agents_deleted.assert_called_once_with(
        room_state.room.id, channel_id="channel-archived", deleted_at=deleted_at
    )
    repositories.deliveries.soft_delete_pending.assert_called_once_with(
        room_state.room.id, channel_id="channel-archived", deleted_at=deleted_at
    )
    repositories.events.append.assert_any_call(
        room_state.room.id, "channel-archived", "room", "channel-archived"
    )


def test_channel_delete_closes_only_unreferenced_sessions_outside_lock_and_tx(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    only_api_session = "0194f1c1-1111-7000-8000-000000000001"
    shared_session = "0194f1c1-2222-7000-8000-000000000002"
    expired_session = "0194f1c1-3333-7000-8000-000000000003"
    room_state.members[1].session_id = shared_session
    git_driver = Mock(spec=WorktreeDriver)
    session_driver = Mock(spec=SessionDriver)
    repositories.members.list_members.side_effect = None
    repositories.members.list_members.return_value = [
        Member(
            id="m-human",
            kind="human",
            session_id=None,
            name="用户",
            initials="用户",
            presence="available",
            activity="",
        ),
        Member(
            id="m-only",
            kind="agent",
            session_id=only_api_session,
            name="API Worker",
            initials="AW",
            presence="available",
            activity="",
        ),
        Member(
            id="m-shared",
            kind="agent",
            session_id=shared_session,
            name="Shared Worker",
            initials="SW",
            presence="available",
            activity="",
        ),
        Member(
            id="m-missing",
            kind="agent",
            session_id=expired_session,
            name="Expired Worker",
            initials="EW",
            presence="available",
            activity="",
        ),
    ]
    closed: list[str] = []

    def close_session(session_id: str) -> ClosedSession:
        room_scope.write.return_value.__exit__.assert_called_once()
        operation_guard.room.return_value.__exit__.assert_called_once()
        closed.append(session_id)
        if session_id == expired_session:
            raise SessionCloseRejectedError(
                "not found", session_id=session_id, code="session_not_found"
            )
        return ClosedSession(session_id=session_id, status="closed")

    session_driver.close_session.side_effect = close_session

    ChannelService(room_scope, operation_guard, git_driver, tmp_path).delete(
        room_state.room.id,
        "channel-api",
        close_session=True,
        driver=session_driver,
    )

    repositories.channels.mark_deleted.assert_called_once()
    repositories.members.mark_agents_deleted.assert_called_once()
    assert closed == [only_api_session, expired_session]
    operation_guard.session.assert_any_call(only_api_session)
    operation_guard.session.assert_any_call(shared_session)
    operation_guard.session.assert_any_call(expired_session)


def test_channel_delete_skips_closing_sessions_when_disabled_or_already_archived(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    only_api_session = "0194f1c1-1111-7000-8000-000000000001"
    git_driver = Mock(spec=WorktreeDriver)
    session_driver = Mock(spec=SessionDriver)
    repositories.members.list_members.side_effect = None
    repositories.members.list_members.return_value = [
        Member(
            id="m-only",
            kind="agent",
            session_id=only_api_session,
            name="API Worker",
            initials="AW",
            presence="available",
            activity="",
        )
    ]

    ChannelService(room_scope, operation_guard, git_driver, tmp_path).delete(
        room_state.room.id,
        "channel-api",
        close_session=False,
        driver=session_driver,
    )
    session_driver.close_session.assert_not_called()

    archived = Channel(
        id="channel-archived",
        room_id=room_state.room.id,
        name="Archived",
        description="",
        working_path=room_state.working_path,
        is_default=False,
        status="archived",
        workspace_kind="existing",
        archived_at=datetime(2026, 12, 4, tzinfo=UTC),
    )
    repositories.channels.channel.side_effect = None
    repositories.channels.channel.return_value = archived

    ChannelService(room_scope, operation_guard, git_driver, tmp_path).delete(
        room_state.room.id,
        "channel-archived",
        close_session=True,
        driver=session_driver,
    )
    session_driver.close_session.assert_not_called()


def test_channel_delete_raises_partial_error_when_session_close_fails(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    rejected_session = "0194f1c1-1111-7000-8000-000000000001"
    git_driver = Mock(spec=WorktreeDriver)
    session_driver = Mock(spec=SessionDriver)
    repositories.members.list_members.side_effect = None
    repositories.members.list_members.return_value = [
        Member(
            id="m-1",
            kind="agent",
            session_id=rejected_session,
            name="Worker 1",
            initials="W1",
            presence="available",
            activity="",
        )
    ]
    session_driver.close_session.side_effect = SessionCloseRejectedError(
        "rejected", session_id=rejected_session
    )

    with pytest.raises(ChannelDeletionPartialError) as caught:
        ChannelService(room_scope, operation_guard, git_driver, tmp_path).delete(
            room_state.room.id,
            "channel-api",
            close_session=True,
            driver=session_driver,
        )

    assert caught.value.code == "channel_delete_partial"
    assert caught.value.channel_id == "channel-api"
    assert list(caught.value.failures.keys()) == [rejected_session]
    repositories.channels.mark_deleted.assert_called_once()


def test_record_observations_preserves_archived_channel_history(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    archived = Channel(
        id="channel-archived",
        room_id=room_state.room.id,
        name="Archived",
        description="",
        working_path=room_state.working_path,
        is_default=False,
        status="archived",
        workspace_kind="existing",
        archived_at=datetime(2026, 12, 4, tzinfo=UTC),
    )
    repositories.channels.channel.side_effect = None
    repositories.channels.channel.return_value = archived
    service = MemberService(
        room_scope, operation_guard, Mock(spec=SessionDriver), channel_id=archived.id
    )

    service.record_observations(room_state.room.id, [], datetime(2026, 12, 4, 12, 0, tzinfo=UTC))

    repositories.members.save_observation.assert_not_called()
    repositories.events.append.assert_not_called()


def test_channel_create_broadcasts_directory_event_to_all_active_channels(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    repositories.channels.active_channel_ids.return_value = {
        (room_state.room.id, room_state.channel_id),
        (room_state.room.id, "0000000000201"),
        (room_state.room.id, "0000000000202"),
    }
    driver = Mock(spec=WorktreeDriver)

    created = ChannelService(room_scope, operation_guard, driver, tmp_path).create(
        room_state.room.id,
        CreateChannel(
            channel_id="0000000000202",
            name="release",
            description="Release notes",
            use_worktree=False,
        ),
    )

    assert created.id == "0000000000202"
    for target_channel_id in (room_state.channel_id, "0000000000201", "0000000000202"):
        repositories.events.append.assert_any_call(
            room_state.room.id, target_channel_id, "room", "0000000000202"
        )


def test_channel_update_broadcasts_directory_event_to_all_active_channels(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    target = Channel(
        id="0000000000201",
        room_id=room_state.room.id,
        name="1211",
        description="",
        working_path=room_state.working_path,
        is_default=False,
        status="active",
        workspace_kind="existing",
    )
    repositories.channels.channel.side_effect = None
    repositories.channels.channel.return_value = target
    repositories.channels.active_channel_ids.return_value = {
        (room_state.room.id, room_state.channel_id),
        (room_state.room.id, "0000000000201"),
    }

    updated = ChannelService(
        room_scope, operation_guard, Mock(spec=WorktreeDriver), tmp_path
    ).update(
        room_state.room.id,
        "0000000000201",
        UpdateChannel(name="1211-补充-release", description="核对提交历史"),
    )

    assert updated.name == "1211-补充-release"
    repositories.channels.save.assert_called_once_with(updated)
    for target_channel_id in (room_state.channel_id, "0000000000201"):
        repositories.events.append.assert_any_call(
            room_state.room.id, target_channel_id, "room", "0000000000201"
        )


def test_channel_update_allows_editing_archived_channel_even_with_active_name(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    archived_at = datetime(2026, 12, 4, tzinfo=UTC)
    archived = Channel(
        id="channel-archived",
        room_id=room_state.room.id,
        name="API",
        description="Old note",
        working_path=room_state.working_path,
        is_default=False,
        status="archived",
        workspace_kind="existing",
        archived_at=archived_at,
    )
    repositories.channels.channel.side_effect = None
    repositories.channels.channel.return_value = archived
    repositories.channels.active_names.return_value = ["默认", "API"]
    repositories.channels.active_channel_ids.return_value = {
        (room_state.room.id, room_state.channel_id),
    }

    updated = ChannelService(
        room_scope, operation_guard, Mock(spec=WorktreeDriver), tmp_path
    ).update(
        room_state.room.id,
        "channel-archived",
        UpdateChannel(name="API", description="Updated archived note"),
    )

    assert updated.name == "API"
    assert updated.description == "Updated archived note"
    assert updated.status == "archived"
    assert updated.archived_at == archived_at
    repositories.channels.active_names.assert_not_called()
    repositories.channels.save.assert_called_once_with(updated)
    repositories.events.append.assert_any_call(
        room_state.room.id, "channel-archived", "room", "channel-archived"
    )
    repositories.events.append.assert_any_call(
        room_state.room.id, room_state.channel_id, "room", "channel-archived"
    )


def test_channel_update_rejects_default_channel(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    default_channel = Channel(
        id=room_state.channel_id,
        room_id=room_state.room.id,
        name="默认",
        description="",
        working_path=room_state.working_path,
        is_default=True,
        status="active",
        workspace_kind="existing",
    )
    repositories.channels.channel.side_effect = None
    repositories.channels.channel.return_value = default_channel

    with pytest.raises(RoomConflictError) as error:
        ChannelService(room_scope, operation_guard, Mock(spec=WorktreeDriver), tmp_path).update(
            room_state.room.id,
            room_state.channel_id,
            UpdateChannel(name="Renamed", description="Nope"),
        )

    assert error.value.code == "default_channel_read_only"
    repositories.channels.save.assert_not_called()


def _worktree_channel(
    room_id: str,
    *,
    channel_id: str = "channel-wt",
    status: str = "active",
) -> Channel:
    return Channel(
        id=channel_id,
        room_id=room_id,
        name="WT",
        description="",
        working_path="d:/project-wt",
        is_default=False,
        status="archived" if status == "archived" else "active",
        workspace_kind="worktree",
        branch="conflua/wt",
        base_branch="develop",
        base_commit="base-sha",
        archived_at=datetime(2026, 12, 15, tzinfo=UTC) if status == "archived" else None,
    )


def _removal_state(**overrides: object) -> WorktreeRemovalState:
    defaults: dict[str, object] = {
        "directory_exists": True,
        "is_valid_worktree": True,
        "is_dirty": False,
        "uncommitted_changes_count": 0,
        "current_branch": "conflua/wt",
        "branch_matches_channel": True,
        "branch_exists": True,
        "branch_checked_out_elsewhere": False,
        "unmerged_commit_count": 0,
        "is_branch_merged_or_unchanged": True,
        "can_remove_worktree": True,
        "worktree_block_reason": None,
        "can_delete_branch": True,
        "requires_force_delete_branch": False,
        "branch_block_reason": None,
        "branch_tip": "tip-sha",
    }
    defaults.update(overrides)
    return WorktreeRemovalState(**defaults)  # type: ignore[arg-type]


def test_worktree_context_and_base_branch_creation_rules(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    driver = Mock(spec=WorktreeDriver)
    driver.context.return_value = WorktreeRepositoryContext(
        is_git_repo=True,
        is_repository_root=True,
        current_branch="develop",
        head_commit="8b5c02f1234",
        head_short_commit="8b5c02f",
        branches=("develop", "main", "origin/develop"),
        error_code=None,
    )
    service = ChannelService(room_scope, operation_guard, driver, tmp_path)

    ctx = service.worktree_context(room_state.room.id)
    assert ctx.is_git_repo is True
    assert ctx.current_branch == "develop"
    assert ctx.branches == ["develop", "main", "origin/develop"]
    driver.context.assert_called_once_with(room_state.room.workspace_path)

    with pytest.raises(RoomInputError) as requires_wt:
        service.create(
            room_state.room.id,
            CreateChannel(
                name="Plain",
                channel_id="0000000000301",
                use_worktree=False,
                base_branch="develop",
            ),
        )
    assert requires_wt.value.code == "worktree_base_branch_requires_worktree"

    with pytest.raises(RoomInputError) as invalid_ref:
        service.create(
            room_state.room.id,
            CreateChannel(
                name="BadBase",
                channel_id="0000000000302",
                use_worktree=True,
                base_branch="--evil",
            ),
        )
    assert invalid_ref.value.code == "worktree_base_branch_invalid"

    driver.resolve_base.side_effect = RoomInputError(
        "missing", code="worktree_base_branch_not_found"
    )
    with pytest.raises(RoomInputError) as missing_ref:
        service.create(
            room_state.room.id,
            CreateChannel(
                name="MissingBase",
                channel_id="0000000000303",
                use_worktree=True,
                base_branch="release/none",
            ),
        )
    assert missing_ref.value.code == "worktree_base_branch_not_found"
    repositories.channels.insert.assert_not_called()

    driver.resolve_base.side_effect = None
    driver.resolve_base.return_value = ResolvedWorktreeBase(
        base_branch="release/v1", base_commit="rel-sha"
    )
    created = service.create(
        room_state.room.id,
        CreateChannel(
            name="FromRelease",
            channel_id="0000000000304",
            use_worktree=True,
            worktree_name="from-rel",
            base_branch=" release/v1 ",
        ),
    )
    assert created.base_branch == "release/v1"
    assert created.base_commit == "rel-sha"
    driver.resolve_base.assert_called_with(room_state.room.workspace_path, "release/v1")
    driver.create.assert_called_with(
        room_state.room.workspace_path, "d:/project-from-rel", "conflua/from-rel", "rel-sha"
    )


def test_preview_worktree_removal_and_delete_precheck_guards(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    driver = Mock(spec=WorktreeDriver)
    service = ChannelService(room_scope, operation_guard, driver, tmp_path)

    # Non-worktree channel rejected for preview and delete(remove_worktree=True)
    with pytest.raises(RoomInputError) as non_wt_preview:
        service.preview_worktree_removal(room_state.room.id, "channel-api")
    assert non_wt_preview.value.code == "channel_not_worktree"

    with pytest.raises(RoomInputError) as force_without_delete:
        service.delete(
            room_state.room.id,
            "channel-wt",
            remove_worktree=True,
            delete_branch=False,
            force_delete_branch=True,
        )
    assert force_without_delete.value.code == "worktree_force_delete_requires_delete_branch"

    with pytest.raises(RoomInputError) as delete_branch_without_wt:
        service.delete(
            room_state.room.id,
            "channel-wt",
            remove_worktree=False,
            delete_branch=True,
        )
    assert delete_branch_without_wt.value.code == "worktree_delete_branch_requires_remove_worktree"

    with pytest.raises(RoomInputError) as non_wt_delete:
        service.delete(room_state.room.id, "channel-api", remove_worktree=True)
    assert non_wt_delete.value.code == "channel_not_worktree"

    wt = _worktree_channel(room_state.room.id)
    repositories.channels.channel.side_effect = None
    repositories.channels.channel.return_value = wt
    repositories.members.list_members.side_effect = None
    repositories.members.list_members.return_value = [
        Member(
            id="m-agent",
            kind="agent",
            session_id="0194f1c1-1111-7000-8000-000000000001",
            name="Worker",
            initials="WO",
            presence="available",
            activity="",
        )
    ]

    with pytest.raises(RoomConflictError) as require_close:
        service.delete(
            room_state.room.id,
            wt.id,
            close_session=False,
            remove_worktree=True,
        )
    assert require_close.value.code == "worktree_remove_requires_close_session"

    driver.preview_removal.return_value = _removal_state(
        is_dirty=True,
        uncommitted_changes_count=2,
        can_remove_worktree=False,
        worktree_block_reason="worktree_dirty",
    )
    preview = service.preview_worktree_removal(room_state.room.id, wt.id)
    assert preview.is_dirty is True
    assert preview.worktree_block_reason == "worktree_dirty"
    with pytest.raises(RoomConflictError) as dirty_err:
        service.delete(room_state.room.id, wt.id, close_session=True, remove_worktree=True)
    assert dirty_err.value.code == "worktree_dirty"

    driver.preview_removal.return_value = _removal_state(
        is_valid_worktree=False,
        can_remove_worktree=False,
        worktree_block_reason="worktree_identity_mismatch",
    )
    with pytest.raises(RoomConflictError) as identity_err:
        service.delete(room_state.room.id, wt.id, close_session=True, remove_worktree=True)
    assert identity_err.value.code == "worktree_identity_mismatch"

    driver.preview_removal.return_value = _removal_state(
        branch_matches_channel=False,
        can_delete_branch=False,
        branch_block_reason="worktree_branch_switched",
    )
    with pytest.raises(RoomConflictError) as switched_err:
        service.delete(
            room_state.room.id,
            wt.id,
            close_session=True,
            remove_worktree=True,
            delete_branch=True,
        )
    assert switched_err.value.code == "worktree_branch_switched"

    driver.preview_removal.return_value = _removal_state(
        branch_checked_out_elsewhere=True,
        can_delete_branch=False,
        branch_block_reason="worktree_branch_in_use",
    )
    with pytest.raises(RoomConflictError) as in_use_err:
        service.delete(
            room_state.room.id,
            wt.id,
            close_session=True,
            remove_worktree=True,
            delete_branch=True,
        )
    assert in_use_err.value.code == "worktree_branch_in_use"

    driver.preview_removal.return_value = _removal_state(
        unmerged_commit_count=3,
        is_branch_merged_or_unchanged=False,
        requires_force_delete_branch=True,
    )
    with pytest.raises(RoomConflictError) as unmerged_err:
        service.delete(
            room_state.room.id,
            wt.id,
            close_session=True,
            remove_worktree=True,
            delete_branch=True,
            force_delete_branch=False,
        )
    assert unmerged_err.value.code == "worktree_branch_unmerged"
    repositories.channels.mark_deleted.assert_not_called()


def test_delete_worktree_executes_cleanup_sequence_and_reports_partial_failures(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    session_id = "0194f1c1-1111-7000-8000-000000000001"
    wt = _worktree_channel(room_state.room.id)
    repositories.channels.channel.side_effect = None
    repositories.channels.channel.return_value = wt
    repositories.members.list_members.side_effect = None
    repositories.members.list_members.return_value = [
        Member(
            id="m-agent",
            kind="agent",
            session_id=session_id,
            name="Worker",
            initials="WO",
            presence="available",
            activity="",
        )
    ]

    # 1. Happy path: DB soft delete -> close session -> remove worktree -> safe delete branch
    order: list[str] = []
    repositories.channels.mark_deleted.side_effect = lambda *_args: order.append("mark_deleted")

    def _close_in_order(sid: str) -> ClosedSession:
        order.append("close_session")
        return ClosedSession(session_id=sid, status="closed")

    session_driver = Mock(spec=SessionDriver)
    session_driver.close_session.side_effect = _close_in_order
    git_driver = Mock(spec=WorktreeDriver)
    git_driver.preview_removal.return_value = _removal_state(branch_tip="safe-tip")
    git_driver.remove_worktree.side_effect = lambda *_args: order.append("remove_worktree")
    git_driver.delete_branch.side_effect = lambda *_args, **_kwargs: order.append("delete_branch")

    ChannelService(room_scope, operation_guard, git_driver, tmp_path).delete(
        room_state.room.id,
        wt.id,
        close_session=True,
        remove_worktree=True,
        delete_branch=True,
        driver=session_driver,
    )
    assert order == ["mark_deleted", "close_session", "remove_worktree", "delete_branch"]
    git_driver.delete_branch.assert_called_once_with(
        room_state.room.workspace_path,
        "conflua/wt",
        force=False,
        safe_verified_tip="safe-tip",
    )

    # 2. Session close failure skips worktree/branch cleanup and reports worktreeCleanupFailure
    git_driver.reset_mock()
    git_driver.preview_removal.return_value = _removal_state(branch_tip="safe-tip")
    session_driver.close_session.side_effect = SessionCloseRejectedError(
        "busy", session_id=session_id
    )
    with pytest.raises(ChannelDeletionPartialError) as skipped:
        ChannelService(room_scope, operation_guard, git_driver, tmp_path).delete(
            room_state.room.id,
            wt.id,
            close_session=True,
            remove_worktree=True,
            delete_branch=True,
            driver=session_driver,
        )
    assert list(skipped.value.failures.keys()) == [session_id]
    assert skipped.value.worktree_cleanup_failure is not None
    assert skipped.value.worktree_cleanup_failure.stage == "worktree"
    assert skipped.value.worktree_cleanup_failure.code == "worktree_cleanup_skipped_session_open"
    git_driver.remove_worktree.assert_not_called()
    git_driver.delete_branch.assert_not_called()

    # 3. Worktree remove failure skips branch delete and reports partial error with empty sessions
    git_driver.reset_mock()
    git_driver.preview_removal.return_value = _removal_state(branch_tip="safe-tip")
    git_driver.remove_worktree.side_effect = RoomConflictError(
        "locked", code="worktree_remove_failed"
    )
    session_driver.close_session.side_effect = lambda sid: ClosedSession(
        session_id=sid, status="closed"
    )
    with pytest.raises(ChannelDeletionPartialError) as remove_fail:
        ChannelService(room_scope, operation_guard, git_driver, tmp_path).delete(
            room_state.room.id,
            wt.id,
            close_session=True,
            remove_worktree=True,
            delete_branch=True,
            driver=session_driver,
        )
    assert remove_fail.value.failures == {}
    assert remove_fail.value.worktree_cleanup_failure is not None
    assert remove_fail.value.worktree_cleanup_failure.stage == "worktree"
    assert remove_fail.value.worktree_cleanup_failure.code == "worktree_remove_failed"
    git_driver.delete_branch.assert_not_called()

    # 4. Branch delete failure reports stage="branch"
    git_driver.reset_mock()
    git_driver.preview_removal.return_value = _removal_state(
        unmerged_commit_count=2,
        is_branch_merged_or_unchanged=False,
        requires_force_delete_branch=True,
        branch_tip="unmerged-tip",
    )
    git_driver.remove_worktree.side_effect = None
    git_driver.delete_branch.side_effect = RoomConflictError(
        "failed", code="worktree_branch_delete_failed"
    )
    with pytest.raises(ChannelDeletionPartialError) as branch_fail:
        ChannelService(room_scope, operation_guard, git_driver, tmp_path).delete(
            room_state.room.id,
            wt.id,
            close_session=True,
            remove_worktree=True,
            delete_branch=True,
            force_delete_branch=True,
            driver=session_driver,
        )
    assert branch_fail.value.failures == {}
    assert branch_fail.value.worktree_cleanup_failure is not None
    assert branch_fail.value.worktree_cleanup_failure.stage == "branch"
    assert branch_fail.value.worktree_cleanup_failure.code == "worktree_branch_delete_failed"
    git_driver.delete_branch.assert_called_once_with(
        room_state.room.workspace_path,
        "conflua/wt",
        force=True,
        safe_verified_tip=None,
    )

    # 5. Archived worktree with missing branch is idempotent even when close_session=False
    archived_wt = _worktree_channel(room_state.room.id, status="archived")
    repositories.channels.channel.return_value = archived_wt
    git_driver.reset_mock()
    git_driver.preview_removal.return_value = _removal_state(
        directory_exists=False,
        is_valid_worktree=False,
        branch_exists=False,
        can_delete_branch=False,
        branch_block_reason="worktree_branch_missing",
    )
    git_driver.remove_worktree.side_effect = None
    git_driver.delete_branch.side_effect = None
    ChannelService(room_scope, operation_guard, git_driver, tmp_path).delete(
        room_state.room.id,
        archived_wt.id,
        close_session=False,
        remove_worktree=True,
        delete_branch=True,
        driver=session_driver,
    )
    git_driver.remove_worktree.assert_called_once_with(
        room_state.room.workspace_path, archived_wt.working_path
    )
    git_driver.delete_branch.assert_not_called()
