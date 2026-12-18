from typing import cast

import click

from conflua.domain.rooms.models import AGENT_RUNTIMES, AgentRuntime
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds._options import channel_id_option
from conflua.interfaces.dto import ApiResult


@click.group("member", no_args_is_help=False)
def member_commands() -> None:
    """成员和会话。"""


@member_commands.command("list", help="列出当前频道成员")
@channel_id_option
@click.pass_obj
def member_list(client: ConfluaClient) -> ApiResult:
    return client.member_list()


@member_commands.command("sessions", help="列出指定运行时在频道工作目录中的候选会话")
@channel_id_option
@click.option(
    "--runtime",
    type=click.Choice(AGENT_RUNTIMES),
    default="codex",
    show_default=True,
    help="目标智能体运行时",
)
@click.pass_obj
def member_sessions(client: ConfluaClient, runtime: str) -> ApiResult:
    return client.member_sessions(runtime=cast(AgentRuntime, runtime))


@member_commands.command("tree", help="读取频道成员树")
@channel_id_option
@click.pass_obj
def member_tree(client: ConfluaClient) -> ApiResult:
    return client.member_tree()


@member_commands.group("group", no_args_is_help=True)
def member_group_commands() -> None:
    """管理成员分组。"""


@member_group_commands.command("create", help="创建分组")
@channel_id_option
@click.option("--name", required=True)
@click.option("--parent-group-id")
@click.pass_obj
def member_group_create(client: ConfluaClient, name: str, parent_group_id: str | None) -> ApiResult:
    return client.member_group_create(name, parent_group_id)


@member_group_commands.command("update", help="重命名或移动分组")
@click.argument("group_id")
@channel_id_option
@click.option("--name")
@click.option("--parent-group-id")
@click.option("--root", is_flag=True, help="移动到顶层")
@click.pass_obj
def member_group_update(
    client: ConfluaClient,
    group_id: str,
    name: str | None,
    parent_group_id: str | None,
    root: bool,
) -> ApiResult:
    return client.member_group_update(group_id, name, parent_group_id, root)


@member_group_commands.command("delete", help="删除分组（默认只删除空分组）")
@click.argument("group_id")
@channel_id_option
@click.option("--confirm-contents", is_flag=True, help="一并删除成员和子分组")
@click.option(
    "--close-session/--no-close-session",
    default=True,
    show_default=True,
    help="删除含成员分组时是否关闭不再有活动绑定的会话",
)
@click.pass_obj
def member_group_delete(
    client: ConfluaClient,
    group_id: str,
    confirm_contents: bool,
    close_session: bool,
) -> ApiResult:
    if close_session:
        return client.member_group_delete(group_id, confirm_contents=confirm_contents)
    return client.member_group_delete(
        group_id, confirm_contents=confirm_contents, close_session=False
    )


@member_commands.command("create", help="创建未绑定会话的成员")
@channel_id_option
@click.option("--name", required=True, help="聊天室中的成员名称")
@click.option("--group-id", help="成员归属的分组")
@click.pass_obj
def member_create(
    client: ConfluaClient,
    name: str,
    group_id: str | None,
) -> ApiResult:
    return client.member_create(name, group_id)


@member_commands.command("bind", help="将已有会话绑定到未绑定成员")
@click.argument("member_id")
@channel_id_option
@click.option("--session-id", required=True, help="完整会话 UUID")
@click.option(
    "--runtime",
    type=click.Choice(AGENT_RUNTIMES),
    default="codex",
    show_default=True,
    help="目标智能体运行时",
)
@click.pass_obj
def member_bind(client: ConfluaClient, member_id: str, session_id: str, runtime: str) -> ApiResult:
    return client.member_bind(member_id, session_id, runtime=cast(AgentRuntime, runtime))


@member_commands.command("unbind", help="解绑成员与智能体会话，保留成员和会话")
@click.argument("member_id")
@channel_id_option
@click.pass_obj
def member_unbind(client: ConfluaClient, member_id: str) -> ApiResult:
    return client.member_unbind(member_id)


@member_commands.command("update", help="修改成员名称、分组或迁移到同目录活跃频道，不改变会话绑定")
@click.argument("member_id")
@channel_id_option
@click.option("--name")
@click.option("--group-id")
@click.option("--ungroup", is_flag=True, help="取消成员分组")
@click.option(
    "--target-channel-id",
    help="迁移成员到同项目同目录的另一活跃频道（迁出后自动移出原分组）",
)
@click.pass_obj
def member_update(
    client: ConfluaClient,
    member_id: str,
    name: str | None,
    group_id: str | None,
    ungroup: bool,
    target_channel_id: str | None,
) -> ApiResult:
    if target_channel_id is None:
        return client.member_update(member_id, name, group_id, ungroup)
    return client.member_update(
        member_id, name, group_id, ungroup, target_channel_id=target_channel_id
    )


@member_commands.command("delete", help="删除成员，保留历史且不关闭会话")
@click.argument("member_id")
@channel_id_option
@click.pass_obj
def member_delete(client: ConfluaClient, member_id: str) -> ApiResult:
    return client.member_delete(member_id)


@member_commands.command("interrupt", help="中断成员当前运行轮次")
@click.argument("member_id")
@channel_id_option
@click.pass_obj
def member_interrupt(client: ConfluaClient, member_id: str) -> ApiResult:
    return client.member_interrupt(member_id)


@member_commands.command("resume", help="恢复成员已绑定的既有会话")
@click.argument("member_id")
@channel_id_option
@click.pass_obj
def member_resume(client: ConfluaClient, member_id: str) -> ApiResult:
    return client.member_resume(member_id)


@member_commands.command(
    "close-session",
    help="关闭空闲成员当前运行的会话，保留成员与绑定关系（后续可随时恢复）",
)
@click.argument("member_id")
@channel_id_option
@click.pass_obj
def member_close_session(client: ConfluaClient, member_id: str) -> ApiResult:
    return client.member_close_session(member_id)


@member_commands.command("model", help="读取成员会话模型目录、当前模型与推理强度")
@click.argument("member_id")
@channel_id_option
@click.pass_obj
def member_model(client: ConfluaClient, member_id: str) -> ApiResult:
    return client.member_model(member_id)


@member_commands.command("model-update", help="设置成员后续轮次使用的模型及推理强度")
@click.argument("member_id")
@channel_id_option
@click.option("--session-id", required=True)
@click.option("-m", "--model", required=True)
@click.option("--reasoning-effort", help="推理强度，例如 low、medium、high、xhigh")
@click.pass_obj
def member_model_update(
    client: ConfluaClient,
    member_id: str,
    session_id: str,
    model: str,
    reasoning_effort: str | None,
) -> ApiResult:
    if reasoning_effort is None:
        return client.member_model_update(member_id, session_id, model)
    return client.member_model_update(
        member_id, session_id, model, reasoning_effort=reasoning_effort
    )


@member_commands.command("mcp", help="查询成员会话可用的 MCP 服务目录")
@click.argument("member_id")
@channel_id_option
@click.pass_obj
def member_mcp(client: ConfluaClient, member_id: str) -> ApiResult:
    return client.member_mcp(member_id)


@member_commands.command("catalog", help="查看聊天室和同伴")
@click.argument("member_id", required=False)
@channel_id_option
@click.pass_obj
def member_catalog(client: ConfluaClient, member_id: str | None) -> ApiResult:
    return client.member_catalog(member_id)


@member_commands.command("context", help="查阅成员最近可见消息，可筛选；记录提供内容，不代表已读")
@click.argument("member_id", required=False)
@channel_id_option
@click.option("--message-id", help="查单条消息，与其他筛选和游标互斥")
@click.option(
    "--message-seq", type=click.IntRange(min=1), help="按序号查单条消息，与其他筛选和游标互斥"
)
@click.option("--keyword", help="正文中的字面子串")
@click.option("--before-seq", type=click.IntRange(min=1))
@click.option("--after-seq", type=click.IntRange(min=0))
@click.option("--limit", type=click.IntRange(1, 200), default=50, show_default=True)
@click.pass_obj
def member_context(
    client: ConfluaClient,
    member_id: str | None,
    message_id: str | None,
    message_seq: int | None,
    keyword: str | None,
    before_seq: int | None,
    after_seq: int | None,
    limit: int,
) -> ApiResult:
    return client.member_context(
        member_id,
        message_id,
        keyword,
        before_seq,
        after_seq,
        limit,
        message_seq=message_seq,
    )
