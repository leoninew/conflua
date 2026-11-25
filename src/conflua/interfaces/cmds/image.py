import click

from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult


@click.group("image", no_args_is_help=False)
def image_commands() -> None:
    """上传图片并定位图片读取地址。"""


@image_commands.command("upload", help="上传本地图片并返回 URL 与 Markdown")
@click.argument("room_id")
@click.option(
    "--file",
    "file_path",
    required=True,
    type=click.Path(exists=True, dir_okay=False, readable=True, resolve_path=True, path_type=str),
)
@click.pass_obj
def image_upload(client: ConfluaClient, room_id: str, file_path: str) -> ApiResult:
    return client.image_upload(room_id, file_path)


@image_commands.command("read", help="返回服务端图片读取 URL，不打印二进制内容")
@click.argument("room_id")
@click.argument("image_id")
@click.pass_obj
def image_read(client: ConfluaClient, room_id: str, image_id: str) -> ApiResult:
    return client.image_read(room_id, image_id)
