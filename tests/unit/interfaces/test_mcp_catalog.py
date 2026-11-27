import asyncio
from collections.abc import Mapping
from dataclasses import dataclass
from typing import Any
from urllib.request import Request

import pytest
from mcp.shared.exceptions import MCPError
from mcp.types import CallToolResult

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


def test_queue_clear_rejects_removed_filter_without_sending_a_request() -> None:
    def reject_request(request: Request, *, timeout: float) -> HttpResponse:
        raise AssertionError("Unknown queue filters must not reach the service")

    server = create_mcp_server(
        ConfluaClient("http://unused", 10, opener=reject_request, session_id="session")
    )
    with pytest.raises(MCPError, match="Unknown queue_clear arguments"):
        asyncio.run(
            server.call_tool(
                "queue_clear",
                {"room_id": "room", "channel_id": "channel", "topic_id": "removed"},
            )
        )


def test_tool_catalog_exposes_typed_collaboration_and_management() -> None:
    def reject_request(request: Request, *, timeout: float) -> HttpResponse:
        raise AssertionError("Tool discovery must not send HTTP requests")

    server = create_mcp_server(ConfluaClient("http://unused", 10, opener=reject_request))
    tools = {tool.name: tool for tool in asyncio.run(server.list_tools())}
    assert set(tools) == {
        "room_list",
        "room_create",
        "room_update",
        "room_delete",
        "room_clear",
        "room_get",
        "activity",
        "queue_list",
        "queue_clear",
        "queue_delete_message",
        "room_metadata",
        "room_events",
        "member_list",
        "member_tree",
        "member_group_create",
        "member_group_update",
        "member_group_delete",
        "member_sessions",
        "member_create",
        "member_add",
        "member_bind",
        "member_unbind",
        "session_create",
        "session_get",
        "session_models",
        "session_close",
        "session_bindings",
        "codex_session_list",
        "codex_session_get",
        "codex_queue_list",
        "member_update",
        "member_interrupt",
        "member_model",
        "member_model_update",
        "member_delete",
        "member_remove",
        "member_catalog",
        "member_context",
        "message_list",
        "message_get",
        "message_updates",
        "message_publish",
        "publication_get",
        "delivery_list",
        "delivery_get",
        "channel_list",
        "channel_get",
        "channel_issue_id",
        "channel_create",
        "channel_archive",
        "channel_update",
        "channel_delete",
        "image_upload",
        "image_read",
    }
    publish = tools["message_publish"]
    assert set(publish.input_schema["required"]) == {
        "channel_id",
        "publication_id",
        "content",
    }
    assert "room_id" in publish.input_schema["properties"]
    assert "reply_to_message_seq" in publish.input_schema["properties"]
    for name in set(tools) - {
        "room_list",
        "room_create",
        "room_update",
        "room_delete",
        "channel_list",
        "channel_get",
        "channel_issue_id",
        "channel_archive",
        "channel_update",
        "channel_delete",
        "session_create",
        "session_get",
        "session_models",
        "session_close",
        "session_bindings",
        "codex_session_list",
        "codex_session_get",
        "codex_queue_list",
    }:
        assert "channel_id" in tools[name].input_schema["required"]
    for name in ("channel_get", "channel_archive", "channel_update", "channel_delete"):
        assert "room_id" not in tools[name].input_schema["required"]
        assert "room_id" in tools[name].input_schema["properties"]
    assert "to_console" not in publish.input_schema["properties"]
    assert "as_member" not in publish.input_schema["properties"]
    create = tools["member_create"]
    assert set(create.input_schema["required"]) == {
        "channel_id",
        "name",
    }
    assert "room_id" in create.input_schema["properties"]
    assert set(tools["session_create"].input_schema["required"]) == {"cwd", "model"}
    add = tools["member_add"]
    assert set(add.input_schema["required"]) == {
        "channel_id",
        "name",
        "session",
    }
    assert "room_id" in add.input_schema["properties"]
    assert "member_id" not in tools["member_catalog"].input_schema["properties"]
    assert publish.annotations and publish.annotations.idempotent_hint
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

    def schema_objects(value: object) -> list[dict[str, object]]:
        if isinstance(value, dict):
            nested = [schema for item in value.values() for schema in schema_objects(item)]
            return [value, *nested]
        if isinstance(value, list):
            return [schema for item in value for schema in schema_objects(item)]
        return []

    for tool_name in ("room_get", "message_list", "queue_list"):
        schema = tools[tool_name].input_schema["properties"]
        before_schemas = schema_objects(schema["before_seq"])
        limit_schemas = schema_objects(schema["limit"])
        assert any(schema.get("minimum") == 1 for schema in before_schemas)
        assert any(schema.get("minimum") == 1 for schema in limit_schemas)
        assert any(schema.get("maximum") == 200 for schema in limit_schemas)
    for tool_name in ("room_get", "message_list"):
        schema = tools[tool_name].input_schema["properties"]
        assert any(schema.get("maxLength") == 200 for schema in schema_objects(schema["keyword"]))


def test_scoped_mcp_tools_resolve_room_id_from_channel_id_and_support_seq() -> None:
    calls: list[tuple[str, str, Any]] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append((request.get_method(), request.full_url, request.data))
        if request.full_url.endswith("/api/channel/channel-default"):
            return _FakeResponse(
                200, {}, b'{"roomId":"room-resolved","channelId":"channel-default"}'
            )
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
        ("GET", "/api/channel/channel-default"),
        ("GET", "/api/room/room-resolved/channel/channel-default/session/session/member"),
        ("POST", "/api/room/room-resolved/channel/channel-default/member/member-self/message"),
        ("GET", "/api/room/room-resolved/channel/channel-default/message/by-seq/2"),
    ]
    assert isinstance(calls[2][2], bytes)
    assert b'"replyToMessageSeq": 2' in calls[2][2]
