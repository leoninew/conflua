import asyncio
import errno
import json
from collections.abc import Mapping
from dataclasses import dataclass
from typing import Any
from unittest.mock import Mock
from urllib.request import Request

import pytest
from mcp.shared.exceptions import MCPError
from mcp.types import CallToolResult

from conflua.interfaces.cli import main as cli_main
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.mcp import create_mcp_server
from conflua.interfaces.transport import HttpResponse


@dataclass
class _FakeResponse:
    status: int
    headers: Mapping[str, str]
    content: bytes

    def read(self) -> bytes:
        return self.content

    def close(self) -> None:
        pass


def test_tool_catalog_exposes_streamlined_orthogonal_tools() -> None:
    def reject_request(request: Request, *, timeout: float) -> HttpResponse:
        raise AssertionError("Tool discovery must not send HTTP requests")

    server = create_mcp_server(ConfluaClient("http://unused", 10, opener=reject_request))
    tools = {tool.name: tool for tool in asyncio.run(server.list_tools())}
    expected_tools = {
        "preferences_get",
        "preferences_update",
        "preferences_apply_codex_proxy",
        "room_list",
        "room_create",
        "room_update",
        "room_delete",
        "channel_list",
        "channel_get",
        "channel_create",
        "channel_update",
        "channel_archive",
        "channel_delete",
        "channel_clear",
        "channel_skills",
        "queue_list",
        "queue_clear",
        "queue_delete",
        "codex_queue_list",
        "member_tree",
        "member_group_create",
        "member_group_update",
        "member_group_delete",
        "member_sessions",
        "member_add",
        "member_bind",
        "member_unbind",
        "member_update",
        "member_interrupt",
        "member_resume",
        "member_model",
        "member_model_update",
        "member_mcp",
        "member_remove",
        "member_catalog",
        "member_context",
        "session_create",
        "session_get",
        "session_models",
        "session_close",
        "session_bindings",
        "message_list",
        "message_get",
        "message_publish",
        "message_publication_get",
        "image_upload",
    }
    assert len(expected_tools) == 46
    assert expected_tools == tools.keys()

    publish = tools["message_publish"]
    assert set(publish.input_schema["required"]) == {
        "channel_id",
        "publication_id",
        "content",
    }
    assert "room_id" not in publish.input_schema["properties"]
    assert "reply_to_message_seq" in publish.input_schema["properties"]
    assert "capabilities" in publish.input_schema["properties"]
    assert "close_session" in tools["member_group_delete"].input_schema["properties"]
    archive_schema = tools["channel_archive"].input_schema["properties"]["close_session"]
    assert archive_schema["type"] == "boolean" and archive_schema["default"] is True
    room_delete = tools["room_delete"]
    assert room_delete.input_schema["required"] == ["room_id"]
    close_schema = room_delete.input_schema["properties"]["close_session"]
    assert close_schema["type"] == "boolean" and close_schema["default"] is True
    assert room_delete.annotations and room_delete.annotations.destructive_hint
    assert "archived channels" not in (tools["session_bindings"].description or "")

    unscoped = {
        "preferences_get",
        "preferences_update",
        "preferences_apply_codex_proxy",
        "room_list",
        "room_create",
        "room_update",
        "room_delete",
        "channel_list",
        "channel_get",
        "channel_create",
        "channel_archive",
        "channel_update",
        "channel_delete",
        "session_create",
        "session_get",
        "session_models",
        "session_close",
        "session_bindings",
        "codex_queue_list",
    }
    for name in expected_tools - unscoped:
        assert "channel_id" in tools[name].input_schema["required"]
        assert "room_id" not in tools[name].input_schema["properties"]
    for name in ("channel_get", "channel_archive", "channel_update", "channel_delete"):
        assert "channel_id" in tools[name].input_schema["required"]
        assert "room_id" not in tools[name].input_schema["properties"]

    assert set(tools["channel_create"].input_schema["required"]) == {"room_id", "name"}
    assert "channel_id" in tools["channel_create"].input_schema["properties"]
    assert set(tools["session_create"].input_schema["required"]) == {"cwd", "model"}

    add = tools["member_add"]
    assert set(add.input_schema["required"]) == {"channel_id", "name"}
    assert "session" in add.input_schema["properties"]
    update = tools["member_update"]
    assert set(update.input_schema["required"]) == {"channel_id", "member_id"}
    assert "session_name" in update.input_schema["properties"]

    assert publish.annotations and publish.annotations.idempotent_hint
    for name in ("room_delete", "channel_archive", "member_group_delete", "member_resume"):
        annotations = tools[name].annotations
        assert annotations and annotations.open_world_hint
    resume = tools["member_resume"].annotations
    assert resume and resume.idempotent_hint

    for name in ("member_context", "member_sessions"):
        annotations = tools[name].annotations
        assert annotations and not annotations.read_only_hint

    queue_list = tools["queue_list"]
    assert queue_list.annotations
    assert queue_list.annotations.read_only_hint
    assert queue_list.annotations.idempotent_hint
    assert not queue_list.annotations.destructive_hint

    queue_clear = tools["queue_clear"]
    assert queue_clear.annotations
    assert not queue_clear.annotations.read_only_hint
    assert not queue_clear.annotations.idempotent_hint
    assert queue_clear.annotations.destructive_hint
    assert queue_clear.annotations.open_world_hint
    clear_schema = queue_clear.input_schema["properties"]["clear_codex"]
    assert clear_schema["type"] == "boolean" and clear_schema["default"] is False

    prefs_props = tools["preferences_update"].input_schema["properties"]
    assert "codex_https_proxy" in prefs_props
    assert "antigravity_https_proxy" in prefs_props

    apply_proxy = tools["preferences_apply_codex_proxy"]
    assert apply_proxy.annotations
    assert not apply_proxy.annotations.read_only_hint
    assert not apply_proxy.annotations.idempotent_hint
    assert apply_proxy.annotations.destructive_hint
    assert apply_proxy.annotations.open_world_hint
    confirm_schema = apply_proxy.input_schema["properties"]["confirmed"]
    assert confirm_schema["type"] == "boolean" and confirm_schema["default"] is False

    def schema_objects(value: object) -> list[dict[str, object]]:
        if isinstance(value, dict):
            nested = [schema for item in value.values() for schema in schema_objects(item)]
            return [value, *nested]
        if isinstance(value, list):
            return [schema for item in value for schema in schema_objects(item)]
        return []

    for tool_name in ("message_list", "queue_list"):
        schema = tools[tool_name].input_schema["properties"]
        before_schemas = schema_objects(schema["before_seq"])
        limit_schemas = schema_objects(schema["limit"])
        assert any(schema.get("minimum") == 1 for schema in before_schemas)
        assert any(schema.get("minimum") == 1 for schema in limit_schemas)
        assert any(schema.get("maximum") == 200 for schema in limit_schemas)
    msg_schema = tools["message_list"].input_schema["properties"]
    assert any(schema.get("maxLength") == 200 for schema in schema_objects(msg_schema["keyword"]))


def test_member_group_delete_confirms_contents_by_default() -> None:
    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        assert request.get_method() == "DELETE"
        assert request.full_url == (
            "http://unused/api/channel/channel/member/group/group?confirm_contents=true"
        )
        return _FakeResponse(204, {}, b"")

    server = create_mcp_server(
        ConfluaClient("http://unused", 10, opener=open_request, session_id="session")
    )
    result = asyncio.run(
        server.call_tool("member_group_delete", {"channel_id": "channel", "group_id": "group"})
    )

    assert isinstance(result, CallToolResult) and not result.is_error


def test_member_update_forwards_session_name_and_preserves_partial_outcome() -> None:
    calls: list[dict[str, object]] = []
    details = {
        "member": {"id": "member", "name": "Renamed"},
        "sessionRenameError": {"code": "session_rename_rejected", "error": "Rename rejected"},
    }

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        assert request.get_method() == "PATCH"
        assert request.full_url == "http://unused/api/channel/channel/member/member"
        assert isinstance(request.data, bytes)
        body = json.loads(request.data)
        calls.append(body)
        if "name" not in body:
            return _FakeResponse(200, {}, b'{"id":"member"}')
        payload = {
            "code": "member_update_partial",
            "error": "Member saved, rename rejected",
            "requestId": "req-rename",
            "outcome": "partial",
            "details": details,
        }
        return _FakeResponse(409, {"X-Request-Id": "req-rename"}, json.dumps(payload).encode())

    server = create_mcp_server(
        ConfluaClient("http://unused", 10, opener=open_request, session_id="session")
    )
    params = {"channel_id": "channel", "member_id": "member", "session_name": "New title"}
    success = asyncio.run(server.call_tool("member_update", params))
    partial = asyncio.run(server.call_tool("member_update", {**params, "name": "Renamed"}))

    assert calls == [{"sessionName": "New title"}, {"name": "Renamed", "sessionName": "New title"}]
    assert isinstance(success, CallToolResult) and not success.is_error
    assert isinstance(partial, CallToolResult) and partial.is_error
    assert partial.structured_content is not None
    error = partial.structured_content["error"]
    assert error["code"] == "member_update_partial"
    assert error["outcome"] == "partial" and error["details"] == details


def test_channel_archive_forwards_close_session_option() -> None:
    calls: list[tuple[str, str, Any]] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append((request.get_method(), request.full_url, request.data))
        return _FakeResponse(200, {}, b'{"id":"channel-api","status":"archived"}')

    server = create_mcp_server(
        ConfluaClient("http://unused", 10, opener=open_request, session_id="session")
    )
    default_result = asyncio.run(server.call_tool("channel_archive", {"channel_id": "channel-api"}))
    keep_result = asyncio.run(
        server.call_tool("channel_archive", {"channel_id": "channel-api", "close_session": False})
    )

    assert isinstance(default_result, CallToolResult) and not default_result.is_error
    assert isinstance(keep_result, CallToolResult) and not keep_result.is_error
    assert calls == [
        ("POST", "http://unused/api/channel/channel-api/archive", None),
        (
            "POST",
            "http://unused/api/channel/channel-api/archive",
            b'{"closeSession": false}',
        ),
    ]


def test_room_delete_forwards_close_session_option_and_rejects_unknown_arguments() -> None:
    calls: list[tuple[str, str]] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append((request.get_method(), request.full_url))
        return _FakeResponse(204, {}, b"")

    server = create_mcp_server(
        ConfluaClient("http://unused", 10, opener=open_request, session_id="session")
    )
    default_result = asyncio.run(server.call_tool("room_delete", {"room_id": "room"}))
    keep_result = asyncio.run(
        server.call_tool("room_delete", {"room_id": "room", "close_session": False})
    )
    with pytest.raises(MCPError, match="Unknown room_delete arguments"):
        asyncio.run(server.call_tool("room_delete", {"room_id": "room", "closeSession": False}))

    assert isinstance(default_result, CallToolResult) and not default_result.is_error
    assert isinstance(keep_result, CallToolResult) and not keep_result.is_error
    assert calls == [
        ("DELETE", "http://unused/api/room/room"),
        ("DELETE", "http://unused/api/room/room?close_session=false"),
    ]


def test_member_resume_targets_channel_member_resume_route() -> None:
    calls: list[tuple[str, str, Any]] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append((request.get_method(), request.full_url, request.data))
        return _FakeResponse(200, {}, b'{"id":"worker-1","presence":"available"}')

    server = create_mcp_server(
        ConfluaClient("http://unused", 10, opener=open_request, session_id="session")
    )
    result = asyncio.run(
        server.call_tool("member_resume", {"channel_id": "channel-api", "member_id": "worker-1"})
    )

    assert isinstance(result, CallToolResult) and not result.is_error
    assert calls == [("POST", "http://unused/api/channel/channel-api/member/worker-1/resume", None)]


def test_member_add_without_session_creates_unbound_member_and_channel_create_auto_issues_id() -> (
    None
):
    calls: list[tuple[str, str, Any]] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append((request.get_method(), request.full_url, request.data))
        if request.full_url.endswith("/issue-id"):
            return _FakeResponse(200, {}, b'{"channelId":"0000000000125"}')
        if request.full_url.endswith("/channel"):
            return _FakeResponse(201, {}, b'{"id":"0000000000125","name":"API"}')
        return _FakeResponse(201, {}, b'{"id":"m-unbound","sessionId":null}')

    server = create_mcp_server(
        ConfluaClient("http://unused", 10, opener=open_request, session_id="session")
    )
    ch_result = asyncio.run(server.call_tool("channel_create", {"room_id": "r1", "name": "API"}))
    mem_result = asyncio.run(
        server.call_tool("member_add", {"channel_id": "ch-1", "name": "Placeholder"})
    )

    assert isinstance(ch_result, CallToolResult) and not ch_result.is_error
    assert isinstance(mem_result, CallToolResult) and not mem_result.is_error
    assert [(method, url.split("http://unused", 1)[1]) for method, url, _ in calls] == [
        ("POST", "/api/room/r1/channel/issue-id"),
        ("POST", "/api/room/r1/channel"),
        ("POST", "/api/channel/ch-1/member"),
    ]


def test_scoped_mcp_tools_target_channel_routes_and_support_seq() -> None:
    calls: list[tuple[str, str, Any]] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append((request.get_method(), request.full_url, request.data))
        if "/session/session/member" in request.full_url:
            return _FakeResponse(200, {}, b'{"id":"member-self"}')
        if "/message/by-seq/2" in request.full_url:
            return _FakeResponse(200, {}, b'{"id":"message-two","seq":2}')
        return _FakeResponse(201, {}, b'{"id":"message-three","seq":3}')

    server = create_mcp_server(
        ConfluaClient("http://unused", 10, opener=open_request, session_id="session")
    )
    publish_result = asyncio.run(
        server.call_tool(
            "message_publish",
            {
                "channel_id": "channel-default",
                "publication_id": "pub-1",
                "content": "回复",
                "mentioned_member_ids": ["member-1"],
                "reply_to_message_seq": 2,
            },
        )
    )
    get_result = asyncio.run(
        server.call_tool(
            "message_get",
            {
                "channel_id": "channel-default",
                "message_seq": 2,
            },
        )
    )

    assert isinstance(publish_result, CallToolResult)
    assert isinstance(get_result, CallToolResult)
    assert publish_result.structured_content == {
        "requestId": None,
        "data": {"id": "message-three", "seq": 3},
    }
    assert get_result.structured_content == {
        "requestId": None,
        "data": {"id": "message-two", "seq": 2},
    }
    assert [(method, url.split("http://unused", 1)[1]) for method, url, _ in calls] == [
        ("GET", "/api/channel/channel-default/session/session/member"),
        ("POST", "/api/channel/channel-default/member/member-self/message"),
        ("GET", "/api/channel/channel-default/message/by-seq/2"),
    ]
    assert isinstance(calls[1][2], bytes)
    assert b'"replyToMessageSeq": 2' in calls[1][2]


@pytest.mark.parametrize(
    "error",
    [
        ExceptionGroup("stdio", [BrokenPipeError("closed")]),
        ExceptionGroup("stdio", [OSError(errno.EPIPE, "broken pipe")]),
        OSError(errno.EINVAL, "invalid descriptor"),
    ],
)
def test_mcp_command_exits_cleanly_when_stdio_pipe_closes(
    monkeypatch: pytest.MonkeyPatch, error: BaseException
) -> None:
    server = Mock()
    server.run.side_effect = error
    monkeypatch.setattr("conflua.interfaces.mcp.create_mcp_server", lambda _client: server)

    assert cli_main(["--base-url", "http://unused", "mcp"]) == 0


def test_mcp_command_still_propagates_non_stdio_task_errors(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    server = Mock()
    server.run.side_effect = ExceptionGroup("task", [RuntimeError("unexpected failure")])
    monkeypatch.setattr("conflua.interfaces.mcp.create_mcp_server", lambda _client: server)

    with pytest.raises(ExceptionGroup, match="task"):
        cli_main(["--base-url", "http://unused", "mcp"])


def test_mcp_message_publish_reports_conflua_exited_when_desktop_stopped() -> None:
    from urllib.error import URLError

    def refuse_connection(request: Request, *, timeout: float) -> HttpResponse:
        raise URLError(ConnectionRefusedError(10061, "Connection refused"))

    server = create_mcp_server(
        ConfluaClient(
            "http://127.0.0.1:9081",
            10,
            opener=refuse_connection,
            session_id="session",
            desktop_exited=lambda: True,
        )
    )
    result = asyncio.run(
        server.call_tool(
            "message_publish",
            {
                "channel_id": "channel-default",
                "publication_id": "pub-exited",
                "content": "hello",
                "mentioned_member_ids": ["member-user"],
            },
        )
    )
    assert isinstance(result, CallToolResult)
    assert result.is_error is True
    assert result.structured_content == {
        "requestId": None,
        "error": {
            "code": "conflua_exited",
            "message": "Conflua 已退出。请等应用重新打开后再发布，无需排查或反复重试。",
            "outcome": "rejected",
        },
    }
