import click

from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult


@click.group("member", no_args_is_help=False)
def member_commands() -> None:
    """成员和会话。"""


@member_commands.command("list", help="列出聊天室成员")
@click.argument("room_id")
@click.pass_obj
def member_list(client: ConfluaClient, room_id: str) -> ApiResult:
    return client.member_list(room_id)


@member_commands.command("sessions", help="列出项目目录内的 Codex 会话")
@click.argument("room_id")
@click.pass_obj
def member_sessions(client: ConfluaClient, room_id: str) -> ApiResult:
    return client.member_sessions(room_id)


@member_commands.command("create", help="创建指定模型的 Codex 会话并加入当前频道")
@click.argument("room_id")
@click.option("--name", required=True, help="聊天室中的成员名称")
@click.option("-m", "--model", required=True, help="完整模型值，例如 sub2api/gpt-6.1-terra")
@click.option(
    "--cwd",
    type=click.Path(exists=True, file_okay=False, resolve_path=True, path_type=str),
    help="创建会话的工作目录；省略时使用当前频道目录",
)
@click.option("--topic-id", multiple=True, help="订阅话题，可重复；省略时不订阅话题")
@click.option("--role-id", help="创建后发送给成员的角色 ID")
@click.pass_obj
def member_create(
    client: ConfluaClient,
    room_id: str,
    name: str,
    model: str,
    cwd: str | None,
    topic_id: tuple[str, ...],
    role_id: str | None,
) -> ApiResult:
    return client.member_create(room_id, name, model, cwd, list(topic_id), role_id)


@member_commands.command("add", help="添加已存在的会话为成员")
@click.argument("room_id")
@click.option("--session-id", required=True)
@click.option("--name", required=True)
@click.option("--topic-id", multiple=True, help="订阅话题，可重复；省略时不订阅话题")
@click.pass_obj
def member_add(
    client: ConfluaClient, room_id: str, session_id: str, name: str, topic_id: tuple[str, ...]
) -> ApiResult:
    return client.member_add(room_id, session_id, name, list(topic_id))


@member_commands.command("update", help="更新成员")
@click.argument("room_id")
@click.argument("member_id")
@click.option("--name", required=True)
@click.option("--topic-id", multiple=True, help="订阅话题，可重复；省略时清空订阅")
@click.pass_obj
def member_update(
    client: ConfluaClient, room_id: str, member_id: str, name: str, topic_id: tuple[str, ...]
) -> ApiResult:
    return client.member_update(room_id, member_id, name, list(topic_id))


@member_commands.command("delete", help="删除成员")
@click.argument("room_id")
@click.argument("member_id")
@click.pass_obj
def member_delete(client: ConfluaClient, room_id: str, member_id: str) -> ApiResult:
    return client.member_delete(room_id, member_id)


@member_commands.command("interrupt", help="中断成员当前运行轮次")
@click.argument("room_id")
@click.argument("member_id")
@click.pass_obj
def member_interrupt(client: ConfluaClient, room_id: str, member_id: str) -> ApiResult:
    return client.member_interrupt(room_id, member_id)


@member_commands.command("model", help="读取成员会话模型目录")
@click.argument("room_id")
@click.argument("member_id")
@click.pass_obj
def member_model(client: ConfluaClient, room_id: str, member_id: str) -> ApiResult:
    return client.member_model(room_id, member_id)


@member_commands.command("model-update", help="设置成员后续轮次使用的模型")
@click.argument("room_id")
@click.argument("member_id")
@click.option("--session-id", required=True)
@click.option("-m", "--model", required=True)
@click.pass_obj
def member_model_update(
    client: ConfluaClient, room_id: str, member_id: str, session_id: str, model: str
) -> ApiResult:
    return client.member_model_update(room_id, member_id, session_id, model)


@member_commands.command("catalog", help="查看聊天室、同伴、话题及自身订阅")
@click.argument("room_id")
@click.argument("member_id", required=False)
@click.pass_obj
def member_catalog(client: ConfluaClient, room_id: str, member_id: str | None) -> ApiResult:
    return client.member_catalog(room_id, member_id)


@member_commands.command("context", help="查阅成员最近可见消息，可筛选；记录提供位置，不代表已读")
@click.argument("room_id")
@click.argument("member_id", required=False)
@click.option("--message-id", help="查单条消息，与其他筛选和游标互斥")
@click.option("--topic-id")
@click.option("--keyword", help="正文中的字面子串")
@click.option("--before-seq", type=click.IntRange(min=1))
@click.option("--after-seq", type=click.IntRange(min=0))
@click.option("--limit", type=click.IntRange(1, 200), default=50, show_default=True)
@click.pass_obj
def member_context(
    client: ConfluaClient,
    room_id: str,
    member_id: str | None,
    message_id: str | None,
    topic_id: str | None,
    keyword: str | None,
    before_seq: int | None,
    after_seq: int | None,
    limit: int,
) -> ApiResult:
    return client.member_context(
        room_id, member_id, message_id, topic_id, keyword, before_seq, after_seq, limit
    )


@member_commands.command("positions", help="查看成员话题查阅位置，不推进位置")
@click.argument("room_id")
@click.argument("member_id", required=False)
@click.pass_obj
def member_positions(client: ConfluaClient, room_id: str, member_id: str | None) -> ApiResult:
    return client.member_positions(room_id, member_id)
