from __future__ import annotations

from collections.abc import Callable
from contextlib import AbstractContextManager
from dataclasses import replace
from typing import Any, cast

from websockets.exceptions import ConnectionClosed

from conflua.application.dto.capabilities import McpCatalog
from conflua.application.dto.delivery import (
    InputPage,
    QueuedInput,
    QueueEntry,
    QueueHead,
    QueuePage,
    QueueReceipt,
    QueueRequest,
    ReceivedInput,
    SteerReceipt,
)
from conflua.application.dto.members import SessionInfo
from conflua.application.errors.delivery import (
    ActivationRejectedError,
    InputHistoryUnavailableError,
    QueueRejectedError,
    SubmissionDeferredError,
    SubmissionRejectedError,
    SubmissionUnknownError,
    TargetSessionUnavailableError,
)
from conflua.domain.rooms.models import SubmissionMethod
from conflua.infrastructure.codex.catalog import decode_skills, server_option
from conflua.infrastructure.codex.errors import (
    ProxyConfigurationError,
    RpcDisconnectedError,
    RpcRejectedError,
)
from conflua.infrastructure.codex.models import McpPage, SkillBinding, SkillDiscovery
from conflua.infrastructure.codex.parsing import (
    active_turn,
    is_thread_not_loaded_error,
    read_thread_summary,
)
from conflua.infrastructure.codex.rpc import CodexRpc

RpcOpener = Callable[..., AbstractContextManager[CodexRpc]]
EnsureSubscribedFn = Callable[[CodexRpc, str, SessionInfo, bool], SessionInfo]
TargetSessionFn = Callable[[CodexRpc, str], SessionInfo]


def discover_skills(
    open_rpc: RpcOpener, workspace_path: str, *, force_reload: bool = False
) -> SkillDiscovery:
    with open_rpc() as rpc:
        return _discover_skills_on_rpc(rpc, workspace_path, force_reload=force_reload)


def _discover_skills_on_rpc(
    rpc: CodexRpc, workspace_path: str, *, force_reload: bool = False
) -> SkillDiscovery:
    payload = rpc.call("skills/list", {"cwds": [workspace_path], "forceReload": force_reload})
    return decode_skills(payload, workspace_path)


def resolve_skill(open_rpc: RpcOpener, workspace_path: str, skill_id: str) -> SkillBinding:
    discovery = discover_skills(open_rpc, workspace_path, force_reload=True)
    for binding in discovery.bindings:
        if binding.option.id == skill_id and binding.option.enabled:
            return binding
    raise RpcDisconnectedError("Selected skill is unavailable")


def list_mcp_servers(open_rpc: RpcOpener, thread_id: str) -> McpCatalog:
    with open_rpc() as rpc:
        return mcp_catalog(rpc, thread_id)


def mcp_catalog(
    rpc: CodexRpc,
    thread_id: str,
    required_ids: frozenset[str] = frozenset(),
    server_name: str | None = None,
) -> McpCatalog:
    servers = []
    cursor: str | None = None
    seen_cursors: set[str] = set()
    seen_servers: set[str] = set()
    while True:
        page = McpPage.model_validate(
            rpc.call(
                "mcpServerStatus/list",
                {
                    "threadId": thread_id,
                    "cursor": cursor,
                    "limit": 100,
                    "detail": "toolsAndAuthOnly",
                    "serverName": server_name,
                },
            )
        )
        for server in page.data:
            if server_name is not None and server.name != server_name:
                raise RpcDisconnectedError("MCP server does not match the requested name")
            if server.name in seen_servers:
                raise RpcDisconnectedError("Duplicate MCP server identity")
            seen_servers.add(server.name)
            option = server_option(server)
            if option.id in required_ids and not option.available:
                if (
                    server.runtime_status in {"disabled", "authenticationRequired"}
                    or server.auth_status == "notLoggedIn"
                ):
                    raise QueueRejectedError("选中的 MCP 服务器已禁用或需要认证")
                raise SubmissionDeferredError("选中的 MCP 服务器暂时未就绪，稍后重试")
            servers.append(option)
        cursor = page.next_cursor
        if cursor is None:
            return McpCatalog(servers=servers)
        if not cursor or cursor in seen_cursors:
            raise RpcDisconnectedError("Invalid MCP pagination cursor")
        seen_cursors.add(cursor)


def target_session(
    rpc: CodexRpc,
    thread_id: str,
    *,
    max_name_length: int,
    ensure_subscribed: EnsureSubscribedFn,
) -> SessionInfo:
    session = read_thread_summary(rpc, thread_id, max_name_length=max_name_length)
    if session.id != thread_id:
        raise QueueRejectedError("目标 Codex 会话标识与绑定不符")
    session = ensure_subscribed(rpc, thread_id, session, True)
    if not session.usable:
        raise TargetSessionUnavailableError("目标 Codex 会话暂时未接入或状态异常，稍后重试")
    return session


def queue_inputs(
    rpc: CodexRpc,
    thread_id: str,
    request: QueueRequest,
    *,
    resolve_target_session: TargetSessionFn,
) -> list[dict[str, Any]]:
    resolve_target_session(rpc, thread_id)
    discovery = _discover_skills_on_rpc(rpc, request.workspace_path, force_reload=True)
    required = [
        binding
        for binding in discovery.bindings
        if binding.native_name == "conflua:conflua"
        and binding.option.plugin_id == "conflua@conflua-local"
        and binding.option.enabled
    ]
    if len(required) != 1:
        raise QueueRejectedError(
            "Conflua skill unavailable; restart Conflua to sync the Codex plugin"
        )
    required_skill = required[0]
    seen = {("skill", required_skill.option.id)}
    skill_names: dict[str, str] = {required_skill.option.id: required_skill.native_name}
    skills = {binding.option.id: binding for binding in discovery.bindings}
    mcp_references = {ref.name: ref for ref in request.capabilities if ref.type == "mcp_server"}
    servers = {
        server.id: server
        for name, reference in mcp_references.items()
        for server in mcp_catalog(
            rpc, thread_id, frozenset({reference.id}), server_name=name
        ).servers
    }
    capability_inputs: list[dict[str, Any]] = []
    for reference in request.capabilities:
        key = (reference.type, reference.id)
        if key in seen:
            continue
        seen.add(key)
        if reference.type == "skill":
            binding = skills.get(reference.id)
            if binding is None or not binding.option.enabled:
                raise QueueRejectedError("Selected skill is unavailable")
            skill_names[reference.id] = binding.native_name
            capability_inputs.append(
                {"type": "skill", "name": binding.native_name, "path": binding.native_path}
            )
        else:
            server = servers.get(reference.id)
            if server is None or not server.available:
                raise QueueRejectedError("Selected MCP server is unavailable in this session")
            capability_inputs.append(
                {"type": "mention", "name": server.name, "path": f"mcp://{server.name}"}
            )
    text = request.render_text(skill_prefix="$", skill_names=skill_names)
    return [
        {"type": "text", "text": text},
        {
            "type": "skill",
            "name": required_skill.native_name,
            "path": required_skill.native_path,
        },
        *capability_inputs,
    ]


def enqueue_inputs(
    rpc: CodexRpc, thread_id: str, client_message_id: str, inputs: list[dict[str, Any]]
) -> QueueReceipt:
    try:
        result = rpc.call(
            "thread/queue/add",
            {
                "threadId": thread_id,
                "clientUserMessageId": client_message_id,
                "input": inputs,
            },
        )
    except RpcRejectedError as exc:
        if exc.code not in {-32600, -32601, -32602}:
            raise SubmissionUnknownError("Queue acceptance is uncertain", "queue") from exc
        raise QueueRejectedError(str(exc)) from exc
    receipt = result.get("queuedSubmission")
    if (
        not isinstance(receipt, dict)
        or not isinstance(receipt.get("id"), str)
        or not receipt["id"]
        or receipt.get("clientUserMessageId") != client_message_id
    ):
        raise RpcDisconnectedError("Queue receipt does not match this submission")
    return QueueReceipt(
        receipt["id"], {key: value for key, value in receipt.items() if key != "input"}
    )


def enqueue_delivery(
    open_rpc: RpcOpener,
    thread_id: str,
    client_message_id: str,
    request: QueueRequest,
    *,
    resolve_target_session: TargetSessionFn,
) -> QueueReceipt:
    with open_rpc() as rpc:
        try:
            inputs = queue_inputs(
                rpc, thread_id, request, resolve_target_session=resolve_target_session
            )
        except Exception as exc:
            raise QueueRejectedError(
                "Capability validation failed before queue submission"
            ) from exc
        return enqueue_inputs(rpc, thread_id, client_message_id, inputs)


def _steer_fallback(
    rpc: CodexRpc,
    thread_id: str,
    expected_turn_id: str,
    *,
    resolve_target_session: TargetSessionFn,
) -> bool:
    try:
        session = resolve_target_session(rpc, thread_id)
        if session.status == "idle":
            return True
        turn_id = active_turn(rpc, thread_id)
        return turn_id is not None and turn_id != expected_turn_id
    except Exception:
        return False


def submit_delivery(
    open_rpc: RpcOpener,
    thread_id: str,
    client_message_id: str,
    request: QueueRequest,
    *,
    resolve_target_session: TargetSessionFn,
) -> QueueReceipt | SteerReceipt:
    method: SubmissionMethod | None = None
    try:
        with open_rpc() as rpc:
            inputs = queue_inputs(
                rpc, thread_id, request, resolve_target_session=resolve_target_session
            )
            session = resolve_target_session(rpc, thread_id)
            turn_id = active_turn(rpc, thread_id) if session.status == "active" else None
            note = None
            if turn_id is not None:
                method = "steer"
                try:
                    result = rpc.call(
                        "turn/steer",
                        {
                            "threadId": thread_id,
                            "expectedTurnId": turn_id,
                            "clientUserMessageId": client_message_id,
                            "input": inputs,
                        },
                    )
                except RpcRejectedError as exc:
                    if exc.code == -32601:
                        note = "当前输入通道不支持即时送达，已入队等待接收"
                    elif exc.code in {-32600, -32602}:
                        if not _steer_fallback(
                            rpc, thread_id, turn_id, resolve_target_session=resolve_target_session
                        ):
                            raise SubmissionRejectedError(
                                "Steer request was not accepted", method
                            ) from exc
                        note = "当前轮次已变化，已入队等待接收"
                    else:
                        raise SubmissionUnknownError("Steer result is uncertain", method) from exc
                else:
                    if result.get("turnId") != turn_id:
                        raise RpcDisconnectedError("Steer response does not match the active turn")
                    return SteerReceipt(turn_id)
            elif session.status == "active":
                note = "暂时无法定位当前轮次，已入队等待接收"
            method = "queue"
            return replace(enqueue_inputs(rpc, thread_id, client_message_id, inputs), note=note)
    except (SubmissionDeferredError, SubmissionRejectedError, SubmissionUnknownError):
        raise
    except TargetSessionUnavailableError as exc:
        if method is None:
            raise SubmissionDeferredError(str(exc)) from exc
        raise SubmissionUnknownError("Codex submission result is uncertain", method) from exc
    except QueueRejectedError as exc:
        raise SubmissionRejectedError(str(exc), method) from exc
    except (ProxyConfigurationError, FileNotFoundError, PermissionError) as exc:
        if method is None:
            raise SubmissionRejectedError("Codex 启动配置无效、文件缺失或没有执行权限") from exc
        raise SubmissionUnknownError("Codex submission result is uncertain", method) from exc
    except (ConnectionError, TimeoutError, RpcDisconnectedError, ConnectionClosed) as exc:
        if method is None:
            raise SubmissionDeferredError("提交前 Codex 通道暂时不可用，稍后重试") from exc
        raise SubmissionUnknownError("Codex submission result is uncertain", method) from exc
    except OSError as exc:
        if method is None:
            raise SubmissionRejectedError("Codex 启动或连接配置不可用，未提交输入") from exc
        raise SubmissionUnknownError("Codex submission result is uncertain", method) from exc
    except RpcRejectedError as exc:
        if method is None and (exc.code == -32603 or is_thread_not_loaded_error(exc, thread_id)):
            raise SubmissionDeferredError("提交前 Codex 服务暂时不可用，稍后重试") from exc
        if method is None:
            raise SubmissionRejectedError(str(exc)) from exc
        raise SubmissionUnknownError("Codex submission result is uncertain", method) from exc
    except Exception as exc:
        if method is None:
            raise SubmissionRejectedError("Validation failed before submission") from exc
        raise SubmissionUnknownError("Codex submission result is uncertain", method) from exc


def queue_page(
    rpc: CodexRpc, thread_id: str, cursor: str | None
) -> tuple[list[tuple[QueueEntry, dict[str, Any]]], str | None]:
    page = rpc.call("thread/queue/list", {"threadId": thread_id, "cursor": cursor, "limit": 100})
    data = page.get("data")
    if not isinstance(data, list):
        raise RpcDisconnectedError("Missing Codex queue page")
    rows = []
    for row in data:
        if not isinstance(row, dict) or not isinstance(row.get("id"), str) or not row["id"]:
            raise RpcDisconnectedError("Invalid Codex queued input")
        client_id = row.get("clientUserMessageId")
        if client_id is not None and (not isinstance(client_id, str) or not client_id):
            raise RpcDisconnectedError("Invalid Codex queued client identity")
        rows.append((QueueEntry(row["id"], client_id), row))
    next_cursor = page.get("nextCursor")
    if next_cursor is not None and (
        not isinstance(next_cursor, str) or not next_cursor or next_cursor == cursor
    ):
        raise RpcDisconnectedError("Invalid Codex queue pagination cursor")
    return rows, next_cursor


def read_queue_page(open_rpc: RpcOpener, thread_id: str, cursor: str | None = None) -> QueuePage:
    with open_rpc() as rpc:
        rows, next_cursor = queue_page(rpc, thread_id, cursor)
    inputs = []
    for entry, row in rows:
        if entry.client_message_id is not None:
            metadata = {key: value for key, value in row.items() if key != "input"}
            inputs.append(QueuedInput(entry.client_message_id, QueueReceipt(entry.id, metadata)))
    return QueuePage(tuple(inputs), next_cursor)


def list_queue_entries(open_rpc: RpcOpener, thread_id: str) -> list[QueueEntry]:
    entries: list[QueueEntry] = []
    cursor: str | None = None
    seen: set[str] = set()
    with open_rpc() as rpc:
        while True:
            rows, cursor = queue_page(rpc, thread_id, cursor)
            entries.extend(entry for entry, _row in rows)
            if cursor is None:
                return entries
            if cursor in seen:
                raise RpcDisconnectedError("Repeated Codex queue pagination cursor")
            seen.add(cursor)


def delete_queued_submission(
    open_rpc: RpcOpener, thread_id: str, queued_submission_id: str
) -> bool:
    with open_rpc() as rpc:
        try:
            result = rpc.call(
                "thread/queue/delete",
                {"threadId": thread_id, "queuedSubmissionId": queued_submission_id},
            )
        except RpcRejectedError as exc:
            raise QueueRejectedError(str(exc)) from exc
        deleted = result.get("deleted")
        if not isinstance(deleted, bool):
            raise RpcDisconnectedError("Missing Codex queue deletion result")
        return deleted


def activation_candidate(
    open_rpc: RpcOpener, thread_id: str, *, max_name_length: int
) -> QueueHead | None:
    with open_rpc() as rpc:
        info = read_thread_summary(rpc, thread_id, max_name_length=max_name_length)
        if info.id != thread_id:
            raise RpcDisconnectedError("Codex session identity mismatch")
        if info.status != "idle":
            return None
        page = rpc.call("thread/queue/list", {"threadId": thread_id, "limit": 1})
        data = page.get("data")
        if not isinstance(data, list):
            raise RpcDisconnectedError("Missing Codex queue list")
        if not data:
            return None
        head = data[0]
        if not isinstance(head, dict) or not isinstance(head.get("id"), str) or not head["id"]:
            raise RpcDisconnectedError("Invalid Codex queue head")
        client_id = head.get("clientUserMessageId")
        return QueueHead(head["id"], client_id if isinstance(client_id, str) else None)


def activate_queued_submission(
    open_rpc: RpcOpener, thread_id: str, queued_submission_id: str
) -> str:
    with open_rpc() as rpc:
        try:
            result = rpc.call(
                "thread/queue/start",
                {"threadId": thread_id, "queuedSubmissionId": queued_submission_id},
            )
        except RpcRejectedError as exc:
            raise ActivationRejectedError(str(exc)) from exc
        turn = result.get("turn")
        if not isinstance(turn, dict) or not isinstance(turn.get("id"), str) or not turn["id"]:
            raise RpcDisconnectedError("Missing started Codex turn identity")
        return cast(str, turn["id"])


def read_input_page(open_rpc: RpcOpener, thread_id: str, cursor: str | None = None) -> InputPage:
    with open_rpc() as rpc:
        try:
            return _read_input_page(rpc, thread_id, cursor)
        except RpcRejectedError as exc:
            if exc.code == -32601:
                raise InputHistoryUnavailableError(
                    "Codex input history methods are unsupported"
                ) from exc
            if is_thread_not_loaded_error(exc, thread_id):
                raise InputHistoryUnavailableError("Codex session is not loaded") from exc
            raise


def _read_input_page(rpc: CodexRpc, thread_id: str, cursor: str | None) -> InputPage:
    source = "items"
    if cursor is not None:
        source, separator, cursor = cursor.partition(":")
        if not separator or source not in {"items", "turns"} or not cursor:
            raise RpcDisconnectedError("Invalid Codex input history cursor")
    params = {"threadId": thread_id, "cursor": cursor, "limit": 100, "sortDirection": "desc"}
    if source == "items":
        try:
            page = rpc.call("thread/items/list", params)
        except RpcRejectedError as exc:
            if exc.code != -32601:
                raise
            source = "turns"
            params = {**params, "cursor": None}
    if source == "turns":
        page = rpc.call("thread/turns/list", {**params, "itemsView": "full"})
    data = page.get("data")
    if not isinstance(data, list):
        raise RpcDisconnectedError("Missing Codex input history page")
    if source == "turns":
        rows: list[dict[str, Any]] = []
        for turn in data:
            if not isinstance(turn, dict) or not isinstance(turn.get("items"), list):
                raise RpcDisconnectedError("Invalid Codex history turn")
            rows.extend({"turnId": turn.get("id"), "item": item} for item in turn["items"])
        data = rows
    inputs = []
    for row in data:
        if not isinstance(row, dict) or not isinstance(row.get("item"), dict):
            raise RpcDisconnectedError("Invalid Codex history item")
        item = row["item"]
        if item.get("type") != "userMessage" or not item.get("clientId"):
            continue
        values = (item["clientId"], item.get("id"), row.get("turnId"))
        if any(not isinstance(value, str) or not value for value in values):
            raise RpcDisconnectedError("Incomplete Codex input identity")
        inputs.append(ReceivedInput(*(cast(str, value) for value in values)))
    next_cursor = page.get("nextCursor")
    if next_cursor is not None:
        if not isinstance(next_cursor, str) or not next_cursor:
            raise RpcDisconnectedError("Invalid Codex input history cursor")
        next_cursor = f"{source}:{next_cursor}"
    return InputPage(tuple(inputs), next_cursor)
