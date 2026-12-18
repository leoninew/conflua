import json

from conflua.infrastructure.terminal.conflua_mcp import summarize_conflua_mcp


def test_codex_message_publish_and_task_update_summaries() -> None:
    publish_result = {
        "content": [
            {
                "type": "text",
                "text": json.dumps(
                    {
                        "requestId": "req_123",
                        "data": {
                            "seq": 12,
                            "deliveries": [{"memberId": "m1"}, {"memberId": "m2"}],
                        },
                    }
                ),
            }
        ]
    }
    summary = summarize_conflua_mcp(
        "message_publish",
        server="conflua",
        arguments={
            "channel_id": "ch1",
            "content": "First line summary\nSecond line details",
            "mentioned_member_ids": ["m1", "m2"],
            "reply_to_message_seq": 11,
        },
        output=publish_result,
    )
    assert summary is not None
    assert summary.tool == "message_publish"
    assert summary.category == "message"
    assert summary.action_key == "message_publish"
    assert summary.fields == {
        "seq": 12,
        "recipientCount": 2,
        "preview": "First line summary",
        "replyToSeq": 11,
    }

    # Human-only publish returns empty deliveries[] while recipientIds lists the human recipient.
    human_only = summarize_conflua_mcp(
        "message_publish",
        server="conflua",
        arguments={"channel_id": "ch1", "content": "@用户 done", "mentioned_member_ids": ["u1"]},
        output=json.dumps(
            {
                "requestId": "req_human",
                "data": {
                    "seq": 13,
                    "content": "@用户 done",
                    "recipientIds": ["u1"],
                    "deliveries": [],
                },
            }
        ),
    )
    assert human_only is not None
    assert human_only.fields == {"seq": 13, "recipientCount": 1, "preview": "@用户 done"}

    tree_summary = summarize_conflua_mcp(
        "member_tree",
        server="conflua",
        output=json.dumps(
            {
                "requestId": "req_tree",
                "data": {
                    "members": [{"id": "u1"}],
                    "groups": [{"id": "g1", "members": [{"id": "a1"}, {"id": "a2"}]}],
                },
            }
        ),
    )
    assert tree_summary is not None
    assert tree_summary.fields == {"memberCount": 3}

    task_summary = summarize_conflua_mcp(
        "task_update",
        server="conflua",
        arguments={"task_id": "t2", "status": "done"},
        output=json.dumps(
            {
                "requestId": "req_456",
                "data": {"seq": 2, "title": "T01 core", "status": "done"},
            }
        ),
    )
    assert task_summary is not None
    assert task_summary.category == "task"
    assert task_summary.action_key == "task_update"
    assert task_summary.fields == {"taskSeq": 2, "title": "T01 core", "status": "done"}


def test_claude_prefixed_tools_and_error_handling() -> None:
    context_summary = summarize_conflua_mcp(
        "mcp__conflua__member_context",
        arguments={"keyword": "drawer"},
        output=json.dumps(
            {
                "requestId": "req_ctx",
                "data": {"messages": [{"seq": 1}, {"seq": 2}, {"seq": 3}]},
            }
        ),
    )
    assert context_summary is not None
    assert context_summary.tool == "member_context"
    assert context_summary.category == "context"
    assert context_summary.action_key == "member_context"
    assert context_summary.fields == {"count": 3, "keyword": "drawer"}

    error_summary = summarize_conflua_mcp(
        "mcp__conflua__message_publish",
        arguments={"content": "hello"},
        output=json.dumps(
            {
                "requestId": "req_err",
                "error": {"code": "forbidden", "message": "not a channel member"},
            }
        ),
    )
    assert error_summary is not None
    assert error_summary.fields["preview"] == "hello"
    assert error_summary.fields["errorMessage"] == "not a channel member"


def test_acp_title_and_response_envelope_recognition() -> None:
    catalog = summarize_conflua_mcp(
        None,
        title="MCP Tool member_catalog",
        output=json.dumps(
            {
                "requestId": "req_cat",
                "data": {
                    "channel": {"name": "main"},
                    "self": {"id": "a"},
                    "peers": [{"id": "b"}, {"id": "c"}],
                },
            }
        ),
    )
    assert catalog is not None
    assert catalog.tool == "member_catalog"
    assert catalog.category == "member"
    assert catalog.action_key == "member_catalog"
    assert catalog.fields == {"memberCount": 3, "channelName": "main"}

    by_prefix = summarize_conflua_mcp(
        None,
        title="conflua.member_add",
        arguments={"name": "后端开发", "session": {"runtime": "antigravity"}},
    )
    assert by_prefix is not None
    assert by_prefix.tool == "member_add"
    assert by_prefix.fields == {"memberName": "后端开发", "runtime": "antigravity"}

    close_session = summarize_conflua_mcp(
        None,
        title="MCP Tool member_close_session",
        output=json.dumps(
            {
                "requestId": "req_close",
                "data": {"id": "m1", "name": "前端", "runtime": "codex"},
            }
        ),
    )
    assert close_session is not None
    assert close_session.tool == "member_close_session"
    assert close_session.category == "member"
    assert close_session.action_key == "member_close_session"
    assert close_session.fields == {"memberName": "前端", "runtime": "codex"}

    worktree_ctx = summarize_conflua_mcp(None, title="MCP Tool room_worktree_context")
    assert worktree_ctx is not None
    assert worktree_ctx.tool == "room_worktree_context"
    assert worktree_ctx.category == "room"

    worktree_preview = summarize_conflua_mcp(
        None, title="MCP Tool channel_worktree_removal_preview"
    )
    assert worktree_preview is not None
    assert worktree_preview.tool == "channel_worktree_removal_preview"
    assert worktree_preview.category == "channel"

    by_envelope = summarize_conflua_mcp(
        "queue_clear",
        output=json.dumps({"requestId": "req_q", "data": {"clearedCount": 4}}),
    )
    assert by_envelope is not None
    assert by_envelope.category == "queue"
    assert by_envelope.action_key == "queue_clear"
    assert by_envelope.fields == {"count": 4}


def test_remaining_specialized_tools_generic_fallback_and_non_conflua() -> None:
    upload = summarize_conflua_mcp(
        "mcp__conflua__image_upload",
        arguments={"path": r"C:\tmp\screenshots\preview.png"},
    )
    assert upload is not None
    assert upload.action_key == "image_upload"
    assert upload.fields == {"filename": "preview.png"}

    skills = summarize_conflua_mcp(
        "conflua:channel_skills",
        output={"requestId": "req_s", "data": {"channelName": "dev", "skills": ["a", "b"]}},
    )
    assert skills is not None
    assert skills.category == "capability"
    assert skills.fields == {"channelName": "dev", "count": 2}

    generic = summarize_conflua_mcp(
        "room_list",
        server="conflua",
        error="timeout",
    )
    assert generic is not None
    assert generic.category == "room"
    assert generic.action_key == "generic"
    assert generic.fields == {"tool": "room_list", "errorMessage": "timeout"}

    malformed = summarize_conflua_mcp(
        "message_get",
        server="conflua",
        arguments="{not-valid-json",
        output="{broken-json",
    )
    assert malformed is not None
    assert malformed.action_key == "message_get"
    assert malformed.fields == {}

    assert summarize_conflua_mcp("search_issues", server="github") is None
    assert summarize_conflua_mcp("Bash", title="Run command") is None
    assert summarize_conflua_mcp("unknown_tool", title="MCP Tool unknown_tool") is None
