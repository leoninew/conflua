from __future__ import annotations

from pathlib import Path
from uuid import UUID

import click

from conflua.interfaces import codex_local
from conflua.interfaces.dto import ApiResult


@click.group("codex")
def codex_commands() -> None:
    """查询本机共享 Codex daemon 模型、会话与等待队列（不连接 Conflua 服务）。"""


@codex_commands.command("models", help="查询本机共享 Codex daemon 可用模型及推理强度")
def codex_models() -> ApiResult | None:
    rows = codex_local.list_models()
    output = click.get_current_context().find_root().meta["output"]
    if output == "json":
        return ApiResult(rows, request_id=None)
    if not rows:
        click.echo("暂无可用模型")
        return None
    click.echo(f"{'MODEL':32}  {'EFFORTS':24}  NAME")
    for row in rows:
        efforts = row.get("supportedReasoningEfforts")
        effort_text = ",".join(str(item) for item in efforts) if isinstance(efforts, list) else "-"
        if not effort_text:
            effort_text = "-"
        model_text = _codex_display(str(row.get("model")) if row.get("model") is not None else None)
        name_text = _codex_display(
            str(row.get("displayName")) if row.get("displayName") is not None else None
        )
        click.echo(f"{model_text:32}  {effort_text:24}  {name_text}")
    return None


@codex_commands.group("session")
def codex_session_commands() -> None:
    """本机共享 Codex daemon 会话查询。"""


def _codex_display(value: str | None) -> str:
    if value is None:
        return "-"
    return "".join(character if character.isprintable() else " " for character in value)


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


@codex_session_commands.command("get", help="按完整 UUID 查看本机单个 Codex 会话及状态来源")
@click.argument("session_id", type=click.UUID)
@click.option(
    "--cwd",
    type=click.Path(exists=True, file_okay=False, resolve_path=True, path_type=Path),
    help="核对会话的完整目录",
)
def codex_session_get(session_id: UUID, cwd: Path | None) -> ApiResult | None:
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
    """本机 Codex daemon 等待队列，不是 Conflua 投递队列。"""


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
