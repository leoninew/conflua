from __future__ import annotations

import json
import os
import re
from collections.abc import Mapping
from typing import Any

from conflua.application.dto.terminal import (
    ConfluaMcpCategory,
    ConfluaMcpFieldValue,
    ConfluaMcpSummary,
)
from conflua.infrastructure.terminal.ansi import sanitize_text

KNOWN_CONFLUA_MCP_TOOLS: frozenset[str] = frozenset(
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
        "channel_clear",
        "channel_skills",
        "member_tree",
        "member_catalog",
        "member_model",
        "member_model_update",
        "member_mcp",
        "member_sessions",
        "member_add",
        "member_update",
        "member_group_create",
        "member_group_update",
        "member_group_delete",
        "member_interrupt",
        "member_resume",
        "member_close_session",
        "member_remove",
        "member_bind",
        "member_unbind",
        "member_context",
        "session_create",
        "session_get",
        "session_models",
        "session_close",
        "session_bindings",
        "message_list",
        "message_get",
        "message_publication_get",
        "message_publish",
        "image_upload",
        "task_list",
        "task_get",
        "task_create",
        "task_update",
        "task_delete",
        "queue_list",
        "queue_clear",
        "queue_delete",
        "codex_queue_list",
    }
)

_SPECIALIZED_ACTIONS: frozenset[str] = frozenset(
    {
        "message_publish",
        "message_get",
        "message_publication_get",
        "member_context",
        "message_list",
        "member_catalog",
        "member_tree",
        "task_create",
        "task_update",
        "task_delete",
        "task_get",
        "task_list",
        "member_add",
        "member_update",
        "member_remove",
        "member_interrupt",
        "member_resume",
        "member_close_session",
        "member_bind",
        "member_unbind",
        "channel_create",
        "channel_update",
        "channel_archive",
        "channel_unarchive",
        "channel_list",
        "channel_skills",
        "queue_list",
        "queue_clear",
        "queue_delete",
        "image_upload",
    }
)

_CONFLUA_PREFIX_RE = re.compile(
    r"^(?:mcp__conflua__|mcp_conflua_|conflua[.:/\s]+)(?P<tool>[A-Za-z][A-Za-z0-9_]*)$",
    re.IGNORECASE,
)
_ACP_MCP_TOOL_RE = re.compile(
    r"^(?:mcp\s+tool\s+)(?P<tool>[A-Za-z][A-Za-z0-9_]*)$",
    re.IGNORECASE,
)
_IDENTIFIER_RE = re.compile(r"[A-Za-z][A-Za-z0-9_]*")
_PREVIEW_MAX_CHARS = 80
_ERROR_MAX_CHARS = 160


def _clean_single_line(text: str, max_chars: int) -> str:
    cleaned = sanitize_text(text)
    for raw_line in cleaned.splitlines():
        stripped = raw_line.strip()
        if stripped:
            if len(stripped) > max_chars:
                return stripped[: max_chars - 1] + "…"
            return stripped
    return ""


def _parse_json_maybe(value: Any) -> Any:
    if isinstance(value, str):
        stripped = value.strip()
        if not stripped or stripped[0] not in "{[":
            return None
        try:
            return json.loads(stripped)
        except (ValueError, RecursionError):
            return None
    return value


def _as_dict(value: Any) -> dict[str, Any]:
    parsed = _parse_json_maybe(value)
    return dict(parsed) if isinstance(parsed, Mapping) else {}


def _unwrap_output_payload(output: Any) -> dict[str, Any]:
    parsed = _parse_json_maybe(output)
    if isinstance(parsed, Mapping):
        structured = parsed.get("structuredContent") or parsed.get("structured_content")
        if isinstance(structured, Mapping):
            return dict(structured)
        if "data" in parsed or "error" in parsed or "requestId" in parsed:
            return dict(parsed)
        content = parsed.get("content")
        if isinstance(content, list):
            unwrapped = _unwrap_content_blocks(content)
            if unwrapped:
                return unwrapped
        return dict(parsed)
    if isinstance(parsed, list):
        return _unwrap_content_blocks(parsed)
    return {}


def _unwrap_content_blocks(blocks: list[Any]) -> dict[str, Any]:
    for block in blocks:
        if not isinstance(block, Mapping):
            continue
        if block.get("type") == "text" and isinstance(block.get("text"), str):
            nested = _parse_json_maybe(block["text"])
            if isinstance(nested, Mapping):
                return dict(nested)
        inner = block.get("content")
        if isinstance(inner, Mapping) and inner.get("type") == "text":
            nested = _parse_json_maybe(inner.get("text"))
            if isinstance(nested, Mapping):
                return dict(nested)
    return {}


def _has_conflua_response_envelope(payload: Mapping[str, Any]) -> bool:
    request_id = payload.get("requestId")
    return (
        isinstance(request_id, str)
        and request_id.startswith("req_")
        and ("data" in payload or "error" in payload)
    )


def _extract_prefixed_tool(raw: str | None) -> str | None:
    if not isinstance(raw, str):
        return None
    stripped = raw.strip()
    if not stripped:
        return None
    match = _CONFLUA_PREFIX_RE.match(stripped)
    if match is not None:
        return match.group("tool")
    return None


def _extract_acp_known_tool(raw: str | None) -> str | None:
    if not isinstance(raw, str):
        return None
    stripped = raw.strip()
    if not stripped:
        return None
    match = _ACP_MCP_TOOL_RE.match(stripped)
    if match is not None:
        candidate = match.group("tool")
        if candidate in KNOWN_CONFLUA_MCP_TOOLS:
            return candidate
    return None


def _extract_known_tool_token(raw: str | None) -> str | None:
    if not isinstance(raw, str):
        return None
    stripped = raw.strip()
    if stripped in KNOWN_CONFLUA_MCP_TOOLS:
        return stripped
    for token in _IDENTIFIER_RE.findall(stripped):
        if isinstance(token, str) and token in KNOWN_CONFLUA_MCP_TOOLS:
            return token
    return None


def _resolve_conflua_tool(
    tool_name: str | None,
    *,
    server: str | None,
    title: str | None,
    payload: Mapping[str, Any],
) -> str | None:
    server_norm = server.strip().lower() if isinstance(server, str) else ""
    if server_norm == "conflua":
        for candidate in (tool_name, title):
            prefixed = _extract_prefixed_tool(candidate)
            if prefixed:
                return prefixed
            if isinstance(candidate, str) and candidate.strip():
                return candidate.strip()
        return None

    for candidate in (tool_name, title):
        prefixed = _extract_prefixed_tool(candidate)
        if prefixed:
            return prefixed

    for candidate in (title, tool_name):
        acp_tool = _extract_acp_known_tool(candidate)
        if acp_tool:
            return acp_tool

    if _has_conflua_response_envelope(payload):
        for candidate in (tool_name, title):
            known = _extract_known_tool_token(candidate)
            if known:
                return known

    return None


def _resolve_category(tool: str) -> ConfluaMcpCategory:
    if tool == "member_context":
        return "context"
    if tool in ("channel_skills", "member_mcp"):
        return "capability"
    if tool == "image_upload" or tool.startswith("message_"):
        return "message"
    if tool.startswith("task_"):
        return "task"
    if tool.startswith("member_") or tool.startswith("session_"):
        return "member"
    if tool.startswith("channel_"):
        return "channel"
    if tool.startswith("room_"):
        return "room"
    if tool.startswith("queue_") or tool == "codex_queue_list":
        return "queue"
    if tool.startswith("preferences_"):
        return "preferences"
    return "other"


def _int_value(*candidates: Any) -> int | None:
    for value in candidates:
        if type(value) is int:
            return value
    return None


def _str_value(*candidates: Any) -> str | None:
    for value in candidates:
        if isinstance(value, str):
            cleaned = _clean_single_line(value, _PREVIEW_MAX_CHARS)
            if cleaned:
                return cleaned
    return None


def _nested_mapping(mapping: Mapping[str, Any], key: str) -> Mapping[str, Any]:
    nested = mapping.get(key)
    return nested if isinstance(nested, Mapping) else {}


def _list_count(value: Any, *keys: str) -> int | None:
    if isinstance(value, list):
        return len(value)
    if isinstance(value, Mapping):
        for key in keys:
            candidate = value.get(key)
            if isinstance(candidate, list):
                return len(candidate)
    return None


def _count_tree_members(node: Any) -> int:
    if isinstance(node, list):
        return sum(_count_tree_members(item) for item in node)
    if not isinstance(node, Mapping):
        return 0
    total = 0
    members = node.get("members")
    if isinstance(members, list):
        total += len(members)
    for child_key in ("children", "groups", "subgroups", "nodes"):
        children = node.get(child_key)
        if isinstance(children, list):
            total += _count_tree_members(children)
    return total


def _extract_error_message(error: Any, payload: Mapping[str, Any]) -> str | None:
    for candidate in (error, payload.get("error")):
        if isinstance(candidate, str):
            cleaned = _clean_single_line(candidate, _ERROR_MAX_CHARS)
            if cleaned:
                return cleaned
        elif isinstance(candidate, Mapping):
            msg = candidate.get("message") or candidate.get("detail") or candidate.get("code")
            if isinstance(msg, str):
                cleaned = _clean_single_line(msg, _ERROR_MAX_CHARS)
                if cleaned:
                    return cleaned
    return None


def _extract_fields(
    tool: str,
    args: Mapping[str, Any],
    data: Any,
    error_message: str | None,
) -> dict[str, ConfluaMcpFieldValue]:
    fields: dict[str, ConfluaMcpFieldValue] = {}
    data_map: Mapping[str, Any] = data if isinstance(data, Mapping) else {}

    if tool == "message_publish":
        message_map = _nested_mapping(data_map, "message")
        seq = _int_value(data_map.get("seq"), message_map.get("seq"))
        if seq is not None:
            fields["seq"] = seq

        recipient_count = _list_count(
            data_map,
            "recipientIds",
            "recipients",
            "recipientMemberIds",
            "mentionedMemberIds",
            "deliveries",
        )
        if recipient_count == 0 and data_map.get("recipientIds") is None:
            fallback_count = _list_count(data_map, "mentionedMemberIds")
            if fallback_count:
                recipient_count = fallback_count
        if recipient_count is None:
            member_ids = args.get("mentioned_member_ids") or args.get("mentionedMemberIds")
            group_ids = args.get("mentioned_group_ids") or args.get("mentionedGroupIds")
            total = (len(member_ids) if isinstance(member_ids, list) else 0) + (
                len(group_ids) if isinstance(group_ids, list) else 0
            )
            if total > 0:
                recipient_count = total
        if recipient_count is not None:
            fields["recipientCount"] = recipient_count

        preview = _str_value(
            args.get("content"), data_map.get("content"), message_map.get("content")
        )
        if preview:
            fields["preview"] = preview

        reply_to = _int_value(
            args.get("reply_to_message_seq"),
            args.get("replyToMessageSeq"),
            data_map.get("replyToMessageSeq"),
            data_map.get("referMessageSeq"),
            message_map.get("replyToMessageSeq"),
            message_map.get("referMessageSeq"),
        )
        if reply_to is not None:
            fields["replyToSeq"] = reply_to

    elif tool in ("message_get", "message_publication_get"):
        message_map = _nested_mapping(data_map, "message")
        seq = _int_value(
            data_map.get("seq"),
            message_map.get("seq"),
            args.get("message_seq"),
            args.get("seq"),
        )
        if seq is not None:
            fields["seq"] = seq
        status = _str_value(data_map.get("status"), message_map.get("status"))
        if status:
            fields["status"] = status

    elif tool in ("member_context", "message_list"):
        count = _list_count(data, "messages", "items")
        if count is None and isinstance(data_map.get("message"), Mapping):
            count = 1
        if count is not None:
            fields["count"] = count
        keyword = _str_value(args.get("keyword"))
        if keyword:
            fields["keyword"] = keyword

    elif tool in ("member_catalog", "member_tree"):
        member_count: int | None = None
        if (
            isinstance(data_map.get("groups"), list)
            or isinstance(data_map.get("tree"), list)
            or isinstance(data_map.get("ungroupedMembers"), list)
        ):
            ungrouped = data_map.get("ungroupedMembers")
            member_count = _count_tree_members(data_map) + (
                len(ungrouped) if isinstance(ungrouped, list) else 0
            )
            if isinstance(data_map.get("tree"), list):
                member_count += _count_tree_members(data_map["tree"])
        elif isinstance(data_map.get("members"), list):
            member_count = len(data_map["members"])
        elif isinstance(data_map.get("peers"), list):
            member_count = len(data_map["peers"]) + (
                1 if isinstance(data_map.get("self"), Mapping) else 0
            )
        elif isinstance(data, list):
            member_count = len(data)
        if member_count is not None:
            fields["memberCount"] = member_count
        channel_name = _str_value(
            _nested_mapping(data_map, "channel").get("name"),
            data_map.get("channelName"),
        )
        if channel_name:
            fields["channelName"] = channel_name

    elif tool in ("task_create", "task_update", "task_delete", "task_get", "task_list"):
        task_map = _nested_mapping(data_map, "task")
        task_seq = _int_value(
            data_map.get("seq"),
            task_map.get("seq"),
            args.get("task_seq"),
            args.get("seq"),
        )
        if task_seq is not None:
            fields["taskSeq"] = task_seq
        title = _str_value(data_map.get("title"), task_map.get("title"), args.get("title"))
        if title:
            fields["title"] = title
        status = _str_value(data_map.get("status"), task_map.get("status"), args.get("status"))
        if status:
            fields["status"] = status
        if tool == "task_list":
            count = _list_count(data, "tasks", "items")
            if count is not None:
                fields["count"] = count

    elif tool in (
        "member_add",
        "member_update",
        "member_remove",
        "member_interrupt",
        "member_resume",
        "member_close_session",
        "member_bind",
        "member_unbind",
    ):
        member_map = _nested_mapping(data_map, "member")
        session_arg = _nested_mapping(args, "session")
        member_name = _str_value(
            data_map.get("name"),
            member_map.get("name"),
            args.get("name"),
            args.get("member_name"),
            args.get("member_id"),
        )
        if member_name:
            fields["memberName"] = member_name
        runtime = _str_value(
            data_map.get("runtime"),
            member_map.get("runtime"),
            args.get("runtime"),
            session_arg.get("runtime"),
        )
        if runtime:
            fields["runtime"] = runtime

    elif tool in (
        "channel_create",
        "channel_update",
        "channel_archive",
        "channel_unarchive",
        "channel_list",
        "channel_skills",
    ):
        channel_map = _nested_mapping(data_map, "channel")
        channel_name = _str_value(
            data_map.get("name"),
            channel_map.get("name"),
            data_map.get("channelName"),
            args.get("name"),
        )
        if channel_name:
            fields["channelName"] = channel_name
        if tool == "channel_list":
            count = _list_count(data, "channels", "items")
            if count is not None:
                fields["count"] = count
        elif tool == "channel_skills":
            count = _list_count(data, "skills", "items")
            if count is not None:
                fields["count"] = count

    elif tool in ("queue_list", "queue_clear", "queue_delete"):
        count = _list_count(data, "items", "deliveries", "queue")
        if count is None:
            count = _int_value(
                data_map.get("deletedCount"),
                data_map.get("clearedCount"),
                data_map.get("count"),
                data_map.get("removedCount"),
            )
        if count is not None:
            fields["count"] = count

    elif tool == "image_upload":
        raw_name = _str_value(
            data_map.get("filename"),
            data_map.get("name"),
            args.get("filename"),
        )
        if not raw_name:
            raw_path = args.get("path") or args.get("file_path") or args.get("filePath")
            if isinstance(raw_path, str) and raw_path.strip():
                raw_name = _clean_single_line(
                    os.path.basename(raw_path.strip().replace("\\", "/")),
                    _PREVIEW_MAX_CHARS,
                )
        if raw_name:
            fields["filename"] = raw_name

    else:
        fields["tool"] = tool

    if error_message:
        fields["errorMessage"] = error_message

    return fields


def summarize_conflua_mcp(
    tool_name: str | None,
    *,
    server: str | None = None,
    title: str | None = None,
    arguments: Any = None,
    output: Any = None,
    error: Any = None,
) -> ConfluaMcpSummary | None:
    """Identify and summarize a Conflua MCP tool invocation across all runtimes.

    Returns ``None`` when the invocation is not a Conflua MCP call. Never raises on
    malformed arguments or output payloads.
    """
    try:
        payload = _unwrap_output_payload(output)
        canonical_tool = _resolve_conflua_tool(
            tool_name, server=server, title=title, payload=payload
        )
        if not canonical_tool:
            return None

        args = _as_dict(arguments)
        data = payload.get("data") if "data" in payload else payload
        error_message = _extract_error_message(error, payload)
        category = _resolve_category(canonical_tool)
        action_key = canonical_tool if canonical_tool in _SPECIALIZED_ACTIONS else "generic"
        fields = _extract_fields(canonical_tool, args, data, error_message)
        return ConfluaMcpSummary(
            tool=canonical_tool,
            category=category,
            action_key=action_key,
            fields=fields,
        )
    except Exception:
        return None
