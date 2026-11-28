"""MCP adapter for the Conflua HTTP client and local shared Codex daemon queries."""

import inspect
import json
from collections.abc import Awaitable, Callable
from functools import wraps
from typing import Any, cast, get_type_hints
from urllib.parse import quote
from uuid import UUID

from mcp.server.mcpserver import Context, MCPServer
from mcp.shared.exceptions import MCPError
from mcp.types import (
    INVALID_PARAMS,
    CallToolResult,
    InputRequiredResult,
    TextContent,
    ToolAnnotations,
)
from starlette.concurrency import run_in_threadpool

from conflua.application.dto.channels import ChannelId
from conflua.interfaces import codex_local
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.errors import ConfluaClientError

READ_TOOLS = frozenset(
    {
        "room_list",
        "room_get",
        "activity",
        "queue_list",
        "room_metadata",
        "room_events",
        "member_list",
        "member_tree",
        "member_catalog",
        "member_model",
        "message_list",
        "message_get",
        "message_updates",
        "publication_get",
        "delivery_list",
        "delivery_get",
        "channel_list",
        "channel_get",
        "image_read",
        "session_get",
        "session_models",
        "session_bindings",
        "codex_session_list",
        "codex_session_get",
        "codex_queue_list",
    }
)

WRITE_TOOLS = frozenset(
    {
        "room_create",
        "room_update",
        "room_delete",
        "room_clear",
        "queue_clear",
        "queue_delete_message",
        "member_sessions",
        "member_create",
        "member_add",
        "member_update",
        "member_group_create",
        "member_group_update",
        "member_group_delete",
        "member_interrupt",
        "member_model_update",
        "member_delete",
        "member_remove",
        "member_bind",
        "member_unbind",
        "session_create",
        "session_close",
        "member_context",
        "message_publish",
        "channel_issue_id",
        "channel_create",
        "channel_archive",
        "channel_update",
        "channel_delete",
        "image_upload",
    }
)


def _tool_handler(
    action: Callable[..., ApiResult],
    client: ConfluaClient,
) -> Callable[..., Awaitable[CallToolResult]]:
    optional_room_tools = {
        "channel_get",
        "channel_archive",
        "channel_update",
        "channel_delete",
    }
    scoped = action.__name__ not in {
        "room_list",
        "room_create",
        "room_update",
        "room_delete",
        "channel_list",
        "channel_create",
        "session_create",
        "session_get",
        "session_models",
        "session_close",
        "session_bindings",
        *optional_room_tools,
    }
    optional_room_only = action.__name__ in optional_room_tools

    @wraps(action)
    async def handle(ctx: Context[None, Any], **arguments: Any) -> CallToolResult:
        def invoke() -> ApiResult:
            caller = _caller(client, ctx)
            if scoped:
                caller = caller.for_channel(arguments.pop("channel_id"))
            if (scoped or optional_room_only) and (
                "room_id" not in arguments and "room_id" in inspect.signature(action).parameters
            ):
                arguments["room_id"] = None
            return cast(ApiResult, getattr(caller, action.__name__)(**arguments))

        return await _invoke(invoke)

    annotations = get_type_hints(action, include_extras=True)
    parameters: list[inspect.Parameter] = []
    optional_room = False
    for parameter in inspect.signature(action).parameters.values():
        annotation = annotations.get(parameter.name, parameter.annotation)
        if (scoped or optional_room_only) and parameter.name == "room_id":
            optional_room = True
            annotations["room_id"] = str | None
            continue
        parameters.append(parameter.replace(annotation=annotation))
    parameters.append(
        inspect.Parameter("ctx", inspect.Parameter.KEYWORD_ONLY, annotation=Context[None, Any])
    )
    if scoped:
        parameters.append(
            inspect.Parameter("channel_id", inspect.Parameter.KEYWORD_ONLY, annotation=str)
        )
    if optional_room:
        parameters.append(
            inspect.Parameter(
                "room_id",
                inspect.Parameter.KEYWORD_ONLY,
                default=None,
                annotation=str | None,
            )
        )
    handle.__dict__["__signature__"] = inspect.signature(action).replace(parameters=parameters)
    handle.__annotations__ = {
        **annotations,
        "ctx": Context[None, Any],
    }
    if scoped:
        handle.__annotations__["channel_id"] = str

    return handle


async def _invoke(action: Callable[[], ApiResult]) -> CallToolResult:
    try:
        result = await run_in_threadpool(action)
        payload: dict[str, object] = {"requestId": result.request_id, "data": result.data}
        is_error = False
    except ConfluaClientError as exc:
        payload = {"requestId": exc.request_id, "error": exc.error}
        is_error = True
    return CallToolResult(
        content=[TextContent(type="text", text=json.dumps(payload, ensure_ascii=False))],
        structured_content=payload,
        is_error=is_error,
    )


def _caller(client: ConfluaClient, ctx: Context[None, Any]) -> ConfluaClient:
    try:
        meta = ctx.request_context.meta
    except ValueError:
        meta = None
    session_id = meta.get("threadId") if meta else None
    if not isinstance(session_id, str) or not session_id:
        session_id = client.session_id
    if not session_id:
        raise ConfluaClientError(2, "session_required", "MCP 调用缺少会话上下文")
    return client.for_session(session_id)


class ConfluaMCPServer(MCPServer[None]):
    async def call_tool(
        self, name: str, arguments: dict[str, Any], context: Context[None, Any] | None = None
    ) -> CallToolResult | InputRequiredResult:
        strict_tools = {
            "queue_clear",
            "member_create",
            "member_add",
            "member_update",
            "member_group_create",
            "member_group_update",
            "member_group_delete",
            "member_bind",
            "member_unbind",
            "member_delete",
            "member_remove",
            "session_create",
            "session_get",
            "session_models",
            "session_close",
            "session_bindings",
        }
        local_tools = {
            "codex_session_list": codex_local.list_sessions,
            "codex_session_get": codex_local.get_session,
            "codex_queue_list": codex_local.list_queue,
        }
        if name in strict_tools or name in local_tools:
            action = cast(
                Callable[..., object],
                local_tools[name] if name in local_tools else getattr(ConfluaClient, name),
            )
            parameters = inspect.signature(action).parameters
            allowed = parameters.keys() - {"self"}
            if "room_id" in allowed:
                allowed.add("channel_id")
            if arguments.keys() - allowed:
                raise MCPError(code=INVALID_PARAMS, message=f"Unknown {name} arguments")
        return await super().call_tool(name, arguments, context)


def create_mcp_server(client: ConfluaClient) -> MCPServer[None]:
    server = ConfluaMCPServer(
        "conflua",
        instructions=(
            "Use the conflua skill to collaborate. Member tools resolve your identity from "
            "the MCP request's session context (Codex threadId or CONFLUA_SESSION_ID) and "
            "channel_id (room_id is optional and resolved from channel_id when omitted). "
            "Use member_catalog to "
            "discover members, including the human member named 用户. Use channel_list "
            "to discover channels; pass channel_id explicitly for channel operations. "
            "For a new channel, first use channel_issue_id, then call channel_create once with "
            "that ID. For an unknown outcome, use channel_get with the same ID. "
            "To add a member, call member_add once with channel_id, name and session "
            "(room_id is optional and resolved from channel_id when omitted): "
            "{kind: new, model: MODEL, runtime: codex|antigravity} or "
            "{kind: existing, id: SESSION_ID, runtime: codex|antigravity}. "
            "runtime defaults to codex when omitted. "
            "Use session_models(runtime=...) to discover available models for new sessions. "
            "codex_session_list, codex_session_get and codex_queue_list query the shared daemon "
            "on the MCP host without room, channel or caller identity. cwd is local to that host; "
            "list defaults to the MCP process directory and get/queue accept optional cwd checks. "
            "session_get queries the Conflua server instead. Use member_sessions(channel_id, "
            "runtime=...) to choose candidates for the target channel, especially when the server "
            "is remote. "
            "session_create, member_create and member_bind remain available for explicit "
            "composition. member_create alone creates an unbound member. "
            "To remove a member, call member_remove once with channel_id and member_id "
            "(room_id is optional). "
            "It closes the bound session by default; use close_session=false to preserve it. "
            "A partial error includes the removed member and the sessionClose outcome. "
            "Continue with the session only; do not repeat member_remove. "
            "If a write reports unknown, query the original ID before taking any action and do "
            "not retry create, bind, unbind or close blindly. "
            "Publish explicit messages "
            "using member or group IDs; ordinary model output is not published. "
            "Use member_tree to find groups; a group targets all eligible descendant members. "
            "message_publish rejects empty targets before HTTP. "
            "Use member_interrupt and member_model_update for member control. "
            "activity and message_updates are channel-scoped; image_upload reads a local path "
            "and returns URL metadata, while image_read returns the binary endpoint URL. "
            "Human recipients never enter agent delivery queues. queue_list reads active "
            "unfinished Conflua deliveries; codex_queue_list reads local Codex waiting IDs "
            "without content. "
            "delivery_list and delivery_get preserve history, including deletedAt. "
            "queue_clear defaults to Conflua only. Set clear_codex=true only when authorized to "
            "delete matching waiting Codex items. It does not interrupt running turns. "
            "Do not infer task completion from queued, received or an empty queue. "
            "Retain publication_id and look up unknown publications without retry; do not blindly "
            "retry a queue_clear with an unknown outcome."
        ),
    )

    async def codex_session_list(cwd: str = ".") -> CallToolResult:
        """List unarchived sessions in an exact directory on the MCP host's shared daemon.

        cwd defaults to the MCP process directory; subdirectories are excluded.
        Returns id, name, status and daemonStatus. open is local runtime evidence,
        not confirmation that the daemon can use the session. No Conflua context is required.
        """
        return await _invoke(lambda: ApiResult(codex_local.list_sessions(cwd), None))

    async def codex_session_get(session_id: UUID, cwd: str | None = None) -> CallToolResult:
        """Inspect a session on the MCP host's shared daemon, including archived history.

        Requires a full UUID. Optional cwd checks the exact local directory.
        Returns directory, model, daemonStatus, status and statusSource.
        Use session_get for Conflua server state. No Conflua context is required.
        """
        return await _invoke(lambda: ApiResult(codex_local.get_session(session_id, cwd), None))

    async def codex_queue_list(session_id: UUID, cwd: str | None = None) -> CallToolResult:
        """List local Codex waiting IDs and clientUserMessageId, without message content.

        Requires a full session UUID; cwd optionally checks the exact local directory.
        This is not the Conflua delivery queue. No Conflua context is required.
        An empty result does not prove reception or task completion.
        """
        return await _invoke(
            lambda: ApiResult(
                {"sessionId": str(session_id), "items": codex_local.list_queue(session_id, cwd)},
                None,
            )
        )

    async def member_catalog(
        channel_id: str, ctx: Context[None, Any], room_id: str | None = None
    ) -> CallToolResult:
        """Discover your room/project context, member identity and peers."""
        return await _invoke(
            lambda: _caller(client, ctx).for_channel(channel_id).member_catalog(room_id)
        )

    async def member_context(
        channel_id: str,
        ctx: Context[None, Any],
        room_id: str | None = None,
        message_id: str | None = None,
        message_seq: int | None = None,
        keyword: str | None = None,
        before_seq: int | None = None,
        after_seq: int | None = None,
        limit: int = 50,
    ) -> CallToolResult:
        """Read recent messages visible to you, optionally filtered by keyword, ID or seq.
        Single-message lookup excludes other filters. Choose one cursor direction; limit 1..200.
        Records provided messages, not read receipts.
        """
        return await _invoke(
            lambda: (
                _caller(client, ctx)
                .for_channel(channel_id)
                .member_context(
                    room_id,
                    message_id=message_id,
                    message_seq=message_seq,
                    keyword=keyword,
                    before_seq=before_seq,
                    after_seq=after_seq,
                    limit=limit,
                )
            )
        )

    async def message_publish(
        channel_id: str,
        publication_id: str,
        content: str,
        ctx: Context[None, Any],
        room_id: str | None = None,
        mentioned_member_ids: list[str] | None = None,
        reply_to_message_id: str | None = None,
        reply_to_message_seq: int | None = None,
        mentioned_group_ids: list[str] | None = None,
    ) -> CallToolResult:
        """Publish as yourself to explicit members or groups discovered through member_tree.
        Group targets include eligible members in every descendant group.
        Mention the human member named 用户 to reply to the user, even with no other Agent present.
        Human recipients are shown in the room and never enter the Codex queue.
        Retain publication_id for lookup. References do not inherit targets. Saved is not received.
        """
        return await _invoke(
            lambda: (
                _caller(client, ctx)
                .for_channel(channel_id)
                .message_publish(
                    room_id,
                    publication_id,
                    content,
                    mentioned_member_ids,
                    reply_to_message_id,
                    mentioned_group_ids=mentioned_group_ids,
                    reply_to_message_seq=reply_to_message_seq,
                )
            )
        )

    async def publication_get(
        channel_id: str, publication_id: str, ctx: Context[None, Any], room_id: str | None = None
    ) -> CallToolResult:
        """Find your original saved publication without sending again."""
        return await _invoke(
            lambda: (
                _caller(client, ctx)
                .for_channel(channel_id)
                .publication_get(room_id, publication_id)
            )
        )

    async def channel_issue_id(room_id: ChannelId, ctx: Context[None, Any]) -> CallToolResult:
        """Issue a channel ID without creating a channel or worktree."""
        return await _invoke(
            lambda: _caller(client, ctx).request(
                "POST", f"/api/room/{quote(room_id, safe='')}/channel/issue-id"
            )
        )

    async def channel_create(
        room_id: ChannelId,
        channel_id: ChannelId,
        name: str,
        ctx: Context[None, Any],
        use_worktree: bool = False,
        description: str = "",
    ) -> CallToolResult:
        """Create once with an issued ID; look it up with channel_get if the outcome is unknown."""

        def create() -> ApiResult:
            try:
                return _caller(client, ctx).request(
                    "POST",
                    f"/api/room/{quote(room_id, safe='')}/channel",
                    body={
                        "channelId": channel_id,
                        "name": name,
                        "description": description,
                        "useWorktree": use_worktree,
                    },
                )
            except ConfluaClientError as exc:
                exc.error["channelId"] = channel_id
                raise

        return await _invoke(create)

    custom_tools: dict[str, Callable[..., Awaitable[CallToolResult]]] = {
        "codex_session_list": codex_session_list,
        "codex_session_get": codex_session_get,
        "codex_queue_list": codex_queue_list,
        "channel_issue_id": channel_issue_id,
        "channel_create": channel_create,
        "member_catalog": member_catalog,
        "member_context": member_context,
        "message_publish": message_publish,
        "publication_get": publication_get,
    }
    for name in sorted(READ_TOOLS | WRITE_TOOLS):
        handler = (
            custom_tools[name]
            if name in custom_tools
            else _tool_handler(getattr(client, name), client)
        )
        read_only = name in READ_TOOLS
        server.add_tool(
            handler,
            name=name,
            structured_output=False,
            annotations=ToolAnnotations(
                read_only_hint=read_only,
                destructive_hint=name.endswith(("_update", "_delete", "_activation"))
                or name
                in {
                    "queue_clear",
                    "queue_delete_message",
                    "room_clear",
                    "member_unbind",
                    "member_remove",
                    "session_close",
                },
                idempotent_hint=read_only or name in {"message_publish", "image_upload"},
                open_world_hint=name
                in {
                    "message_publish",
                    "member_sessions",
                    "member_add",
                    "member_remove",
                    "member_bind",
                    "session_create",
                    "session_get",
                    "session_close",
                    "queue_clear",
                    "image_upload",
                    "codex_session_list",
                    "codex_session_get",
                    "codex_queue_list",
                },
            ),
        )
    return server
