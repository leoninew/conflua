from __future__ import annotations

from pathlib import Path
from typing import cast
from uuid import UUID

import click

from conflua.domain.rooms.models import AgentRuntime
from conflua.interfaces import codex_local
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult


@click.group("codex")
def codex_commands() -> None:
    """管理共享 Codex daemon 会话。"""


@codex_commands.group("session")
def codex_session_commands() -> None:
    """Codex 会话。"""


def _codex_display(value: str | None) -> str:
    if value is None:
        return "-"
    return "".join(character if character.isprintable() else " " for character in value)


@codex_session_commands.command("create", help="通过服务端创建指定模型的智能体会话")
@click.option("--cwd", required=True, help="Conflua 服务端上的绝对工作目录")
@click.option("-m", "--model", required=True, help="完整模型值，例如 sub2api/gpt-6.1-terra")
@click.option(
    "--runtime",
    type=click.Choice(("codex", "antigravity")),
    default="codex",
    show_default=True,
    help="目标智能体运行时",
)
@click.option(
    "--reasoning-effort",
    help="推理强度，例如 low、medium、high、xhigh",
)
@click.pass_obj
def codex_session_create(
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


@codex_session_commands.command("close", help="关闭共享 daemon 中的 Codex 会话并保留历史")
@click.argument("session_id", type=click.UUID)
@click.pass_obj
def codex_session_close(client: ConfluaClient, session_id: UUID) -> ApiResult:
    return client.session_close(str(session_id))


@codex_session_commands.command("bindings", help="查询指定会话在所有频道中的活动绑定")
@click.argument("session_id", type=click.UUID)
@click.pass_obj
def codex_session_bindings(client: ConfluaClient, session_id: UUID) -> ApiResult:
    return client.session_bindings(str(session_id))


@codex_session_commands.command("models", help="列出可用于新建会话的模型")
@click.option(
    "--runtime",
    type=click.Choice(("codex", "antigravity")),
    default="codex",
    show_default=True,
    help="目标智能体运行时",
)
@click.pass_obj
def codex_session_models(client: ConfluaClient, runtime: str) -> ApiResult:
    return client.session_models(runtime=cast(AgentRuntime, runtime))


@codex_session_commands.command("list", help="列出指定目录未归档的 Codex 会话及其状态")
@click.option(
    "--cwd",
    type=click.Path(exists=True, file_okay=False, resolve_path=True, path_type=Path),
    default=".",
    show_default=True,
    help="按完整目录匹配，不包含子目录",
)
def codex_session_list(cwd: Path) -> ApiResult | None:
    rows = codex_local.list_sessions(str(cwd))
    output = click.get_current_context().find_root().meta["output"]
    if output == "json":
        return ApiResult(rows, request_id=None)
    click.echo(f"{'ID':36}  {'DAEMON':10}  {'STATUS':10}  NAME")
    for row in rows:
        name = _codex_display(row["name"])
        if len(name) > 50:
            name = name[:47] + "..."
        click.echo(f"{row['id']:36}  {row['daemonStatus']:10}  {row['status']:10}  {name}")
    return None


@codex_session_commands.command("get", help="按完整 UUID 查看单个 Codex 会话及状态来源")
@click.argument("session_id", type=click.UUID)
@click.option(
    "--cwd",
    type=click.Path(exists=True, file_okay=False, resolve_path=True, path_type=Path),
    help="核对会话的完整目录",
)
@click.option("--server", is_flag=True, help="向 Conflua 服务查询，适用于核对关闭结果")
@click.pass_obj
def codex_session_get(
    client: ConfluaClient, session_id: UUID, cwd: Path | None, server: bool
) -> ApiResult | None:
    if server:
        if cwd is not None:
            raise click.UsageError("--server 与 --cwd 不能同时使用")
        return client.session_get(str(session_id))

    data = codex_local.get_session(session_id, str(cwd) if cwd is not None else None)
    output = click.get_current_context().find_root().meta["output"]
    if output == "json":
        return ApiResult(data, request_id=None)
    for label, value in zip(
        ("ID", "NAME", "CWD", "DAEMON", "STATUS", "SOURCE", "PROVIDER", "MODEL", "EFFORT"),
        data.values(),
        strict=True,
    ):
        click.echo(f"{label:8}  {_codex_display(value)}")
    return None


@codex_commands.group("queue")
def codex_queue_commands() -> None:
    """Codex daemon 等待队列，不是 Conflua 投递队列。"""


@codex_queue_commands.command("list", help="按完整会话 UUID 列出 Codex 等待项，不输出正文")
@click.argument("session_id", type=click.UUID)
@click.option(
    "--cwd",
    type=click.Path(exists=True, file_okay=False, resolve_path=True, path_type=Path),
    help="核对会话的完整目录",
)
def codex_queue_list(session_id: UUID, cwd: Path | None) -> ApiResult | None:
    entries = codex_local.list_queue(session_id, str(cwd) if cwd is not None else None)
    output = click.get_current_context().find_root().meta["output"]
    if output == "json":
        return ApiResult(
            {
                "sessionId": str(session_id),
                "items": entries,
            },
            request_id=None,
        )
    if not entries:
        click.echo("暂无等待项")
        return None
    click.echo(f"{'QUEUED ID':36}  CLIENT USER MESSAGE ID")
    for entry in entries:
        click.echo(
            f"{_codex_display(entry['id']):36}  {_codex_display(entry['clientUserMessageId'])}"
        )
    return None
