import click

from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds._options import channel_id_option
from conflua.interfaces.dto import ApiResult


@click.group("delivery", no_args_is_help=False)
def delivery_commands() -> None:
    """查询持久投递。"""


@delivery_commands.command("list", help="列出消息的历史投递（status 不代表当前队列）")
@click.argument("message_id", required=False)
@channel_id_option
@click.option("--message-seq", type=click.IntRange(min=1), help="按频道内消息序号查询")
@click.option(
    "--status",
    type=click.Choice(("pending", "submitting", "queued", "received", "rejected", "unknown")),
)
@click.option("--member-id")
@click.pass_obj
def delivery_list(
    client: ConfluaClient,
    message_id: str | None,
    message_seq: int | None,
    status: str | None,
    member_id: str | None,
) -> ApiResult:
    if message_seq is None:
        return client.delivery_list(message_id, status, member_id)
    return client.delivery_list(message_id, status, member_id, message_seq=message_seq)


@delivery_commands.command(
    "get",
    help="查询单条历史投递（MESSAGE_ID DELIVERY_ID，或 DELIVERY_ID --message-seq SEQ）",
)
@click.argument("first_id")
@click.argument("second_id", required=False)
@channel_id_option
@click.option("--message-seq", type=click.IntRange(min=1), help="按频道内消息序号查询")
@click.pass_obj
def delivery_get(
    client: ConfluaClient,
    first_id: str,
    second_id: str | None,
    message_seq: int | None,
) -> ApiResult:
    if message_seq is not None:
        if second_id is not None:
            raise click.UsageError("使用 --message-seq 时只能提供单个投递 ID")
        return client.delivery_get(None, first_id, message_seq=message_seq)
    if second_id is None:
        raise click.UsageError("请提供 MESSAGE_ID 和 DELIVERY_ID，或使用 DELIVERY_ID --message-seq")
    return client.delivery_get(first_id, second_id)
