import asyncio
import json
from collections.abc import Mapping
from urllib.parse import urlsplit
from urllib.request import Request

import pytest
from click.testing import CliRunner
from mcp.shared.exceptions import MCPError
from mcp.types import INVALID_PARAMS

from conflua.interfaces.cli import main as cli_main
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds.member import member_commands
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.mcp import _STRICT_TOOLS, WRITE_TOOLS, create_mcp_server
from conflua.interfaces.timeouts import HttpTimeoutProfile


class _FakeHttpResponse:
    def __init__(
        self,
        status: int,
        body: bytes = b"",
        headers: Mapping[str, str] | None = None,
    ) -> None:
        self.status = status
        self._body = body
        self.headers: Mapping[str, str] = dict(headers or {})

    def read(self) -> bytes:
        return self._body

    def close(self) -> None:
        return None


def _json_bytes(payload: object) -> bytes:
    return json.dumps(payload, ensure_ascii=False).encode("utf-8")


def test_client_member_close_session_uses_runtime_timeout(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    client = ConfluaClient("http://localhost", channel_id="ch-1")
    called: list[tuple[str, str, object]] = []

    def fake_request(
        method: str,
        path: str,
        *,
        params: object = None,
        body: object = None,
        timeout_profile: object = None,
        timeout: object = None,
    ) -> ApiResult:
        del params, body, timeout
        called.append((method, path, timeout_profile))
        return ApiResult({"id": "m-1", "presence": "offline"}, "req-close-1")

    monkeypatch.setattr(client, "request", fake_request)

    result = client.member_close_session("m-1")
    assert result.data == {"id": "m-1", "presence": "offline"}
    assert result.request_id == "req-close-1"
    assert called == [
        ("POST", "/api/channel/ch-1/member/m-1/close-session", HttpTimeoutProfile.RUNTIME)
    ]


def test_cli_member_close_session_success_help_and_busy_conflict(
    capsys: pytest.CaptureFixture[str],
) -> None:
    runner = CliRunner()
    help_result = runner.invoke(member_commands, ["close-session", "--help"])
    assert help_result.exit_code == 0, help_result.exception
    assert "--channel-id" in help_result.output

    def ok_opener(request: Request, *, timeout: float) -> _FakeHttpResponse:
        del timeout
        assert request.get_method() == "POST"
        assert urlsplit(request.full_url).path == "/api/channel/ch-1/member/m-1/close-session"
        return _FakeHttpResponse(
            200,
            _json_bytes({"id": "m-1", "name": "前端", "presence": "offline"}),
            {"X-Request-Id": "req-ok"},
        )

    assert (
        cli_main(
            ["member", "close-session", "m-1", "--channel-id", "ch-1", "-o", "json"],
            opener=ok_opener,
        )
        == 0
    )
    ok_payload = json.loads(capsys.readouterr().out)
    assert ok_payload == {
        "requestId": "req-ok",
        "data": {"id": "m-1", "name": "前端", "presence": "offline"},
    }

    def busy_opener(request: Request, *, timeout: float) -> _FakeHttpResponse:
        del timeout
        assert request.get_method() == "POST"
        return _FakeHttpResponse(
            409,
            _json_bytes(
                {
                    "code": "member_busy",
                    "error": "该成员正在忙碌，请先打断再关闭会话",
                    "requestId": "req-busy",
                }
            ),
            {"X-Request-Id": "req-busy"},
        )

    rc = cli_main(
        ["member", "close-session", "m-1", "--channel-id", "ch-1", "-o", "json"],
        opener=busy_opener,
    )
    err_payload = json.loads(capsys.readouterr().err)
    assert rc == 3
    assert err_payload["requestId"] == "req-busy"
    assert err_payload["error"]["code"] == "member_busy"
    assert err_payload["error"]["httpStatus"] == 409


def test_mcp_exposes_member_close_session_with_annotations_and_strict_validation(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    assert "member_close_session" in WRITE_TOOLS
    assert "member_close_session" in _STRICT_TOOLS

    client = ConfluaClient("http://localhost", session_id="0194f1c1-1111-7000-8000-000000000001")
    server = create_mcp_server(client)
    tools = {tool.name: tool for tool in asyncio.run(server.list_tools())}

    tool = tools["member_close_session"]
    assert tool.annotations is not None
    assert tool.annotations.read_only_hint is False
    assert tool.annotations.destructive_hint is True
    assert tool.annotations.idempotent_hint is False
    assert tool.annotations.open_world_hint is True
    assert {"member_id", "channel_id"} <= tool.input_schema["properties"].keys()

    with pytest.raises(MCPError) as caught:
        asyncio.run(
            server.call_tool(
                "member_close_session",
                {"member_id": "m-1", "channel_id": "ch-1", "extra": True},
            )
        )
    assert caught.value.error.code == INVALID_PARAMS

    called: list[tuple[str, str]] = []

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
        del params, body, timeout_profile, timeout
        called.append((method, path))
        return ApiResult({"id": "m-1", "presence": "offline"}, "req-mcp-close")

    monkeypatch.setattr(ConfluaClient, "request", fake_request)

    result = asyncio.run(
        server.call_tool("member_close_session", {"member_id": "m-1", "channel_id": "ch-1"})
    )
    payload = json.loads(result.content[0].text)  # type: ignore[union-attr]
    assert payload == {
        "requestId": "req-mcp-close",
        "data": {"id": "m-1", "presence": "offline"},
    }
    assert called == [("POST", "/api/channel/ch-1/member/m-1/close-session")]
