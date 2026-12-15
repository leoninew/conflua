from datetime import UTC, datetime
from pathlib import Path
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.channels.ports import WorktreeDriver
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

    def inspect_head(*_args: object) -> str:
        events.append("git_inspect")
        return "current-head"

    room_scope.write.return_value.__enter__.side_effect = enter_write
    driver = Mock(spec=WorktreeDriver)
    driver.inspect.side_effect = inspect_head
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
        driver.inspect.assert_called_once_with(room_state.room.workspace_path)
        driver.create.assert_called_once_with(
            room_state.room.workspace_path, channel.working_path, channel.branch, "current-head"
        )
        driver.verify.assert_called_once_with(
            room_state.room.workspace_path, channel.working_path, channel.branch, "current-head"
        )
        assert events == [
            "git_inspect",
            "git_available",
            "git_create",
            "git_verify",
            "write_enter",
            "insert",
        ]
    else:
        assert channel.working_path == room_state.room.workspace_path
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
    driver.inspect.return_value = "head-sha"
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
    race_driver.inspect.return_value = "head-sha"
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


def test_channel_archive_raises_partial_error_when_session_close_fails(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    tmp_path: Path,
) -> None:
    rejected_session = "0194f1c1-4444-7000-8000-000000000004"
    unknown_session = "0194f1c1-5555-7000-8000-000000000005"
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

    def close_session(session_id: str) -> ClosedSession:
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
