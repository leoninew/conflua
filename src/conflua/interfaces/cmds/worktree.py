from __future__ import annotations

from pathlib import Path

import click

from conflua.interfaces.dto import ApiResult
from conflua.interfaces.worktree_local import create_sibling_worktree


@click.group("worktree")
def worktree_commands() -> None:
    """按项目同级目录规范管理本机 Git worktree（不连接 Conflua 服务）。"""


@worktree_commands.command(
    "create",
    help="在主仓库同级目录创建 <repo>-<name> worktree（以当前 checkout HEAD 为起点）",
)
@click.argument("name")
@click.option(
    "--repo",
    type=click.Path(exists=True, file_okay=False, resolve_path=True, path_type=Path),
    default=".",
    show_default=True,
    help="目标 Git 仓库或已有 worktree 路径（支持任意子目录；基于该 checkout 的 HEAD 创建）",
)
@click.option(
    "--branch",
    default=None,
    help="可选分支名，默认为 conflua/<name>",
)
def worktree_create(name: str, repo: Path, branch: str | None) -> ApiResult:
    return ApiResult(
        create_sibling_worktree(name, repo=repo, branch=branch),
        request_id=None,
    )
