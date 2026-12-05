from pathlib import Path
from unittest.mock import Mock

import pytest

from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.timeouts import HttpTimeoutProfile
from conflua.interfaces.worktree_local import create_sibling_worktree


def test_create_sibling_worktree_uses_primary_repo_from_linked_worktree(tmp_path: Path) -> None:
    primary_repo = tmp_path / "demo"
    linked_worktree = tmp_path / "demo-old"
    primary_repo.mkdir()
    linked_worktree.mkdir()
    git = Mock()
    git.run.side_effect = [
        str(linked_worktree),
        str(primary_repo / ".git"),
    ]
    git.inspect.return_value = "abc1234"

    created = create_sibling_worktree("AI-MCP", repo=linked_worktree, git=git)

    expected_primary = primary_repo.resolve().as_posix()
    expected_checkout = linked_worktree.resolve().as_posix()
    expected_path = (tmp_path / "demo-ai-mcp").resolve().as_posix()
    assert created == {
        "name": "ai-mcp",
        "repoRoot": expected_primary,
        "sourceCheckout": expected_checkout,
        "path": expected_path,
        "branch": "conflua/ai-mcp",
        "baseCommit": "abc1234",
    }
    git.inspect.assert_called_once_with(expected_checkout)
    git.available.assert_called_once_with(expected_checkout, expected_path, "conflua/ai-mcp")
    git.create.assert_called_once_with(
        expected_checkout, expected_path, "conflua/ai-mcp", "abc1234"
    )
    git.verify.assert_called_once_with(
        expected_checkout, expected_path, "conflua/ai-mcp", "abc1234"
    )


def test_client_channel_create_includes_optional_worktree_name(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    client = ConfluaClient("http://localhost")
    request = Mock(
        side_effect=[
            ApiResult({"channelId": "0000000000124"}, "req-1"),
            ApiResult({"id": "0000000000124"}, "req-2"),
        ]
    )
    monkeypatch.setattr(client, "request", request)

    client.channel_create(
        "room-1",
        "1205 AI-MCP",
        use_worktree=True,
        description="desc",
        worktree_name="ai-mcp",
    )

    assert request.call_args_list[1].args == ("POST", "/api/room/room-1/channel")
    assert request.call_args_list[1].kwargs == {
        "body": {
            "name": "1205 AI-MCP",
            "description": "desc",
            "useWorktree": True,
            "channelId": "0000000000124",
            "worktreeName": "ai-mcp",
        },
        "timeout_profile": HttpTimeoutProfile.RUNTIME,
    }
