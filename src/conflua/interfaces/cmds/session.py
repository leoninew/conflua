from __future__ import annotations

from typing import cast
from uuid import UUID

import click

from conflua.domain.rooms.models import AGENT_RUNTIMES, AgentRuntime
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult


@click.group("session", no_args_is_help=False)
def session_commands() -> None:
    """管理 Codex、Antigravity、Grok Build 和 Claude Code 的服务端会话。"""


@session_commands.command("create", help="通过服务端创建指定运行时、模型与推理强度的智能体会话")
@click.option("--cwd", required=True, help="Conflua 服务端上的绝对工作目录")
@click.option(
    "-m",
    "--model",
    required=True,
    help="完整模型值，例如 sub2api/gpt-6.1-terra 或 gemini-3-flash",
)
@click.option(
    "--runtime",
    type=click.Choice(AGENT_RUNTIMES),
    default="codex",
    show_default=True,
    help="目标智能体运行时",
)
@click.option(
    "--reasoning-effort",
    help="推理强度，例如 low、medium、high、xhigh",
)
@click.pass_obj
def session_create(
    client: ConfluaClient,
    cwd: str,
    model: str,
    runtime: str,
    reasoning_effort: str | None,
) -> ApiResult:
    selected = cast(AgentRuntime, runtime)
    if selected == "codex" and reasoning_effort is None:
        return client.session_create(cwd, model)
    if reasoning_effort is None:
        return client.session_create(cwd, model, runtime=selected)
    return client.session_create(cwd, model, runtime=selected, reasoning_effort=reasoning_effort)


@session_commands.command("models", help="列出指定运行时可用于新建会话的模型及推理强度")
@click.option(
    "--runtime",
    type=click.Choice(AGENT_RUNTIMES),
    default="codex",
    show_default=True,
    help="目标智能体运行时",
)
@click.option("--all", "include_all", is_flag=True, help="列出该运行时的全量模型")
@click.pass_obj
def session_models(client: ConfluaClient, runtime: str, include_all: bool) -> ApiResult:
    return client.session_models(runtime=cast(AgentRuntime, runtime), include_all=include_all)


@session_commands.command("get", help="向 Conflua 服务查询单个会话的状态、运行时、模型与推理强度")
@click.argument("session_id", type=click.UUID)
@click.option(
    "--runtime",
    type=click.Choice(AGENT_RUNTIMES),
    help="可选的目标智能体运行时提示",
)
@click.pass_obj
def session_get(client: ConfluaClient, session_id: UUID, runtime: str | None) -> ApiResult:
    if runtime is None:
        return client.session_get(str(session_id))
    return client.session_get(str(session_id), runtime=cast(AgentRuntime, runtime))


@session_commands.command("rename", help="修改支持改名的服务端会话名称")
@click.argument("session_id", type=click.UUID)
@click.option("--name", required=True, help="新的会话名称")
@click.pass_obj
def session_rename(client: ConfluaClient, session_id: UUID, name: str) -> ApiResult:
    return client.session_rename(str(session_id), name)


@session_commands.command("close", help="关闭未绑定的服务端智能体会话并保留历史")
@click.argument("session_id", type=click.UUID)
@click.pass_obj
def session_close(client: ConfluaClient, session_id: UUID) -> ApiResult:
    return client.session_close(str(session_id))


@session_commands.command("bindings", help="查询指定会话在所有频道中的活动绑定")
@click.argument("session_id", type=click.UUID)
@click.pass_obj
def session_bindings(client: ConfluaClient, session_id: UUID) -> ApiResult:
    return client.session_bindings(str(session_id))
