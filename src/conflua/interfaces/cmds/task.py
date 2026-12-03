from collections.abc import Callable
from typing import get_args

import click

from conflua.domain.rooms.models import TaskStatus
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds._options import channel_id_option
from conflua.interfaces.dto import ApiResult

_STATUS = click.Choice(get_args(TaskStatus))


def _task_selector[F: Callable[..., object]](command: F) -> F:
    command = click.option("--task-seq", type=click.IntRange(min=1), help="频道内序号，如 T1 传 1")(
        command
    )
    return click.argument("task_id", required=False)(command)


def _task_fields[F: Callable[..., object]](command: F) -> F:
    options = (
        click.option("--description", help="任务描述"),
        click.option("--status", type=_STATUS, help="任务状态"),
        click.option("--parent-task-id", help="同频道父任务的完整 ID"),
        click.option(
            "--depends-on",
            "depends_on",
            multiple=True,
            help="同频道前置任务 ID，可重复；更新时替换整份列表",
        ),
        click.option("--assignee-member-id", help="负责人的频道成员 ID"),
        click.option("--note", help="进展或阻塞原因"),
        click.option(
            "--source-message-seq", type=click.IntRange(min=1), help="来源消息在本频道的序号"
        ),
    )
    for option in reversed(options):
        command = option(command)
    return command


@click.group("task", no_args_is_help=False)
def task_commands() -> None:
    """频道任务。"""


@task_commands.command("list", help="查询频道任务（默认包含已关闭任务）")
@channel_id_option
@click.option("--status", type=_STATUS, help="按任务状态筛选")
@click.option("--assignee-member-id", help="按负责人 ID 筛选")
@click.option("--parent-task-id", help="仅列出指定父任务的直接子任务")
@click.option(
    "--include-closed/--no-include-closed", default=True, help="是否包含已完成和已取消的任务"
)
@click.pass_obj
def task_list(
    client: ConfluaClient,
    status: TaskStatus | None,
    assignee_member_id: str | None,
    parent_task_id: str | None,
    include_closed: bool,
) -> ApiResult:
    return client.list_tasks(
        status=status,
        assignee_member_id=assignee_member_id,
        parent_task_id=parent_task_id,
        include_closed=include_closed,
    )


@task_commands.command("get", help="按任务 ID 或 --task-seq 查询")
@_task_selector
@channel_id_option
@click.pass_obj
def task_get(client: ConfluaClient, task_id: str | None, task_seq: int | None) -> ApiResult:
    return client.get_task(task_id, task_seq=task_seq)


@task_commands.command("create", help="创建频道任务")
@channel_id_option
@click.option("--title", required=True, help="任务标题")
@_task_fields
@click.pass_obj
def task_create(
    client: ConfluaClient,
    title: str,
    description: str | None,
    status: TaskStatus | None,
    parent_task_id: str | None,
    depends_on: tuple[str, ...],
    assignee_member_id: str | None,
    note: str | None,
    source_message_seq: int | None,
) -> ApiResult:
    return client.create_task(
        title,
        description=description,
        status=status,
        parent_task_id=parent_task_id,
        depends_on_task_ids=list(depends_on) if depends_on else None,
        assignee_member_id=assignee_member_id,
        note=note,
        source_message_seq=source_message_seq,
    )


@task_commands.command("update", help="按任务 ID 或 --task-seq 更新。省略的字段保留原值。")
@_task_selector
@channel_id_option
@click.option("--title", help="新标题")
@_task_fields
@click.option("--clear-parent", is_flag=True, help="移至顶层")
@click.option("--clear-assignee", is_flag=True, help="取消指派")
@click.option("--clear-dependencies", is_flag=True, help="清除全部前置依赖")
@click.option("--clear-description", is_flag=True, help="清空任务描述")
@click.option("--clear-note", is_flag=True, help="清空备注")
@click.option("--clear-source-message-seq", is_flag=True, help="解除来源消息关联")
@click.pass_obj
def task_update(
    client: ConfluaClient,
    task_id: str | None,
    task_seq: int | None,
    title: str | None,
    description: str | None,
    status: TaskStatus | None,
    parent_task_id: str | None,
    depends_on: tuple[str, ...],
    assignee_member_id: str | None,
    note: str | None,
    source_message_seq: int | None,
    clear_parent: bool,
    clear_assignee: bool,
    clear_dependencies: bool,
    clear_description: bool,
    clear_note: bool,
    clear_source_message_seq: bool,
) -> ApiResult:
    if clear_dependencies and depends_on:
        raise click.UsageError("不能同时使用 --depends-on 和 --clear-dependencies")
    return client.update_task(
        task_id,
        task_seq=task_seq,
        title=title,
        description=description,
        status=status,
        parent_task_id=parent_task_id,
        depends_on_task_ids=list(depends_on) if depends_on or clear_dependencies else None,
        assignee_member_id=assignee_member_id,
        note=note,
        source_message_seq=source_message_seq,
        clear_parent=clear_parent,
        clear_assignee=clear_assignee,
        clear_description=clear_description,
        clear_note=clear_note,
        clear_source_message_seq=clear_source_message_seq,
    )


@task_commands.command(
    "delete", help="按任务 ID 或 --task-seq 删除。子任务上移一级，与该任务相连的依赖移除。"
)
@_task_selector
@channel_id_option
@click.pass_obj
def task_delete(client: ConfluaClient, task_id: str | None, task_seq: int | None) -> ApiResult:
    return client.delete_task(task_id, task_seq=task_seq)


@task_commands.command(
    "clear", help="删除本频道指定状态的任务并移除关联依赖。保留的子任务上移到最近保留的祖先或顶层。"
)
@channel_id_option
@click.option(
    "--status", "statuses", type=_STATUS, multiple=True, help="可重复；默认 done、cancelled"
)
@click.pass_obj
def task_clear(client: ConfluaClient, statuses: tuple[TaskStatus, ...]) -> ApiResult:
    return client.clear_tasks(list(statuses) if statuses else None)
