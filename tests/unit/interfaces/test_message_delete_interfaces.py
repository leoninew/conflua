import asyncio
import json
from collections.abc import Mapping
from urllib.parse import urlsplit
from urllib.request import Request

import pytest
from click.testing import CliRunner

from conflua.interfaces.cli import main as cli_main
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds.message import message_commands
from conflua.interfaces.errors import ConfluaClientError
from conflua.interfaces.mcp import READ_TOOLS, WRITE_TOOLS, create_mcp_server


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


def test_client_message_delete_by_id_and_seq_and_selector_validation() -> None:
    calls: list[tuple[str, str]] = []

    def opener(request: Request, *, timeout: float) -> _FakeHttpResponse:
        del timeout
        path = urlsplit(request.full_url).path
        calls.append((request.get_method(), path))
        if request.get_method() == "GET" and path == "/api/channel/ch-1/message/by-seq/7":
            return _FakeHttpResponse(
                200,
                _json_bytes({"id": "msg-from-seq-7", "seq": 7}),
                {"X-Request-Id": "req-lookup-7"},
            )
        if request.get_method() == "DELETE" and path in {
            "/api/channel/ch-1/message/msg-1",
            "/api/channel/ch-1/message/msg-from-seq-7",
        }:
            return _FakeHttpResponse(204, b"", {"X-Request-Id": f"req-del-{len(calls)}"})
        raise AssertionError(f"Unexpected request: {request.get_method()} {path}")

    client = ConfluaClient("http://localhost", opener=opener, channel_id="ch-1")

    res_by_id = client.message_delete("msg-1")
    assert res_by_id.data is None
    assert res_by_id.request_id == "req-del-1"

    res_by_seq = client.message_delete(message_seq=7)
    assert res_by_seq.data is None
    assert res_by_seq.request_id == "req-del-3"

    assert calls == [
        ("DELETE", "/api/channel/ch-1/message/msg-1"),
        ("GET", "/api/channel/ch-1/message/by-seq/7"),
        ("DELETE", "/api/channel/ch-1/message/msg-from-seq-7"),
    ]

    invalid_selectors: tuple[tuple[str | None, int | None], ...] = (
        (None, None),
        ("msg-1", 7),
    )
    for message_id, message_seq in invalid_selectors:
        with pytest.raises(ConfluaClientError) as exc_info:
            client.message_delete(message_id, message_seq=message_seq)
        assert exc_info.value.exit_code == 2
        assert exc_info.value.error["code"] == "message_selector_invalid"


@pytest.mark.parametrize(
    ("status_code", "error_code", "error_message"),
    [
        (404, "message_not_found", "消息不存在"),
        (409, "channel_archived", "频道已归档，当前为只读状态"),
    ],
)
def test_cli_message_delete_maps_http_errors_and_exit_codes(
    status_code: int,
    error_code: str,
    error_message: str,
    capsys: pytest.CaptureFixture[str],
) -> None:
    def opener(request: Request, *, timeout: float) -> _FakeHttpResponse:
        del timeout
        assert request.get_method() == "DELETE"
        assert urlsplit(request.full_url).path == "/api/channel/ch-1/message/msg-9"
        return _FakeHttpResponse(
            status_code,
            _json_bytes(
                {
                    "code": error_code,
                    "error": error_message,
                    "requestId": "req-err-1",
                }
            ),
            {"X-Request-Id": "req-err-1"},
        )

    exit_code = cli_main(
        ["message", "delete", "msg-9", "--channel-id", "ch-1", "-o", "json"],
        opener=opener,
    )
    captured = capsys.readouterr()

    assert exit_code == 3
    assert captured.out == ""
    payload = json.loads(captured.err)
    assert payload["requestId"] == "req-err-1"
    assert payload["error"]["code"] == error_code
    assert payload["error"]["message"] == error_message
    assert payload["error"]["httpStatus"] == status_code
    assert payload["error"]["outcome"] == "rejected"


def test_cli_message_delete_json_output_matches_204_delete_contract_and_selector_errors(
    capsys: pytest.CaptureFixture[str],
) -> None:
    calls: list[tuple[str, str]] = []

    def opener(request: Request, *, timeout: float) -> _FakeHttpResponse:
        del timeout
        path = urlsplit(request.full_url).path
        calls.append((request.get_method(), path))
        if request.get_method() == "GET" and path == "/api/channel/ch-1/message/by-seq/12":
            return _FakeHttpResponse(
                200,
                _json_bytes({"id": "msg-12", "seq": 12}),
                {"X-Request-Id": "req-seq-12"},
            )
        if request.get_method() == "DELETE" and path in {
            "/api/channel/ch-1/message/msg-1",
            "/api/channel/ch-1/message/msg-12",
            "/api/channel/ch-1/task/task-1",
        }:
            return _FakeHttpResponse(204, b"", {"X-Request-Id": "req-204"})
        raise AssertionError(f"Unexpected request: {request.get_method()} {path}")

    # Compare 204 JSON envelope directly against `conflua task delete`
    assert (
        cli_main(["task", "delete", "task-1", "--channel-id", "ch-1", "-o", "json"], opener=opener)
        == 0
    )
    task_delete_out = json.loads(capsys.readouterr().out)

    assert (
        cli_main(
            ["message", "delete", "msg-1", "--channel-id", "ch-1", "-o", "json"], opener=opener
        )
        == 0
    )
    msg_delete_id_out = json.loads(capsys.readouterr().out)
    assert msg_delete_id_out == task_delete_out == {"requestId": "req-204", "data": None}

    assert (
        cli_main(
            ["message", "delete", "--message-seq", "12", "--channel-id", "ch-1", "-o", "json"],
            opener=opener,
        )
        == 0
    )
    msg_delete_seq_out = json.loads(capsys.readouterr().out)
    assert msg_delete_seq_out == {"requestId": "req-204", "data": None}

    assert calls == [
        ("DELETE", "/api/channel/ch-1/task/task-1"),
        ("DELETE", "/api/channel/ch-1/message/msg-1"),
        ("GET", "/api/channel/ch-1/message/by-seq/12"),
        ("DELETE", "/api/channel/ch-1/message/msg-12"),
    ]

    # Missing both or passing both message_id and --message-seq -> exit code 2
    for argv in (
        ["message", "delete", "--channel-id", "ch-1", "-o", "json"],
        ["message", "delete", "msg-1", "--message-seq", "12", "--channel-id", "ch-1", "-o", "json"],
    ):
        rc = cli_main(argv, opener=opener)
        err = json.loads(capsys.readouterr().err)
        assert rc == 2
        assert err["error"]["code"] == "message_selector_invalid"


def test_cli_message_delete_help_and_mcp_excludes_message_delete() -> None:
    runner = CliRunner()
    help_result = runner.invoke(message_commands, ["delete", "--help"])
    assert help_result.exit_code == 0, help_result.exception
    assert "--message-seq" in help_result.output
    assert "--channel-id" in help_result.output
    assert "不撤回智能体会话上下文" in help_result.output

    assert "message_delete" not in READ_TOOLS
    assert "message_delete" not in WRITE_TOOLS
    server = create_mcp_server(ConfluaClient("http://localhost"))
    registered_tools = {tool.name for tool in asyncio.run(server.list_tools())}
    assert "message_delete" not in registered_tools
