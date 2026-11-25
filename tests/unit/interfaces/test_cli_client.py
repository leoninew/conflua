import json
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path
from urllib.error import URLError
from urllib.parse import parse_qs, urlsplit
from urllib.request import Request

import pytest

from conflua.interfaces.cli import main
from conflua.interfaces.client import ConfluaClient, HttpResponse

ROOM = "conflua"
ISSUED_CHANNEL_ID = "0000000000124"


@pytest.fixture(autouse=True)
def operator_environment(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("CODEX_THREAD_ID", raising=False)
    monkeypatch.delenv("CONFLUA_SESSION_ID", raising=False)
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
    assert main(["topic", "list", ROOM]) == 2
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
        assert timeout == 10 and request.get_method() == "DELETE"
        raise URLError("connection lost")

    assert (
        main(
            ["queue", "clear", ROOM, "--member-id", "frontend-worker", "-o", "json"],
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
        payload = b'{"topics":[]}' if request.full_url.endswith("/metadata") else b"[]"
        return BufferedResponse(200, {}, payload)

    assert main(["--channel-id", "channel-api", "topic", "list", ROOM], opener=open_request) == 0
    assert urlsplit(calls[-1].full_url).path == f"/api/room/{ROOM}/channel/channel-api/metadata"
    capsys.readouterr()
    assert main(["--channel-id", "channel-api", "channel", "list", ROOM], opener=open_request) == 0
    assert urlsplit(calls[-1].full_url).path == f"/api/room/{ROOM}/channel"


def test_channel_archive_posts_status_instead_of_deleting(
    capsys: pytest.CaptureFixture[str],
) -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        return BufferedResponse(200, {}, b'{"id":"channel-api","status":"archived"}')

    assert main(["channel", "archive", ROOM, "channel-api", "-o", "json"], opener=open_request) == 0
    assert calls[0].get_method() == "POST"
    assert urlsplit(calls[0].full_url).path == f"/api/room/{ROOM}/channel/channel-api/archive"
    assert json.loads(capsys.readouterr().out)["data"]["status"] == "archived"


@pytest.mark.parametrize(
    "arguments", [["topic", "list"], ["room", "get"], ["member", "catalog"], ["message", "list"]]
)
def test_channel_resources_require_an_explicit_scope(
    arguments: list[str], monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.delenv("CONFLUA_CHANNEL_ID")

    def reject_request(request: Request, *, timeout: float) -> HttpResponse:
        raise AssertionError("A missing channel must not send a request")

    assert (
        main(
            ["--session-id", "test-session", *arguments, ROOM, "-o", "json"],
            opener=reject_request,
        )
        == 2
    )
    assert json.loads(capsys.readouterr().err)["error"]["code"] == "channel_required"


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

    assert main(["queue", "clear", ROOM, "--clear-codex", "-o", "json"], opener=old_service) == 4
    payload = json.loads(capsys.readouterr().err)
    assert payload["requestId"] == "old-conflua" and payload["error"]["outcome"] == "unknown"


def test_message_query_validates_http_bounds_before_sending(
    capsys: pytest.CaptureFixture[str],
) -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        return BufferedResponse(200, {}, b"[]")

    assert main(["message", "list", ROOM, "--before-seq", "0"], opener=open_request) == 2
    capsys.readouterr()
    assert main(["message", "list", ROOM, "--keyword", "x" * 201], opener=open_request) == 2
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


def test_client_encodes_base_path_and_query_values() -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        assert timeout == 4
        return BufferedResponse(200, {"x-request-id": "request-encoding"}, b"[]")

    client = ConfluaClient("http://localhost/conflua/", 4, opener=open_request)
    result = client.request("GET", "/api/room", params={"topic_id": "话题 +&", "limit": 10})
    url = urlsplit(calls[0].full_url)
    assert url.path == "/conflua/api/room"
    assert parse_qs(url.query) == {"topic_id": ["话题 +&"], "limit": ["10"]}
    assert result.request_id == "request-encoding"


@pytest.mark.parametrize(
    ("targets", "topic_ids", "mentions", "publisher"),
    [
        (["--topic-id", "backend"], ["backend"], [], None),
        (["--mention", "frontend-worker"], [], ["frontend-worker"], None),
        (
            ["--topic-id", "frontend", "--topic-id", "backend", "--mention", "test-worker"],
            ["frontend", "backend"],
            ["test-worker"],
            None,
        ),
        (["--mention", "user", "--as-member", "coordinator"], [], ["user"], "coordinator"),
    ],
)
def test_publish_encodes_explicit_targets_and_publisher(
    targets: list[str],
    topic_ids: list[str],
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
                ROOM,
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
    assert (
        urlsplit(calls[0].full_url).path
        == f"/api/room/{ROOM}/channel/channel-default{suffix}/message"
    )
    assert isinstance(calls[0].data, bytes)
    assert json.loads(calls[0].data) == {
        "publicationId": "publication",
        "content": "请核对接口与路由",
        "topicIds": topic_ids,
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
            main(["queue", "clear", ROOM, "--topic-id", "frontend", *options], opener=open_request)
            == 0
        )
        capsys.readouterr()
    assert all(request.get_method() == "DELETE" for request in calls)
    assert parse_qs(urlsplit(calls[0].full_url).query) == {"topic_id": ["frontend"]}
    assert parse_qs(urlsplit(calls[1].full_url).query) == {
        "topic_id": ["frontend"],
        "clear_codex": ["true"],
    }


@pytest.mark.parametrize("action", ["add", "update"])
def test_member_commands_send_empty_subscriptions_when_topics_are_omitted(
    action: str, capsys: pytest.CaptureFixture[str]
) -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        return BufferedResponse(200, {}, b'{"id":"member"}')

    identity = ["--session-id", "candidate"] if action == "add" else ["member"]
    assert main(["member", action, ROOM, *identity, "--name", "协作成员"], opener=open_request) == 0
    capsys.readouterr()
    assert len(calls) == 1
    assert calls[0].get_method() == ("POST" if action == "add" else "PATCH")
    assert isinstance(calls[0].data, bytes)
    payload = json.loads(calls[0].data)
    assert payload["name"] == "协作成员" and payload["topicIds"] == []
    if action == "add":
        assert payload["sessionId"] == "candidate"


def test_member_create_sends_model_directory_and_topics(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    calls: list[Request] = []

    def open_request(request: Request, *, timeout: float) -> HttpResponse:
        calls.append(request)
        return BufferedResponse(201, {}, b'{"sessionId":"session","memberId":"member"}')

    assert (
        main(
            [
                "member",
                "create",
                ROOM,
                "--name",
                "副手",
                "-m",
                "sub2api/gpt-6.1-terra",
                "--cwd",
                str(tmp_path),
                "--topic-id",
                "backend",
                "--role-id",
                "reviewer",
                "-o",
                "json",
            ],
            opener=open_request,
        )
        == 0
    )

    assert len(calls) == 1 and calls[0].get_method() == "POST"
    assert urlsplit(calls[0].full_url).path == f"/api/room/{ROOM}/channel/channel-default/session"
    assert isinstance(calls[0].data, bytes)
    assert json.loads(calls[0].data) == {
        "name": "副手",
        "model": "sub2api/gpt-6.1-terra",
        "cwd": str(tmp_path),
        "topicIds": ["backend"],
        "roleId": "reviewer",
    }
    assert json.loads(capsys.readouterr().out)["data"]["sessionId"] == "session"


def test_publish_requires_a_topic_or_mention_before_http(
    capsys: pytest.CaptureFixture[str],
) -> None:
    def reject_request(request: Request, *, timeout: float) -> HttpResponse:
        raise AssertionError("An empty publication target must not send HTTP")

    assert (
        main(
            [
                "message",
                "publish",
                ROOM,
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
    client.room_clear(ROOM)
    client.channel_update(ROOM, "channel-other", "API", "Backend")
    client.channel_delete(ROOM, "channel-other")
    client.topic_set_activation(ROOM, "topic", False)
    client.member_interrupt(ROOM, "member")
    client.member_model_update(ROOM, "member", "session", "sub2api/gpt-6.1-terra")
    client.activity(ROOM)
    client.message_updates(ROOM, ["message"], ["retained"], "topic", "member", "needle")
    client.queue_delete_message(ROOM, "message")
    client.member_role_create("Reviewer", "Review changes")
    client.member_role_set_activation("role", False)

    assert [(request.get_method(), urlsplit(request.full_url).path) for request in calls] == [
        ("PATCH", f"/api/room/{ROOM}"),
        ("DELETE", f"/api/room/{ROOM}"),
        ("POST", f"/api/room/{ROOM}/channel/channel-default/clear"),
        ("PATCH", f"/api/room/{ROOM}/channel/channel-other"),
        ("DELETE", f"/api/room/{ROOM}/channel/channel-other"),
        ("PUT", f"/api/room/{ROOM}/channel/channel-default/topic/topic/activation"),
        ("POST", f"/api/room/{ROOM}/channel/channel-default/member/member/interrupt"),
        ("PATCH", f"/api/room/{ROOM}/channel/channel-default/member/member/model"),
        ("GET", f"/api/room/{ROOM}/channel/channel-default/activity"),
        ("POST", f"/api/room/{ROOM}/channel/channel-default/message/updates"),
        ("DELETE", f"/api/room/{ROOM}/channel/channel-default/queue/message"),
        ("POST", "/api/member-role"),
        ("PUT", "/api/member-role/role/activation"),
    ]
    assert json.loads(calls[0].data or b"{}") == {
        "name": "Renamed",
        "workspacePath": "D:/workspace",
    }
    assert json.loads(calls[5].data or b"{}") == {"isActive": False}
    assert json.loads(calls[7].data or b"{}") == {
        "sessionId": "session",
        "model": "sub2api/gpt-6.1-terra",
    }
    assert json.loads(calls[9].data or b"{}") == {
        "messageIds": ["message"],
        "retainedIds": ["retained"],
        "topicId": "topic",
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
    result = client.image_upload(ROOM, str(image))

    assert result.data == {"id": "image"}
    request = calls[0]
    assert request.get_method() == "POST"
    assert urlsplit(request.full_url).path == f"/api/room/{ROOM}/channel/channel-default/image"
    assert request.headers["Content-type"].startswith("multipart/form-data; boundary=")
    assert request.data and b'name="file"' in request.data
    assert b'filename="screen shot.png"' in request.data
    assert b"Content-Type: image/png" in request.data
    boundary = request.headers["Content-type"].split("boundary=", 1)[1]
    assert request.data.endswith(f"--{boundary}--\r\n".encode())
