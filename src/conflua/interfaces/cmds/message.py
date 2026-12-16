from typing import Literal

import click
from pydantic import ValidationError

from conflua.domain.rooms.models import CapabilityReference, McpServerReference, SkillReference
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds._options import channel_id_option, validate_keyword
from conflua.interfaces.dto import ApiResult


def _parse_capability(raw: str, kind: Literal["skill", "mcp_server"]) -> CapabilityReference:
    item_id, separator, item_name = raw.partition("=")
    item_id = item_id.strip()
    item_name = item_name.strip() if separator else item_id
    try:
        if kind == "skill":
            return SkillReference(id=item_id, name=item_name)
        return McpServerReference(id=item_id, name=item_name)
    except ValidationError as exc:
        raise click.BadParameter(f"无效的能力引用：{raw}") from exc


@click.group("message", no_args_is_help=False)
def message_commands() -> None:
    """消息和发布。"""


@message_commands.command("list", help="查询消息页")
@channel_id_option
@click.option("--member-id", help="筛选发送者或实际接收成员")
@click.option("--keyword", callback=validate_keyword, help="正文中的字面子串，最多 200 字符")
@click.option("--before-seq", type=click.IntRange(min=1))
@click.option("--limit", type=click.IntRange(1, 200), default=50, show_default=True)
@click.pass_obj
def message_list(
    client: ConfluaClient,
    member_id: str | None,
    keyword: str | None,
    before_seq: int | None,
    limit: int,
) -> ApiResult:
    return client.message_list(member_id, before_seq, limit, keyword=keyword)


@message_commands.command("get", help="查询单条消息（按消息 ID 或 --message-seq）")
@click.argument("message_id", required=False)
@channel_id_option
@click.option("--message-seq", type=click.IntRange(min=1), help="按频道内消息序号查询")
@click.pass_obj
def message_get(
    client: ConfluaClient,
    message_id: str | None,
    message_seq: int | None,
) -> ApiResult:
    if message_seq is None:
        return client.message_get(message_id)
    return client.message_get(message_id, message_seq=message_seq)


@message_commands.command("updates", help="按 ID 批量获取消息更新")
@channel_id_option
@click.option("--message-id", "message_ids", multiple=True, required=True)
@click.option("--retained-id", "retained_ids", multiple=True)
@click.option("--member-id")
@click.option("--keyword", callback=validate_keyword)
@click.pass_obj
def message_updates(
    client: ConfluaClient,
    message_ids: tuple[str, ...],
    retained_ids: tuple[str, ...],
    member_id: str | None,
    keyword: str | None,
) -> ApiResult:
    return client.message_updates(
        list(message_ids),
        list(retained_ids),
        member_id,
        keyword,
    )


@message_commands.command("publish", help="显式发布消息")
@channel_id_option
@click.option("--publication-id", required=True)
@click.option("--content", required=True)
@click.option("--mention", multiple=True)
@click.option("--group", "groups", multiple=True, help="选择分组及其全部下级成员")
@click.option("--reply-to")
@click.option("--reply-to-seq", type=click.IntRange(min=1), help="按频道内消息序号引用回复")
@click.option(
    "--skill",
    "skills",
    multiple=True,
    help="附带技能引用（格式 ID 或 ID=NAME，可重复）",
)
@click.option(
    "--mcp-server",
    "mcp_servers",
    multiple=True,
    help="附带 MCP 服务引用（格式 ID 或 ID=NAME，可重复）",
)
@click.option("--as-member", help="以此成员发布；省略时使用固定用户身份")
@click.pass_obj
def message_publish(
    client: ConfluaClient,
    publication_id: str,
    content: str,
    mention: tuple[str, ...],
    groups: tuple[str, ...],
    reply_to: str | None,
    reply_to_seq: int | None,
    skills: tuple[str, ...],
    mcp_servers: tuple[str, ...],
    as_member: str | None,
) -> ApiResult:
    capabilities: list[CapabilityReference] = [
        *(_parse_capability(item, "skill") for item in skills),
        *(_parse_capability(item, "mcp_server") for item in mcp_servers),
    ]
    if capabilities:
        return client.message_publish(
            publication_id,
            content,
            list(mention),
            reply_to,
            as_member,
            mentioned_group_ids=list(groups),
            reply_to_message_seq=reply_to_seq,
            capabilities=capabilities,
        )
    return client.message_publish(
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
@channel_id_option
@click.option("--as-member", help="使用发布时的成员身份找回；省略时查询固定用户发布")
@click.pass_obj
def message_publication_get(
    client: ConfluaClient, publication_id: str, as_member: str | None
) -> ApiResult:
    return client.message_publication_get(publication_id, as_member)


@message_commands.command(
    "delete",
    help=(
        "删除单条消息（按消息 ID 或 --message-seq，"
        "仅移除 Conflua 记录与未完成投递，不撤回智能体会话上下文）"
    ),
)
@click.argument("message_id", required=False)
@channel_id_option
@click.option("--message-seq", type=click.IntRange(min=1), help="按频道内消息序号指定消息")
@click.pass_obj
def message_delete(
    client: ConfluaClient,
    message_id: str | None,
    message_seq: int | None,
) -> ApiResult:
    if message_seq is None:
        return client.message_delete(message_id)
    return client.message_delete(message_id, message_seq=message_seq)
