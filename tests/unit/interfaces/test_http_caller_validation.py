from collections.abc import Iterator
from contextlib import contextmanager
from types import SimpleNamespace
from unittest.mock import Mock

import pytest
from fastapi import FastAPI, Request
from fastapi.dependencies.models import Dependant
from fastapi.routing import APIRoute

from conflua.application.channels.ports import ChannelRepository
from conflua.application.members.ports import GroupRepository, MemberRepository
from conflua.application.messages.ports import MessageRepository
from conflua.application.persistence import Repositories
from conflua.application.rooms.ports import RoomRepository
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.domain.rooms.errors import RoomNotFoundError
from conflua.domain.rooms.models import Channel, Member, Room, Session
from conflua.interfaces.http.capabilities.routes import router as capability_router
from conflua.interfaces.http.dto import HttpDependencies
from conflua.interfaces.http.members.routes import router as member_router
from conflua.interfaces.http.messages.routes import router as message_router
from conflua.interfaces.http.persistence import (
    get_independent_management_room_id,
    get_independent_management_scope,
    get_independent_scope,
    get_request_management_room_id,
    get_request_management_scope,
    get_request_scope,
)
from conflua.interfaces.http.rooms.dependencies import get_management_room_queries
from conflua.interfaces.http.tasks.routes import router as task_router


class _StaticScope(RepositoryScope[Repositories]):
    def __init__(self, repos: Repositories) -> None:
        self._repos = repos

    @contextmanager
    def read(self) -> Iterator[Repositories]:
        yield self._repos

    @contextmanager
    def write(self) -> Iterator[Repositories]:
        yield self._repos


def _dependency_calls(dependant: Dependant) -> set[object]:
    calls: set[object] = set()
    stack = list(dependant.dependencies)
    while stack:
        item = stack.pop()
        if item.call is not None:
            calls.add(item.call)
        stack.extend(item.dependencies)
    return calls


def _build_request(
    *,
    session_id: str,
    channel_id: str = "ch-new",
    joined_session_id: str | None = None,
) -> Request:
    room = Room(
        id="room-1",
        name="Room",
        workspace_path="d:/project",
        raw_workspace_path="d:/project",
        description="",
    )
    channel = Channel(
        id=channel_id,
        room_id="room-1",
        name="New Channel",
        description="",
        working_path="d:/project",
        is_default=False,
        workspace_kind="existing",
    )
    rooms = Mock(spec=RoomRepository)
    rooms.room.return_value = room
    channels = Mock(spec=ChannelRepository)
    channels.room_id_for_channel.return_value = "room-1"
    channels.channel.return_value = channel
    channels.find_channel.return_value = channel
    channels.working_path.return_value = "d:/project"

    members_list = [
        Member(
            id="user-1",
            kind="human",
            session_id=None,
            name="用户",
            initials="用户",
            presence="available",
            activity="",
        )
    ]
    if joined_session_id is not None:
        members_list.append(
            Member(
                id="member-joined",
                kind="agent",
                session_id=joined_session_id,
                name="架构",
                initials="架构",
                presence="available",
                activity="",
            )
        )
    members = Mock(spec=MemberRepository)
    members.list_members.return_value = members_list
    members.list_sessions.return_value = (
        [Session(id=joined_session_id, name="架构", provider="antigravity", presence="available")]
        if joined_session_id is not None
        else []
    )
    groups = Mock(spec=GroupRepository)
    groups.list_groups.return_value = []
    messages = Mock(spec=MessageRepository)
    messages.select_window.return_value = ([], False, False)

    repos = Mock(spec=Repositories)
    repos.rooms = rooms
    repos.channels = channels
    repos.members = members
    repos.groups = groups
    repos.messages = messages
    scope = _StaticScope(repos)

    app = FastAPI()
    app.state.http_dependencies = HttpDependencies(
        request_scope=lambda _tx: scope,
        request_channel_service=lambda _tx: Mock(),
        independent_channel_service=Mock(),
        scope=scope,
        guard=Mock(spec=OperationGuard),
        session_driver=Mock(),
        queue_driver=Mock(),
        capability_driver=Mock(),
        logging=Mock(),
    )
    request = Request(
        {
            "type": "http",
            "app": app,
            "path_params": {"channel_id": channel_id},
            "headers": [(b"x-conflua-session-id", session_id.encode("utf-8"))],
        }
    )
    request.state.database_transaction = SimpleNamespace()
    return request


def test_management_dependencies_allow_unjoined_session_headers() -> None:
    request = _build_request(session_id="session-in-another-channel", channel_id="ch-new")

    independent_scope = get_independent_management_scope(request)
    assert get_independent_management_room_id(request, independent_scope) == "room-1"

    request_scope = get_request_management_scope(request)
    assert get_request_management_room_id(request, request_scope) == "room-1"

    tree = get_management_room_queries(request_scope, "ch-new").member_tree("room-1")
    assert [member.id for member in tree.members] == ["user-1"]
    page = get_management_room_queries(request_scope, "ch-new").page("room-1")
    assert page.messages == []
    assert not hasattr(request.state, "caller_member_id")


def test_collaboration_dependencies_reject_unjoined_session_headers() -> None:
    request = _build_request(session_id="session-in-another-channel", channel_id="ch-new")

    with pytest.raises(RoomNotFoundError) as exc_info:
        get_request_scope(request)

    assert exc_info.value.code == "session_not_joined"


def test_collaboration_dependencies_resolve_joined_caller_member_id() -> None:
    request = _build_request(
        session_id="session-joined",
        channel_id="ch-joined",
        joined_session_id="session-joined",
    )

    get_request_scope(request)
    assert request.state.caller_member_id == "member-joined"

    request.state.caller_member_id = None
    get_independent_scope(request)
    assert request.state.caller_member_id == "member-joined"


def test_management_and_collaboration_routes_wire_expected_caller_scopes() -> None:
    routes_by_name = {
        route.name: route
        for router in (member_router, capability_router, message_router, task_router)
        for route in router.routes
        if isinstance(route, APIRoute) and route.name
    }

    management_routes = {
        "list_sessions",
        "get_member_tree",
        "create_member_group",
        "update_member_group",
        "delete_member_group",
        "add_member",
        "create_member",
        "update_member",
        "interrupt_member",
        "resume_member",
        "get_member_models",
        "update_member_model",
        "delete_member",
        "remove_member",
        "bind_member",
        "unbind_member",
        "list_skills",
        "list_mcp_servers",
        "list_messages",
        "get_message_updates",
        "get_message_by_seq",
        "get_message",
    }
    for name in management_routes:
        calls = _dependency_calls(routes_by_name[name].dependant)
        assert get_request_scope not in calls, name
        assert get_independent_scope not in calls, name

    collaboration_routes = {
        "get_session_member",
        "get_catalog",
        "query_context",
        "publish_message",
        "get_publication",
        "create_message",
        "delete_message",
        "create_task",
    }
    for name in collaboration_routes:
        calls = _dependency_calls(routes_by_name[name].dependant)
        assert get_request_scope in calls or get_independent_scope in calls, name
