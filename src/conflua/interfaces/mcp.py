"""MCP adapter for the Conflua HTTP client and local Codex waiting-queue diagnostics."""

import inspect
import json
import os
from collections.abc import Awaitable, Callable
from functools import wraps
from typing import Any, cast, get_type_hints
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

from conflua.domain.rooms.models import CapabilityReference
from conflua.interfaces import codex_local
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.errors import ConfluaClientError

READ_TOOLS = frozenset(
    {
        "preferences_get",
        "room_list",
        "room_worktree_context",
        "channel_list",
        "channel_get",
        "channel_worktree_removal_preview",
        "channel_skills",
        "member_tree",
        "member_catalog",
        "member_model",
        "member_mcp",
        "message_list",
        "message_get",
        "message_publication_get",
        "task_list",
        "task_get",
        "queue_list",
        "codex_queue_list",
        "session_get",
        "session_models",
        "session_bindings",
    }
)

WRITE_TOOLS = frozenset(
    {
        "preferences_update",
        "preferences_apply_codex_proxy",
        "room_create",
        "room_update",
        "room_delete",
        "channel_create",
        "channel_archive",
        "channel_unarchive",
        "channel_update",
        "channel_delete",
        "channel_clear",
        "queue_clear",
        "queue_delete",
        "member_sessions",
        "member_add",
        "member_update",
        "member_group_create",
        "member_group_update",
        "member_group_delete",
        "member_interrupt",
        "member_resume",
        "member_close_session",
        "member_model_update",
        "member_remove",
        "member_bind",
        "member_unbind",
        "session_create",
        "session_close",
        "member_context",
        "message_publish",
        "task_create",
        "task_update",
        "task_delete",
        "image_upload",
    }
)

UNSCOPED_TOOLS = frozenset(
    {
        "preferences_get",
        "preferences_update",
        "preferences_apply_codex_proxy",
        "room_list",
        "room_worktree_context",
        "room_create",
        "room_update",
        "room_delete",
        "channel_list",
        "channel_get",
        "channel_worktree_removal_preview",
        "channel_create",
        "channel_archive",
        "channel_unarchive",
        "channel_update",
        "channel_delete",
        "session_create",
        "session_get",
        "session_models",
        "session_close",
        "session_bindings",
    }
)

TASK_ACTIONS = {
    "task_list": "list_tasks",
    "task_get": "get_task",
    "task_create": "create_task",
    "task_update": "update_task",
    "task_delete": "delete_task",
}

_STRICT_TOOLS = frozenset(
    {
        "preferences_update",
        "preferences_apply_codex_proxy",
        "queue_clear",
        "room_worktree_context",
        "channel_worktree_removal_preview",
        "channel_archive",
        "channel_unarchive",
        "channel_delete",
        "room_delete",
        "channel_skills",
        "member_mcp",
        "member_add",
        "member_update",
        "member_group_create",
        "member_group_update",
        "member_group_delete",
        "member_bind",
        "member_unbind",
        "member_resume",
        "member_close_session",
        "member_model_update",
        "member_remove",
        "session_create",
        "session_get",
        "session_models",
        "session_close",
        "session_bindings",
    }
)

_DESTRUCTIVE_TOOLS = frozenset(
    {
        "preferences_apply_codex_proxy",
        "queue_clear",
        "queue_delete",
        "channel_clear",
        "member_unbind",
        "member_close_session",
        "member_remove",
        "session_close",
    }
)

_IDEMPOTENT_WRITE_TOOLS = frozenset({"message_publish", "image_upload", "member_resume"})

_OPEN_WORLD_TOOLS = frozenset(
    {
        "preferences_apply_codex_proxy",
        "channel_archive",
        "channel_delete",
        "room_delete",
        "message_publish",
        "member_sessions",
        "member_add",
        "member_group_delete",
        "member_resume",
        "member_close_session",
        "member_remove",
        "member_bind",
        "session_create",
        "session_get",
        "session_close",
        "queue_clear",
        "image_upload",
        "codex_queue_list",
    }
)

_LOCAL_TOOLS: dict[str, Callable[..., object]] = {
    "codex_queue_list": codex_local.list_queue,
}

_SERVER_INSTRUCTIONS = (
    "Use the conflua skill across Codex, Antigravity, Grok Build and Claude Code. "
    "Member identity is resolved from MCP session context (threadId, conversationId, "
    "ANTIGRAVITY_CONVERSATION_ID or CONFLUA_SESSION_ID); pass channel_id explicitly for "
    "channel tools. Ordinary assistant output is NOT visible in the room: call "
    "message_publish with a unique publication_id and explicit targets (mention 用户 to "
    "reply to the human). Delivered messages end with a blank line followed by "
    "channelId, messageSeq, sender, recipient and optional referMessageSeq. "
    "Use member_catalog/member_tree to inspect room, workingPath, self and peers, and "
    "channel_list to discover channels. "
    "Member, group, capability management and read-only message tools (member_add, "
    "member_tree, member_sessions, channel_skills, member_mcp, message_list, message_get, "
    "etc.) work cross-channel without joining the target channel first. However, "
    "member_add(session={kind: existing, ...}) and member_bind require "
    "session.cwd == channel.workingPath, and collaboration tools "
    "(message_publish, member_context, task_*) require joining the target channel. "
    "When creating a new use_worktree=true channel for a new task: NEVER bind your "
    "current session as existing and NEVER call message_publish into NEW_CH; "
    "instead call member_add(channel_id=NEW_CH, ..., session={kind: new, ...}) to create "
    "new member(s) in the worktree, then call message_publish(channel_id=OLD_CH, ...) "
    "in your current channel with a copyable handoff prompt for the user to paste and "
    "@ the new member in NEW_CH. "
    "Never blindly retry unknown writes or *_partial errors: inspect error.channelId "
    "(channel_get), publication_id (message_publication_get), session_get, member_tree, "
    "sessionCloseFailures or worktreeCleanupFailure first. Before deleting a worktree "
    "channel with remove_worktree=true, inspect channel_worktree_removal_preview first and "
    "only pass force_delete_branch=true with explicit user confirmation. "
    "Do not infer task completion from queued, received or an empty queue. "
    "Only pass clear_codex=true to queue_clear or confirmed=true to "
    "preferences_apply_codex_proxy when explicitly authorized by the user."
)


def _tool_handler(
    action: Callable[..., ApiResult],
    client: ConfluaClient,
) -> Callable[..., Awaitable[CallToolResult]]:
    scoped = action.__name__ not in UNSCOPED_TOOLS

    @wraps(action)
    async def handle(ctx: Context[None, Any], **arguments: Any) -> CallToolResult:
        def invoke() -> ApiResult:
            caller = _caller(client, ctx)
            if scoped:
                caller = caller.for_channel(arguments.pop("channel_id"))
            return cast(ApiResult, getattr(caller, action.__name__)(**arguments))

        return await _invoke(invoke)

    annotations = get_type_hints(action, include_extras=True)
    parameters: list[inspect.Parameter] = [
        parameter.replace(annotation=annotations.get(parameter.name, parameter.annotation))
        for parameter in inspect.signature(action).parameters.values()
    ]
    parameters.append(
        inspect.Parameter("ctx", inspect.Parameter.KEYWORD_ONLY, annotation=Context[None, Any])
    )
    if scoped:
        parameters.append(
            inspect.Parameter("channel_id", inspect.Parameter.KEYWORD_ONLY, annotation=str)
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
    session_id: object = None
    if meta:
        for key in ("threadId", "conversationId", "sessionId"):
            candidate = meta.get(key)
            if isinstance(candidate, str) and candidate.strip():
                session_id = candidate.strip()
                break
    if not isinstance(session_id, str) or not session_id:
        session_id = client.session_id
    if not session_id:
        env_session = os.environ.get("ANTIGRAVITY_CONVERSATION_ID")
        if env_session and env_session.strip():
            session_id = env_session.strip()
    if not session_id:
        raise ConfluaClientError(2, "session_required", "MCP 调用缺少会话上下文")
    return client.for_session(session_id)


class ConfluaMCPServer(MCPServer[None]):
    async def call_tool(
        self, name: str, arguments: dict[str, Any], context: Context[None, Any] | None = None
    ) -> CallToolResult | InputRequiredResult:
        if name in _STRICT_TOOLS or name in _LOCAL_TOOLS or name in TASK_ACTIONS:
            action = (
                _LOCAL_TOOLS[name]
                if name in _LOCAL_TOOLS
                else cast(
                    Callable[..., object], getattr(ConfluaClient, TASK_ACTIONS.get(name, name))
                )
            )
            parameters = inspect.signature(action).parameters
            allowed = parameters.keys() - {"self"}
            if name not in _LOCAL_TOOLS and name not in UNSCOPED_TOOLS:
                allowed.add("channel_id")
            if arguments.keys() - allowed:
                raise MCPError(code=INVALID_PARAMS, message=f"Unknown {name} arguments")
        return await super().call_tool(name, arguments, context)


def _tool_annotations(name: str) -> ToolAnnotations:
    read_only = name in READ_TOOLS
    return ToolAnnotations(
        read_only_hint=read_only,
        destructive_hint=(
            name.endswith(("_update", "_delete", "_activation")) or name in _DESTRUCTIVE_TOOLS
        ),
        idempotent_hint=read_only or name in _IDEMPOTENT_WRITE_TOOLS,
        open_world_hint=name in _OPEN_WORLD_TOOLS,
    )


def _build_custom_tools(
    client: ConfluaClient,
) -> dict[str, Callable[..., Awaitable[CallToolResult]]]:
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

    async def member_catalog(channel_id: str, ctx: Context[None, Any]) -> CallToolResult:
        """Discover your room/project context, member identity and peers."""
        return await _invoke(lambda: _caller(client, ctx).for_channel(channel_id).member_catalog())

    async def member_context(
        channel_id: str,
        ctx: Context[None, Any],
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
        mentioned_member_ids: list[str] | None = None,
        reply_to_message_id: str | None = None,
        reply_to_message_seq: int | None = None,
        mentioned_group_ids: list[str] | None = None,
        capabilities: list[CapabilityReference] | None = None,
    ) -> CallToolResult:
        """Publish as yourself to explicit members or groups discovered through member_tree.
        Group targets include eligible members in every descendant group.
        Optional capabilities attach skill or MCP server references discovered via
        channel_skills or member_mcp.
        Mention the human member named 用户 to reply to the user, even with no other Agent present.
        Human recipients are shown in the room and never enter agent delivery queues.
        Retain publication_id for lookup. References do not inherit targets. Saved is not received.
        """
        return await _invoke(
            lambda: (
                _caller(client, ctx)
                .for_channel(channel_id)
                .message_publish(
                    publication_id,
                    content,
                    mentioned_member_ids,
                    reply_to_message_id,
                    mentioned_group_ids=mentioned_group_ids,
                    reply_to_message_seq=reply_to_message_seq,
                    capabilities=capabilities,
                )
            )
        )

    async def message_publication_get(
        channel_id: str, publication_id: str, ctx: Context[None, Any]
    ) -> CallToolResult:
        """Find your original saved publication without sending again."""
        return await _invoke(
            lambda: (
                _caller(client, ctx).for_channel(channel_id).message_publication_get(publication_id)
            )
        )

    return {
        "codex_queue_list": codex_queue_list,
        "member_catalog": member_catalog,
        "member_context": member_context,
        "message_publish": message_publish,
        "message_publication_get": message_publication_get,
    }


def create_mcp_server(client: ConfluaClient) -> MCPServer[None]:
    server = ConfluaMCPServer("conflua", instructions=_SERVER_INSTRUCTIONS)
    custom_tools = _build_custom_tools(client)
    for name in sorted(READ_TOOLS | WRITE_TOOLS):
        handler = (
            custom_tools[name]
            if name in custom_tools
            else _tool_handler(getattr(client, TASK_ACTIONS.get(name, name)), client)
        )
        server.add_tool(
            handler,
            name=name,
            structured_output=False,
            annotations=_tool_annotations(name),
        )
    return server
