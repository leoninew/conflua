import json
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from pathlib import Path
from urllib.error import URLError
from urllib.parse import parse_qs, urlsplit
from urllib.request import Request

import pytest

from conflua.application.dto.members import ExistingMemberSession, NewMemberSession
from conflua.interfaces.cli import main
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.errors import ConfluaClientError
from conflua.interfaces.timeouts import HttpTimeoutProfile
from conflua.interfaces.transport import HttpResponse

ROOM = "conflua"
ISSUED_CHANNEL_ID = "0000000000124"


def request_body(request: Request) -> bytes:
    body = request.data
    assert isinstance(body, bytes)
    return body


@pytest.fixture(autouse=True)
def operator_environment(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("CODEX_THREAD_ID", raising=False)
    monkeypatch.delenv("ANTIGRAVITY_CONVERSATION_ID", raising=False)
    monkeypatch.delenv("CONFLUA_SESSION_ID", raising=False)
    monkeypatch.delenv("CONFLUA_HTTP_TIMEOUT", raising=False)
    monkeypatch.setenv("CONFLUA_CHANNEL_ID", "channel-default")


@dataclass
class BufferedResponse:
    status: int
    headers: Mapping[str, str]
    content: bytes

    def read(self) -> bytes:
        return self.content

    def close(self) -> None:
        pass


def test_no_arguments_displays_top_level_help(capsys: pytest.CaptureFixture[str]) -> None:
    assert main(["--help"]) == 0
    help_text = capsys.readouterr().out
    assert "Usage: conflua" in help_text
    assert "Commands:" in help_text
    assert "15s/60s/120s" in help_text
    assert "CONFLUA_HTTP_TIMEOUT" in help_text

    assert main([]) == 2
    output = capsys.readouterr()
    assert output.out == ""
    assert output.err == help_text


def test_success_is_text_by_default_and_json_is_explicit(
    capsys: pytest.CaptureFixture[str],
) -> None:
    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        assert request.get_method() == "GET"
        return BufferedResponse(200, {}, b"[]")

    assert main(["room", "list"], opener=open_request) == 0
    assert capsys.readouterr().out == "（无数据）\n"

    assert main(["-o", "json", "room", "list"], opener=open_request) == 0
    assert json.loads(capsys.readouterr().out) == {"requestId": None, "data": []}


def test_failure_is_text_by_default(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.delenv("CONFLUA_CHANNEL_ID")
    assert main(["channel", "metadata"]) == 2
    output = capsys.readouterr()
    assert output.out == ""
    assert output.err == "请显式指定频道 ID\n"


def test_queue_clear_unknown_transport_result_is_not_retried(
    capsys: pytest.CaptureFixture[str],
) -> None:
    calls = 0

    def fail_request(request: Request, *, timeout: float) -> HttpResponse:
        nonlocal calls
        calls += 1
        assert timeout == 15.0 and request.get_method() == "DELETE"
        raise URLError("connection lost")

    assert (
        main(
            [
                "queue",
                "clear",
                "--member-id",
                "frontend-worker",
                "-o",
                "json",
            ],
            opener=fail_request,
        )
        == 5
    )
    payload = json.loads(capsys.readouterr().err)
    assert payload["error"]["code"] == "transport_error"
    assert payload["error"]["outcome"] == "unknown" and calls == 1


def test_channel_scope_applies_to_resource_requests_and_preserves_discovery(
    capsys: pytest.CaptureFixture[str],
) -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        path = urlsplit(request.full_url).path
        payload = b'{"members":[]}' if path.endswith("/metadata") else b"[]"
        return BufferedResponse(200, {}, payload)

    assert main(["--channel-id", "channel-api", "channel", "metadata"], opener=open_request) == 0
    assert [urlsplit(req.full_url).path for req in calls] == [
        "/api/channel/channel-api/metadata",
    ]
    capsys.readouterr()
    assert main(["--channel-id", "channel-api", "channel", "list", ROOM], opener=open_request) == 0
    assert urlsplit(calls[-1].full_url).path == f"/api/room/{ROOM}/channel"


@pytest.mark.parametrize("confirm_contents", [False, True])
def test_member_group_delete_cli_requires_explicit_recursive_confirmation(
    confirm_contents: bool,
) -> None:
    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        assert request.get_method() == "DELETE"
        query = parse_qs(urlsplit(request.full_url).query)
        assert query == ({"confirm_contents": ["true"]} if confirm_contents else {})
        return BufferedResponse(204, {}, b"")

    args = ["member", "group", "delete", "group"]
    if confirm_contents:
        args.append("--confirm-contents")
    assert main(args, opener=open_request) == 0


@pytest.mark.parametrize(
    ("option", "query"),
    [(None, {}), ("--close-session", {}), ("--no-close-session", {"close_session": ["false"]})],
)
def test_room_delete_cli_forwards_close_session_option(
    option: str | None, query: dict[str, list[str]]
) -> None:
    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        url = urlsplit(request.full_url)
        assert request.get_method() == "DELETE" and url.path == f"/api/room/{ROOM}"
        assert parse_qs(url.query) == query and request.data is None
        return BufferedResponse(204, {}, b"")

    args = ["room", "delete", ROOM]
    if option is not None:
        args.append(option)
    assert main(args, opener=open_request) == 0


def test_room_delete_cli_preserves_partial_session_close_details(
    capsys: pytest.CaptureFixture[str],
) -> None:
    failures = [
        {
            "sessionId": "sess-1",
            "code": "session_close_unknown",
            "status": "unknown",
            "bindings": [],
        }
    ]
    payload = {
        "code": "room_delete_partial",
        "error": "聊天室已删除，但部分关联会话未能确认关闭",
        "requestId": "req-delete-partial",
        "outcome": "partial",
        "roomId": ROOM,
        "sessionCloseFailures": failures,
    }

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        return BufferedResponse(
            503, {"X-Request-Id": "req-delete-partial"}, json.dumps(payload).encode()
        )

    assert main(["room", "delete", ROOM, "-o", "json"], opener=open_request) == 4
    result = json.loads(capsys.readouterr().err)
    assert result["requestId"] == "req-delete-partial"
    assert result["error"]["code"] == "room_delete_partial"
    assert result["error"]["outcome"] == "partial"
    assert result["error"]["roomId"] == ROOM
    assert result["error"]["sessionCloseFailures"] == failures


def test_channel_archive_posts_status_without_requiring_room_id(
    capsys: pytest.CaptureFixture[str],
) -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        return BufferedResponse(200, {}, b'{"id":"channel-api","status":"archived"}')

    assert main(["channel", "archive", "channel-api", "-o", "json"], opener=open_request) == 0
    assert [(req.get_method(), urlsplit(req.full_url).path) for req in calls] == [
        ("POST", "/api/channel/channel-api/archive"),
    ]
    assert calls[0].data is None
    assert json.loads(capsys.readouterr().out)["data"]["status"] == "archived"

    assert (
        main(
            ["channel", "archive", "channel-api", "--no-close-session", "-o", "json"],
            opener=open_request,
        )
        == 0
    )
    assert json.loads(request_body(calls[1])) == {"closeSession": False}
    assert json.loads(capsys.readouterr().out)["data"]["status"] == "archived"


def test_member_resume_posts_to_channel_member_resume_route(
    capsys: pytest.CaptureFixture[str],
) -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        return BufferedResponse(200, {}, b'{"id":"worker-1","presence":"available"}')

    assert (
        main(
            ["member", "resume", "worker-1", "--channel-id", "channel-api", "-o", "json"],
            opener=open_request,
        )
        == 0
    )
    assert [(req.get_method(), urlsplit(req.full_url).path) for req in calls] == [
        ("POST", "/api/channel/channel-api/member/worker-1/resume"),
    ]
    assert json.loads(capsys.readouterr().out)["data"]["presence"] == "available"


def test_session_rename_uses_atomic_endpoint(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.delenv("CONFLUA_CHANNEL_ID")
    session_id = "00000000-0000-4000-8000-000000000001"

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        assert request.get_method() == "PATCH"
        assert urlsplit(request.full_url).path == f"/api/session/{session_id}"
        assert json.loads(request_body(request)) == {"name": "New title"}
        return BufferedResponse(200, {}, b'{"name":"New title","canRename":true}')

    args = ["session", "rename", session_id, "--name", "New title", "-o", "json"]
    assert main(args, opener=open_request) == 0
    assert json.loads(capsys.readouterr().out)["data"]["name"] == "New title"


def test_channel_archive_preserves_partial_session_close_details(
    capsys: pytest.CaptureFixture[str],
) -> None:
    payload = {
        "code": "channel_archive_partial",
        "error": "频道已归档，但部分关联会话未能确认关闭",
        "requestId": "req-archive-partial",
        "outcome": "partial",
        "channelId": "channel-api",
        "channel": {"id": "channel-api", "status": "archived"},
        "sessionCloseFailures": [
            {
                "sessionId": "session-1",
                "code": "session_close_unknown",
                "status": "unknown",
                "bindings": [],
            }
        ],
    }

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        return BufferedResponse(
            503, {"X-Request-Id": "req-archive-partial"}, json.dumps(payload).encode()
        )

    assert main(["channel", "archive", "channel-api", "-o", "json"], opener=open_request) == 4
    result = json.loads(capsys.readouterr().err)
    assert result["requestId"] == "req-archive-partial"
    assert result["error"]["outcome"] == "partial"
    assert result["error"]["channelId"] == "channel-api"
    assert result["error"]["channel"] == {"id": "channel-api", "status": "archived"}
    assert result["error"]["sessionCloseFailures"] == payload["sessionCloseFailures"]


@pytest.mark.parametrize(
    "arguments",
    [["channel", "metadata"], ["channel", "snapshot"], ["member", "catalog"], ["message", "list"]],
)
def test_channel_resources_require_an_explicit_scope(
    arguments: list[str], monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.delenv("CONFLUA_CHANNEL_ID")

    def reject_request(request: Request, *, timeout: float) -> HttpResponse:
        raise AssertionError("A missing channel must not send a request")

    assert (
        main(
            ["--session-id", "test-session", *arguments, "-o", "json"],
            opener=reject_request,
        )
        == 2
    )
    assert json.loads(capsys.readouterr().err)["error"]["code"] == "channel_required"


def test_subcommand_help_exposes_channel_id_and_omits_room_id(
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert main(["member", "list", "-h"]) == 0
    help_text = capsys.readouterr().out
    assert "Usage: conflua member list [OPTIONS]" in help_text
    assert "ROOM_ID" not in help_text
    assert "--channel-id" in help_text
    assert "--room-id" not in help_text


def test_subcommand_channel_id_targets_channel_route_directly(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.delenv("CONFLUA_CHANNEL_ID")
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        return BufferedResponse(200, {}, b'{"members":[{"id":"m1","name":"Alice"}]}')

    assert (
        main(
            ["member", "list", "--channel-id", "channel-sub", "-o", "json"],
            opener=open_request,
        )
        == 0
    )
    assert [(req.get_method(), urlsplit(req.full_url).path) for req in calls] == [
        ("GET", "/api/channel/channel-sub/metadata"),
    ]
    assert json.loads(capsys.readouterr().out)["data"] == [{"id": "m1", "name": "Alice"}]


def test_channel_creation_issues_id_then_creates_with_same_id(
    capsys: pytest.CaptureFixture[str],
) -> None:
    calls: list[str] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        path = urlsplit(request.full_url).path
        calls.append(path)
        assert request.get_method() == "POST"
        if path.endswith("/issue-id"):
            assert request.data is None
            return BufferedResponse(200, {}, json.dumps({"channelId": ISSUED_CHANNEL_ID}).encode())
        assert isinstance(request.data, bytes)
        assert json.loads(request.data) == {
            "channelId": ISSUED_CHANNEL_ID,
            "name": "API",
            "description": "Backend work",
            "useWorktree": False,
        }
        return BufferedResponse(201, {}, json.dumps({"id": ISSUED_CHANNEL_ID}).encode())

    assert (
        main(
            [
                "channel",
                "create",
                ROOM,
                "--name",
                "API",
                "--description",
                "Backend work",
                "-o",
                "json",
            ],
            opener=open_request,
        )
        == 0
    )
    assert calls == [f"/api/room/{ROOM}/channel/issue-id", f"/api/room/{ROOM}/channel"]
    assert json.loads(capsys.readouterr().out)["data"]["id"] == ISSUED_CHANNEL_ID


def test_channel_creation_preserves_operation_id_when_response_is_unknown(
    capsys: pytest.CaptureFixture[str],
) -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        if urlsplit(request.full_url).path.endswith("/issue-id"):
            return BufferedResponse(200, {}, json.dumps({"channelId": ISSUED_CHANNEL_ID}).encode())
        assert isinstance(request.data, bytes)
        body = json.loads(request.data)
        assert body["name"] == "API" and body["description"] == "Backend work"
        assert body["useWorktree"] is True and body["channelId"] == ISSUED_CHANNEL_ID
        raise URLError("response lost")

    assert (
        main(
            [
                "channel",
                "create",
                ROOM,
                "--name",
                "API",
                "--description",
                "Backend work",
                "--worktree",
                "-o",
                "json",
            ],
            opener=open_request,
        )
        == 5
    )
    error = json.loads(capsys.readouterr().err)["error"]
    assert [urlsplit(request.full_url).path for request in calls] == [
        f"/api/room/{ROOM}/channel/issue-id",
        f"/api/room/{ROOM}/channel",
    ]
    assert error["outcome"] == "unknown"
    assert error["channelId"] == ISSUED_CHANNEL_ID


def test_clear_codex_rejects_old_conflua_response(capsys: pytest.CaptureFixture[str]) -> None:
    def old_service(request: Request, *, timeout: float) -> HttpResponse:
        assert request.get_method() == "DELETE"
        return BufferedResponse(200, {"X-Request-Id": "old-conflua"}, b'{"removedMessages": 1}')

    assert (
        main(
            ["queue", "clear", "--clear-codex", "-o", "json"],
            opener=old_service,
        )
        == 4
    )
    payload = json.loads(capsys.readouterr().err)
    assert payload["requestId"] == "old-conflua" and payload["error"]["outcome"] == "unknown"


def test_message_query_validates_http_bounds_before_sending(
    capsys: pytest.CaptureFixture[str],
) -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        return BufferedResponse(200, {}, b"[]")

    assert main(["message", "list", "--before-seq", "0"], opener=open_request) == 2
    capsys.readouterr()
    assert main(["message", "list", "--keyword", "x" * 201], opener=open_request) == 2
    assert not calls


def test_cli_address_and_timeout_configuration_precedence(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    calls: list[tuple[Request, float]] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append((request, timeout))
        return BufferedResponse(200, {}, b"[]")

    monkeypatch.setenv("CONFLUA_URL", "http://configured-conflua")
    monkeypatch.setenv("CONFLUA_HTTP_TIMEOUT", "3.5")
    assert main(["room", "list"], opener=open_request) == 0
    assert calls[-1][0].full_url == "http://configured-conflua/api/room" and calls[-1][1] == 3.5
    capsys.readouterr()
    assert (
        main(
            ["--base-url", "http://testserver", "--timeout", "7", "room", "list"],
            opener=open_request,
        )
        == 0
    )
    assert calls[-1][0].full_url == "http://testserver/api/room" and calls[-1][1] == 7


@pytest.mark.parametrize(
    ("command", "default_timeout"),
    [
        (["room", "list"], 15.0),
        (["preferences", "apply-codex-proxy", "--confirm"], 60.0),
        (["room", "delete", ROOM], 120.0),
    ],
)
def test_cli_uses_operation_profiles_unless_timeout_is_set(
    monkeypatch: pytest.MonkeyPatch, command: list[str], default_timeout: float
) -> None:
    timeouts: list[float] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        timeouts.append(timeout)
        return BufferedResponse(200, {}, b"{}")

    assert main(command, opener=open_request) == 0
    monkeypatch.setenv("CONFLUA_HTTP_TIMEOUT", "3.5")
    assert main(command, opener=open_request) == 0
    assert main(["--timeout", "180", *command], opener=open_request) == 0

    assert timeouts == [default_timeout, 3.5, 180.0]


@pytest.mark.parametrize("override", [None, 3.5, 180.0])
@pytest.mark.parametrize(
    ("operation", "defaults"),
    [
        pytest.param(ConfluaClient.preferences_get, [15.0], id="preferences-get"),
        pytest.param(
            lambda client: client.preferences_update(language="en"),
            [15.0],
            id="preferences-update",
        ),
        pytest.param(
            lambda client: client.preferences_apply_codex_proxy(confirmed=True),
            [60.0],
            id="preferences-apply-codex-proxy",
        ),
        pytest.param(ConfluaClient.room_list, [15.0], id="room-list"),
        pytest.param(lambda client: client.room_create(ROOM, "/path"), [15.0], id="room-create"),
        pytest.param(lambda client: client.room_update(ROOM, "name"), [15.0], id="room-update"),
        pytest.param(lambda client: client.room_delete(ROOM), [120.0], id="room-delete-close"),
        pytest.param(
            lambda client: client.room_delete(ROOM, close_session=False),
            [15.0],
            id="room-delete-preserve",
        ),
        pytest.param(lambda client: client.channel_list(ROOM), [15.0], id="channel-list"),
        pytest.param(lambda client: client.channel_get("channel"), [15.0], id="channel-get"),
        pytest.param(
            lambda client: client.channel_create(ROOM, "name"),
            [15.0, 15.0],
            id="channel-create",
        ),
        pytest.param(
            lambda client: client.channel_create(ROOM, "name", use_worktree=True),
            [15.0, 60.0],
            id="channel-create-worktree",
        ),
        pytest.param(
            lambda client: client.channel_archive("channel"), [120.0], id="channel-archive-close"
        ),
        pytest.param(
            lambda client: client.channel_archive("channel", close_session=False),
            [15.0],
            id="channel-archive-preserve",
        ),
        pytest.param(
            lambda client: client.channel_update("channel", "name"),
            [15.0],
            id="channel-update",
        ),
        pytest.param(lambda client: client.channel_delete("channel"), [15.0], id="channel-delete"),
        pytest.param(ConfluaClient.channel_clear, [60.0], id="channel-clear"),
        pytest.param(ConfluaClient.channel_snapshot, [15.0], id="channel-snapshot"),
        pytest.param(ConfluaClient.channel_metadata, [15.0], id="channel-metadata"),
        pytest.param(ConfluaClient.channel_activity, [15.0], id="channel-activity"),
        pytest.param(ConfluaClient.channel_events, [15.0], id="channel-events"),
        pytest.param(ConfluaClient.channel_skills, [60.0], id="channel-skills"),
        pytest.param(ConfluaClient.member_list, [15.0], id="member-list"),
        pytest.param(ConfluaClient.member_sessions, [60.0], id="member-sessions"),
        pytest.param(ConfluaClient.member_tree, [15.0], id="member-tree"),
        pytest.param(
            lambda client: client.member_group_create("name"), [15.0], id="member-group-create"
        ),
        pytest.param(
            lambda client: client.member_group_update("group", name="name"),
            [15.0],
            id="member-group-update",
        ),
        pytest.param(
            lambda client: client.member_group_delete("group"),
            [120.0],
            id="member-group-delete-close",
        ),
        pytest.param(
            lambda client: client.member_group_delete("group", close_session=False),
            [15.0],
            id="member-group-delete-preserve",
        ),
        pytest.param(
            lambda client: client.session_create("/path", "model"), [60.0], id="session-create"
        ),
        pytest.param(lambda client: client.session_get("session"), [60.0], id="session-get"),
        pytest.param(ConfluaClient.session_models, [60.0], id="session-models"),
        pytest.param(
            lambda client: client.session_rename("session", "name"), [60.0], id="session-rename"
        ),
        pytest.param(lambda client: client.session_close("session"), [60.0], id="session-close"),
        pytest.param(
            lambda client: client.session_bindings("session"), [15.0], id="session-bindings"
        ),
        pytest.param(lambda client: client.member_create("name"), [15.0], id="member-create"),
        pytest.param(lambda client: client.member_add("name"), [15.0], id="member-add-unbound"),
        pytest.param(
            lambda client: client.member_add("name", NewMemberSession(kind="new", model="model")),
            [60.0],
            id="member-add-new-session",
        ),
        pytest.param(
            lambda client: client.member_add(
                "name", ExistingMemberSession(kind="existing", id="session")
            ),
            [60.0],
            id="member-add-existing-session",
        ),
        pytest.param(
            lambda client: client.member_bind("member", "session"), [60.0], id="member-bind"
        ),
        pytest.param(lambda client: client.member_unbind("member"), [15.0], id="member-unbind"),
        pytest.param(
            lambda client: client.member_update("member", name="name"), [15.0], id="member-update"
        ),
        pytest.param(
            lambda client: client.member_update("member", session_name="name"),
            [60.0],
            id="member-update-session-name",
        ),
        pytest.param(lambda client: client.member_delete("member"), [15.0], id="member-delete"),
        pytest.param(
            lambda client: client.member_remove("member"), [60.0], id="member-remove-close"
        ),
        pytest.param(
            lambda client: client.member_remove("member", close_session=False),
            [15.0],
            id="member-remove-preserve",
        ),
        pytest.param(
            lambda client: client.member_interrupt("member"), [60.0], id="member-interrupt"
        ),
        pytest.param(lambda client: client.member_resume("member"), [60.0], id="member-resume"),
        pytest.param(lambda client: client.member_model("member"), [60.0], id="member-model"),
        pytest.param(
            lambda client: client.member_model_update("member", "session", "model"),
            [60.0],
            id="member-model-update",
        ),
        pytest.param(lambda client: client.member_mcp("member"), [60.0], id="member-mcp"),
        pytest.param(ConfluaClient.member_catalog, [15.0, 15.0], id="member-catalog"),
        pytest.param(ConfluaClient.member_context, [15.0, 15.0], id="member-context"),
        pytest.param(ConfluaClient.message_list, [15.0], id="message-list"),
        pytest.param(
            lambda client: client.message_updates(["message"]), [15.0], id="message-updates"
        ),
        pytest.param(lambda client: client.message_get("message"), [15.0], id="message-get"),
        pytest.param(
            lambda client: client.message_get(message_seq=1), [15.0], id="message-get-by-seq"
        ),
        pytest.param(
            lambda client: client.message_publish("publication", "content", ["recipient"]),
            [15.0, 15.0],
            id="message-publish",
        ),
        pytest.param(
            lambda client: client.message_publication_get("publication"),
            [15.0, 15.0],
            id="message-publication-get",
        ),
        pytest.param(ConfluaClient.queue_list, [15.0], id="queue-list"),
        pytest.param(ConfluaClient.queue_clear, [15.0], id="queue-clear"),
        pytest.param(
            lambda client: client.queue_clear(clear_codex=True), [60.0], id="queue-clear-codex"
        ),
        pytest.param(
            lambda client: client.queue_delete(message_seq=1), [15.0, 15.0], id="queue-delete"
        ),
        pytest.param(lambda client: client.delivery_list("message"), [15.0], id="delivery-list"),
        pytest.param(
            lambda client: client.delivery_get("message", "delivery"), [15.0], id="delivery-get"
        ),
        pytest.param(lambda client: client.image_read("image"), [], id="image-read-url"),
        pytest.param(lambda client: client.request("GET", "/api/app"), [15.0], id="request"),
    ],
)
def test_client_operation_timeout_profiles(
    operation: Callable[[ConfluaClient], ApiResult], defaults: list[float], override: float | None
) -> None:
    timeouts: list[float] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        timeouts.append(timeout)
        return BufferedResponse(
            200,
            {},
            b'{"id":"record","channelId":"channel","sessionId":"session","status":"closed",'
            b'"members":[],"codexQueue":{},"deliveries":[{"id":"delivery"}]}',
        )

    client = ConfluaClient("http://testserver", override, opener=open_request)
    operation(client.for_session("session").for_channel("channel"))

    assert timeouts == (defaults if override is None else [override] * len(defaults))


@pytest.mark.parametrize("override", [None, 3.5, 180.0])
def test_client_upload_timeout_profile(tmp_path: Path, override: float | None) -> None:
    timeouts: list[float] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        timeouts.append(timeout)
        content_type = request.get_header("Content-type")
        assert content_type is not None and content_type.startswith("multipart/form-data;")
        return BufferedResponse(200, {}, b"{}")

    image_path = tmp_path / "image.png"
    image_path.write_bytes(b"image")
    client = ConfluaClient("http://testserver", override, opener=open_request, channel_id="channel")
    client.image_upload(str(image_path))

    assert timeouts == [60.0 if override is None else override]


def test_client_preserves_explicit_per_request_timeout() -> None:
    timeouts: list[float] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        timeouts.append(timeout)
        return BufferedResponse(200, {}, b"{}")

    client = ConfluaClient("http://testserver", 180.0, opener=open_request)
    client.request("GET", "/api/app", timeout_profile=HttpTimeoutProfile.RUNTIME, timeout=3.5)

    assert timeouts == [3.5]


@pytest.mark.parametrize("timeout", [0.0, -1.0, float("inf"), float("nan")])
def test_client_rejects_invalid_timeout_overrides(timeout: float) -> None:
    with pytest.raises(ConfluaClientError) as exc:
        ConfluaClient("http://testserver", timeout)

    assert exc.value.error["code"] == "invalid_timeout"


def test_client_encodes_base_path_and_query_values() -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        assert timeout == 4
        return BufferedResponse(200, {"x-request-id": "request-encoding"}, b"[]")

    client = ConfluaClient("http://localhost/conflua/", 4, opener=open_request)
    result = client.request("GET", "/api/room", params={"keyword": "关键词 +&", "limit": 10})
    url = urlsplit(calls[0].full_url)
    assert url.path == "/conflua/api/room"
    assert parse_qs(url.query) == {"keyword": ["关键词 +&"], "limit": ["10"]}
    assert result.request_id == "request-encoding"


@pytest.mark.parametrize(
    ("targets", "mentions", "publisher"),
    [
        (["--mention", "frontend-worker"], ["frontend-worker"], None),
        (
            ["--mention", "frontend-worker", "--mention", "test-worker"],
            ["frontend-worker", "test-worker"],
            None,
        ),
        (["--mention", "user", "--as-member", "coordinator"], ["user"], "coordinator"),
    ],
)
def test_publish_encodes_explicit_targets_and_publisher(
    targets: list[str],
    mentions: list[str],
    publisher: str | None,
    capsys: pytest.CaptureFixture[str],
) -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        return BufferedResponse(201, {"X-Request-Id": "req_publish"}, b'{"id":"saved"}')

    assert (
        main(
            [
                "message",
                "publish",
                "--publication-id",
                "publication",
                "--content",
                "请核对接口与路由",
                "--reply-to",
                "original",
                *targets,
                "-o",
                "json",
            ],
            opener=open_request,
        )
        == 0
    )
    assert len(calls) == 1 and calls[0].get_method() == "POST"
    suffix = f"/member/{publisher}" if publisher is not None else ""
    assert urlsplit(calls[0].full_url).path == f"/api/channel/channel-default{suffix}/message"
    assert isinstance(calls[0].data, bytes)
    assert json.loads(calls[0].data) == {
        "publicationId": "publication",
        "content": "请核对接口与路由",
        "mentionedMemberIds": mentions,
        "replyToMessageId": "original",
    }
    assert json.loads(capsys.readouterr().out) == {
        "requestId": "req_publish",
        "data": {"id": "saved"},
    }


def test_queue_clear_codex_flag_is_opt_in(capsys: pytest.CaptureFixture[str]) -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        return BufferedResponse(200, {}, b'{"removedMessages":0,"codexQueue":{"deleted":0}}')

    for options in ([], ["--clear-codex"]):
        assert (
            main(
                ["queue", "clear", "--member-id", "frontend", *options],
                opener=open_request,
            )
            == 0
        )
        capsys.readouterr()
    assert all(request.get_method() == "DELETE" for request in calls)
    assert parse_qs(urlsplit(calls[0].full_url).query) == {"member_id": ["frontend"]}
    assert parse_qs(urlsplit(calls[1].full_url).query) == {
        "member_id": ["frontend"],
        "clear_codex": ["true"],
    }


@pytest.mark.parametrize("action", ["bind", "update"])
def test_member_commands_send_only_fields_for_the_action(
    action: str, capsys: pytest.CaptureFixture[str]
) -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        return BufferedResponse(200, {}, b'{"id":"member"}')

    options = ["--session-id", "candidate"] if action == "bind" else ["--name", "协作成员"]
    assert main(["member", action, "member", *options], opener=open_request) == 0
    capsys.readouterr()
    assert len(calls) == 1
    assert calls[0].get_method() == ("POST" if action == "bind" else "PATCH")
    assert isinstance(calls[0].data, bytes)
    payload = json.loads(calls[0].data)
    if action == "bind":
        assert payload == {"sessionId": "candidate"}
    else:
        assert payload == {"name": "协作成员"}


def test_member_create_sends_name_without_session(capsys: pytest.CaptureFixture[str]) -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        return BufferedResponse(201, {}, b'{"sessionId":null,"id":"member"}')

    assert (
        main(
            [
                "member",
                "create",
                "--name",
                "副手",
                "-o",
                "json",
            ],
            opener=open_request,
        )
        == 0
    )

    assert len(calls) == 1 and calls[0].get_method() == "POST"
    assert urlsplit(calls[0].full_url).path == "/api/channel/channel-default/member"
    assert isinstance(calls[0].data, bytes)
    assert json.loads(calls[0].data) == {"name": "副手"}
    assert json.loads(capsys.readouterr().out)["data"]["sessionId"] is None


def test_publish_requires_a_member_target_before_http(
    capsys: pytest.CaptureFixture[str],
) -> None:
    def reject_request(request: Request, *, timeout: float) -> HttpResponse:
        raise AssertionError("An empty publication target must not send HTTP")

    assert (
        main(
            [
                "message",
                "publish",
                "--publication-id",
                "publication",
                "--content",
                "内容",
                "-o",
                "json",
            ],
            opener=reject_request,
        )
        == 2
    )
    error = json.loads(capsys.readouterr().err)
    assert error["error"]["code"] == "message_targets_required"


def test_extended_resource_methods_use_expected_paths_and_bodies() -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        return BufferedResponse(200, {}, b"{}")

    client = ConfluaClient("http://unused", 10, opener=open_request, channel_id="channel-default")
    client.room_update(ROOM, "Renamed", "D:/workspace")
    client.room_delete(ROOM)
    client.channel_clear()
    client.channel_update("channel-other", "API", "Backend")
    client.channel_delete("channel-other")
    client.member_interrupt("member")
    client.member_model_update("member", "session", "sub2api/gpt-6.1-terra")
    client.channel_activity()
    client.message_updates(["message"], ["retained"], "member", "needle")
    client.queue_delete("message")

    assert [(request.get_method(), urlsplit(request.full_url).path) for request in calls] == [
        ("PATCH", f"/api/room/{ROOM}"),
        ("DELETE", f"/api/room/{ROOM}"),
        ("POST", "/api/channel/channel-default/clear"),
        ("PATCH", "/api/channel/channel-other"),
        ("DELETE", "/api/channel/channel-other"),
        ("POST", "/api/channel/channel-default/member/member/interrupt"),
        ("PATCH", "/api/channel/channel-default/member/member/model"),
        ("GET", "/api/channel/channel-default/activity"),
        ("POST", "/api/channel/channel-default/message/updates"),
        ("DELETE", "/api/channel/channel-default/queue/message"),
    ]
    assert json.loads(request_body(calls[0])) == {
        "name": "Renamed",
        "workspacePath": "D:/workspace",
    }
    assert json.loads(request_body(calls[6])) == {
        "sessionId": "session",
        "model": "sub2api/gpt-6.1-terra",
    }
    assert json.loads(request_body(calls[8])) == {
        "messageIds": ["message"],
        "retainedIds": ["retained"],
        "memberId": "member",
        "keyword": "needle",
    }


def test_image_upload_encodes_one_local_file_as_multipart(
    tmp_path: Path,
) -> None:
    image = tmp_path / "screen shot.png"
    image.write_bytes(b"png-bytes")
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        return BufferedResponse(201, {}, b'{"id":"image"}')

    client = ConfluaClient("http://unused", 10, opener=open_request, channel_id="channel-default")
    result = client.image_upload(str(image))

    assert result.data == {"id": "image"}
    request = calls[0]
    assert request.get_method() == "POST"
    assert urlsplit(request.full_url).path == "/api/channel/channel-default/image"
    assert request.headers["Content-type"].startswith("multipart/form-data; boundary=")
    body = request_body(request)
    assert b'name="file"' in body
    assert b'filename="screen shot.png"' in body
    assert b"Content-Type: image/png" in body
    boundary = request.headers["Content-type"].split("boundary=", 1)[1]
    assert body.endswith(f"--{boundary}--\r\n".encode())


def test_client_and_cli_resolve_message_seq_on_channel_routes(
    capsys: pytest.CaptureFixture[str],
) -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        path = urlsplit(request.full_url).path
        if path == "/api/channel/channel-other/message/by-seq/3":
            return BufferedResponse(200, {}, b'{"id":"msg-3","seq":3}')
        if path == "/api/channel/channel-other/queue/msg-3":
            return BufferedResponse(200, {}, b'{"removedMessages":1}')
        return BufferedResponse(201, {}, b'{"id":"msg-4","seq":4}')

    assert (
        main(
            [
                "message",
                "publish",
                "--content",
                "跟进",
                "--publication-id",
                "pub-seq",
                "--mention",
                "worker",
                "--reply-to-seq",
                "3",
                "-o",
                "json",
            ],
            opener=open_request,
        )
        == 0
    )
    capsys.readouterr()
    assert json.loads(request_body(calls[0])) == {
        "publicationId": "pub-seq",
        "content": "跟进",
        "mentionedMemberIds": ["worker"],
        "replyToMessageSeq": 3,
    }

    client = ConfluaClient("http://unused", 10, opener=open_request, channel_id="channel-other")
    deleted = client.queue_delete(message_seq=3)
    assert deleted.data == {"removedMessages": 1}
    assert [(req.get_method(), urlsplit(req.full_url).path) for req in calls[1:]] == [
        ("GET", "/api/channel/channel-other/message/by-seq/3"),
        ("DELETE", "/api/channel/channel-other/queue/msg-3"),
    ]


def test_client_methods_target_channel_routes_without_room_id() -> None:
    calls: list[tuple[str, str]] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        path = urlsplit(request.full_url).path
        calls.append((request.get_method(), path))
        if path.endswith("/metadata"):
            return BufferedResponse(200, {}, b'{"members":[]}')
        return BufferedResponse(200, {}, b"{}")

    client = ConfluaClient("http://unused", 10, opener=open_request, channel_id="channel-other")
    client.member_list()
    client.channel_activity()
    client.member_interrupt("member")
    client.channel_get("channel-other")
    client.channel_update("channel-other", "API", "Desc")
    client.channel_delete("channel-other")

    assert calls == [
        ("GET", "/api/channel/channel-other/metadata"),
        ("GET", "/api/channel/channel-other/activity"),
        ("POST", "/api/channel/channel-other/member/member/interrupt"),
        ("GET", "/api/channel/channel-other"),
        ("PATCH", "/api/channel/channel-other"),
        ("DELETE", "/api/channel/channel-other"),
    ]


def test_cli_uses_runtime_endpoint_only_when_frozen_and_unconfigured(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    import os
    import sys

    from conflua.bootstrap.desktop_runtime import write_runtime_endpoint

    calls: list[str] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request.full_url)
        return BufferedResponse(200, {}, b"[]")

    write_runtime_endpoint(tmp_path / ".conflua", "http://127.0.0.1:9089", pid=os.getpid())
    monkeypatch.delenv("CONFLUA_URL", raising=False)
    monkeypatch.setattr(Path, "home", lambda: tmp_path)

    monkeypatch.setattr(sys, "frozen", False, raising=False)
    assert main(["room", "list"], opener=open_request) == 0
    assert calls[-1] == "http://127.0.0.1:9081/api/room"

    monkeypatch.setattr(sys, "frozen", True, raising=False)
    assert main(["room", "list"], opener=open_request) == 0
    assert calls[-1] == "http://127.0.0.1:9089/api/room"

    monkeypatch.setenv("CONFLUA_URL", "http://configured-conflua")
    assert main(["room", "list"], opener=open_request) == 0
    assert calls[-1] == "http://configured-conflua/api/room"

    assert main(["--base-url", "http://explicit-conflua", "room", "list"], opener=open_request) == 0
    assert calls[-1] == "http://explicit-conflua/api/room"
    capsys.readouterr()


def test_client_reports_conflua_exited_without_retry_guidance_when_desktop_stopped() -> None:
    def refuse_connection(request: Request, *, timeout: float) -> HttpResponse:
        raise URLError(ConnectionRefusedError(10061, "Connection refused"))

    session_client = ConfluaClient(
        "http://127.0.0.1:9081",
        opener=refuse_connection,
        session_id="sess-1",
        channel_id="ch-1",
        desktop_exited=lambda: True,
    )
    with pytest.raises(ConfluaClientError) as publish_exc:
        session_client.message_publish("pub-1", "hello", ["user-1"])
    assert publish_exc.value.exit_code == 5
    assert publish_exc.value.error == {
        "code": "conflua_exited",
        "message": "Conflua 已退出。请等应用重新打开后再发布，无需排查或反复重试。",
        "outcome": "rejected",
    }

    direct_client = ConfluaClient(
        "http://localhost:9081",
        opener=refuse_connection,
        channel_id="ch-1",
        desktop_exited=lambda: True,
    )
    with pytest.raises(ConfluaClientError) as direct_publish_exc:
        direct_client.message_publish("pub-2", "hello", ["member-1"])
    assert direct_publish_exc.value.error["message"] == (
        "Conflua 已退出。请等应用重新打开后再发布，无需排查或反复重试。"
    )
    assert direct_publish_exc.value.error["outcome"] == "rejected"

    with pytest.raises(ConfluaClientError) as read_exc:
        direct_client.room_list()
    assert read_exc.value.error == {
        "code": "conflua_exited",
        "message": "Conflua 已退出。请等应用重新打开后再试，无需排查或反复重试。",
    }

    remote_client = ConfluaClient(
        "http://example.com:9081",
        opener=refuse_connection,
        channel_id="ch-1",
        desktop_exited=lambda: True,
    )
    with pytest.raises(ConfluaClientError) as remote_exc:
        remote_client.message_publish("pub-3", "hello", ["member-1"])
    assert remote_exc.value.error["code"] == "transport_error"
    assert remote_exc.value.error["outcome"] == "unknown"

    running_client = ConfluaClient(
        "http://127.0.0.1:9081",
        opener=refuse_connection,
        channel_id="ch-1",
        desktop_exited=lambda: False,
    )
    with pytest.raises(ConfluaClientError) as running_exc:
        running_client.message_publish("pub-4", "hello", ["member-1"])
    assert running_exc.value.error["code"] == "transport_error"
