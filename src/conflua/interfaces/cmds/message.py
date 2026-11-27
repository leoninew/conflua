import click

from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds._options import channel_scoped_options, validate_keyword
from conflua.interfaces.dto import ApiResult


@click.group("message", no_args_is_help=False)
def message_commands() -> None:
    """消息和发布。"""


@message_commands.command("list", help="查询消息页")
@channel_scoped_options
@click.option("--member-id", help="筛选发送者或实际接收成员")
@click.option("--keyword", callback=validate_keyword, help="正文中的字面子串，最多 200 字符")
@click.option("--before-seq", type=click.IntRange(min=1))
@click.option("--limit", type=click.IntRange(1, 200), default=50, show_default=True)
@click.pass_obj
def message_list(
    client: ConfluaClient,
    room_id: str | None,
    member_id: str | None,
    keyword: str | None,
    before_seq: int | None,
    limit: int,
) -> ApiResult:
    return client.message_list(room_id, member_id, before_seq, limit, keyword=keyword)


@message_commands.command("get", help="查询单条消息")
@click.argument("message_id")
@channel_scoped_options
@click.pass_obj
def message_get(client: ConfluaClient, message_id: str, room_id: str | None) -> ApiResult:
    return client.message_get(room_id, message_id)


@message_commands.command("updates", help="按 ID 批量获取消息更新")
@channel_scoped_options
@click.option("--message-id", "message_ids", multiple=True, required=True)
@click.option("--retained-id", "retained_ids", multiple=True)
@click.option("--member-id")
@click.option("--keyword", callback=validate_keyword)
@click.pass_obj
def message_updates(
    client: ConfluaClient,
    room_id: str | None,
    message_ids: tuple[str, ...],
    retained_ids: tuple[str, ...],
    member_id: str | None,
    keyword: str | None,
) -> ApiResult:
    return client.message_updates(
        room_id,
        list(message_ids),
        list(retained_ids),
        member_id,
        keyword,
    )


@message_commands.command("publish", help="显式发布消息")
@channel_scoped_options
@click.option("--publication-id", required=True)
@click.option("--content", required=True)
@click.option("--mention", multiple=True)
@click.option("--group", "groups", multiple=True, help="选择分组及其全部下级成员")
@click.option("--reply-to")
@click.option("--reply-to-seq", type=click.IntRange(min=1), help="按频道内消息序号引用回复")
@click.option("--as-member", help="以此成员发布；省略时使用固定用户身份")
@click.pass_obj
def message_publish(
    client: ConfluaClient,
    room_id: str | None,
    publication_id: str,
    content: str,
    mention: tuple[str, ...],
    groups: tuple[str, ...],
    reply_to: str | None,
    reply_to_seq: int | None,
    as_member: str | None,
) -> ApiResult:
    return client.message_publish(
        room_id,
        publication_id,
        content,
        list(mention),
        reply_to,
        as_member,
        mentioned_group_ids=list(groups),
        reply_to_message_seq=reply_to_seq,
    )


@message_commands.command("publication", help="按稳定编号找回发布")
@click.argument("publication_id")
@channel_scoped_options
@click.option("--as-member", help="使用发布时的成员身份找回；省略时查询固定用户发布")
@click.pass_obj
def publication_get(
    client: ConfluaClient, publication_id: str, room_id: str | None, as_member: str | None
) -> ApiResult:
    return client.publication_get(room_id, publication_id, as_member)
