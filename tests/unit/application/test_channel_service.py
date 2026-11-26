from pathlib import Path
from unittest.mock import MagicMock, Mock

import pytest

from conflua.application.channels.ports import WorktreeDriver
from conflua.application.channels.service import ChannelService
from conflua.application.dto.channels import CreateChannel
from conflua.domain.identifiers import is_tsid
from conflua.domain.rooms.errors import RoomConflictError
from conflua.domain.rooms.models import RoomState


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
        assert channel.working_path == (tmp_path / room_state.room.id / channel.id).as_posix()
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
    expected_path = (tmp_path.resolve() / room_state.room.id / "0000000000123").as_posix()
    repositories.channels.worktree_paths.return_value = [expected_path]
    driver = Mock(spec=WorktreeDriver)

    with pytest.raises(RoomConflictError) as error:
        ChannelService(room_scope, operation_guard, driver, tmp_path).create(
            room_state.room.id,
            CreateChannel(name="API", channel_id="0000000000123", use_worktree=True),
        )
    assert error.value.code == "worktree_path_exists"
    room_scope.write.assert_not_called()
    repositories.channels.insert.assert_not_called()
    driver.inspect.assert_not_called()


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
