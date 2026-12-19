from typing import cast

import click

from conflua.domain.rooms.models import (
    AGENT_RUNTIMES,
    CHANNEL_LIST_STATUSES,
    AgentRuntime,
    ChannelListStatus,
)
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds._options import channel_id_option, validate_keyword
from conflua.interfaces.dto import ApiResult


@click.group("channel", no_args_is_help=False)
def channel_commands() -> None:
    """频道、工作目录与频道状态。"""


@channel_commands.command("list", help="列出指定聊天室的频道")
@click.argument("room_id")
@click.option(
    "--status",
    type=click.Choice(CHANNEL_LIST_STATUSES),
    default="active",
    show_default=True,
    help="按频道状态筛选",
)
@click.option("--keyword", default=None, callback=validate_keyword, help="按频道名称关键词筛选")
@click.option("--limit", type=click.IntRange(1, 200), default=None, help="最多返回的频道数量")
@click.option("--offset", type=click.IntRange(min=0), default=None, help="跳过的频道数量")
@click.pass_obj
def channel_list(
    client: ConfluaClient,
    room_id: str,
    status: str,
    keyword: str | None,
    limit: int | None,
    offset: int | None,
) -> ApiResult:
    return client.channel_list(
        room_id,
        status=cast(ChannelListStatus, status),
        keyword=keyword,
        limit=limit,
        offset=offset,
    )


@channel_commands.command("create", help="在指定聊天室创建频道")
@click.argument("room_id")
@click.option("--name", required=True)
@click.option("--description", default="")
@click.option("--worktree/--no-worktree", default=False)
@click.option(
    "--worktree-name",
    default=None,
    help="启用 --worktree 时可选的英文短名（生成同级目录 <repo>-<name> 与分支 conflua/<name>）",
)
@click.option(
    "--base-branch",
    default=None,
    help="启用 --worktree 时可选的基准分支或 Git 引用（默认取房间主目录当前 HEAD）",
)
@click.pass_obj
def channel_create(
    client: ConfluaClient,
    room_id: str,
    name: str,
    description: str,
    worktree: bool,
    worktree_name: str | None,
    base_branch: str | None,
) -> ApiResult:
    return client.channel_create(
        room_id,
        name,
        worktree,
        description,
        worktree_name=worktree_name,
        base_branch=base_branch,
    )


@channel_commands.command("get", help="读取频道信息")
@click.argument("channel_id")
@click.pass_obj
def channel_get(client: ConfluaClient, channel_id: str) -> ApiResult:
    return client.channel_get(channel_id)


@channel_commands.command(
    "worktree-preview", help="只读预检 worktree 频道的目录、脏状态与分支合并情况"
)
@click.argument("channel_id")
@click.pass_obj
def channel_worktree_preview(client: ConfluaClient, channel_id: str) -> ApiResult:
    return client.channel_worktree_removal_preview(channel_id)


@channel_commands.command("archive", help="归档非默认频道")
@click.argument("channel_id")
@click.option(
    "--close-session/--no-close-session",
    default=True,
    show_default=True,
    help="归档频道时是否关闭不再有其他活跃频道绑定的会话",
)
@click.pass_obj
def channel_archive(client: ConfluaClient, channel_id: str, close_session: bool) -> ApiResult:
    return client.channel_archive(channel_id, close_session=close_session)


@channel_commands.command("unarchive", help="恢复已归档的非默认频道")
@click.argument("channel_id")
@click.option("--name", default=None, help="恢复时可选指定新的频道名称")
@click.pass_obj
def channel_unarchive(client: ConfluaClient, channel_id: str, name: str | None) -> ApiResult:
    return client.channel_unarchive(channel_id, name=name)


@channel_commands.command("update", help="修改频道名称和描述")
@click.argument("channel_id")
@click.option("--name", required=True)
@click.option("--description", default="")
@click.pass_obj
def channel_update(
    client: ConfluaClient,
    channel_id: str,
    name: str,
    description: str,
) -> ApiResult:
    return client.channel_update(channel_id, name, description)


@channel_commands.command("delete", help="删除非默认频道")
@click.argument("channel_id")
@click.option(
    "--close-session/--no-close-session",
    default=True,
    show_default=True,
    help="删除活跃频道时是否关闭不再有其他活跃频道绑定的会话",
)
@click.option(
    "--remove-worktree/--no-remove-worktree",
    default=False,
    show_default=True,
    help="删除 worktree 频道时同时移除干净的 Git worktree 目录",
)
@click.option(
    "--delete-branch/--no-delete-branch",
    default=False,
    show_default=True,
    help="移除 worktree 目录后同时删除已合并或无新提交的关联分支",
)
@click.option(
    "--force-delete-branch",
    is_flag=True,
    default=False,
    help="与 --delete-branch 配合，强制删除包含未合并提交的关联分支（不可恢复）",
)
@click.pass_obj
def channel_delete(
    client: ConfluaClient,
    channel_id: str,
    close_session: bool,
    remove_worktree: bool,
    delete_branch: bool,
    force_delete_branch: bool,
) -> ApiResult:
    return client.channel_delete(
        channel_id,
        close_session=close_session,
        remove_worktree=remove_worktree,
        delete_branch=delete_branch,
        force_delete_branch=force_delete_branch,
    )


@channel_commands.command("snapshot", help="读取指定频道的资源快照和消息页")
@channel_id_option
@click.option("--member-id", help="筛选发送者或实际接收成员")
@click.option("--keyword", callback=validate_keyword, help="正文中的字面子串，最多 200 字符")
@click.option("--before-seq", type=click.IntRange(min=1))
@click.option("--limit", type=click.IntRange(1, 200), default=50, show_default=True)
@click.pass_obj
def channel_snapshot(
    client: ConfluaClient,
    member_id: str | None,
    keyword: str | None,
    before_seq: int | None,
    limit: int,
) -> ApiResult:
    return client.channel_snapshot(member_id, before_seq, limit, keyword=keyword)


@channel_commands.command("metadata", help="读取当前频道资源和统计")
@channel_id_option
@click.pass_obj
def channel_metadata(client: ConfluaClient) -> ApiResult:
    return client.channel_metadata()


@channel_commands.command("activity", help="读取当前频道活动摘要和事件游标")
@channel_id_option
@click.pass_obj
def channel_activity(client: ConfluaClient) -> ApiResult:
    return client.channel_activity()


@channel_commands.command("events", help="补取当前频道事件")
@channel_id_option
@click.option("--after-event-id", type=int, default=0, show_default=True)
@click.option("--limit", type=click.IntRange(1, 200), default=200, show_default=True)
@click.pass_obj
def channel_events(client: ConfluaClient, after_event_id: int, limit: int) -> ApiResult:
    return client.channel_events(after_event_id, limit)


@channel_commands.command("clear", help="清空当前频道消息和不可用成员")
@channel_id_option
@click.pass_obj
def channel_clear(client: ConfluaClient) -> ApiResult:
    return client.channel_clear()


@channel_commands.command("skills", help="查询指定运行时在当前频道工作目录可用的技能")
@channel_id_option
@click.option("--force-reload", is_flag=True, help="强制重新扫描技能目录")
@click.option(
    "--runtime",
    type=click.Choice(AGENT_RUNTIMES),
    multiple=True,
    help="目标智能体运行时，可重复指定以查询交集（省略时按频道活跃成员自动推导）",
)
@click.pass_obj
def channel_skills(
    client: ConfluaClient,
    force_reload: bool,
    runtime: tuple[str, ...],
) -> ApiResult:
    unique = list(dict.fromkeys(runtime))
    if len(unique) > 1:
        return client.channel_skills(
            force_reload=force_reload,
            runtimes=cast(list[AgentRuntime], unique),
        )
    return client.channel_skills(
        force_reload=force_reload,
        runtime=cast(AgentRuntime | None, unique[0] if unique else None),
    )
