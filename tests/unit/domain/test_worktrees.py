from datetime import UTC, datetime
from itertools import islice

from conflua.domain.rooms.worktrees import (
    candidate_worktree_slugs,
    derive_worktree_slug,
    normalize_worktree_branch_name,
    normalize_worktree_name,
    sibling_worktree_path,
    worktree_branch_name,
)


def test_normalize_and_derive_worktree_slugs() -> None:
    now = datetime(2026, 12, 5, 3, 0, tzinfo=UTC)
    assert normalize_worktree_name(" AI-MCP_01 ") == "ai-mcp_01"
    assert derive_worktree_slug("1205 题目 AI-MCP 独立工作区", now=now) == "1205-ai-mcp"
    assert derive_worktree_slug("题目录入优化", now=now) == "wt-1205-1"
    assert list(islice(candidate_worktree_slugs("ai-mcp"), 3)) == [
        "ai-mcp",
        "ai-mcp-2",
        "ai-mcp-3",
    ]
    assert list(islice(candidate_worktree_slugs("wt-1205-1"), 3)) == [
        "wt-1205-1",
        "wt-1205-2",
        "wt-1205-3",
    ]


def test_sibling_worktree_path_and_branch_names() -> None:
    assert (
        sibling_worktree_path("D:\\SourceCodes\\mywork\\conflua", "ai-mcp")
        == "D:/SourceCodes/mywork/conflua-ai-mcp"
    )
    assert sibling_worktree_path("/workspace/repos/conflua", "ai-mcp") == (
        "/workspace/repos/conflua-ai-mcp"
    )
    assert worktree_branch_name("ai-mcp") == "conflua/ai-mcp"
    assert normalize_worktree_branch_name(" conflua/ai-mcp ") == "conflua/ai-mcp"
    assert normalize_worktree_branch_name("feat/sub_1") == "feat/sub_1"
