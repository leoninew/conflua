from __future__ import annotations

from pathlib import Path
from uuid import UUID

import click

from conflua.interfaces import agy_local
from conflua.interfaces.dto import ApiResult


def _agy_display(value: object) -> str:
    if value is None:
        return "-"
    text = str(value)
    return "".join(character if character.isprintable() else " " for character in text)


@click.group("agy")
def agy_commands() -> None:
    """查询本机 Antigravity CLI/ACP 会话与模型（不连接 Conflua 服务）。"""


@agy_commands.command("models", help="查询本机 Antigravity CLI 可用模型及推理强度")
def agy_models() -> ApiResult | None:
    rows = agy_local.list_models()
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
        click.echo(
            f"{_agy_display(row.get('model')):32}  {effort_text:24}  "
            f"{_agy_display(row.get('displayName'))}"
        )
    return None


@agy_commands.group("session")
def agy_session_commands() -> None:
    """本机 Antigravity 会话查询。"""


@agy_session_commands.command("list", help="列出指定目录在本机 Antigravity 中的会话")
@click.option(
    "--cwd",
    type=click.Path(exists=True, file_okay=False, resolve_path=True, path_type=Path),
    default=".",
    show_default=True,
    help="按完整目录匹配，不包含子目录",
)
def agy_session_list(cwd: Path) -> ApiResult | None:
    rows = agy_local.list_sessions(str(cwd))
    output = click.get_current_context().find_root().meta["output"]
    if output == "json":
        return ApiResult(rows, request_id=None)
    click.echo(f"{'ID':36}  {'STATUS':10}  NAME")
    for row in rows:
        name = _agy_display(row["name"])
        if len(name) > 50:
            name = name[:47] + "..."
        click.echo(f"{_agy_display(row['id']):36}  {_agy_display(row['status']):10}  {name}")
    return None


@agy_session_commands.command("get", help="按完整 UUID 查看本机单个 Antigravity 会话")
@click.argument("session_id", type=click.UUID)
@click.option(
    "--cwd",
    type=click.Path(exists=True, file_okay=False, resolve_path=True, path_type=Path),
    help="核对会话的完整目录",
)
def agy_session_get(session_id: UUID, cwd: Path | None) -> ApiResult | None:
    data = agy_local.get_session(session_id, str(cwd) if cwd is not None else None)
    output = click.get_current_context().find_root().meta["output"]
    if output == "json":
        return ApiResult(data, request_id=None)
    for label, key in (
        ("ID", "id"),
        ("NAME", "name"),
        ("CWD", "cwd"),
        ("RUNTIME", "runtime"),
        ("PROVIDER", "provider"),
        ("STATUS", "status"),
    ):
        click.echo(f"{label:8}  {_agy_display(data.get(key))}")
    return None
