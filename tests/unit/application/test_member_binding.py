import logging
from dataclasses import replace
from unittest.mock import MagicMock, Mock, call

import pytest

from conflua.application.dto.members import (
    BindMember,
    ClosedSession,
    CreateMember,
    CreateSessionRequest,
    RemoveMemberRequest,
    SessionChannel,
    SessionInfo,
    SessionStatus,
)
from conflua.application.errors.members import (
    MemberRemovalPartialError,
    SessionBindingUnavailableError,
    SessionCloseRejectedError,
    SessionCreationRejectedError,
    SessionCreationUnknownError,
    SessionNotFoundError,
    SessionUnavailableError,
)
from conflua.application.members.service import CODEX_SESSION_MISSING_ACTIVITY, MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError
from conflua.domain.rooms.models import Channel, Member, RoomState

SESSION_ID = "00000000-0000-4000-8000-000000000001"
OTHER_SESSION_ID = "00000000-0000-4000-8000-000000000002"


@pytest.fixture
def session_driver() -> Mock:
    driver = Mock(spec=SessionDriver)
    driver.list_sessions.return_value = []
    return driver


@pytest.mark.parametrize("changed_facts", [False, True])
def test_bind_releases_read_scope_and_validates_current_resources_before_saving(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
    changed_facts: bool,
) -> None:
    member = Member(
        id="unbound",
        name="New member",
        initials="NE",
        session_id=None,
        presence="unknown",
        activity="",
    )
    room_state.members.append(member)

    def inspect(thread_id: str, *, runtime: str | None = None) -> SessionInfo:
        del runtime
        room_scope.read.return_value.__exit__.assert_called_once()
        if changed_facts:
            member.session_id = OTHER_SESSION_ID
        return SessionInfo(thread_id, "codex", "Original", "idle", cwd="d:/project")

    session_driver.inspect.side_effect = inspect
    service = MemberService(room_scope, operation_guard, session_driver)
    request = BindMember(session_id=SESSION_ID)
    if changed_facts:
        with pytest.raises(RoomConflictError, match="先解绑"):
            service.bind(room_state.room.id, member.id, request)
        repositories.members.save_members.assert_not_called()
    else:
        bound = service.bind(room_state.room.id, member.id, request)
        assert bound.session_id == SESSION_ID
        assert bound.metadata.members[-1].id == member.id
        repositories.members.save_members.assert_called_once()
    session_driver.inspect.assert_called_once_with(SESSION_ID, runtime="codex")


def test_empty_sessions_and_driver_failure_do_not_bind_members(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    room_state.members.append(
        Member(
            id="unbound",
            name="Worker",
            initials="WO",
            session_id=None,
            presence="unknown",
            activity="",
        )
    )
    service = MemberService(room_scope, operation_guard, session_driver)
    assert service.candidates("conflua") == []
    session_driver.list_sessions.side_effect = TimeoutError("secret upstream detail")
    session_driver.inspect.side_effect = TimeoutError("secret upstream detail")
    with pytest.raises(SessionUnavailableError):
        service.candidates("conflua")
    with pytest.raises(SessionUnavailableError):
        service.bind("conflua", "unbound", BindMember(session_id=SESSION_ID))
    repositories.members.save_members.assert_not_called()


def test_bind_stores_session_metadata(
    room_scope: MagicMock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    session_driver.inspect.return_value = SessionInfo(
        SESSION_ID, "codex", "Original", "idle", cwd="d:/project"
    )
    service = MemberService(room_scope, operation_guard, session_driver)
    member = service.create_member("conflua", CreateMember(name="NewMember"))
    bound = service.bind("conflua", member.id, BindMember(session_id=SESSION_ID))
    session = next(item for item in bound.metadata.sessions if item.id == SESSION_ID)
    assert session.name == "Original"


def test_create_session_uses_explicit_directory_without_creating_a_member(
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    session_driver.create_session.return_value = SessionInfo(
        SESSION_ID, "sub2api", "New session", "idle", model="gpt-6.1-terra", cwd="D:/project"
    )
    created = MemberService(room_scope, operation_guard, session_driver).create_session(
        CreateSessionRequest(cwd="D:/project", model="sub2api/gpt-6.1-terra"),
    )

    session_driver.create_session.assert_called_once_with(
        "D:/project", "sub2api/gpt-6.1-terra", runtime="codex"
    )
    assert created.id == SESSION_ID and created.requested_model == "sub2api/gpt-6.1-terra"
    assert (created.provider, created.model, created.cwd) == (
        "sub2api",
        "gpt-6.1-terra",
        "D:/project",
    )
    repositories.members.save_members.assert_not_called()


def test_create_session_rejects_a_relative_directory_before_start(
    room_scope: MagicMock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    with pytest.raises(RoomInputError, match="工作目录"):
        MemberService(room_scope, operation_guard, session_driver).create_session(
            CreateSessionRequest(model="sub2api/gpt-6.1-terra", cwd="relative"),
        )

    session_driver.create_session.assert_not_called()


@pytest.mark.parametrize(
    ("failure", "error"),
    [
        (SessionCreationRejectedError("rejected"), RoomConflictError),
        (SessionCreationUnknownError("unknown"), SessionCreationUnknownError),
    ],
)
def test_create_session_maps_driver_outcomes_without_joining(
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
    failure: Exception,
    error: type[Exception],
) -> None:
    session_driver.create_session.side_effect = failure

    with pytest.raises(error):
        MemberService(room_scope, operation_guard, session_driver).create_session(
            CreateSessionRequest(cwd="D:/project", model="provider/model"),
        )

    repositories.members.save_members.assert_not_called()


@pytest.mark.parametrize("working_path", ["d:/project", "d:/worktrees/feature"])
def test_discovery_queries_sessions_in_the_channel_working_directory(
    room_state: RoomState,
    room_scope: MagicMock,
    operation_guard: MagicMock,
    session_driver: Mock,
    working_path: str,
) -> None:
    room_state.working_path = working_path
    session_driver.list_sessions.return_value = [
        SessionInfo("matching", "codex", "Matching", "idle"),
    ]
    candidates = MemberService(room_scope, operation_guard, session_driver).candidates("conflua")
    session_driver.list_sessions.assert_called_once_with(working_path, runtime="codex")
    assert [candidate.id for candidate in candidates] == ["matching"]


def test_candidates_exclude_archived_sessions(
    room_scope: MagicMock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    session_driver.list_sessions.return_value = [
        SessionInfo("archived", "codex", "Archived", "idle", archived=True),
        SessionInfo("archived-unavailable", "codex", "Archived", "unavailable", archived=True),
        SessionInfo("unavailable", "codex", "Unavailable", "unavailable"),
        SessionInfo("available", "codex", "Available", "idle"),
    ]

    candidates = MemberService(room_scope, operation_guard, session_driver).candidates("conflua")

    assert [candidate.id for candidate in candidates] == ["unavailable", "available"]


@pytest.mark.parametrize("status", ["idle", "unavailable"])
def test_candidates_include_joined_channels_without_changing_current_membership(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
    status: SessionStatus,
) -> None:
    session_driver.list_sessions.return_value = [
        SessionInfo("shared", "codex", "Shared", status),
        SessionInfo("current", "codex", "Current", "idle"),
        SessionInfo("fresh", "codex", "Fresh", "idle"),
    ]
    channels = [
        SessionChannel(id="channel-api", name="API"),
        SessionChannel(id="channel-web", name="Web"),
    ]
    repositories.channels.list_active.side_effect = None
    repositories.channels.list_active.return_value = [
        Channel(
            id="channel-default",
            room_id="conflua",
            name="默认",
            description="",
            working_path="d:/project",
            is_default=True,
            workspace_kind="existing",
        ),
        Channel(
            id="channel-api",
            room_id="conflua",
            name="API",
            description="",
            working_path="d:/project",
            is_default=False,
            workspace_kind="existing",
        ),
        Channel(
            id="channel-web",
            room_id="conflua",
            name="Web",
            description="",
            working_path="d:/project",
            is_default=False,
            workspace_kind="existing",
        ),
    ]
    repositories.members.list_members.side_effect = None
    repositories.members.list_members.return_value = [
        Member(
            id="current-member",
            session_id="current",
            name="Current",
            initials="CU",
            presence="available",
            activity="",
        )
    ]
    repositories.members.active_bindings_in_room.side_effect = None
    repositories.members.active_bindings_in_room.return_value = [
        ("shared", "channel-api", "member-api"),
        ("shared", "channel-web", "member-web"),
        ("current", "channel-default", "current-member"),
    ]

    shared, current, fresh = MemberService(room_scope, operation_guard, session_driver).candidates(
        "conflua"
    )

    assert shared.joined_channels == channels
    assert shared.member_id is None
    assert shared.usable == (status == "idle")
    assert shared.model_dump(by_alias=True)["joinedChannels"] == [
        {"id": "channel-api", "name": "API", "isDefault": False, "workspaceKind": "existing"},
        {"id": "channel-web", "name": "Web", "isDefault": False, "workspaceKind": "existing"},
    ]
    assert current.member_id == "current-member"
    assert current.joined_channels == [
        SessionChannel(id="channel-default", name="默认", is_default=True)
    ]
    assert fresh.joined_channels == []
    assert fresh.member_id is None
    # Called once inside record_observations() to lock bound channels and once for joined_channels.
    assert repositories.members.active_bindings_in_room.call_args_list == [
        call("conflua"),
        call("conflua"),
    ]


def test_invalid_binding_does_not_save_resources(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    room_state.members.append(
        Member(
            id="unbound",
            name="Worker",
            initials="WO",
            session_id=None,
            presence="unknown",
            activity="",
        )
    )
    session_driver.inspect.return_value = SessionInfo(OTHER_SESSION_ID, "codex", "Other", "idle")
    with pytest.raises(SessionBindingUnavailableError, match="身份不匹配"):
        MemberService(room_scope, operation_guard, session_driver).bind(
            "conflua", "unbound", BindMember(session_id=SESSION_ID)
        )
    repositories.members.save_members.assert_not_called()


@pytest.mark.parametrize("failure", ["unavailable", "identity"])
def test_presence_failure_records_unknown_and_continues_other_members(
    failure: str,
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = [
        (
            "conflua",
            "channel-default",
            "frontend-worker",
            "frontend-worker",
            "frontend-worker-session",
        ),
        (
            "conflua",
            "channel-default",
            "backend-worker",
            "backend-worker",
            "backend-worker-session",
        ),
    ]
    room_state.members = [
        member
        for member in room_state.members
        if member.id in {"frontend-worker", "backend-worker"}
    ]

    def inspect_sessions(
        session_ids: list[str], *, cancelled: object = None, include_offline: bool = True
    ) -> dict[str, SessionInfo | Exception]:
        del cancelled
        assert include_offline
        room_scope.read.return_value.__exit__.assert_called_once()
        assert list(session_ids) == ["frontend-worker-session", "backend-worker-session"]
        backend = SessionInfo("backend-worker-session", "codex", "Original", "idle")
        frontend = SessionInfo("frontend-worker-session", "codex", "Original", "idle")
        failed_entry: SessionInfo | Exception = (
            TimeoutError("upstream unavailable")
            if failure == "unavailable"
            else replace(frontend, id="different")
        )
        return {
            "frontend-worker-session": failed_entry,
            "backend-worker-session": backend,
        }

    session_driver.inspect_sessions.side_effect = inspect_sessions
    MemberService(room_scope, operation_guard, session_driver).refresh_presence(
        logging.getLogger("tests.member-presence"), lambda: False
    )
    observations = {
        observation.args[2]: observation
        for observation in repositories.members.save_observation.call_args_list
    }
    assert set(observations) == {"frontend-worker", "backend-worker"}
    failed = observations["frontend-worker"]
    assert failed.args[4] == "unknown" and failed.args[7] is None
    assert "未能核验" in failed.args[5]
    assert failed.kwargs["refresh_cutoff"] < failed.args[6]
    assert observations["backend-worker"].args[4] == "available"
    session_driver.inspect.assert_not_called()
    session_driver.list_sessions.assert_not_called()
    repositories.members.list_sessions.assert_not_called()


@pytest.mark.parametrize("stale", [True, False])
def test_periodic_presence_only_repairs_stale_omissions(
    stale: bool,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    front = "frontend-worker-session"
    back = "backend-worker-session"
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = [
        ("conflua", "channel-default", "frontend-worker", "Front", front),
        ("conflua", "channel-default", "backend-worker", "Back", back),
    ]
    repositories.members.active_binding_presences.return_value = {
        front: {"offline"},
        back: {"offline", "busy"} if stale else {"offline"},
    }
    session_driver.inspect_sessions.side_effect = [
        {},
        {back: SessionInfo(back, "claude", "Back", "offline", runtime="claude")},
    ]
    logger = Mock()
    cancelled = Mock(return_value=False)
    service = MemberService(room_scope, operation_guard, session_driver)
    service.refresh_presence(logger, cancelled, full=False)
    expected = [call([front, back], cancelled=cancelled, include_offline=False)]
    if stale:
        expected.append(call([back], cancelled=cancelled, include_offline=True))
        repositories.members.save_observation.assert_called_once()
        assert repositories.members.save_observation.call_args.args[3:5] == (back, "offline")
    else:
        room_scope.write.assert_not_called()
    assert session_driver.inspect_sessions.call_args_list == expected
    logger.warning.assert_not_called()


def test_presence_failure_logs_once_until_the_session_recovers(
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = [
        (
            "conflua",
            "channel-default",
            "frontend-worker",
            "frontend-worker",
            "frontend-worker-session",
        )
    ]
    first_error = TimeoutError("upstream unavailable")
    session_driver.inspect_sessions.side_effect = [
        {"frontend-worker-session": first_error},
        {"frontend-worker-session": TimeoutError("still unavailable")},
        {
            "frontend-worker-session": SessionInfo(
                "frontend-worker-session", "codex", "Original", "idle"
            )
        },
    ]
    logger = Mock(spec=logging.Logger)
    service = MemberService(room_scope, operation_guard, session_driver)

    for _ in range(3):
        service.refresh_presence(logger, lambda: False)

    logger.warning.assert_called_once_with(
        "Member presence unavailable session=%s reason=%s",
        "frontend-worker-session",
        first_error,
    )
    logger.exception.assert_not_called()
    assert "frontend-worker-session" not in service.unavailable_presence_sessions


def test_refresh_presence_skips_archived_channels_and_deleted_rooms(
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    repositories.channels.active_channel_ids.return_value = {("conflua", "channel-default")}
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = [
        ("conflua", "channel-archived", "m1", "Archived", "archived-session"),
        ("deleted-room", "channel-default", "m2", "Deleted", "deleted-session"),
    ]
    service = MemberService(room_scope, operation_guard, session_driver)
    service.refresh_presence(logging.getLogger("tests.member-presence"), lambda: False)

    session_driver.inspect_sessions.assert_not_called()
    repositories.members.save_observation.assert_not_called()


def test_refresh_presence_marks_all_unknown_when_batch_rpc_fails(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = [
        (
            "conflua",
            "channel-default",
            "frontend-worker",
            "frontend-worker",
            "frontend-worker-session",
        )
    ]
    room_state.members = [m for m in room_state.members if m.id == "frontend-worker"]
    error = TimeoutError("daemon unreachable")
    session_driver.inspect_sessions.side_effect = error
    logger = Mock(spec=logging.Logger)
    service = MemberService(room_scope, operation_guard, session_driver)

    service.refresh_presence(logger, lambda: False)

    logger.warning.assert_called_once_with(
        "Member presence unavailable session=%s reason=%s",
        "frontend-worker-session",
        error,
    )
    saved = repositories.members.save_observation.call_args.args
    assert saved[2] == "frontend-worker" and saved[4] == "unknown"


def test_remove_member_logs_warning_and_succeeds_when_codex_session_not_found(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    repositories.groups.list_groups.return_value = []
    target = next(m for m in room_state.members if m.id == "frontend-worker")
    target.session_id = SESSION_ID
    session_driver.close_session.side_effect = SessionCloseRejectedError(
        "Codex 中不存在该会话或会话已失效，无需归档",
        session_id=SESSION_ID,
        code="session_not_found",
    )
    logger = Mock(spec=logging.Logger)
    service = MemberService(room_scope, operation_guard, session_driver, logger=logger)

    result = service.remove_member(
        room_state.room.id,
        target.id,
        RemoveMemberRequest(close_session=True, expected_session_id=SESSION_ID),
    )

    assert result.deleted_at is not None
    assert result.session_close == ClosedSession(session_id=SESSION_ID, status="not_found")
    logger.warning.assert_called_once()
    message, *arguments = logger.warning.call_args.args
    assert SESSION_ID in (message % tuple(arguments))


def test_remove_member_raises_partial_when_codex_rejects_live_session_close(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    repositories.groups.list_groups.return_value = []
    target = next(m for m in room_state.members if m.id == "frontend-worker")
    target.session_id = SESSION_ID
    session_driver.close_session.side_effect = SessionCloseRejectedError(
        "Codex 拒绝关闭会话",
        session_id=SESSION_ID,
        code="session_close_rejected",
    )
    service = MemberService(room_scope, operation_guard, session_driver)

    with pytest.raises(MemberRemovalPartialError) as caught:
        service.remove_member(
            room_state.room.id,
            target.id,
            RemoveMemberRequest(close_session=True, expected_session_id=SESSION_ID),
        )
    assert caught.value.code == "session_close_rejected"


def test_targeted_presence_only_saves_verified_session(
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    idle = SessionInfo("target", "codex", "Worker", "idle")
    repositories.channels.active_channel_ids.return_value = {("conflua", "channel-default")}
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = [
        ("conflua", "channel-default", "target-member", "Worker", "target")
    ]
    session_driver.inspect.side_effect = [TimeoutError(), replace(idle, id="other"), idle]
    service = MemberService(room_scope, operation_guard, session_driver)
    for _ in range(3):
        service.refresh_session_presence("target", logging.getLogger("tests.member-presence"))

    repositories.members.save_observation.assert_called_once()
    saved = repositories.members.save_observation.call_args.args
    assert saved[:6] == (
        "conflua",
        "channel-default",
        "target-member",
        "target",
        "available",
        MemberService.activity(idle),
    )


@pytest.mark.parametrize("status", ["unavailable", "idle"])
def test_candidates_explain_unavailable_sessions_and_record_presence(
    status: str,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    info = SessionInfo("frontend-worker-session", "codex", "Existing", "idle")
    if status == "unavailable":
        info = replace(info, status="unavailable")
    session_driver.list_sessions.return_value = [info]
    candidate = MemberService(room_scope, operation_guard, session_driver).candidates("conflua")[0]
    assert candidate.member_id == "frontend-worker"
    assert candidate.usable is (status == "idle")
    if status == "unavailable":
        assert candidate.unavailable_reason and "独立实例" in candidate.unavailable_reason
    recorded = next(
        observation
        for observation in repositories.members.save_observation.call_args_list
        if observation.args[3] == info.id
    )
    assert recorded.args[4] == candidate.presence
    if not candidate.usable:
        assert recorded.args[5] == candidate.unavailable_reason


def test_candidates_for_antigravity_does_not_mark_codex_members_unknown(
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    repositories.members.session_runtimes.return_value = {
        "frontend-worker-session": "codex",
        "backend-worker-session": "codex",
        "test-worker-session": "codex",
    }
    session_driver.list_sessions.return_value = [
        SessionInfo(
            "agy-session-1",
            "antigravity",
            "Agy Session",
            "idle",
            cwd="d:/project",
            runtime="antigravity",
        )
    ]
    candidates = MemberService(room_scope, operation_guard, session_driver).candidates(
        "conflua", runtime="antigravity"
    )
    session_driver.list_sessions.assert_called_once_with("d:/project", runtime="antigravity")
    assert len(candidates) == 1
    assert candidates[0].runtime == "antigravity"
    repositories.members.save_observation.assert_not_called()


def test_targeted_presence_records_missing_codex_session_activity(
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    repositories.channels.active_channel_ids.return_value = {("conflua", "channel-default")}
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = [
        ("conflua", "channel-default", "target-member", "Worker", "missing-codex")
    ]
    repositories.members.session_runtime.return_value = "codex"
    session_driver.inspect.side_effect = SessionNotFoundError("missing")

    service = MemberService(room_scope, operation_guard, session_driver)
    service.refresh_session_presence("missing-codex", logging.getLogger("tests.member-presence"))

    repositories.members.save_observation.assert_called_once()
    saved = repositories.members.save_observation.call_args.args
    assert saved[:6] == (
        "conflua",
        "channel-default",
        "target-member",
        "missing-codex",
        "unknown",
        CODEX_SESSION_MISSING_ACTIVITY,
    )


def test_refresh_presence_distinguishes_missing_codex_session_from_transport_failure(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    repositories.channels.active_channel_ids.return_value = {("conflua", "channel-default")}
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = [
        ("conflua", "channel-default", "frontend-worker", "前端", "frontend-worker-session"),
        ("conflua", "channel-default", "backend-worker", "后端", "backend-worker-session"),
    ]
    repositories.members.session_runtimes.return_value = {
        "frontend-worker-session": "codex",
        "backend-worker-session": "codex",
    }
    session_driver.inspect_sessions.return_value = {
        "frontend-worker-session": SessionNotFoundError("missing"),
        "backend-worker-session": TimeoutError("daemon timeout"),
    }

    service = MemberService(room_scope, operation_guard, session_driver)
    service.refresh_presence(logging.getLogger("tests.member-presence"), lambda: False)

    saved_by_session = {
        call.args[3]: (call.args[4], call.args[5])
        for call in repositories.members.save_observation.call_args_list
    }
    assert saved_by_session["frontend-worker-session"] == (
        "unknown",
        CODEX_SESSION_MISSING_ACTIVITY,
    )
    assert saved_by_session["backend-worker-session"] == (
        "unknown",
        "未能核验原会话的当前接入状态；请使用共享 daemon 打开后刷新",
    )


def test_binding_changes_emit_session_event_to_other_active_channels_only(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
    session_driver: Mock,
) -> None:
    member = Member(
        id="shared-member",
        name="Shared",
        initials="SH",
        session_id=None,
        presence="unknown",
        activity="",
    )
    room_state.members.append(member)
    repositories.channels.active_channel_ids.return_value = {
        ("conflua", "channel-default"),
        ("conflua", "channel-api"),
    }
    repositories.members.active_bindings_in_room.side_effect = None
    repositories.members.active_bindings_in_room.return_value = [
        (SESSION_ID, "channel-default", "shared-member"),
        (SESSION_ID, "channel-api", "member-api"),
        (SESSION_ID, "channel-archived", "member-archived"),
    ]
    session_driver.inspect.return_value = SessionInfo(
        SESSION_ID, "codex", "Shared Session", "idle", cwd="d:/project"
    )

    service = MemberService(room_scope, operation_guard, session_driver)
    service.bind("conflua", "shared-member", BindMember(session_id=SESSION_ID))

    assert call("conflua", "channel-api", "session", SESSION_ID) in (
        repositories.events.append.call_args_list
    )
    assert call("conflua", "channel-archived", "session", SESSION_ID) not in (
        repositories.events.append.call_args_list
    )
    assert call("conflua", "channel-default", "session", SESSION_ID) not in (
        repositories.events.append.call_args_list
    )

    repositories.events.append.reset_mock()
    repositories.members.active_bindings_in_room.return_value = [
        (SESSION_ID, "channel-api", "member-api"),
        (SESSION_ID, "channel-archived", "member-archived"),
    ]

    service.unbind("conflua", "shared-member")

    assert repositories.events.append.call_args_list == [
        call("conflua", "channel-api", "session", SESSION_ID),
    ]


def test_remove_member_uses_close_session_on_removal_when_supported(
    room_state: RoomState,
    room_scope: MagicMock,
    repositories: Mock,
    operation_guard: MagicMock,
) -> None:
    for member in room_state.members:
        if member.id == "frontend-worker":
            member.session_id = SESSION_ID
    driver = Mock()
    driver.list_sessions.return_value = []
    driver.close_session_on_removal.return_value = ClosedSession(
        session_id=SESSION_ID, status="closed"
    )
    driver.close_session.return_value = ClosedSession(session_id=SESSION_ID, status="closed")
    repositories.members.all_active_bindings.side_effect = None
    repositories.members.all_active_bindings.return_value = []

    service = MemberService(room_scope, operation_guard, driver)
    result = service.remove_member(
        "conflua",
        "frontend-worker",
        RemoveMemberRequest(close_session=True, expected_session_id=SESSION_ID),
    )

    assert result.session_close == ClosedSession(session_id=SESSION_ID, status="closed")
    driver.close_session_on_removal.assert_called_once_with(SESSION_ID)
    driver.close_session.assert_not_called()

    # Direct close_session still calls driver.close_session.
    service.close_session(SESSION_ID)
    driver.close_session.assert_called_once_with(SESSION_ID)
