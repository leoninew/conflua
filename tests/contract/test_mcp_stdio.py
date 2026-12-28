from __future__ import annotations

import json
import subprocess

from contract.conftest import (
    FULL_MCP_TOOL_COUNT,
    MCP_PROTOCOL_VERSION,
    ContractTarget,
    IsolatedEnv,
    read_json_line,
    terminate_process,
)


def _send_jsonrpc(process: subprocess.Popen[str], message: dict[str, object]) -> None:
    assert process.stdin is not None
    process.stdin.write(json.dumps(message, separators=(",", ":")) + "\n")
    process.stdin.flush()


def test_mcp_stdio_handshake_and_stdout_purity(
    contract_target: ContractTarget,
    isolated_env: IsolatedEnv,
) -> None:
    process = contract_target.popen(["mcp"], env=isolated_env.env, cwd=isolated_env.root)
    try:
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
        assert isinstance(init_result.get("protocolVersion"), str)
        assert init_result["protocolVersion"]
        capabilities = init_result.get("capabilities")
        assert isinstance(capabilities, dict)
        assert "tools" in capabilities
        server_info = init_result.get("serverInfo")
        assert isinstance(server_info, dict)
        assert server_info.get("name") == "conflua"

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
        tool_names: set[str] = set()
        for tool in tools:
            assert isinstance(tool, dict)
            name = tool.get("name")
            assert isinstance(name, str) and name
            tool_names.add(name)

        if contract_target.is_poc:
            assert len(tool_names) >= 1
            assert "member_catalog" in tool_names
        else:
            assert len(tool_names) == FULL_MCP_TOOL_COUNT
            assert "member_catalog" in tool_names

        assert process.stdin is not None
        process.stdin.close()
        assert process.stdout is not None
        trailing = process.stdout.read()
        assert trailing == "", f"Unexpected trailing stdout after tools/list: {trailing!r}"
        exit_code = process.wait(timeout=10.0)
        assert exit_code == 0, f"Unexpected MCP exit code: {exit_code}"
    finally:
        terminate_process(process)
