from pathlib import Path
from unittest.mock import Mock

import pytest
from click.testing import CliRunner

from conflua.application.channels.ports import ResolvedWorktreeBase
from conflua.domain.rooms.errors import RoomInputError
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds.worktree import worktree_commands
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.errors import ConfluaClientError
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
    git.resolve_base.return_value = ResolvedWorktreeBase(
        base_branch="develop", base_commit="abc1234"
    )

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
        "baseBranch": "develop",
        "baseCommit": "abc1234",
    }
    git.resolve_base.assert_called_once_with(expected_checkout, None)
    git.available.assert_called_once_with(expected_checkout, expected_path, "conflua/ai-mcp")
    git.create.assert_called_once_with(
        expected_checkout, expected_path, "conflua/ai-mcp", "abc1234"
    )
    git.verify.assert_called_once_with(
        expected_checkout, expected_path, "conflua/ai-mcp", "abc1234"
    )


def test_create_sibling_worktree_supports_base_branch_and_rejects_invalid_or_missing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = tmp_path / "demo"
    repo.mkdir()
    git = Mock()
    git.run.side_effect = [str(repo), str(repo / ".git")]
    git.resolve_base.return_value = ResolvedWorktreeBase(
        base_branch="release/v1", base_commit="def5678"
    )

    created = create_sibling_worktree("feature", repo=repo, base_branch=" release/v1 ", git=git)
    assert created["baseBranch"] == "release/v1"
    assert created["baseCommit"] == "def5678"
    git.resolve_base.assert_called_once_with(repo.resolve().as_posix(), "release/v1")

    with pytest.raises(ConfluaClientError) as invalid_err:
        create_sibling_worktree("feature", repo=repo, base_branch="--bad", git=git)
    assert invalid_err.value.exit_code == 2
    assert invalid_err.value.error["code"] == "worktree_base_branch_invalid"

    git.run.side_effect = [str(repo), str(repo / ".git")]
    git.resolve_base.side_effect = RoomInputError(
        "基准分支或引用不存在：missing", code="worktree_base_branch_not_found"
    )
    with pytest.raises(ConfluaClientError) as missing_err:
        create_sibling_worktree("feature", repo=repo, base_branch="missing", git=git)
    assert missing_err.value.exit_code == 2
    assert missing_err.value.error["code"] == "worktree_base_branch_not_found"

    forwarded = Mock(return_value={"name": "feature", "baseBranch": "release/v1"})
    monkeypatch.setattr("conflua.interfaces.cmds.worktree.create_sibling_worktree", forwarded)
    result = CliRunner().invoke(
        worktree_commands,
        ["create", "feature", "--repo", str(repo), "--branch", "feat/x", "--base-branch", "main"],
    )
    assert result.exit_code == 0, result.exception
    forwarded.assert_called_once_with(
        "feature", repo=repo.resolve(), branch="feat/x", base_branch="main"
    )


def test_client_channel_create_includes_optional_worktree_name_and_base_branch(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    client = ConfluaClient("http://localhost")
    request = Mock(
        side_effect=[
            ApiResult({"channelId": "0000000000124"}, "req-1"),
            ApiResult({"id": "0000000000124"}, "req-2"),
            ApiResult({"channelId": "0000000000125"}, "req-3"),
            ApiResult({"id": "0000000000125"}, "req-4"),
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

    client.channel_create(
        "room-1",
        "1215 Base",
        use_worktree=True,
        description="desc",
        worktree_name="base-wt",
        base_branch="origin/develop",
    )

    assert request.call_args_list[3].args == ("POST", "/api/room/room-1/channel")
    assert request.call_args_list[3].kwargs == {
        "body": {
            "name": "1215 Base",
            "description": "desc",
            "useWorktree": True,
            "channelId": "0000000000125",
            "worktreeName": "base-wt",
            "baseBranch": "origin/develop",
        },
        "timeout_profile": HttpTimeoutProfile.RUNTIME,
    }
