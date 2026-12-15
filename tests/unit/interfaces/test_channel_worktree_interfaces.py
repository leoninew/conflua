import asyncio
import json
from unittest.mock import Mock

import pytest
from click.testing import CliRunner
from mcp.shared.exceptions import MCPError
from mcp.types import INVALID_PARAMS

from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds.channel import channel_commands
from conflua.interfaces.cmds.room import room_commands
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.mcp import _STRICT_TOOLS, READ_TOOLS, UNSCOPED_TOOLS, create_mcp_server
from conflua.interfaces.timeouts import HttpTimeoutProfile


def test_client_worktree_context_preview_and_delete_options(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    client = ConfluaClient("http://localhost")
    request = Mock(return_value=ApiResult({}, "req-1"))
    monkeypatch.setattr(client, "request", request)

    client.room_worktree_context("room-1")
    assert request.call_args.args == ("GET", "/api/room/room-1/worktree-context")
    assert request.call_args.kwargs == {"timeout_profile": HttpTimeoutProfile.RUNTIME}

    client.channel_worktree_removal_preview("ch-1")
    assert request.call_args.args == ("GET", "/api/channel/ch-1/worktree-removal-preview")
    assert request.call_args.kwargs == {"timeout_profile": HttpTimeoutProfile.RUNTIME}

    # Default channel_delete preserves backwards-compatible query params & timeout
    client.channel_delete("ch-1")
    assert request.call_args.args == ("DELETE", "/api/channel/ch-1")
    assert request.call_args.kwargs == {
        "params": None,
        "timeout_profile": HttpTimeoutProfile.BATCH_RUNTIME,
    }

    client.channel_delete("ch-1", close_session=False)
    assert request.call_args.kwargs == {
        "params": {"close_session": "false"},
        "timeout_profile": HttpTimeoutProfile.FAST,
    }

    client.channel_delete("ch-1", close_session=False, remove_worktree=True)
    assert request.call_args.kwargs == {
        "params": {"close_session": "false", "remove_worktree": "true"},
        "timeout_profile": HttpTimeoutProfile.BATCH_RUNTIME,
    }

    client.channel_delete(
        "ch-1",
        close_session=True,
        remove_worktree=True,
        delete_branch=True,
        force_delete_branch=True,
    )
    assert request.call_args.kwargs == {
        "params": {
            "remove_worktree": "true",
            "delete_branch": "true",
            "force_delete_branch": "true",
        },
        "timeout_profile": HttpTimeoutProfile.BATCH_RUNTIME,
    }


def test_cli_channel_and_room_worktree_commands_forward_arguments() -> None:
    client = Mock()
    runner = CliRunner()

    res_create = runner.invoke(
        channel_commands,
        [
            "create",
            "room-1",
            "--name",
            "Worktree Task",
            "--description",
            "desc",
            "--worktree",
            "--worktree-name",
            "wt-task",
            "--base-branch",
            "release/v1",
        ],
        obj=client,
    )
    assert res_create.exit_code == 0, res_create.exception
    client.channel_create.assert_called_once_with(
        "room-1",
        "Worktree Task",
        True,
        "desc",
        worktree_name="wt-task",
        base_branch="release/v1",
    )

    res_ctx = runner.invoke(room_commands, ["worktree-context", "room-1"], obj=client)
    assert res_ctx.exit_code == 0, res_ctx.exception
    client.room_worktree_context.assert_called_once_with("room-1")

    res_preview = runner.invoke(channel_commands, ["worktree-preview", "ch-1"], obj=client)
    assert res_preview.exit_code == 0, res_preview.exception
    client.channel_worktree_removal_preview.assert_called_once_with("ch-1")

    res_delete_default = runner.invoke(channel_commands, ["delete", "ch-1"], obj=client)
    assert res_delete_default.exit_code == 0, res_delete_default.exception
    client.channel_delete.assert_called_with(
        "ch-1",
        close_session=True,
        remove_worktree=False,
        delete_branch=False,
        force_delete_branch=False,
    )

    res_delete_full = runner.invoke(
        channel_commands,
        [
            "delete",
            "ch-1",
            "--no-close-session",
            "--remove-worktree",
            "--delete-branch",
            "--force-delete-branch",
        ],
        obj=client,
    )
    assert res_delete_full.exit_code == 0, res_delete_full.exception
    client.channel_delete.assert_called_with(
        "ch-1",
        close_session=False,
        remove_worktree=True,
        delete_branch=True,
        force_delete_branch=True,
    )


def test_mcp_exposes_worktree_tools_schemas_annotations_and_strict_validation(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    assert {"room_worktree_context", "channel_worktree_removal_preview"} <= READ_TOOLS
    assert {"room_worktree_context", "channel_worktree_removal_preview"} <= UNSCOPED_TOOLS
    assert {"room_worktree_context", "channel_worktree_removal_preview"} <= _STRICT_TOOLS

    client = ConfluaClient("http://localhost", session_id="0194f1c1-1111-7000-8000-000000000001")
    server = create_mcp_server(client)
    tools = {tool.name: tool for tool in asyncio.run(server.list_tools())}

    for tool_name in ("room_worktree_context", "channel_worktree_removal_preview"):
        tool = tools[tool_name]
        assert tool.annotations is not None
        assert tool.annotations.read_only_hint is True
        assert tool.annotations.destructive_hint is False
        assert tool.annotations.idempotent_hint is True
        assert tool.annotations.open_world_hint is False

    assert "room_id" in tools["room_worktree_context"].input_schema["properties"]
    assert "channel_id" not in tools["room_worktree_context"].input_schema["properties"]
    assert "channel_id" in tools["channel_worktree_removal_preview"].input_schema["properties"]
    assert "base_branch" in tools["channel_create"].input_schema["properties"]
    assert {
        "channel_id",
        "close_session",
        "remove_worktree",
        "delete_branch",
        "force_delete_branch",
    } <= tools["channel_delete"].input_schema["properties"].keys()

    for strict_tool, payload in (
        ("room_worktree_context", {"room_id": "room-1", "extra": True}),
        ("channel_worktree_removal_preview", {"channel_id": "ch-1", "extra": True}),
        ("channel_delete", {"channel_id": "ch-1", "unknown_flag": True}),
    ):
        with pytest.raises(MCPError) as caught:
            asyncio.run(server.call_tool(strict_tool, payload))
        assert caught.value.error.code == INVALID_PARAMS

    called: list[tuple[str, str, object]] = []

    def fake_request(
        _self: ConfluaClient,
        method: str,
        path: str,
        *,
        params: object = None,
        body: object = None,
        timeout_profile: object = None,
        timeout: object = None,
    ) -> ApiResult:
        called.append((method, path, params))
        return ApiResult({"ok": True}, "req-mcp")

    monkeypatch.setattr(ConfluaClient, "request", fake_request)

    ctx_result = asyncio.run(server.call_tool("room_worktree_context", {"room_id": "room-1"}))
    assert json.loads(ctx_result.content[0].text)["data"] == {"ok": True}  # type: ignore[union-attr]

    prev_result = asyncio.run(
        server.call_tool("channel_worktree_removal_preview", {"channel_id": "ch-1"})
    )
    assert json.loads(prev_result.content[0].text)["data"] == {"ok": True}  # type: ignore[union-attr]

    del_result = asyncio.run(
        server.call_tool(
            "channel_delete",
            {
                "channel_id": "ch-1",
                "remove_worktree": True,
                "delete_branch": True,
                "force_delete_branch": False,
            },
        )
    )
    assert json.loads(del_result.content[0].text)["data"] == {"ok": True}  # type: ignore[union-attr]
    assert called == [
        ("GET", "/api/room/room-1/worktree-context", None),
        ("GET", "/api/channel/ch-1/worktree-removal-preview", None),
        (
            "DELETE",
            "/api/channel/ch-1",
            {"remove_worktree": "true", "delete_branch": "true"},
        ),
    ]
