import click

from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds._options import channel_scoped_options
from conflua.interfaces.dto import ApiResult


@click.group("image", no_args_is_help=False)
def image_commands() -> None:
    """上传图片并定位图片读取地址。"""


@image_commands.command("upload", help="上传本地图片并返回 URL 与 Markdown")
@channel_scoped_options
@click.option(
    "--file",
    "file_path",
    required=True,
    type=click.Path(exists=True, dir_okay=False, readable=True, resolve_path=True, path_type=str),
)
@click.pass_obj
def image_upload(client: ConfluaClient, room_id: str | None, file_path: str) -> ApiResult:
    return client.image_upload(room_id, file_path)


@image_commands.command("read", help="返回服务端图片读取 URL，不打印二进制内容")
@click.argument("image_id")
@channel_scoped_options
@click.pass_obj
def image_read(client: ConfluaClient, image_id: str, room_id: str | None) -> ApiResult:
    return client.image_read(room_id, image_id)
