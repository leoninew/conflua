from __future__ import annotations

import json
import subprocess
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import (
    FULL_MCP_TOOL_COUNT,
    MCP_PROTOCOL_VERSION,
    RUST_EXTRA_MCP_TOOL_ARGS,
    RUST_EXTRA_MCP_TOOLS,
    RUST_FULL_MCP_TOOL_COUNT,
    ContractTarget,
    IsolatedEnv,
    LiveServer,
    read_json_line,
    terminate_process,
)

REQUIRED_ANNOTATION_KEYS = (
    "readOnlyHint",
    "destructiveHint",
    "idempotentHint",
    "openWorldHint",
)


def _send_jsonrpc(process: subprocess.Popen[str], message: dict[str, object]) -> None:
    assert process.stdin is not None
    process.stdin.write(json.dumps(message, separators=(",", ":")) + "\n")
    process.stdin.flush()


def _mcp_handshake(
    process: subprocess.Popen[str],
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    _send_jsonrpc(
        process,
        {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": {"name": "conflua-contract-test", "version": "1.0.0"},
            },
        },
    )
    init_response = read_json_line(process, timeout=20.0, label="MCP initialize")
    assert init_response.get("jsonrpc") == "2.0"
    assert init_response.get("id") == 1
    assert "error" not in init_response
    init_result = init_response.get("result")
    assert isinstance(init_result, dict)
    assert isinstance(init_result.get("protocolVersion"), str) and init_result["protocolVersion"]
    capabilities = init_result.get("capabilities")
    assert isinstance(capabilities, dict) and "tools" in capabilities
    server_info = init_result.get("serverInfo")
    assert isinstance(server_info, dict) and server_info.get("name") == "conflua"

    _send_jsonrpc(process, {"jsonrpc": "2.0", "method": "notifications/initialized"})
    _send_jsonrpc(process, {"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
    tools_response = read_json_line(process, timeout=20.0, label="MCP tools/list")
    assert tools_response.get("jsonrpc") == "2.0"
    assert tools_response.get("id") == 2
    assert "error" not in tools_response
    tools_result = tools_response.get("result")
    assert isinstance(tools_result, dict)
    tools = tools_result.get("tools")
    assert isinstance(tools, list)
    validated: list[dict[str, Any]] = []
    for tool in tools:
        assert isinstance(tool, dict)
        name = tool.get("name")
        assert isinstance(name, str) and name
        validated.append(tool)
    return init_result, validated


def _fetch_tools_catalog(
    target: ContractTarget, *, env: dict[str, str], cwd: Path
) -> list[dict[str, Any]]:
    process = target.popen(["mcp"], env=env, cwd=cwd)
    try:
        _init_result, tools = _mcp_handshake(process)
        assert process.stdin is not None
        process.stdin.close()
        assert process.stdout is not None
        trailing = process.stdout.read()
        assert trailing == "", f"Unexpected trailing stdout after tools/list: {trailing!r}"
        exit_code = process.wait(timeout=10.0)
        assert exit_code == 0, f"Unexpected MCP exit code: {exit_code}"
        return tools
    finally:
        terminate_process(process)


def _normalize_tool_contract(tool: dict[str, Any]) -> dict[str, Any]:
    annotations = tool.get("annotations")
    assert isinstance(annotations, dict), f"Tool {tool.get('name')} missing annotations"
    normalized_annotations = {key: annotations.get(key) for key in REQUIRED_ANNOTATION_KEYS}
    for key, value in normalized_annotations.items():
        assert isinstance(value, bool), (
            f"Tool {tool.get('name')} annotation {key} must be bool, got {value!r}"
        )

    schema = tool.get("inputSchema")
    assert isinstance(schema, dict), f"Tool {tool.get('name')} missing inputSchema"
    properties = schema.get("properties")
    assert isinstance(properties, dict), f"Tool {tool.get('name')} missing inputSchema.properties"
    required = schema.get("required") or []
    assert isinstance(required, list) and all(isinstance(item, str) for item in required)
    return {
        "annotations": normalized_annotations,
        "properties": sorted(properties.keys()),
        "required": sorted(required),
    }


def _call_tool(
    process: subprocess.Popen[str],
    request_id: int,
    name: str,
    arguments: dict[str, object],
) -> tuple[bool, dict[str, Any]]:
    _send_jsonrpc(
        process,
        {
            "jsonrpc": "2.0",
            "id": request_id,
            "method": "tools/call",
            "params": {"name": name, "arguments": arguments},
        },
    )
    response = read_json_line(process, timeout=20.0, label=f"MCP tools/call {name}")
    assert response.get("jsonrpc") == "2.0"
    assert response.get("id") == request_id
    assert "error" not in response, f"Unexpected JSON-RPC error for {name}: {response!r}"
    result = response.get("result")
    assert isinstance(result, dict)
    is_error = bool(result.get("isError", False))
    content = result.get("content")
    assert isinstance(content, list) and content
    first = content[0]
    assert isinstance(first, dict) and first.get("type") == "text"
    text = first.get("text")
    assert isinstance(text, str)
    payload = json.loads(text)
    assert isinstance(payload, dict)
    return is_error, payload


def _cli_json(
    target: ContractTarget,
    args: list[str],
    *,
    env: dict[str, str],
    cwd: Path,
) -> Any:
    result = target.run([*args, "-o", "json"], env=env, cwd=cwd)
    assert result.returncode == 0, (
        f"CLI failed rc={result.returncode}, args={args}, stderr={result.stderr!r}"
    )
    return json.loads(result.stdout)["data"]


def test_mcp_stdio_handshake_and_stdout_purity(
    contract_target: ContractTarget,
    python_reference_target: ContractTarget,
    isolated_env: IsolatedEnv,
) -> None:
    tools = _fetch_tools_catalog(contract_target, env=isolated_env.env, cwd=isolated_env.root)
    tool_map = {str(tool["name"]): tool for tool in tools}
    assert len(tool_map) == len(tools), "Duplicate tool names in MCP tools/list"

    if contract_target.is_poc:
        assert len(tool_map) >= 1
        assert "member_catalog" in tool_map
        return

    expected_count = RUST_FULL_MCP_TOOL_COUNT if contract_target.is_rust else FULL_MCP_TOOL_COUNT
    assert len(tool_map) == expected_count
    if contract_target.command == python_reference_target.command:
        golden_tools = tools
    else:
        golden_tools = _fetch_tools_catalog(
            python_reference_target, env=isolated_env.env, cwd=isolated_env.root
        )
    golden_map = {str(tool["name"]): tool for tool in golden_tools}
    assert len(golden_map) == FULL_MCP_TOOL_COUNT
    expected_names = (
        set(golden_map.keys()) | set(RUST_EXTRA_MCP_TOOLS)
        if contract_target.is_rust
        else set(golden_map.keys())
    )
    assert set(tool_map.keys()) == expected_names

    for name in sorted(golden_map.keys()):
        actual = _normalize_tool_contract(tool_map[name])
        expected = _normalize_tool_contract(golden_map[name])
        if contract_target.is_rust and name in RUST_EXTRA_MCP_TOOL_ARGS:
            expected["properties"] = sorted(
                set(expected["properties"]) | set(RUST_EXTRA_MCP_TOOL_ARGS[name])
            )
        assert actual == expected, (
            f"MCP schema/annotations mismatch for {name}: actual={actual}, expected={expected}"
        )

    if contract_target.is_rust:
        for extra_name in sorted(RUST_EXTRA_MCP_TOOLS):
            extra_contract = _normalize_tool_contract(tool_map[extra_name])
            assert "channel_id" in extra_contract["required"]


def test_mcp_tools_call_missing_session_and_local_tool(
    contract_target: ContractTarget,
    isolated_env: IsolatedEnv,
    live_server: LiveServer,
) -> None:
    if contract_target.is_poc:
        return

    process = contract_target.popen(["mcp"], env=live_server.cli_env(), cwd=isolated_env.root)
    try:
        _mcp_handshake(process)

        is_error, pref_err = _call_tool(process, 10, "preferences_get", {})
        assert is_error is True
        assert pref_err["error"]["code"] == "session_required"

        is_error, pub_err = _call_tool(
            process,
            11,
            "message_publish",
            {
                "channel_id": "missing-channel",
                "publication_id": f"pub-missing-{uuid4().hex[:8]}",
                "content": "should fail without session context",
            },
        )
        assert is_error is True
        assert pub_err["error"]["code"] == "session_required"

        queue_uuid = str(uuid4())
        missing_dir = str(isolated_env.root / "missing-codex-cwd")
        is_error, queue_err = _call_tool(
            process,
            12,
            "codex_queue_list",
            {"session_id": queue_uuid, "cwd": missing_dir},
        )
        assert is_error is True
        assert queue_err["error"]["code"] == "codex_directory_invalid"

        assert process.stdin is not None
        process.stdin.close()
        assert process.wait(timeout=10.0) == 0
    finally:
        terminate_process(process)


def test_mcp_tools_call_end_to_end_loop(
    contract_target: ContractTarget,
    python_reference_target: ContractTarget,
    isolated_env: IsolatedEnv,
    live_server: LiveServer,
) -> None:
    if contract_target.is_poc:
        return

    workspace = isolated_env.root / f"mcp-ws-{uuid4().hex[:8]}"
    workspace.mkdir(parents=True, exist_ok=True)
    seed_env = live_server.cli_env()
    room = _cli_json(
        python_reference_target,
        [
            "room",
            "create",
            "--name",
            f"mcp-room-{uuid4().hex[:6]}",
            "--workspace-path",
            str(workspace),
        ],
        env=seed_env,
        cwd=isolated_env.root,
    )
    room_id = str(room["id"])
    channel = _cli_json(
        python_reference_target,
        ["channel", "create", room_id, "--name", "mcp-ch"],
        env=seed_env,
        cwd=isolated_env.root,
    )
    channel_id = str(channel["id"])
    agent = _cli_json(
        python_reference_target,
        ["member", "create", "--channel-id", channel_id, "--name", "mcp-bot"],
        env=seed_env,
        cwd=isolated_env.root,
    )
    agent_id = str(agent["id"])
    session_id = str(uuid4())
    live_server.bind_test_session(
        room_id=room_id,
        channel_id=channel_id,
        member_id=agent_id,
        session_id=session_id,
    )

    mcp_env = live_server.cli_env(CONFLUA_SESSION_ID=session_id)
    process = contract_target.popen(["mcp"], env=mcp_env, cwd=isolated_env.root)
    try:
        _mcp_handshake(process)

        is_error, prefs = _call_tool(process, 100, "preferences_get", {})
        assert is_error is False
        assert isinstance(prefs["data"].get("agents"), dict)

        created_ws = isolated_env.root / f"mcp-created-{uuid4().hex[:8]}"
        created_ws.mkdir(parents=True, exist_ok=True)
        is_error, created_room = _call_tool(
            process,
            101,
            "room_create",
            {"name": f"mcp-created-{uuid4().hex[:6]}", "workspace_path": str(created_ws)},
        )
        assert is_error is False
        created_room_id = str(created_room["data"]["id"])

        is_error, rooms = _call_tool(process, 102, "room_list", {})
        assert is_error is False
        assert any(str(item["id"]) == created_room_id for item in rooms["data"])

        is_error, created_ch = _call_tool(
            process,
            103,
            "channel_create",
            {"room_id": created_room_id, "name": "extra"},
        )
        assert is_error is False
        created_ch_id = str(created_ch["data"]["id"])

        is_error, fetched_ch = _call_tool(
            process, 104, "channel_get", {"channel_id": created_ch_id}
        )
        assert is_error is False
        assert fetched_ch["data"]["id"] == created_ch_id

        is_error, listed_ch = _call_tool(process, 105, "channel_list", {"room_id": created_room_id})
        assert is_error is False
        assert any(str(item["id"]) == created_ch_id for item in listed_ch["data"]["channels"])

        is_error, tree = _call_tool(process, 106, "member_tree", {"channel_id": channel_id})
        assert is_error is False
        human_member = next(item for item in tree["data"]["members"] if item.get("kind") == "human")
        human_id = str(human_member["id"])

        is_error, catalog = _call_tool(process, 107, "member_catalog", {"channel_id": channel_id})
        assert is_error is False
        assert catalog["data"]["memberId"] == agent_id

        is_error, task_created = _call_tool(
            process,
            108,
            "task_create",
            {"channel_id": channel_id, "title": "mcp-task", "description": "from contract"},
        )
        assert is_error is False
        task_id = str(task_created["data"]["id"])

        is_error, task_list = _call_tool(process, 109, "task_list", {"channel_id": channel_id})
        assert is_error is False
        assert any(str(item["id"]) == task_id for item in task_list["data"]["tasks"])

        is_error, task_updated = _call_tool(
            process,
            110,
            "task_update",
            {"channel_id": channel_id, "task_id": task_id, "status": "in_progress"},
        )
        assert is_error is False
        assert task_updated["data"]["status"] == "in_progress"

        pub_id = f"mcp-pub-{uuid4().hex[:8]}"
        is_error, published = _call_tool(
            process,
            111,
            "message_publish",
            {
                "channel_id": channel_id,
                "publication_id": pub_id,
                "content": "hello from mcp contract",
                "mentioned_member_ids": [human_id],
            },
        )
        assert is_error is False
        assert published["data"]["publicationId"] == pub_id

        is_error, msg_list = _call_tool(process, 112, "message_list", {"channel_id": channel_id})
        assert is_error is False
        assert any(
            item.get("content") == "hello from mcp contract"
            for item in msg_list["data"]["messages"]
        )

        is_error, _deleted = _call_tool(
            process, 113, "task_delete", {"channel_id": channel_id, "task_id": task_id}
        )
        assert is_error is False

        assert process.stdin is not None
        process.stdin.close()
        assert process.stdout is not None
        trailing = process.stdout.read()
        assert trailing == "", f"Unexpected trailing stdout after tools/call: {trailing!r}"
        assert process.wait(timeout=10.0) == 0
    finally:
        terminate_process(process)
