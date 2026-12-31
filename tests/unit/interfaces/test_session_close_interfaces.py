import asyncio
import json
from collections.abc import Mapping
from urllib.parse import urlsplit
from urllib.request import Request

import pytest

from conflua.interfaces.cli import main as cli_main
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.errors import ConfluaClientError
from conflua.interfaces.mcp import create_mcp_server
from conflua.interfaces.timeouts import HttpTimeoutProfile

_SESSION_ID = "0194f1c1-1111-7000-8000-000000000001"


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


@pytest.mark.parametrize("status", ["closed", "not_found"])
def test_client_session_close_accepts_closed_and_not_found(
    monkeypatch: pytest.MonkeyPatch,
    status: str,
) -> None:
    client = ConfluaClient("http://localhost")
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
        return ApiResult({"sessionId": _SESSION_ID, "status": status}, f"req-close-{status}")

    monkeypatch.setattr(client, "request", fake_request)

    result = client.session_close(_SESSION_ID)
    assert result.data == {"sessionId": _SESSION_ID, "status": status}
    assert result.request_id == f"req-close-{status}"
    assert called == [("POST", f"/api/session/{_SESSION_ID}/close", HttpTimeoutProfile.RUNTIME)]


@pytest.mark.parametrize(
    "payload",
    [
        {"sessionId": _SESSION_ID, "status": "running"},
        {"sessionId": _SESSION_ID, "status": "unknown"},
        {"sessionId": "0194f1c1-1111-7000-8000-000000000099", "status": "closed"},
        {"sessionId": _SESSION_ID},
        ["unexpected"],
    ],
)
def test_client_session_close_rejects_invalid_receipt(
    monkeypatch: pytest.MonkeyPatch,
    payload: object,
) -> None:
    client = ConfluaClient("http://localhost")

    def fake_request(*_args: object, **_kwargs: object) -> ApiResult:
        return ApiResult(payload, "req-close-bad")

    monkeypatch.setattr(client, "request", fake_request)

    with pytest.raises(ConfluaClientError) as caught:
        client.session_close(_SESSION_ID)

    err = caught.value
    assert err.exit_code == 4
    assert err.request_id == "req-close-bad"
    assert err.error["code"] == "invalid_response"
    assert err.error["outcome"] == "unknown"
    assert err.error["sessionId"] == _SESSION_ID
    assert err.error["recovery"] == "query_session"


def test_cli_session_close_formats_not_found_in_json_and_text(
    capsys: pytest.CaptureFixture[str],
) -> None:
    def not_found_opener(request: Request, *, timeout: float) -> _FakeHttpResponse:
        del timeout
        assert request.get_method() == "POST"
        assert urlsplit(request.full_url).path == f"/api/session/{_SESSION_ID}/close"
        return _FakeHttpResponse(
            200,
            _json_bytes({"sessionId": _SESSION_ID, "status": "not_found"}),
            {"X-Request-Id": "req-not-found"},
        )

    assert cli_main(["session", "close", _SESSION_ID, "-o", "json"], opener=not_found_opener) == 0
    captured_json = capsys.readouterr()
    assert captured_json.err == ""
    assert json.loads(captured_json.out) == {
        "requestId": "req-not-found",
        "data": {"sessionId": _SESSION_ID, "status": "not_found"},
    }

    assert cli_main(["session", "close", _SESSION_ID, "-o", "text"], opener=not_found_opener) == 0
    captured_text = capsys.readouterr()
    assert captured_text.err == ""
    assert captured_text.out.splitlines() == [
        f"sessionId: {_SESSION_ID}",
        "status: not_found",
    ]


def test_mcp_session_close_accepts_not_found(monkeypatch: pytest.MonkeyPatch) -> None:
    client = ConfluaClient("http://localhost", session_id=_SESSION_ID)
    server = create_mcp_server(client)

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
        assert method == "POST"
        assert path == f"/api/session/{_SESSION_ID}/close"
        return ApiResult({"sessionId": _SESSION_ID, "status": "not_found"}, "req-mcp-nf")

    monkeypatch.setattr(ConfluaClient, "request", fake_request)

    result = asyncio.run(server.call_tool("session_close", {"session_id": _SESSION_ID}))
    payload = json.loads(result.content[0].text)  # type: ignore[union-attr]
    assert payload == {
        "requestId": "req-mcp-nf",
        "data": {"sessionId": _SESSION_ID, "status": "not_found"},
    }
