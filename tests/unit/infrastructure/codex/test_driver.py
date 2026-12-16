import json
from pathlib import Path
from unittest.mock import MagicMock, Mock, call

import pytest
from pytest import MonkeyPatch

from conflua.application.dto.delivery import InputPage, ReceivedInput
from conflua.application.dto.members import ClosedSession, SessionInfo
from conflua.application.errors.delivery import InputHistoryUnavailableError
from conflua.application.errors.members import (
    CodexUnavailableError,
    SessionCloseRejectedError,
    SessionCloseUnknownError,
    SessionCreationRejectedError,
    SessionCreationUnknownError,
    SessionNotFoundError,
    SessionRenameRejectedError,
)
from conflua.domain.rooms.errors import RoomInputError
from conflua.infrastructure.codex.driver import CodexDriver
from conflua.infrastructure.codex.errors import RpcDisconnectedError, RpcRejectedError
from conflua.infrastructure.codex.rpc import ProxyRpc, _launch_command, write_codex_config


@pytest.mark.parametrize("suffix", [".cmd", ".ps1"])
@pytest.mark.parametrize("local_node", [True, False])
def test_npm_codex_uses_node_without_shell_and_preserves_arguments(
    tmp_path: Path, monkeypatch: MonkeyPatch, suffix: str, local_node: bool
) -> None:
    prefix = tmp_path / "Node installation & spaces"
    entry = prefix / "node_modules" / "@openai" / "codex" / "bin" / "codex.js"
    entry.parent.mkdir(parents=True)
    entry.touch()
    shim = prefix / ("codex" + suffix)
    shim.write_text("must never be interpreted as a shell script", encoding="utf-8")
    node = prefix / "node.exe" if local_node else tmp_path / "Node runtime" / "node.exe"
    node.parent.mkdir(parents=True, exist_ok=True)
    node.touch()
    paths = {"codex": str(shim), "node": str(node)}
    monkeypatch.setattr("conflua.infrastructure.codex.rpc.shutil.which", paths.get)
    command = ["codex", "app-server", "proxy", "argument with spaces", "&literal"]
    assert _launch_command(command) == [str(node), str(entry), *command[1:]]
    assert command[0] == "codex"


@pytest.mark.parametrize(
    "command",
    [["codex.exe", "app-server", "proxy"], ["node.exe", "Codex entry.js", "app-server", "proxy"]],
)
def test_native_and_explicit_node_commands_keep_their_arguments(
    tmp_path: Path, monkeypatch: MonkeyPatch, command: list[str]
) -> None:
    executable = tmp_path / command[0]
    monkeypatch.setattr("conflua.infrastructure.codex.rpc.shutil.which", lambda _: str(executable))
    assert _launch_command(command) == [str(executable), *command[1:]]


def test_relative_native_path_keeps_its_directory_prefix(monkeypatch: MonkeyPatch) -> None:
    monkeypatch.setattr("conflua.infrastructure.codex.rpc.shutil.which", lambda _: None)
    command = ["./codex", "app-server", "proxy"]
    assert _launch_command(command) == command


@pytest.mark.parametrize("missing", ["entry", "node"])
def test_incomplete_npm_install_fails_without_another_codex_fallback(
    tmp_path: Path, monkeypatch: MonkeyPatch, missing: str
) -> None:
    shim = tmp_path / "codex.cmd"
    if missing == "node":
        entry = tmp_path / "node_modules" / "@openai" / "codex" / "bin" / "codex.js"
        entry.parent.mkdir(parents=True)
        entry.touch()
    paths = {"codex": str(shim)}
    monkeypatch.setattr("conflua.infrastructure.codex.rpc.shutil.which", paths.get)
    with pytest.raises(FileNotFoundError, match="entry point"):
        _launch_command(["codex", "app-server", "proxy"])


def test_arbitrary_shell_wrapper_is_not_executed(monkeypatch: MonkeyPatch) -> None:
    monkeypatch.setattr("conflua.infrastructure.codex.rpc.shutil.which", lambda _: "custom.cmd")
    with pytest.raises(OSError, match="official npm Codex shim"):
        _launch_command(["codex", "app-server", "proxy"])


@pytest.mark.parametrize("status", ["ok", "overridden"])
def test_write_codex_config_performs_handshake_and_checks_status(
    monkeypatch: MonkeyPatch, status: str
) -> None:
    rpc = MagicMock()
    rpc.__enter__.return_value = rpc
    rpc.__exit__.return_value = None
    rpc.call.side_effect = [{}, {"status": status}]
    client_cls = Mock(return_value=rpc)
    monkeypatch.setattr("conflua.infrastructure.codex.rpc.AcpRpcClient", client_cls)
    monkeypatch.setattr(
        "conflua.infrastructure.codex.rpc.resolve_codex_command", lambda command: list(command)
    )

    if status == "ok":
        write_codex_config("codex", "plugins.conflua@conflua-local.enabled", False, timeout=5.0)
        rpc.notify.assert_called_once_with("initialized", {})
        assert rpc.call.call_args_list[1] == call(
            "config/batchWrite",
            {
                "edits": [
                    {
                        "keyPath": "plugins.conflua@conflua-local.enabled",
                        "value": False,
                        "mergeStrategy": "replace",
                    }
                ]
            },
            timeout=5.0,
        )
    else:
        with pytest.raises(RuntimeError, match="overridden"):
            write_codex_config("codex", "plugins.conflua@conflua-local.enabled", False)


@pytest.mark.parametrize(
    ("name", "preview", "expected"),
    [
        ("会话名称", "首条消息", "会话名称"),
        (None, "  首条消息\n的预览  ", "首条消息"),
        ("  ", "首条消息", "首条消息"),
        ("", "", "未命名会话"),
        (None, None, "未命名会话"),
        (
            None,
            "联系\t前端\n\nchannelId:ch messageSeq:2 sender:甲（a） recipient:乙（b）",
            "联系 前端",
        ),
        (None, "channelId:ch messageSeq:2 sender:甲（a） recipient:乙（b）", "未命名会话"),
        (
            None,
            "channelId: ch\r\nmessageSeq: 2\r\nsender: 甲甲（a）\r\nrecipient: 乙（b）\r\n"
            "referMessageSeq: 1\r\n\r\n旧投递正文\r\n第二行",
            "旧投递正文",
        ),
        (None, "🧪" * 41, "🧪" * 40 + "…"),
        ("  " + "长" * 61 + "  ", "预览", "长" * 61),
        (None, "channelId: 示例\n正文继续", "channelId: 示例"),
    ],
)
def test_session_display_name_uses_preview_before_an_unnamed_label(
    name: str | None, preview: str | None, expected: str
) -> None:
    info = CodexDriver(["unused"], 1)._session(
        {
            "id": "original-id",
            "modelProvider": "test-provider",
            "status": {"type": "idle"},
            "name": name,
            "preview": preview,
        }
    )
    assert info.name == expected
    assert info.id == "original-id"
    assert info.can_rename


def test_rpc_rejection_retains_code_and_data_for_safe_fallback_classification() -> None:
    socket = Mock()
    socket.recv.return_value = json.dumps(
        {"id": 1, "error": {"code": -32600, "message": "Invalid turn", "data": {"reason": "ended"}}}
    )
    rpc = ProxyRpc(["unused"], 1)
    rpc.ws = socket
    with pytest.raises(RpcRejectedError) as raised:
        rpc.call("turn/steer", {})
    assert raised.value.code == -32600
    assert raised.value.data == {"reason": "ended"}


@pytest.mark.parametrize(
    "error", ["invalid", {"message": "Missing code"}, {"code": True, "message": "Bad code"}]
)
def test_malformed_rpc_error_is_uncertain_instead_of_an_explicit_rejection(error: object) -> None:
    socket = Mock()
    socket.recv.return_value = json.dumps({"id": 1, "error": error})
    rpc = ProxyRpc(["unused"], 1)
    rpc.ws = socket
    with pytest.raises(RpcDisconnectedError):
        rpc.call("turn/steer", {})


@pytest.fixture
def history_rpc(monkeypatch: MonkeyPatch) -> Mock:
    rpc = MagicMock(spec=ProxyRpc)
    rpc.__enter__.return_value = rpc
    monkeypatch.setattr("conflua.infrastructure.codex.driver.ProxyRpc", lambda *_: rpc)
    return rpc


@pytest.mark.parametrize("working_path", [None, "D:/Work/project"])
def test_session_discovery_keeps_directory_filter_across_pages_and_loaded_refresh(
    history_rpc: Mock, working_path: str | None
) -> None:
    active = {
        "id": "active",
        "modelProvider": "codex",
        "name": "Active",
        "status": {"type": "idle"},
    }
    archived = {**active, "id": "archived"}
    other = {**active, "id": "other"}
    history_rpc.call.side_effect = [
        {"data": [active], "nextCursor": "active-page"},
        {"data": [{**active, "id": "not-loaded"}]},
        {"data": [], "nextCursor": "archived-page"},
        {"data": [archived]},
        {"data": ["active", "other"], "nextCursor": "loaded-page"},
        {"data": ["archived"]},
        {
            "thread": {
                **active,
                "name": "Refreshed",
                "cwd": "D:/Work/project",
                "status": {"type": "active"},
            }
        },
        {"thread": {**archived, "cwd": "D:/Work/project"}},
        {"thread": {**other, "cwd": "D:/Work/other"}},
    ]

    sessions = CodexDriver(["unused"], 1).list_sessions(working_path)

    expected = {
        "active": ("active", False),
        "not-loaded": ("unavailable", False),
        "archived": ("idle", True),
    }
    if working_path is None:
        expected["other"] = ("idle", False)
    assert {info.id: (info.status, info.archived) for info in sessions} == expected
    assert sessions[0].name == "Refreshed"
    list_requests = [
        request.args[1]
        for request in history_rpc.call.call_args_list
        if request.args[0] == "thread/list"
    ]
    assert [(params["archived"], params["cursor"], params["cwd"]) for params in list_requests] == [
        (False, None, working_path),
        (False, "active-page", working_path),
        (True, None, working_path),
        (True, "archived-page", working_path),
    ]
    read_ids = [
        request.args[1]["threadId"]
        for request in history_rpc.call.call_args_list
        if request.args[0] == "thread/read"
    ]
    expected_read_ids = ["active", "archived", "other"]
    assert read_ids == expected_read_ids


def test_directory_query_includes_loaded_session_without_history(
    history_rpc: Mock,
) -> None:
    new_session = {
        "id": "new-session",
        "modelProvider": "codex",
        "name": "未命名会话",
        "cwd": "D:/Work/empty",
        "status": {"type": "idle"},
    }
    history_rpc.call.side_effect = [
        {"data": []},
        {"data": []},
        {"data": ["new-session"]},
        {"thread": new_session},
    ]
    sessions = CodexDriver(["unused"], 1).list_sessions("D:/Work/empty")
    assert [(item.id, item.name, item.status, item.cwd) for item in sessions] == [
        ("new-session", "未命名会话", "idle", "D:/Work/empty")
    ]
    assert [request.args[0] for request in history_rpc.call.call_args_list] == [
        "thread/list",
        "thread/list",
        "thread/loaded/list",
        "thread/read",
    ]


def test_create_session_passes_the_complete_model_and_confirms_thread_metadata(
    history_rpc: Mock,
) -> None:
    thread_id = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bb"
    history_rpc.call.return_value = {
        "thread": {
            "id": thread_id,
            "modelProvider": "sub2api",
            "model": "gpt-6.1-terra",
            "cwd": "D:/Work/project",
            "status": {"type": "idle"},
        }
    }

    session = CodexDriver(["unused"], 1).create_session("D:/Work/project", "sub2api/gpt-6.1-terra")

    assert session.id == thread_id
    assert session.provider == "sub2api"
    assert session.model == "gpt-6.1-terra"
    history_rpc.call.assert_called_once_with(
        "thread/start",
        {
            "cwd": "D:/Work/project",
            "model": "sub2api/gpt-6.1-terra",
            "approvalPolicy": "never",
            "sandbox": "danger-full-access",
        },
    )


def test_create_session_passes_reasoning_effort_config_and_confirms_effort(
    history_rpc: Mock,
) -> None:
    thread_id = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bc"
    history_rpc.call.return_value = {
        "reasoningEffort": "high",
        "thread": {
            "id": thread_id,
            "modelProvider": "openai",
            "model": "gpt-6.2-sol",
            "reasoningEffort": "high",
            "cwd": "D:/Work/project",
            "status": {"type": "idle"},
        },
    }

    session = CodexDriver(["unused"], 1).create_session(
        "D:/Work/project", "gpt-6.2-sol", reasoning_effort="high"
    )

    assert session.id == thread_id
    assert session.reasoning_effort == "high"
    history_rpc.call.assert_called_once_with(
        "thread/start",
        {
            "cwd": "D:/Work/project",
            "model": "gpt-6.2-sol",
            "approvalPolicy": "never",
            "sandbox": "danger-full-access",
            "config": {"model_reasoning_effort": "high"},
        },
    )


def test_create_session_does_not_retry_explicit_rejection(history_rpc: Mock) -> None:
    history_rpc.call.side_effect = RpcRejectedError("model unavailable", -32602)

    with pytest.raises(SessionCreationRejectedError) as caught:
        CodexDriver(["unused"], 1).create_session("D:/Work/project", "missing/model")

    assert caught.value.code == "session_create_rejected"
    history_rpc.call.assert_called_once()


def test_create_session_marks_connection_loss_as_unknown(history_rpc: Mock) -> None:
    history_rpc.call.side_effect = TimeoutError("private")

    with pytest.raises(SessionCreationUnknownError) as caught:
        CodexDriver(["unused"], 1).create_session("D:/Work/project", "provider/model")

    assert caught.value.code == "session_create_unknown"
    history_rpc.call.assert_called_once()


def test_connected_sessions_only_reads_requested_loaded_ids(history_rpc: Mock) -> None:
    history_rpc.call.side_effect = [
        {"data": ["other", "bound"], "nextCursor": "more"},
        {"data": ["another"]},
        {"thread": {"id": "bound", "modelProvider": "codex", "status": {"type": "idle"}}},
    ]
    result = CodexDriver(["unused"], 1).connected_sessions(frozenset({"bound", "offline"}))
    assert [info.id for info in result] == ["bound"]
    assert [request.args[0] for request in history_rpc.call.call_args_list] == [
        "thread/loaded/list",
        "thread/loaded/list",
        "thread/read",
    ]
    assert history_rpc.call.call_args.args[1]["threadId"] == "bound"


def test_inspect_checks_archive_index_without_resuming(history_rpc: Mock) -> None:
    thread = {
        "id": "saved-session",
        "modelProvider": "codex",
        "cwd": "D:/Work/project",
        "status": {"type": "notLoaded"},
    }
    history_rpc.call.side_effect = [
        {"thread": thread},
        {"data": [], "nextCursor": "next"},
        {"data": [thread]},
    ]
    session = CodexDriver(["unused"], 1).inspect("saved-session", check_archived=True)
    assert session.archived and session.status == "unavailable"
    requests = [request.args for request in history_rpc.call.call_args_list]
    assert [method for method, _params in requests] == ["thread/read", "thread/list", "thread/list"]
    assert requests[1][1]["archived"] is True
    assert requests[2][1]["cursor"] == "next"


def test_connected_sessions_stops_when_all_requested_ids_are_found(history_rpc: Mock) -> None:
    history_rpc.call.side_effect = [
        {"data": ["bound"], "nextCursor": "unneeded"},
        {"thread": {"id": "bound", "modelProvider": "codex", "status": {"type": "idle"}}},
    ]
    assert len(CodexDriver(["unused"], 1).connected_sessions(frozenset({"bound"}))) == 1
    assert history_rpc.call.call_count == 2


def test_input_history_only_returns_correlatable_user_messages(history_rpc: Mock) -> None:
    history_rpc.call.return_value = {
        "data": [
            {"turnId": "turn", "item": {"type": "userMessage", "clientId": "client", "id": "item"}},
            {"turnId": "turn", "item": {"type": "userMessage", "id": "unrelated"}},
            {"turnId": "turn", "item": {"type": "agentMessage", "id": "reply"}},
        ],
        "nextCursor": "older",
    }
    page = CodexDriver(["unused"], 1).read_input_page("original")
    assert page == InputPage((ReceivedInput("client", "item", "turn"),), "items:older")
    history_rpc.call.assert_called_once_with(
        "thread/items/list",
        {"threadId": "original", "cursor": None, "limit": 100, "sortDirection": "desc"},
    )


def test_queue_page_preserves_exact_identity_and_excludes_input_content(history_rpc: Mock) -> None:
    history_rpc.call.return_value = {
        "data": [{"id": "queued", "clientUserMessageId": "client", "input": [{"type": "text"}]}],
        "nextCursor": "older",
    }
    page = CodexDriver(["unused"], 1).read_queue_page("original", "previous")
    assert page.next_cursor == "older" and len(page.inputs) == 1
    assert page.inputs[0].client_message_id == "client"
    assert page.inputs[0].receipt.metadata == {"id": "queued", "clientUserMessageId": "client"}
    history_rpc.call.assert_called_once_with(
        "thread/queue/list", {"threadId": "original", "cursor": "previous", "limit": 100}
    )


def test_queue_listing_keeps_all_pages_and_only_metadata(history_rpc: Mock) -> None:
    history_rpc.call.side_effect = [
        {"data": [{"id": "native", "input": [{"text": "not exposed"}]}], "nextCursor": "next"},
        {"data": [{"id": "linked", "clientUserMessageId": "client"}]},
    ]
    entries = CodexDriver(["unused"], 1).list_queue_entries("original")
    assert [(entry.id, entry.client_message_id) for entry in entries] == [
        ("native", None),
        ("linked", "client"),
    ]
    assert history_rpc.call.call_args_list == [
        call("thread/queue/list", {"threadId": "original", "cursor": None, "limit": 100}),
        call("thread/queue/list", {"threadId": "original", "cursor": "next", "limit": 100}),
    ]


@pytest.mark.parametrize("row", [{"id": ""}, {"id": "q", "clientUserMessageId": 123}])
def test_malformed_queue_evidence_cannot_confirm_original_input(
    history_rpc: Mock, row: object
) -> None:
    history_rpc.call.return_value = {"data": [row]}
    with pytest.raises(RpcDisconnectedError):
        CodexDriver(["unused"], 1).read_queue_page("original")


def test_unsupported_items_history_falls_back_to_full_turn_pages(history_rpc: Mock) -> None:
    history_rpc.call.side_effect = [
        RpcRejectedError("thread/items/list is not supported yet", -32601),
        {
            "data": [
                {
                    "id": "turn",
                    "items": [
                        {"type": "userMessage", "clientId": "client", "id": "item"},
                        {"type": "userMessage", "id": "unrelated"},
                        {"type": "agentMessage", "id": "reply"},
                    ],
                }
            ],
            "nextCursor": "older",
        },
    ]
    page = CodexDriver(["unused"], 1).read_input_page("original", "items:previous")
    assert page == InputPage((ReceivedInput("client", "item", "turn"),), "turns:older")
    history_rpc.call.assert_has_calls(
        [
            call(
                "thread/items/list",
                {
                    "threadId": "original",
                    "cursor": "previous",
                    "limit": 100,
                    "sortDirection": "desc",
                },
            ),
            call(
                "thread/turns/list",
                {
                    "threadId": "original",
                    "cursor": None,
                    "limit": 100,
                    "sortDirection": "desc",
                    "itemsView": "full",
                },
            ),
        ]
    )


@pytest.mark.parametrize("source", ["items", "turns"])
def test_input_history_cursor_continues_with_its_original_method(
    history_rpc: Mock, source: str
) -> None:
    history_rpc.call.return_value = {"data": [], "nextCursor": None}
    assert CodexDriver(["unused"], 1).read_input_page("original", f"{source}:older") == InputPage(
        (), None
    )
    params = {"threadId": "original", "cursor": "older", "limit": 100, "sortDirection": "desc"}
    history_rpc.call.assert_called_once_with(
        f"thread/{source}/list", {**params, "itemsView": "full"} if source == "turns" else params
    )


@pytest.mark.parametrize(
    "error",
    [
        TimeoutError("Lost response"),
        RpcDisconnectedError("Disconnected"),
        RpcRejectedError("Invalid request", -32600),
        RpcRejectedError("Invalid parameters", -32602),
        RpcRejectedError("Internal error", -32603),
        RpcRejectedError("thread not loaded: another", -32600),
    ],
)
def test_other_history_failures_are_not_hidden_or_read_using_another_method(
    history_rpc: Mock, error: Exception
) -> None:
    history_rpc.call.side_effect = error
    with pytest.raises(type(error)) as raised:
        CodexDriver(["unused"], 1).read_input_page("original")
    assert raised.value is error
    history_rpc.call.assert_called_once()


@pytest.mark.parametrize(
    "error",
    [
        RpcRejectedError("thread/turns/list is not supported yet", -32601),
        RpcRejectedError("thread not loaded: original", -32600),
    ],
)
def test_unavailable_input_history_has_a_typed_outcome(
    history_rpc: Mock, error: RpcRejectedError
) -> None:
    history_rpc.call.side_effect = [RpcRejectedError("Not supported yet", -32601), error]
    with pytest.raises(InputHistoryUnavailableError):
        CodexDriver(["unused"], 1).read_input_page("original")
    assert [entry.args[0] for entry in history_rpc.call.call_args_list] == [
        "thread/items/list",
        "thread/turns/list",
    ]


@pytest.mark.parametrize("source", ["items", "turns"])
@pytest.mark.parametrize("failure", ["page", "row", "identity", "cursor"])
def test_invalid_history_is_not_accepted_as_receipt_evidence(
    history_rpc: Mock, source: str, failure: str
) -> None:
    item = {"type": "userMessage", "clientId": "client", "id": "item"}
    row: object = (
        {"turnId": "turn", "item": item} if source == "items" else {"id": "turn", "items": [item]}
    )
    if failure == "identity":
        item.pop("id")
    if failure == "row":
        row = {"turnId": "turn", "item": None} if source == "items" else {"id": "turn"}
    history_rpc.call.return_value = {
        "data": None if failure == "page" else [row],
        "nextCursor": "" if failure == "cursor" else None,
    }
    with pytest.raises(RpcDisconnectedError):
        CodexDriver(["unused"], 1).read_input_page("original", f"{source}:older")


@pytest.mark.parametrize("cursor", ["untagged", "unknown:older", "turns:"])
def test_invalid_history_cursor_is_never_forwarded(history_rpc: Mock, cursor: str) -> None:
    with pytest.raises(RpcDisconnectedError, match="cursor"):
        CodexDriver(["unused"], 1).read_input_page("original", cursor)
    history_rpc.call.assert_not_called()


def test_rename_session_confirms_latest_name_using_shared_rpc(history_rpc: Mock) -> None:
    history_rpc.call.side_effect = [
        {"data": []},
        {},
        {
            "thread": {
                "id": "live",
                "modelProvider": "codex",
                "status": {"type": "idle"},
                "name": "新名称",
            }
        },
    ]

    info = CodexDriver(["unused"], 1).rename_session("live", "  新名称  ")

    assert info.name == "新名称" and info.can_rename
    assert history_rpc.call.call_args_list[0].args[1]["archived"] is True
    assert history_rpc.call.call_args_list[1:] == [
        call("thread/name/set", {"threadId": "live", "name": "新名称"}),
        call("thread/read", {"threadId": "live", "includeTurns": False}),
    ]


def test_invalid_rename_does_not_contact_daemon(history_rpc: Mock) -> None:
    driver = CodexDriver(["unused"], 1, session_name_max_length=3)
    with pytest.raises(RoomInputError) as caught:
        driver.rename_session("live", "🧪" * 4)
    assert caught.value.code == "session_name_too_long"
    history_rpc.call.assert_not_called()


@pytest.mark.parametrize(
    ("error", "expected"),
    [
        (RpcRejectedError("no rollout found for thread id missing", -32600), SessionNotFoundError),
        (RpcRejectedError("Method not found", -32601), SessionRenameRejectedError),
        (RpcDisconnectedError("closed"), CodexUnavailableError),
    ],
)
def test_rename_session_reports_rpc_failures(
    history_rpc: Mock, error: Exception, expected: type[Exception]
) -> None:
    history_rpc.call.side_effect = [{"data": []}, error]
    with pytest.raises(expected):
        CodexDriver(["unused"], 1).rename_session("live", "New name")
    assert history_rpc.call.call_count == 2


def test_rename_session_rejects_archived_session_before_mutation(history_rpc: Mock) -> None:
    history_rpc.call.return_value = {
        "data": [{"id": "archived", "modelProvider": "codex", "status": {"type": "notLoaded"}}]
    }

    with pytest.raises(SessionRenameRejectedError, match="已归档"):
        CodexDriver(["unused"], 1).rename_session("archived", "New name")

    assert [request.args[0] for request in history_rpc.call.call_args_list] == ["thread/list"]


def test_close_session_classifies_missing_session_after_archive_rejection(
    history_rpc: Mock,
) -> None:
    history_rpc.call.side_effect = [
        RpcRejectedError("no rollout found for thread id missing-id", -32600),
        {"data": [], "nextCursor": None},
        {"data": [], "nextCursor": None},
        {"data": [], "nextCursor": None},
    ]

    with pytest.raises(SessionCloseRejectedError) as caught:
        CodexDriver(["unused"], 1).close_session("missing-id")

    assert caught.value.code == "session_not_found"


def test_close_session_treats_already_archived_unloaded_session_as_closed(
    history_rpc: Mock,
) -> None:
    history_rpc.call.side_effect = [
        RpcRejectedError("already archived", -32600),
        {"data": [], "nextCursor": None},
        {"data": [], "nextCursor": None},
        {
            "data": [
                {
                    "id": "archived-id",
                    "modelProvider": "codex",
                    "status": {"type": "notLoaded"},
                }
            ],
            "nextCursor": None,
        },
    ]

    assert CodexDriver(["unused"], 1).close_session("archived-id") == ClosedSession(
        session_id="archived-id", status="closed"
    )


def test_close_session_rejects_when_session_is_still_loaded(
    history_rpc: Mock, caplog: pytest.LogCaptureFixture
) -> None:
    history_rpc.call.side_effect = [
        RpcRejectedError("cannot archive", -32600),
        {"data": ["live-id"], "nextCursor": None},
        {"data": [], "nextCursor": None},
        {"data": [], "nextCursor": None},
    ]

    with caplog.at_level("WARNING"), pytest.raises(SessionCloseRejectedError) as caught:
        CodexDriver(["unused"], 1).close_session("live-id")

    assert caught.value.code == "session_close_rejected"
    assert [request.args[0] for request in history_rpc.call.call_args_list] == [
        "thread/archive",
        "thread/loaded/list",
    ]
    assert any(
        "Codex rejected thread/archive" in record.getMessage()
        and "cannot archive" in record.getMessage()
        for record in caplog.records
    )


def test_close_session_confirm_short_circuits_when_thread_remains_loaded(
    history_rpc: Mock,
) -> None:
    history_rpc.call.side_effect = [
        {},
        {"data": ["still-loaded"], "nextCursor": None},
    ]

    with pytest.raises(SessionCloseUnknownError) as caught:
        CodexDriver(["unused"], 1).close_session("still-loaded")

    assert caught.value.code == "session_close_unconfirmed"
    assert [request.args[0] for request in history_rpc.call.call_args_list] == [
        "thread/archive",
        "thread/loaded/list",
    ]


def test_close_session_classifies_loaded_unpersisted_session_without_rollout_as_not_found(
    history_rpc: Mock, caplog: pytest.LogCaptureFixture
) -> None:
    history_rpc.call.side_effect = [
        RpcRejectedError("no rollout found for thread id empty-live-id", -32600),
        {"data": ["empty-live-id"], "nextCursor": None},
        {"data": [], "nextCursor": None},
        {"data": [], "nextCursor": None},
    ]

    with caplog.at_level("WARNING"), pytest.raises(SessionCloseRejectedError) as caught:
        CodexDriver(["unused"], 1).close_session("empty-live-id")

    assert caught.value.code == "session_not_found"
    assert any("no rollout found" in record.getMessage() for record in caplog.records)


def test_inspect_sessions_batches_over_one_proxy_and_handles_per_session_or_transport_errors(
    history_rpc: Mock, monkeypatch: MonkeyPatch
) -> None:
    created = 0

    def open_proxy(*_args: object) -> Mock:
        nonlocal created
        created += 1
        return history_rpc

    monkeypatch.setattr("conflua.infrastructure.codex.driver.ProxyRpc", open_proxy)
    history_rpc.call.side_effect = [
        {"thread": {"id": "s1", "modelProvider": "codex", "status": {"type": "idle"}}},
        RpcRejectedError("thread not loaded: s2", -32600),
        RpcRejectedError("invalid params", -32602),
        TimeoutError("socket stalled"),
    ]

    outcomes = CodexDriver(["unused"], 1).inspect_sessions(["s1", "s2", "s3", "s4", "s5", "s1"])

    assert created == 1
    assert isinstance(outcomes["s1"], SessionInfo) and outcomes["s1"].status == "idle"
    assert isinstance(outcomes["s2"], SessionNotFoundError)
    assert isinstance(outcomes["s3"], RpcRejectedError)
    assert isinstance(outcomes["s4"], TimeoutError)
    assert outcomes["s5"] is outcomes["s4"]
    assert history_rpc.call.call_count == 4


def test_inspect_maps_thread_not_loaded_to_session_not_found(
    history_rpc: Mock, monkeypatch: MonkeyPatch
) -> None:
    monkeypatch.setattr("conflua.infrastructure.codex.driver.ProxyRpc", lambda *_args: history_rpc)
    driver = CodexDriver(["unused"], 1)

    history_rpc.call.side_effect = RpcRejectedError("thread not loaded: s1", -32600)
    with pytest.raises(SessionNotFoundError):
        driver.inspect("s1")

    other_error = RpcRejectedError("thread not loaded: other", -32600)
    history_rpc.call.side_effect = other_error
    with pytest.raises(RpcRejectedError) as caught:
        driver.inspect("s1")
    assert caught.value is other_error


def test_inspect_sessions_skips_rpc_when_empty_or_cancelled(monkeypatch: MonkeyPatch) -> None:
    proxy_factory = Mock()
    monkeypatch.setattr("conflua.infrastructure.codex.driver.ProxyRpc", proxy_factory)
    driver = CodexDriver(["unused"], 1)

    assert driver.inspect_sessions([]) == {}
    assert driver.inspect_sessions(["s1"], cancelled=lambda: True) == {}
    proxy_factory.assert_not_called()
